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
