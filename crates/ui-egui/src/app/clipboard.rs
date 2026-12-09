use super::FigApp;
use crate::i18n::trf;

impl FigApp {
    /// Put `text` on the system clipboard. Input injected through the control channel never
    /// replaces what the user copied: this is the one write path every copy command goes through.
    pub(crate) fn clipboard_set_text(&mut self, text: &str) {
        if self.control_synthetic {
            return;
        }
        self.services.clipboard_set_text(text);
    }

    /// Put `text` on the clipboard and say so with `done` ("Layer ID copied"): the notice names what
    /// was copied. When the clipboard was not written (an automated action never replaces what the
    /// user copied) it says that `what` was not copied instead, so nothing claims a copy that did not
    /// happen. Whether the text went to the clipboard.
    pub(crate) fn copy_with_notice(&mut self, text: &str, what: &str, done: &str) -> bool {
        if self.control_synthetic {
            self.toast(trf("{what} not copied: an automated action never changes your clipboard", &[("what", &what)]));
            return false;
        }
        self.services.clipboard_set_text(text);
        self.toast(done);
        true
    }

    /// [`Self::clipboard_set_text`] for an image (straight RGBA).
    pub(crate) fn clipboard_set_png(&mut self, width: u32, height: u32, rgba: &[u8]) {
        if self.control_synthetic {
            return;
        }
        self.services.clipboard_set_png(width, height, rgba);
    }
}
