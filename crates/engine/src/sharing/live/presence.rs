//! Who is in the account's files (`account.files.presence`, RSB-55). One request answers for all of
//! them; the answer counts for [`TTL`] and is dropped as soon as the server can't be asked, so
//! nothing shows that is no longer known.

use std::collections::BTreeMap;
use std::time::Duration;

use reissbrett_collab::presence::Present;
use serde_json::{Value, json};
use web_time::Instant;

use super::types::{FilesReply, FilesReq};
use super::{CommandSpec, EngineError, Result, Session, bad, spec};

/// How long an answer is shown without a newer one.
pub const TTL: Duration = Duration::from_secs(30);

/// How often a view that shows it should ask again.
pub const PRESENCE_REFRESH: Duration = Duration::from_secs(10);

/// File id → who is in it.
pub type FilePresence = BTreeMap<String, Vec<Present>>;

/// What the server said last about who is in which file, and when.
pub(crate) type Heard = Option<(Instant, FilePresence)>;

/// The answer to `GET /presence`.
pub fn answer_from_json(body: &str) -> std::result::Result<FilePresence, String> {
    #[derive(serde::Deserialize)]
    struct Answer {
        files: FilePresence,
    }
    serde_json::from_str::<Answer>(body).map(|a| a.files).map_err(|_| "the server's answer about who is in the files couldn't be read".to_string())
}

impl Session {
    /// Who is in the account's files, as far as that is still known (`None`: not asked, the
    /// answer ran out, or the server couldn't be asked). Ask with `account.files.presence` every
    /// [`PRESENCE_REFRESH`] while it is shown.
    pub fn account_presence(&self) -> Option<&FilePresence> {
        let (at, files) = self.live.account.as_ref()?.presence.as_ref()?;
        (at.elapsed() <= TTL).then_some(files)
    }
}

fn presence(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.files.presence";
    s.signed(CMD)?;
    let refresh = match p.get("refresh") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| bad(CMD, "`refresh` must be true or false"))?,
    };
    if refresh {
        let answer = s.account_ask(FilesReq::Presence);
        if matches!(answer, Err(EngineError::Waiting)) {
            return Err(EngineError::Waiting);
        }
        let Some(a) = s.live.account.as_mut() else { return Err(bad(CMD, "you are signed out")) };
        match answer {
            Ok(FilesReply::Presence(files)) => a.presence = files.map(|f| (Instant::now(), f)),
            Ok(_) => return Err(EngineError::Other("the server answered something else".into())),
            Err(e) => {
                a.presence = None;
                return Err(e);
            }
        }
    }
    let known = s.account_presence();
    Ok(json!({"supported": known.is_some(), "files": known.cloned().unwrap_or_default()}))
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![spec!(
        "account.files.presence",
        "Who is in your account's files",
        "{refresh? (default true; false: no network, the last answer while it is under 30 s old)} → {supported (false: nothing known, or the server doesn't say), files: {file id: [{name, color, agent, you, editing}]}}: only files someone is in; idle and closed sessions are left out",
        false,
        presence
    )]
}
