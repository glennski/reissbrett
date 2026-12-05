//! The icon commands in the browser build: the libraries are downloaded to a folder on the
//! computer, which a page doesn't have, so each command says so instead of being unknown
//! (see `icons.rs` for the desktop build).

use crate::cmd::CommandSpec;
use crate::{EngineError, spec};

const WEB: &str =
    "icon libraries aren't available in the browser: they are downloaded to a folder on the computer. Use the desktop app, the CLI or MCP";

/// The icon library commands, all refused here.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!("icons.libraries", "Icon libraries", "{}  not available in the browser", false, |_, _| Err(EngineError::Disabled(
            "icons.libraries".into(),
            WEB.into()
        ))),
        spec!("icons.download", "Download icon library", "{library}  not available in the browser", false, |_, _| Err(EngineError::Disabled(
            "icons.download".into(),
            WEB.into()
        ))),
        spec!("icons.update", "Update icon library", "{library, force?}  not available in the browser", false, |_, _| Err(EngineError::Disabled(
            "icons.update".into(),
            WEB.into()
        ))),
        spec!("icons.remove", "Remove icon library", "{library}  not available in the browser", false, |_, _| Err(EngineError::Disabled(
            "icons.remove".into(),
            WEB.into()
        ))),
        spec!("icons.search", "Search icons", "{query?, library?, variant?, limit?}  not available in the browser", false, |_, _| Err(
            EngineError::Disabled("icons.search".into(), WEB.into())
        )),
        spec!("icons.insert", "Insert icon", "{library, name, variant?, size?, color?, x?, y?}  not available in the browser", true, |_, _| Err(
            EngineError::Disabled("icons.insert".into(), WEB.into())
        )),
    ]
}
