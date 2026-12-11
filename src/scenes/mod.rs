use crate::app::{LockStage, State};
use crate::model;

type Scene = (&'static str, fn(&mut State));

/// Every screen and every state a screenshot should cover, with no network and no real vault.
pub(crate) const SCENES: &[Scene] = &[
    ("list", list::scene_list),
    ("list-empty", list::scene_list_empty),
    ("list-loading", list::scene_list_loading),
    ("list-many", list::scene_list_many),
    ("list-edit", list::scene_list_edit),
    ("list-many-ru", list::scene_list_many_ru),
    ("list-many-hi", list::scene_list_many_hi),
    ("list-search", list::scene_list_search),
    ("list-search-none", list::scene_list_search_none),
    ("lock-checking", lock::scene_lock_checking),
    ("lock-setup", lock::scene_lock_setup),
    ("lock-denied", lock::scene_lock_denied),
    ("lock-password", lock::scene_lock_password),
    ("setup-password", setup::scene_setup_password),
    ("setup-existing", setup::scene_setup_existing),
    ("setup-cloud", setup::scene_setup_cloud),
    ("setup-cloud-account", setup::scene_setup_cloud_account),
    ("setup-resume", setup::scene_setup_resume),
    ("create-name", create::scene_create_name),
    ("create-name-working", create::scene_create_name_working),
    ("home", home::scene_home),
    ("home-backup-prompt", home::scene_home_backup_prompt),
    ("home-backup-prompt-ru", home::scene_home_backup_prompt_ru),
    ("home-backup-prompt-hi", home::scene_home_backup_prompt_hi),
    ("home-activity", home::scene_home_activity),
    ("history", home::scene_history),
    ("history-empty", home::scene_history_empty),
    ("history-end", home::scene_history_end),
    ("history-error", home::scene_history_error),
    ("tx-detail", home::scene_tx_detail),
    ("tx-detail-ru", home::scene_tx_detail_ru),
    ("tx-detail-hi", home::scene_tx_detail_hi),
    ("receive", home::scene_receive),
    ("send", send::scene_send),
    ("send-invalid", send::scene_send_invalid),
    ("send-review", send::scene_send_review),
    ("send-auth", send::scene_send_auth),
    ("send-signing", send::scene_send_signing),
    ("send-sent", send::scene_send_sent),
    ("send-error", send::scene_send_error),
    ("send-settings", send::scene_send_settings),
    ("send-settings-ru", send::scene_send_settings_ru),
    ("scan", send::scene_scan),
    ("home-rename", home::scene_home_rename),
    ("home-remove", home::scene_home_remove),
    ("home-remove-error", home::scene_home_remove_error),
    ("backup-warning", backup::scene_backup_warning),
    ("backup-options", backup::scene_backup_options),
    ("backup-gate", backup::scene_backup_gate),
    ("backup-gate-denied", backup::scene_backup_gate_denied),
    ("backup-qr", backup::scene_backup_qr),
    ("backup-qr-working", backup::scene_backup_qr_working),
    ("backup-qr-failed", backup::scene_backup_qr_failed),
    ("backup-file", backup::scene_backup_file),
    ("backup-saved", backup::scene_backup_saved),
    ("backup-ru", backup::scene_backup_ru),
    ("backup-hi", backup::scene_backup_hi),
    ("settings-app", settings::scene_settings_app),
    ("settings-light", settings::scene_settings_light),
    ("password-change", settings::scene_password_change),
    ("guide", settings::scene_guide),
    ("guide-ru", settings::scene_guide_ru),
    ("guide-hi", settings::scene_guide_hi),
    ("setup-ru", setup::scene_setup_ru),
    ("setup-hi", setup::scene_setup_hi),
    ("setup-hi-password", setup::scene_setup_hi_password),
    ("zh-cn", locales::scene_locale_zh_cn),
    ("ru", locales::scene_locale_ru),
    ("hi", locales::scene_locale_hi),
];

/// A fixed instant for every scene. Relative labels read like a real session, but the same
/// snapshot is produced on any day; without this the tx detail prints the capture's wall clock.
pub(crate) const SCENE_NOW: i64 = 1_796_256_000_000;

/// A neutral account for headless scenes. It has no key, no balance and no history; it only
/// gives the layout a wallet to draw. Scenes are never saved to the store.
pub(crate) const SCENE_WALLET: &str = "0x0000000000000000000000000000000000000001";

pub(crate) const SCENE_RECIPIENT: &str = "0x0000000000000000000000000000000000000002";

pub(crate) const SCENE_TX_HASH: &str = "0x0000000000000000000000000000000000000000000000000000000000000000";

/// A fixed value with the same shape as a generated password, so snapshots do not depend on the
/// random source. It is not and never was a real wallet password.
pub(crate) const SCENE_GENERATED_PASSWORD: &str = "K7QF-9XMR-2BVN-4WPD-8HJT-3CLS-6YRA-5GZE";

/// A neutral private key for the backup scenes. It is not a vault key: the fixture writes it
/// straight into the screen state, exactly like a sent hash, so a headless run never reads the
/// developer's real vault.
pub(crate) const SCENE_BACKUP_KEY: &str = "0x1111111111111111111111111111111111111111111111111111111111111111";

pub(crate) fn scene_wallets(s: &mut State) {
    s.is_scene = true;
    s.now = SCENE_NOW;
    // Scenes never run the launch lock, the setup gate or the cloud: they draw a fixed wallet.
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.wallets = vec![model::Wallet {
        address: SCENE_WALLET.into(),
        name: "Wallet".into(),
        created_at: s.now,
        order: 0,
        balances: [0; 3],
        transfers: Vec::new(),
    }];
}

mod list;
mod lock;
mod setup;
mod create;
mod home;
mod send;
mod backup;
mod settings;
mod locales;

pub(crate) use home::*;
pub(crate) use send::*;

#[cfg(test)]
pub(crate) use create::*;
#[cfg(test)]
pub(crate) use list::*;
#[cfg(test)]
pub(crate) use settings::*;
#[cfg(test)]
pub(crate) use setup::*;
