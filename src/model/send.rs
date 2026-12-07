//! The send flow's display vocabulary: the signing phases and the reasons a send stops.

/// Where a send is in its one and only signing path: the system confirms the user, this device
/// signs, then the transfer is broadcast and its receipt is awaited.
///
/// `Authorizing`, `Signing` and `Broadcast` are the three live phases; `Settled` is kept for
/// layouts that want a single completed step.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignPhase {
    /// The operating system's own unlock prompt (Windows Hello, Touch ID, …) is up. On a target
    /// without a system gate this phase is skipped and the worker goes straight to `Signing`.
    Authorizing,
    Signing,
    Broadcast,
    Settled,
}

impl SignPhase {
    pub fn label_key(self) -> &'static str {
        match self {
            SignPhase::Authorizing => "send.phase_auth",
            SignPhase::Signing => "send.phase_sign",
            SignPhase::Broadcast => "send.phase_broadcast",
            SignPhase::Settled => "send.sent_title",
        }
    }

    pub fn index(self) -> usize {
        match self {
            SignPhase::Authorizing => 0,
            SignPhase::Signing => 1,
            SignPhase::Broadcast => 2,
            SignPhase::Settled => 3,
        }
    }
}

/// Why a send stopped. Every failure keeps the transaction unsigned and unbroadcast.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendFailure {
    /// The system unlock did not confirm the user; nothing was signed or broadcast.
    Auth,
    /// The transfer was signed but the RPC could not broadcast it.
    Broadcast,
    /// The system vault refused or could not sign; nothing left the device.
    Signing,
    /// Polygon included the transaction but it reverted.
    Reverted,
    /// The fresh balance no longer covers the amount plus the fee.
    Balance,
    /// The app password did not open the sealed key.
    Password,
    /// No app password has been set (or the vault has no master record).
    Locked,
}

impl SendFailure {
    pub fn title_key(self) -> &'static str {
        match self {
            SendFailure::Auth => "send.err_auth_title",
            SendFailure::Broadcast => "send.err_broadcast_title",
            SendFailure::Signing => "send.err_signing_title",
            SendFailure::Reverted => "send.err_reverted_title",
            SendFailure::Balance => "send.err_balance_title",
            SendFailure::Password => "send.err_password_title",
            SendFailure::Locked => "send.err_locked_title",
        }
    }

    pub fn body_key(self) -> &'static str {
        match self {
            SendFailure::Auth => "send.err_auth_body",
            SendFailure::Broadcast => "send.err_broadcast_body",
            SendFailure::Signing => "send.err_signing_body",
            SendFailure::Reverted => "send.err_reverted_body",
            SendFailure::Balance => "send.err_balance_body",
            SendFailure::Password => "send.err_password_body",
            SendFailure::Locked => "send.err_locked_body",
        }
    }
}
