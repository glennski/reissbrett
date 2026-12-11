//! The agent change preview on the canvas: while an AI agent changes the file, the canvas first
//! keeps showing the earlier version, the agent's cursor ([`super::swarm`]) arrives, an area in the
//! cursor's colour is drawn over what changed, and only then the change appears
//! ([`reissbrett_engine::agent_preview`] decides when). Display only: the file already has the
//! change, so the agent's results, saving, exports, undo and live sessions never wait, and the area
//! is no layer. Every frame the canvas draws the document the preview says, and where the preview
//! can't tell (the user edited, another page or file came to the front, the setting went off, too
//! much waiting) it shows the current document at once.
//!
//! Off with Preferences ▸ Preview agent changes (`pref.agentPreview`), with the agent cursors off
//! (`view.agentCursors`: there is no cursor to wait for) and with reduced motion (the preference or
//! the system's): the change shows at once and no area is drawn.

use std::time::Duration;

use egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, vec2};
use reissbrett_engine::agent_preview::{Frame, MarkView};
use serde_json::{Value, json};

use crate::FigApp;

/// The area's border (points): thick enough to read on any page.
const BORDER: f32 = 3.0;
/// How much of the cursor's colour fills the area.
const FILL: f32 = 0.14;
/// An area smaller than this on the screen is drawn this big (points), round its centre.
const MIN_SIDE: f32 = 16.0;
/// Frames while something is held back or fading.
const FRAME: Duration = Duration::from_millis(16);

/// Whether the preview is wanted now: the setting is on, the agent cursors are shown (the change
/// is tied to their arrival) and motion is not reduced.
pub(crate) fn wanted(app: &FigApp) -> bool {
    app.session.prefs.agent_preview && app.session.ds().is_ok_and(|d| d.view.agent_cursors) && !app.reduce_motion()
}

/// The part of the page in front that is on the screen, in page coordinates (`None`: unknown, as
/// before the canvas has a size).
fn visible(app: &FigApp) -> Option<reissbrett_geom::Rect> {
    let r = app.canvas.rect;
    if !(r.width() > 0.0 && r.height() > 0.0) {
        return None;
    }
    let (a, b) = (app.to_page(r.min), app.to_page(r.max));
    Some(reissbrett_geom::Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)))
}

/// One frame of the preview, before the canvas asks for its render: shows what has been drawn and
/// asks for the next frame while anything is held back or fading.
pub(crate) fn tick(app: &mut FigApp, ctx: &egui::Context) {
    let now = app.session.activity.now();
    tick_at(app, now);
    if app.session.agent_preview.animating() {
        ctx.request_repaint_after(FRAME);
    }
}

/// [`tick`] at `now` (seconds on the engine's activity clock).
pub(crate) fn tick_at(app: &mut FigApp, now: f64) {
    let on = wanted(app);
    app.session.agent_preview.set_enabled(on);
    let Ok(ds) = app.session.ds() else {
        app.session.agent_preview.clear();
        return;
    };
    let (uid, page, current) = (ds.uid, ds.page, ds.doc.clone());
    let on_screen = visible(app);
    let working = super::swarm::working(app);
    app.session.agent_preview.tick(now, &Frame { uid, page, current: &current, visible: on_screen, working: &working });
}

/// The area of `m` on the screen: drawn in from its top left corner as `grow` goes to 1.
fn on_screen(app: &FigApp, m: &MarkView) -> Rect {
    let (a, b) = (app.to_screen(m.rect.x0, m.rect.y0), app.to_screen(m.rect.x1, m.rect.y1));
    let full = Rect::from_two_pos(a, b);
    let size = vec2(full.width().max(MIN_SIDE), full.height().max(MIN_SIDE));
    let full = Rect::from_center_size(full.center(), size);
    // Eased, so it settles rather than stops.
    let k = 1.0 - (1.0 - m.grow.clamp(0.0, 1.0)).powi(3);
    Rect::from_min_size(full.min, full.size() * k)
}

/// Draw the areas: a faint fill and a border in the cursor's colour, edged in white so it shows on
/// any page. Under the cursors, over the page.
pub fn draw(app: &FigApp, painter: &Painter) {
    let Ok(ds) = app.session.ds() else { return };
    let now = app.session.activity.now();
    for m in app.session.agent_preview.marks(now, ds.page) {
        let colour = super::swarm::actor_color(app, m.actor);
        let r = on_screen(app, &m);
        if r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let fade = |c: Color32, k: f32| c.gamma_multiply(k * m.alpha);
        painter.rect_filled(r, CornerRadius::same(2), fade(colour, FILL));
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(BORDER + 2.0, fade(Color32::WHITE, 0.7)), StrokeKind::Outside);
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(BORDER, fade(colour, 1.0)), StrokeKind::Outside);
    }
}

/// The preview for `ui.inspect`: whether it is wanted, whether the canvas holds a change back, how
/// many changes wait, and the areas drawn now (page coordinates).
pub(crate) fn inspect(app: &FigApp) -> Value {
    let Ok(ds) = app.session.ds() else { return json!({"wanted": wanted(app), "held": false, "pending": 0, "marks": []}) };
    let now = app.session.activity.now();
    let marks: Vec<Value> = app
        .session
        .agent_preview
        .marks(now, ds.page)
        .iter()
        .map(|m| json!({"x": m.rect.x0, "y": m.rect.y0, "width": m.rect.width(), "height": m.rect.height(), "grow": m.grow, "alpha": m.alpha}))
        .collect();
    json!({
        "wanted": wanted(app),
        "held": app.session.agent_preview.shown(ds.uid).is_some(),
        "pending": app.session.agent_preview.pending(),
        "marks": marks,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use reissbrett_engine::Session;
    use reissbrett_engine::agent_preview::WAIT_MAX;
    use serde_json::json;

    use super::{tick_at, wanted};
    use crate::FigApp;
    use crate::live::swarm;
    use crate::present_tests::Ui;

    /// An agent makes a rectangle near the middle of the view.
    fn agent_edit(u: &mut Ui) {
        let p = json!({"x": -60, "y": -40, "width": 120, "height": 80});
        u.app.session.execute_as(Some("Claude"), "shape.rectangle", &p).unwrap();
    }

    /// Whether the canvas draws an earlier version than the document has.
    fn held(app: &FigApp) -> bool {
        let ds = app.session.ds().unwrap();
        !Arc::ptr_eq(&app.canvas_document(ds).0, &ds.doc)
    }

    /// The swarm's frame, then the preview's, as the canvas runs them, from `from` to `to` seconds.
    fn run(app: &mut FigApp, from: f64, to: f64) -> f64 {
        let mut t = from;
        while t <= to {
            swarm::frame(app, t, false);
            tick_at(app, t);
            if !held(app) {
                break;
            }
            t += 0.05;
        }
        t
    }

    #[test]
    fn the_canvas_holds_the_change_back_until_a_cursor_has_come_and_then_shows_it() {
        let mut u = Ui::new(Session::new());
        let t0 = u.app.session.activity.now();
        tick_at(&mut u.app, t0);
        assert!(wanted(&u.app), "on by default");
        agent_edit(&mut u);
        assert!(held(&u.app), "the document has the layer, the canvas does not show it yet");
        let t = run(&mut u.app, t0, t0 + 10.0);
        assert!(!held(&u.app), "it shows within bounded time");
        assert!(t < t0 + WAIT_MAX + 2.0, "and not later than the longest wait and the drawing");
    }

    #[test]
    fn the_setting_and_reduced_motion_show_the_change_at_once() {
        let mut u = Ui::new(Session::new());
        let t0 = u.app.session.activity.now();
        u.app.session.execute("pref.agentPreview", &json!({"on": false})).unwrap();
        tick_at(&mut u.app, t0);
        agent_edit(&mut u);
        assert!(!held(&u.app), "off: no waiting");
        u.app.session.execute("pref.agentPreview", &json!({"on": true})).unwrap();
        u.app.session.execute("pref.reduceMotion", &json!({"on": true})).unwrap();
        tick_at(&mut u.app, t0 + 1.0);
        agent_edit(&mut u);
        assert!(!held(&u.app), "reduced motion: no waiting");
        u.app.session.execute("pref.reduceMotion", &json!({"on": false})).unwrap();
        u.app.session.execute("view.agentCursors", &json!({"on": false})).unwrap();
        tick_at(&mut u.app, t0 + 2.0);
        assert!(!wanted(&u.app), "without the agent cursors there is nothing to wait for");
    }
}
