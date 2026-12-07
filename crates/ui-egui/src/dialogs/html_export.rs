//! The Export prototype as HTML dialog: what the file keeps (the screens and their click links) and
//! what it leaves out, said before the file is written. The HTML export has no transition,
//! duration, easing or reduced-motion options to offer: the screens change at once, so the dialog
//! counts the transitions this file would lose instead of showing switches that do nothing.

use egui::RichText;
use reissbrett_doc::proto::Transition;
use reissbrett_doc::{Document, NodeId};

use super::{FigApp, Tokens, regular, tr, trn, window};

/// How many interactions on `page` use a transition, and how many of those use Smart Animate.
pub(crate) fn transitions_on_page(doc: &Document, page: NodeId) -> (usize, usize) {
    let (mut all, mut smart) = (0, 0);
    for id in doc.subtree(page) {
        let Some(node) = doc.node(id) else { continue };
        for interaction in &node.interactions {
            if interaction.transition != Transition::Instant {
                all += 1;
                smart += usize::from(matches!(interaction.transition, Transition::SmartAnimate));
            }
        }
    }
    (all, smart)
}

/// The dialog that opens from File > Export prototype as HTML (`app.ui.html_export`); its button
/// runs `file.exportPrototypeHtml` through the usual save dialog or download.
pub(super) fn html_export_dialog(app: &mut FigApp, ctx: &egui::Context) {
    let t = Tokens::get(ctx);
    let Ok(ds) = app.session.ds() else {
        app.ui.html_export = false;
        return;
    };
    let (transitions, smart) = transitions_on_page(&ds.doc, ds.page);
    let mut open = true;
    let mut export = false;
    let mut cancel = false;
    let id = egui::Id::unique("html_export_window");
    let shown = window(tr("Export prototype as HTML"), ctx).id(id).open(&mut open).show(ctx, |ui| {
        ui.set_width(340.0);
        let text = |ui: &mut egui::Ui, s: &str, color: egui::Color32| {
            let resp = ui.add(egui::Label::new(RichText::new(s).font(regular(12.0)).color(color)).wrap());
            crate::a11y::label(&resp, s);
        };
        text(ui, tr("Every visible frame of the page becomes a screen, and its click links between screens work in any browser, offline."), t.text);
        ui.add_space(10.0);
        ui.label(RichText::new(tr("What the file leaves out")).font(regular(11.0)).color(t.text_secondary));
        ui.add_space(4.0);
        if transitions == 0 {
            text(ui, tr("No interaction in this file uses a transition."), t.text);
        } else {
            let message = trn(
                "{n} interactions use a transition. The file changes screens at once: transitions, their duration and easing are not exported.",
                transitions,
                &[],
            );
            text(ui, &message, t.text);
        }
        if smart > 0 {
            ui.add_space(4.0);
            let message = trn("{n} of them use Smart Animate. It is not turned into a dissolve: the screen changes at once.", smart, &[]);
            text(ui, &message, t.text);
        }
        ui.add_space(4.0);
        text(ui, tr("There is no animation in the file, so there is no reduced-motion setting to export."), t.text_secondary);
        text(ui, tr("The export names anything else it left out, such as overlays, variables and links to other pages."), t.text_secondary);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            export = crate::widgets::button(ui, tr("Export HTML"), true, true).clicked();
            cancel = crate::widgets::button(ui, tr("Cancel"), false, true).clicked();
        });
    });
    super::name_close_button(ctx, egui::LayerId::new(egui::Order::Middle, id), shown.map(|w| w.response.rect), tr("Export prototype as HTML"));
    if export {
        crate::menus::export_prototype_html(app);
    }
    if export || cancel || !open {
        app.ui.html_export = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reissbrett_doc::proto::{Action, Easing, Interaction, Trigger};
    use reissbrett_engine::Session;
    use serde_json::json;

    fn interaction(transition: Transition) -> Interaction {
        Interaction { trigger: Trigger::OnClick, actions: vec![Action::Back], transition, duration_ms: 300, easing: Easing::Linear, delay_ms: 0 }
    }

    #[test]
    fn the_dialog_counts_the_transitions_the_html_would_lose() {
        let mut s = Session::new();
        let page = s.page().unwrap();
        let frame =
            reissbrett_engine::params::id_of(&s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 100, "height": 100})).unwrap()["id"])
                .unwrap();
        s.doc_mut().unwrap().get_mut(frame).unwrap().interactions =
            vec![interaction(Transition::Instant), interaction(Transition::Dissolve), interaction(Transition::SmartAnimate)];
        let (all, smart) = transitions_on_page(s.doc().unwrap(), page);
        assert!(smart > 0 && all > smart, "Smart Animate is counted among the transitions and an instant change is not");
    }
}
