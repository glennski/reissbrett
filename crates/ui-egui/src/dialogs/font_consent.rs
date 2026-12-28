//! The question before the first download from a font source in a file (RSB-66): who is asked,
//! what for, Cancel or Load. Load is the only place in the app that consents
//! ([`reissbrett_engine::fonts::consent`]); there is no command for it, and events injected through
//! the control channel don't press it.

use egui::Ui;
use reissbrett_engine::fonts::consent::{self, Provider};
use serde_json::{Value, json};

use crate::FigApp;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular};

/// The open question: the family whose download waits for the answer.
#[derive(Clone, Debug)]
pub struct Ask {
    pub family: String,
    pub provider: Provider,
    /// The file it was asked for: the answer counts for no other.
    pub uid: u64,
    /// What had the keyboard before, to give it back.
    previous_focus: Option<Option<egui::Id>>,
}

impl Ask {
    pub fn inspect(&self) -> Value {
        json!({"family": self.family, "source": self.provider.name, "hosts": self.provider.hosts})
    }
}

/// Download `family` for the file in front: at once when allowed, else ask first. A family the
/// store doesn't have goes to the command, which says so.
pub(crate) fn download(app: &mut FigApp, family: &str) {
    match consent::provider(family) {
        Some(provider) if !app.session.font_download_allowed(&provider.id) => {
            match app.session.ds().map(|d| d.uid) {
                Ok(uid) => app.ui.font_consent = Some(Ask { family: family.to_string(), provider, uid, previous_focus: None }),
                // Consent is per file: without one there is nothing to allow it for.
                Err(_) => app.show_error(tr("Open a file first: font downloads are allowed for each file.").to_string()),
            }
        }
        _ => start(app, family),
    }
}

fn start(app: &mut FigApp, family: &str) {
    app.run("font.download", json!({"family": family}));
}

pub(crate) fn show(app: &mut FigApp, ctx: &egui::Context) {
    // The file it was asked for went to the back or closed: the question goes with it.
    let front = app.session.ds().ok().map(|d| d.uid);
    if app.ui.font_consent.as_ref().is_some_and(|a| Some(a.uid) != front) {
        app.ui.font_consent = None;
    }
    let synthetic = app.control_synthetic;
    let Some(ask) = app.ui.font_consent.as_mut() else { return };
    let first_frame = ask.previous_focus.is_none();
    let previous_focus = ctx.memory(|m| m.focused());
    let response = egui::Modal::new(egui::Id::unique("font_consent")).show(ctx, |ui| body(ui, ask, first_frame, previous_focus));
    let (cancel, load) = response.inner;
    // Only the person at this computer consents: an agent's injected click or key does nothing.
    let load = load && !synthetic;
    if (cancel || load || response.should_close())
        && let Some(ask) = app.ui.font_consent.take()
    {
        if let Some(focus) = ask.previous_focus.flatten() {
            ctx.memory_mut(|m| m.request_focus(focus));
        }
        if load {
            match app.session.grant_font_consent(&ask.provider.id) {
                Ok(()) => start(app, &ask.family),
                Err(e) => app.show_error(e),
            }
        }
        ctx.request_repaint();
    }
}

/// What it says; whether Cancel and Load were clicked.
fn body(ui: &mut Ui, ask: &mut Ask, first_frame: bool, previous_focus: Option<egui::Id>) -> (bool, bool) {
    let t = Tokens::get(ui.ctx());
    ui.set_width((ui.ctx().content_rect().width() - 32.0).clamp(0.0, 420.0));
    let source = ask.provider.name.as_str();
    let title = trf("Load from {source}?", &[("source", &source)]);
    let head = ui.heading(&title);
    crate::a11y::heading(&head, &title, 2);
    ui.add_space(4.0);
    let hosts = ask.provider.hosts.join(", ");
    for line in [
        trf("Loading {family} connects to {hosts}. Those sites see your internet address.", &[("family", &ask.family), ("hosts", &hosts)]),
        trf(
            "Your permission covers every {source} download in this file. Preferences ▸ Privacy takes it back; downloaded fonts stay.",
            &[("source", &source)],
        ),
    ] {
        ui.add(egui::Label::new(egui::RichText::new(line).font(regular(11.0)).color(t.text_secondary)).wrap());
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        let cancel = crate::widgets::button(ui, tr("Cancel"), false, true);
        // Cancel has the keyboard first: Enter alone consents to nothing.
        if first_frame && ui.is_visible() {
            ask.previous_focus = Some(previous_focus);
            cancel.request_focus();
            crate::a11y::named_button(&cancel, tr("Cancel"));
        }
        let load = crate::widgets::button(ui, tr("Load"), true, true);
        for button in [&cancel, &load] {
            if button.has_focus() {
                ui.painter().rect_stroke(
                    button.rect.expand(2.0),
                    egui::CornerRadius::same(crate::theme::RADIUS_CONTROL),
                    egui::Stroke::new(2.0, t.accent_text),
                    egui::StrokeKind::Outside,
                );
            }
        }
        (cancel.clicked(), load.clicked())
    })
    .inner
}

#[cfg(test)]
#[path = "font_consent_tests.rs"]
mod tests;
