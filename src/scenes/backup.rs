use super::*;
use crate::app::*;
use crate::i18n;
use zeroize::Zeroizing;

pub(crate) fn scene_backup_warning(s: &mut State) {
    scene_home(s);
    s.open_backup();
}

pub(crate) fn scene_backup_options(s: &mut State) {
    scene_backup_warning(s);
    s.backup_proceed();
}

/// The QR page while the vault is opening the sealed key.
pub(crate) fn scene_backup_qr_working(s: &mut State) {
    scene_backup_options(s);
    s.backup.stage = BackupStage::Qr;
    s.backup.working = true;
}

/// The QR page after the vault or the cloud refused the read.
pub(crate) fn scene_backup_qr_failed(s: &mut State) {
    scene_backup_options(s);
    s.backup.stage = BackupStage::Qr;
    s.backup.error = Some("backup.vault_unavailable");
}

/// The options page while the system gate's prompt is up.
pub(crate) fn scene_backup_gate(s: &mut State) {
    scene_backup_options(s);
    s.backup.pending = Some(BackupStage::File);
}

/// The options page after the system gate was refused: nothing opens.
pub(crate) fn scene_backup_gate_denied(s: &mut State) {
    scene_backup_options(s);
    s.backup.error = Some("backup.gate_denied");
}

pub(crate) fn scene_backup_qr(s: &mut State) {
    scene_backup_qr_working(s);
    s.backup.working = false;
    s.backup.secret = Some(Zeroizing::new(SCENE_BACKUP_KEY.to_string()));
}

pub(crate) fn scene_backup_file(s: &mut State) {
    scene_backup_options(s);
    s.backup_open_file();
}

pub(crate) fn scene_backup_saved(s: &mut State) {
    scene_backup_file(s);
    s.backup.saved_path = Some(format!(
        "/home/user/Downloads/polygon-wallet-{}.json",
        SCENE_WALLET
    ));
}

pub(crate) fn scene_backup_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_backup_warning(s);
}

pub(crate) fn scene_backup_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_backup_file(s);
}
