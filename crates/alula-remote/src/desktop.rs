//! One-shot desktop update requests. Installation sources never come from the client.

/// Action requested by a paired device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Read the running version and updater state.
    Status,
    /// Refresh the signed feed.
    Check,
    /// Download the confirmed release.
    Prepare(String),
    /// Restart only into this verified release.
    Restart(String),
}

impl Action {
    /// A read or check cannot cause an installation.
    pub fn installs(&self) -> bool {
        matches!(self, Self::Prepare(_) | Self::Restart(_))
    }
}

/// Desktop update information for the paired device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Installed build.
    pub current: String,
    /// Offered build.
    pub target: String,
    /// Wire state.
    pub state: &'static str,
    /// Download percentage.
    pub progress: u8,
    /// Plain text release notes.
    pub notes: String,
}
