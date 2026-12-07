//! The send picker's saved preferences and their one cloud sync path.
//!
//! The order, the three caps and the Max shortcut live in `State::send_settings` for drawing and
//! in `prefs.json` as the local cache. The same record is sealed into a single D1 `meta` row;
//! the cloud copy is read at launch and after a save, never by the wallet refresh path. Text
//! edits are debounced so typing a cap is one request, not one per keystroke.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::TextEdit;

use super::{State, cloud_failure};
use crate::keys;
use crate::model::{self, Asset, SendSettingsData};
use crate::remote::RemoteError;

/// The three-slot send-picker state the view draws. Order is a display order, while a cap is
/// indexed by `Asset::index` so it follows the coin rather than its position in the list.
pub struct SendSettings {
    pub order: [Asset; 3],
    /// Typed cap per `Asset::index`; empty means no cap.
    pub limits: [TextEdit; 3],
    pub show_max: bool,
}

impl Default for SendSettings {
    fn default() -> Self {
        Self {
            order: Asset::DEFAULT_SEND_ORDER,
            limits: std::array::from_fn(|_| TextEdit::new("")),
            show_max: true,
        }
    }
}

/// One cloud read or save in flight. The generation is the local edit count when the job was
/// queued: an answer for an older generation must not overwrite a newer local edit.
pub(super) struct SettingsJob {
    generation: u64,
    save: bool,
    result: Receiver<Result<Option<SendSettingsData>, &'static str>>,
}

impl State {
    /// The order the send picker draws.
    pub fn send_asset_order(&self) -> [Asset; 3] {
        self.send_settings.order
    }

    /// The saved cap for `asset` in base units, or `None` when the field is empty.
    pub fn send_asset_limit(&self, asset: Asset) -> Option<u128> {
        model::parse_amount(&self.send_settings.limits[asset.index()].text, asset.decimals())
    }

    /// The cache record: what `prefs.json` and the sealed cloud row both hold.
    pub(super) fn send_settings_data(&self) -> SendSettingsData {
        SendSettingsData {
            order: self
                .send_settings
                .order
                .iter()
                .map(|asset| asset.index() as u8)
                .collect(),
            // The cache and cloud row keep base units, not the typed separators: a cap saved
            // on a decimal-comma device must still parse after a language change or on a
            // device in another locale.
            limits: Asset::ALL
                .iter()
                .map(|asset| {
                    self.send_asset_limit(*asset)
                        .map(|raw| raw.to_string())
                        .unwrap_or_default()
                })
                .collect(),
            show_max: self.send_settings.show_max,
        }
    }

    /// Applies a saved or cloud record. The order is repaired, and each base-unit cap is
    /// formatted into the active locale's separators for the field; the stored value itself
    /// stays locale-independent.
    pub(super) fn apply_send_settings(&mut self, data: &SendSettingsData) {
        self.send_settings.order = data.order_assets();
        for asset in Asset::ALL {
            let text = data
                .limits
                .get(asset.index())
                .map(String::as_str)
                .map(str::trim)
                .and_then(|text| text.parse::<u128>().ok())
                .map(|raw| {
                    model::format_amount(raw, asset.decimals(), asset.decimals() as usize)
                })
                .unwrap_or_default();
            self.send_settings.limits[asset.index()] = TextEdit::new(text);
        }
        self.send_settings.show_max = data.show_max;
    }

    pub fn open_send_settings(&mut self) {
        self.screen = super::Screen::SendSettings;
    }

    /// Moves one coin row in the picker order. Called by the sortable list after a pointer drop
    /// or an Alt+arrow step; the same change saved and pushed to the cloud.
    pub fn move_send_asset(&mut self, from: usize, to: usize) {
        if from == to || from >= self.send_settings.order.len() {
            return;
        }
        let mut order = self.send_settings.order.to_vec();
        let asset = order.remove(from);
        order.insert(to.min(order.len()), asset);
        self.send_settings.order = [order[0], order[1], order[2]];
        self.touch_send_settings();
        self.commit_send_settings();
    }

    /// Flips the amount field's Max shortcut. It only hides the button: the field stays editable.
    pub fn toggle_send_max(&mut self) {
        self.send_settings.show_max = !self.send_settings.show_max;
        self.touch_send_settings();
        self.commit_send_settings();
    }

    /// A cap field changed. The local cache is written at once (it is cheap and is what the next
    /// launch draws), while the cloud write waits for the debounce so a typed number is one
    /// request instead of one per key.
    pub fn send_limit_typed(&mut self, clock: f64) {
        self.touch_send_settings();
        self.settings_due = clock + 0.8;
    }

    /// A field lost focus, a drag ended or the page is being left: flush the debounce and push.
    pub fn commit_send_settings(&mut self) {
        self.settings_due = 0.0;
        self.persist_prefs();
        self.sync_send_settings();
    }

    fn touch_send_settings(&mut self) {
        self.settings_generation = self.settings_generation.wrapping_add(1);
        self.settings_dirty = true;
        self.persist_prefs();
    }

    /// The launch pull: one read of the sealed `send_settings` row. `after_ready` (a normal
    /// launch or unlock) and a completed setup are the only callers; the wallet refresh path
    /// never asks for it.
    pub(crate) fn refresh_send_settings(&mut self) {
        if !self.live() || self.settings_job.is_some() {
            return;
        }
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            return;
        };
        let generation = self.settings_generation;
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let value = (|| {
                let master = keys::master(&*vault, &*remote)?;
                keys::load_send_settings(&*remote, &master)
            })();
            let _ = sender.send(value.map_err(cloud_failure));
        });
        self.settings_job = Some(SettingsJob {
            generation,
            save: false,
            result,
        });
    }

    /// Writes the current record, then reads the winning row back. The read is what refreshes
    /// the cache after a save, and it also picks up a newer row when this write lost a race.
    fn sync_send_settings(&mut self) {
        if !self.live() || !self.settings_dirty || self.settings_job.is_some() {
            return;
        }
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            return;
        };
        let generation = self.settings_generation;
        let data = self.send_settings_data();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let value = (|| {
                let master = keys::master(&*vault, &*remote)?;
                if let Err(error) = keys::save_send_settings(&*remote, &master, &data)
                    && !matches!(error, keys::KeyError::Cloud(RemoteError::Conflict))
                {
                    return Err(error);
                }
                keys::load_send_settings(&*remote, &master)
            })();
            let _ = sender.send(value.map_err(cloud_failure));
        });
        self.settings_job = Some(SettingsJob {
            generation,
            save: true,
            result,
        });
    }

    pub(super) fn drain_settings(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        if self.settings_due > 0.0 {
            if clock >= self.settings_due {
                self.settings_due = 0.0;
                self.sync_send_settings();
            } else {
                tx.wake_at(self.settings_due);
            }
        }

        if let Some(job) = self.settings_job.take() {
            let newer_local_edit = job.generation != self.settings_generation;
            match job.result.try_recv() {
                Ok(result) => {
                    changed |= self.apply_settings_result(job.generation, job.save, result);
                    // A save answered for an older edit: push the newer text now unless the
                    // debounce already has it scheduled.
                    if newer_local_edit && self.settings_dirty && self.settings_due == 0.0 {
                        self.sync_send_settings();
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.settings_job = Some(job);
                    tx.wake_at(clock + 0.1);
                }
                Err(TryRecvError::Disconnected) => {
                    self.settings_error = Some("cloud.err_network");
                    changed = true;
                }
            }
        }
        changed
    }

    fn apply_settings_result(
        &mut self,
        generation: u64,
        save: bool,
        result: Result<Option<SendSettingsData>, &'static str>,
    ) -> bool {
        match result {
            Ok(Some(data)) if generation == self.settings_generation => {
                self.apply_send_settings(&data);
                self.settings_dirty = false;
                self.settings_error = None;
                self.persist_prefs();
                true
            }
            Ok(Some(_)) => false,
            Ok(None) => {
                // No row yet (a brand-new database) or this save lost and the row vanished.
                // Keep the local copy; the next change writes it again.
                if save && generation == self.settings_generation {
                    self.settings_dirty = false;
                }
                false
            }
            Err(key) => {
                self.settings_error = Some(key);
                true
            }
        }
    }

    /// Whether the cloud copy is in step with the local one. Tests use it to wait for a worker.
    #[cfg(test)]
    pub(crate) fn settings_idle(&self) -> bool {
        self.settings_job.is_none() && !self.settings_dirty && self.settings_due == 0.0
    }
}
