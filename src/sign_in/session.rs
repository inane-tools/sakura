//! What the sign-in window hands to the app, as one line on its output.
use engine::client::Account;
use engine::model::Channel;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub account: Account,
    /// Empty if YouTube had not confirmed the session yet.
    pub channels: Vec<Channel>,
}

/// Asks the window to note its steps in `sign-in.log`.
pub const LOG: &str = "--log";

/// What the window says in place of a session when its page has crashed.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const CRASHED: &str = "crashed";
