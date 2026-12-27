//! Who is in the account's files right now (RSB-55): what the server answers on
//! `GET /api/v1/presence` and the clients read. A file nobody is in is not listed.

use serde::{Deserialize, Serialize};

/// One person, or one agent working for someone, in a file. Carries no account, address or link:
/// only what everyone in the file already sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Present {
    /// As shown in the file (an agent's: "client (for name)").
    pub name: String,
    /// The colour of their cursor in the file, `#RRGGBB`.
    pub color: String,
    /// An AI agent, not a person.
    #[serde(default)]
    pub agent: bool,
    /// The account that asks (a person's own sessions, not its agents).
    #[serde(default)]
    pub you: bool,
    /// Changed something in the last minute. Being connected is not editing.
    #[serde(default)]
    pub editing: bool,
}
