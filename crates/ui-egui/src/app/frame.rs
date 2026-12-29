use super::{
    Arc, CJK_CHANGES, FigApp, LEFT_PANEL, MobilePanel, PANEL_DEFAULT, RIGHT_DEFAULT, RIGHT_PANEL, RightTab, ToastClock, Value, a11y, cjk, i18n,
    icons, json, repaint_in, theme,
};
use crate::notices::Origin;
use crate::state::{CANVAS_MIN, fold_panels};

impl FigApp {
    /// Show what `command params` would do on the canvas as a live preview (`text.preview`) while
    /// a font family, font style, text style, named instance or axis slider is hovered or dragged. Call it every frame
    /// the preview should stay: it ends on the first frame nothing asks for it.
    pub fn preview_text(&mut self, ctx: &egui::Context, command: &str, params: Value) {
        self.ui.text_preview_wanted = true;
        let revision = self.session.ds().map_or(0, |d| d.revision);
        if let Some((c, p, rev)) = &self.ui.text_preview
            && c == command
            && *p == params
            && (*rev == revision || reissbrett_engine::textpreview::active(&self.session))
        {
            return;
        }
        let shown = self.session.execute("text.preview", &json!({"command": command, "params": params})).is_ok();
        let revision = self.session.ds().map_or(0, |d| d.revision);
        self.ui.text_preview = shown.then(|| (command.to_string(), params, revision));
        // The canvas drew before the panels: show the preview next frame.
        ctx.request_repaint();
    }

    /// End the live text preview the panels show (Escape, or nothing hovered any more).
    pub fn end_text_preview(&mut self, ctx: &egui::Context) {
        if self.ui.text_preview.take().is_some() {
            let _ = self.session.execute("text.endPreview", &json!({}));
            ctx.request_repaint();
        }
    }

    /// Clicking the control that opened the colour picker closes it again; clicking another opens
    /// the picker for that one.
    pub fn toggle_picker(&mut self, target: crate::colorpicker::PickerTarget, button: Option<egui::Rect>) {
        if self.ui.picker.as_ref() == Some(&target) {
            crate::colorpicker::close(self);
        } else {
            self.open_picker(target, button);
        }
    }

    /// Start a fresh picker beside its control, committing edits to the previous target first.
    pub fn open_picker(&mut self, target: crate::colorpicker::PickerTarget, button: Option<egui::Rect>) {
        if self.ui.picker.is_some() {
            crate::colorpicker::close(self);
        }
        self.ui.picker_popover = None;
        self.ui.picker_button_id = None;
        self.ui.picker = Some(target);
        self.ui.picker_button = button;
    }

    /// Follow only the widget that opened this target, even when several controls edit it.
    pub fn refresh_picker_control(&mut self, target: &crate::colorpicker::PickerTarget, response: &egui::Response) {
        if self.ui.picker.as_ref() == Some(target) && self.ui.picker_button_id.is_none_or(|id| id == response.id) {
            self.ui.picker_button = response.interact_rect.is_positive().then_some(response.rect);
            self.ui.picker_button_id = Some(response.id);
        }
    }

    /// Drawn colour controls refresh their held rectangle and toggle the picker on a click.
    pub fn picker_control(&mut self, target: crate::colorpicker::PickerTarget, response: &egui::Response) {
        self.refresh_picker_control(&target, response);
        if response.clicked() {
            self.toggle_picker(target, Some(response.rect));
            if self.ui.picker.is_some() {
                self.ui.picker_button_id = Some(response.id);
            }
        }
    }

    /// Whether the canvas hides the selection's frame and a text's coloured selection right now:
    /// while a field is scrubbed ([`crate::widgets::scrubbing`]) or the colour picker is used on
    /// the selection ([`Self::picker_hides_selection`]), so the value being changed shows on the
    /// layer itself.
    pub(crate) fn hides_selection(&self, ctx: &egui::Context) -> bool {
        crate::widgets::scrubbing(ctx) || self.picker_hides_selection(ctx)
    }

    /// Whether the colour picker is being used right now for the selected layers' own look (a
    /// paint, an effect, a text range or Selection colors): a drag on its value controls (the
    /// palette, the hue and alpha sliders, a number field, the gradient bar and its stops), the
    /// keyboard in one of its fields, the eyedropper sampling, or a drag of the canvas handles it
    /// owns (gradient stops and handles, image crop). Only then does the canvas hide the selection
    /// frame and a text's coloured selection, so the colour being chosen shows against the page.
    /// Merely having the picker open, or pressing a button, a menu or a swatch, leaves it visible.
    pub(crate) fn picker_hides_selection(&self, ctx: &egui::Context) -> bool {
        let edits_selection = matches!(
            self.ui.picker,
            Some(
                crate::colorpicker::PickerTarget::Paint { .. }
                    | crate::colorpicker::PickerTarget::Effect { .. }
                    | crate::colorpicker::PickerTarget::TextRange { .. }
                    | crate::colorpicker::PickerTarget::SelectionColor { .. }
            )
        );
        if !edits_selection {
            return false;
        }
        // The picker draws after the canvas, so its card comes from the previous frame.
        let card = self.ui.picker_popover.as_ref();
        // A drag changes the colour live; a press alone does not. Buttons, menus, swatches and the
        // paint-type switches are clicks and must not hide the selection while held (they used to,
        // which flickered it). Dragging the card by its header moves the popover, not the colour.
        let header_drag = card.map(|c| c.header_drag_id());
        let dragging = ctx.dragged_id().is_some_and(|id| header_drag != Some(id))
            && ctx.input(|i| i.pointer.any_down() && i.pointer.press_origin().is_some_and(|p| card.is_some_and(|c| c.rect.contains(p))));
        // A value field keeps the keyboard after its click: hide until focus leaves the picker.
        // Only a text edit counts: every clicked control takes focus in egui, and a focused
        // palette square or swatch must not keep the selection hidden after the drag.
        let typing = ctx.text_edit_focused()
            && ctx
                .memory(|m| m.focused())
                .is_some_and(|id| ctx.read_response(id).is_some_and(|r| card.is_some_and(|c| c.rect.contains_rect(r.rect))));
        dragging || typing || self.session.tool.pick_only || crate::handles::gradient_dragging(ctx) || crate::handles::crop_dragging(ctx)
    }

    /// Leaving Design ends a pen path as Escape does and goes back to Move: Prototype and Inspect
    /// don't draw (#307). Checked as the frame starts (the control channel) and after the panels
    /// and shortcuts (the mode switcher, the tabs, Shift+E/Shift+D), before the canvas sees more.
    pub(super) fn end_pen_outside_design(&mut self) {
        if self.ui.right_tab == self.ui.last_right_tab {
            return;
        }
        self.ui.last_right_tab = self.ui.right_tab;
        if self.ui.right_tab != RightTab::Design && self.session.tool.tool == reissbrett_engine::tools::ToolId::Pen {
            self.run("tool.set", json!({"tool": "move"}));
        }
    }

    /// Once a frame, after the panels: a preview nothing asked for this frame ends.
    pub(super) fn end_unwanted_text_preview(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.ui.text_preview_wanted) {
            self.end_text_preview(ctx);
        }
    }

    /// Finish the frame that applies an injected batch: acknowledge it once the pass is presented,
    /// and stop fencing the system clipboard. Only the viewport whose batch this frame took acts.
    pub(crate) fn end_input_frame(&mut self, ctx: &egui::Context) {
        if self.applied_frame != Some(ctx.viewport_id()) {
            return;
        }
        self.applied_input = None;
        if ctx.will_discard() {
            // Keep `applied_frame`/`applied_acks`: the rerun pass must present (and acknowledge)
            // the same frame without replaying the input.
            return;
        }
        self.applied_frame = None;
        self.applied_roots = None;
        for ack in self.applied_acks.drain(..) {
            let _ = ack.tx.send(ack.reply);
        }
        self.control_synthetic = false;
    }

    /// The app's monotonic clock in seconds, also usable from logic-only callbacks (recovery,
    /// control deadlines). Never `ctx.input(i.time)`, which is stale there.
    pub fn now_secs(&self) -> f64 {
        self.clock.now()
    }

    /// Show `msg` at the bottom and keep it in the notifications. A message raised while a
    /// control-channel call runs (the agent's and MCP's tool calls, scripts) is kept as automation's;
    /// any other is the app's own.
    pub fn toast(&mut self, msg: impl Into<String>) {
        let origin = self.own_origin();
        self.toast_from(origin, msg);
    }

    /// The origin of a message the app raises itself now: automation's while a control-channel
    /// call runs, else the app's own.
    pub(crate) fn own_origin(&self) -> Origin {
        if self.control_synthetic { Origin::Automation } else { Origin::App }
    }

    /// [`FigApp::toast`] for a message that came from `origin`: the notifications list names it, and
    /// a screen reader hears it before the text.
    pub fn toast_from(&mut self, origin: Origin, msg: impl Into<String>) {
        self.toast_kind(crate::notice_card::Kind::Information, origin, msg);
    }

    /// [`FigApp::toast_from`] for a message of `kind`: a failure or a warning looks like one and
    /// stays longer, a confirmation shows a tick.
    pub fn toast_kind(&mut self, kind: crate::notice_card::Kind, origin: Origin, msg: impl Into<String>) {
        let msg = msg.into();
        self.ui.notices.push_from(origin, &msg, reissbrett_engine::cmd::comment::now_secs());
        self.ui.toast = Some((msg, ToastClock::Raised));
        self.ui.toast_kind = kind;
    }

    /// Say that `n` documents left unsaved by a crash were opened again from recovery copies.
    pub fn note_recovered(&mut self, n: usize) {
        if n > 0 {
            self.toast(i18n::trn("Recovered {n} unsaved files after the app quit unexpectedly: save them to keep them", n, &[]));
        }
    }

    /// Set the widths asked for this window's side panels (within their limits); the main
    /// window's are kept in the preferences.
    pub fn set_panel_widths(&mut self, left: f32, right: f32) {
        let within = |w: f32, range: std::ops::RangeInclusive<f32>, default: f32| {
            if w.is_finite() { w.clamp(*range.start(), *range.end()) } else { default }
        };
        (self.ui.left_width, self.ui.right_width) = (within(left, LEFT_PANEL, PANEL_DEFAULT), within(right, RIGHT_PANEL, RIGHT_DEFAULT));
        if self.windows.current == 0 {
            self.session.prefs.panel_widths = (self.ui.left_width, self.ui.right_width);
        }
    }

    /// Reduced motion: the preference or the system's setting.
    pub fn reduce_motion(&self) -> bool {
        self.session.prefs.reduce_motion || self.services.reduce_motion()
    }

    /// The CJK, Bengali and Thai scripts the UI shows: the language's, the language picker's (Preferences open),
    /// typed text's, and those in the open file's names and comments (read when it changes, not
    /// mid-drag). Nothing is checked once every script has a face.
    pub(crate) fn cjk_needed(&mut self, ctx: &egui::Context, installed: u8) -> u8 {
        if installed == cjk::ALL {
            return installed;
        }
        let mut need = i18n::current().map_or(0, |l| cjk::language(l.code));
        if self.ui.preferences {
            need |= i18n::languages().iter().filter(|l| cjk::can_show(l.code)).fold(0, |m, l| m | cjk::language(l.code));
        }
        need |= ctx.input(|i| {
            i.events.iter().fold(0, |m, e| match e {
                egui::Event::Text(t) | egui::Event::Ime(egui::ImeEvent::Preedit { text: t, .. } | egui::ImeEvent::Commit(t)) => m | cjk::scripts(t),
                _ => m,
            })
        });
        let dragging = ctx.input(|i| i.pointer.any_down());
        // Pans and zooms change the revision too: only a new version of the document is looked
        // at, and only the layers it changed (a large file has hundreds of thousands of names).
        let current = self.session.docs.get(self.session.active).filter(|_| !dragging).map(|d| (d.uid, d.doc.clone()));
        if let Some((uid, doc)) = current {
            let before = self.cjk_checked.take().filter(|(u, _)| *u == uid).map(|(_, b)| b);
            if !before.as_ref().is_some_and(|b| Arc::ptr_eq(b, &doc)) {
                let mut scan = |s: &str| need |= cjk::scripts(s);
                scan(&doc.name);
                match before.as_ref().and_then(|b| doc.changed_ids(b, CJK_CHANGES)) {
                    Some(ids) => ids.into_iter().filter_map(|id| doc.node(id)).for_each(|n| scan(&n.name)),
                    None => doc.nodes().for_each(|n| scan(&n.name)),
                }
                doc.comments.iter().flat_map(|c| std::iter::once(&c.first).chain(&c.replies)).for_each(|m| {
                    scan(&m.author);
                    scan(&m.text);
                });
            }
            self.cjk_checked = Some((uid, doc));
        }
        need
    }

    /// Whether the right panel shows: never with the UI `hidden`; always on a design file; on a
    /// board, which has no prototypes or Dev Mode (its tab stays Design), only when asked for.
    pub(super) fn right_panel_shown(&mut self, hidden: bool) -> bool {
        let board = self.session.doc().is_ok_and(reissbrett_engine::board::is_board);
        if board {
            self.ui.right_tab = RightTab::Design;
        }
        !hidden && if board { self.ui.board_panel } else { !self.ui.right_collapsed }
    }

    /// In a window `width` wide with no room for both side panels and the canvas's least, fold
    /// one away, and bring it back with the room (see [`fold_panels`]).
    pub(crate) fn fold_crowded_panels(&mut self, ctx: &egui::Context, width: f32) {
        let rail = if self.session.prefs.nav_bar_auto_hide { 0.0 } else { crate::layers::rail_width(self, ctx) };
        let room = width - rail >= LEFT_PANEL.start() + RIGHT_PANEL.start() + CANVAS_MIN;
        let board = self.session.doc().is_ok_and(reissbrett_engine::board::is_board);
        let right = if board { self.ui.board_panel } else { !self.ui.right_collapsed };
        let ((left, right), folded) = fold_panels(room, (!self.ui.left_collapsed, right), self.ui.folded_panel);
        self.ui.left_collapsed = !left;
        if board {
            self.ui.board_panel = right;
        } else {
            self.ui.right_collapsed = !right;
        }
        self.ui.folded_panel = folded;
    }

    /// Whether the inspector is showing: what its toggle says.
    pub(crate) fn inspector_shown(&self) -> bool {
        let Ok(ds) = self.session.ds() else { return false };
        if ds.view.ui_hidden {
            false
        } else if self.ui.narrow {
            self.ui.mobile_panel == Some(MobilePanel::Right)
        } else if reissbrett_engine::board::is_board(&ds.doc) {
            self.ui.board_panel && !(ds.view.ui_minimized && ds.selection.is_empty())
        } else {
            !self.ui.right_collapsed && !(ds.view.ui_minimized && ds.selection.is_empty())
        }
    }

    /// `view.rightSidebar`: show or hide the inspector. A minimized interface is expanded to show it.
    pub(crate) fn toggle_inspector(&mut self) {
        let show = !self.inspector_shown();
        if self.ui.narrow {
            self.ui.mobile_panel = show.then_some(MobilePanel::Right);
            return;
        }
        if show && self.session.ds().is_ok_and(|d| d.view.ui_minimized) {
            self.run("view.minimize", serde_json::json!({"on": false}));
        }
        if self.session.doc().is_ok_and(reissbrett_engine::board::is_board) {
            self.ui.board_panel = show;
        } else {
            self.ui.right_collapsed = !show;
        }
    }

    /// Open the inspector on `tab`.
    pub(crate) fn show_inspector(&mut self, tab: RightTab) {
        self.ui.right_tab = tab;
        self.ui.right_collapsed = false;
    }

    /// A narrow window's two buttons for the side panels (touch-sized); the open one closes again.
    pub(crate) fn mobile_buttons(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        use a11y::Tip as _;
        // These lie above the dialogs' layer: not over Preferences, which take the whole of a narrow
        // window, nor over any modal dialog.
        if self.ui.preferences || crate::dialogs::modal_up(ctx) {
            return;
        }
        let t = theme::Tokens::get(ctx);
        egui::Area::new(egui::Id::unique("mobile_panel_buttons")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            for side in [MobilePanel::Left, MobilePanel::Right] {
                let open = self.ui.mobile_panel == Some(side);
                let (icon, name) = match side {
                    MobilePanel::Left => (icons::Icon::Layers, i18n::tr("Layers")),
                    MobilePanel::Right if open => (icons::Icon::Panels, i18n::tr("Collapse inspector")),
                    MobilePanel::Right => (icons::Icon::Panels, i18n::tr("Show inspector")),
                };
                let size = egui::Vec2::splat(crate::topbar::ACTION);
                // The closed inspector's toggle is the same control as the one in its header, so
                // the keyboard stays on it.
                let (r, resp) = if side == MobilePanel::Right && !open {
                    let r = ui.allocate_exact_size(size, egui::Sense::hover()).0;
                    (r, ui.interact(r, egui::Id::unique("inspector_toggle"), egui::Sense::click()))
                } else {
                    ui.allocate_exact_size(size, egui::Sense::click())
                };
                if side == MobilePanel::Right {
                    a11y::toggle(&resp, name, open);
                }
                let resp = resp.tip(name);
                let fill = if open { t.accent } else { t.panel };
                ui.painter().rect(r, 8.0, fill, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                icons::paint(ui.painter(), r.shrink(10.0), icon, if open { t.accent_on } else { t.icon });
                if resp.clicked() {
                    if side == MobilePanel::Left && !open {
                        self.ui.open_left_panel();
                    } else {
                        self.ui.mobile_panel = if open { None } else { Some(side) };
                    }
                }
                ui.add_space(4.0);
            }
        });
    }

    /// The navigation bar when it hides itself (`view.autoHideNavBar`): it comes out over the layers
    /// panel (the canvas keeps its width) when the pointer reaches the window's edge in `room`, and
    /// stays while the pointer is on it, the main menu it opened is open or one of its controls has
    /// the keyboard. Pointer moves already draw frames, so this asks for none.
    pub(crate) fn nav_bar_peek(&mut self, ctx: &egui::Context, room: egui::Rect, mirrored: bool) {
        /// How far in from the window's edge the pointer brings the bar out.
        const EDGE: f32 = 4.0;
        let at_edge = |w: f32| if mirrored { room.with_min_x(room.max.x - w) } else { room.with_max_x(room.min.x + w) };
        let bar = at_edge(crate::layers::rail_width(self, ctx));
        let (pointer, down) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down()));
        let over = |r: egui::Rect| pointer.is_some_and(|p| r.contains(p));
        // A drag that reaches the edge (a layer row, a panel's edge) doesn't bring it out.
        self.ui.nav_bar_out =
            if self.ui.nav_bar_out { over(bar) || self.ui.main_menu || self.ui.nav_bar_focus } else { !down && over(at_edge(EDGE)) };
        if !self.ui.nav_bar_out {
            self.ui.nav_bar_focus = false;
            return;
        }
        egui::Area::new(egui::Id::unique("nav_bar_peek")).order(egui::Order::Middle).fixed_pos(bar.min).show(ctx, |ui| {
            ui.set_min_size(bar.size());
            ui.set_max_size(bar.size());
            a11y::region(&mut self.ui.nav, ui, a11y::Region::Layers, egui::accesskit::Role::Navigation, i18n::tr("Sidebar"));
            self.ui.nav_bar_focus = crate::layers::rail(self, ui);
        });
    }

    /// The way back from a minimized interface by mouse: a small Panels button at the top left of
    /// the canvas, where the navigation bar was (the shortcut works too).
    pub(crate) fn expand_button(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        use a11y::Tip as _;
        if crate::dialogs::modal_up(ctx) {
            return;
        }
        let t = theme::Tokens::get(ctx);
        egui::Area::new(egui::Id::unique("expand_interface")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
            let resp = resp.tip(i18n::tr("Expand the interface"));
            ui.painter().rect(r, 8.0, t.panel, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            icons::paint(ui.painter(), r.shrink(8.0), icons::Icon::Panels, t.icon);
            if resp.clicked() {
                self.run("view.minimize", serde_json::json!({}));
            }
        });
    }

    /// Draw the toast as a system notice ([`crate::notice_card`]) at the top centre of the canvas:
    /// start its lifetime on the frame **after** the first drawn frame, request that frame and the
    /// frame that hides it, expire and remove it at the deadline. It slides in, runs down in a ring
    /// round its icon and slides out for its last moments.
    pub(super) fn toast_ui(&mut self, ctx: &egui::Context) {
        // Above the toast, which comes below whatever floats there.
        crate::motion_export::show(self, ctx);
        let kind = self.ui.toast_kind;
        let motion = !self.reduce_motion();
        let Some((msg, clock)) = &mut self.ui.toast else { return };
        let now = ctx.input(|i| i.time);
        let total = kind.secs();
        // The clock starts on the frame after the one that first draws the toast: that frame's
        // time was taken before whatever raised it ran (a file dialog, a long open), and would
        // count that wait against it, so a failed open's message expired before it was seen.
        let left = match *clock {
            ToastClock::Raised => {
                *clock = ToastClock::Drawn;
                ctx.request_repaint();
                total
            }
            ToastClock::Drawn => {
                *clock = ToastClock::Since(now);
                total
            }
            ToastClock::Since(t) => total - (now - t),
        };
        if left <= 0.0 {
            self.ui.toast = None;
            return;
        }
        let msg = msg.clone();
        let said = self.ui.notices.said(&msg);
        // Moving, it draws every frame; still, the next frame it needs is the one that hides it.
        if matches!(clock, ToastClock::Since(_)) {
            if motion {
                ctx.request_repaint();
            } else {
                repaint_in(ctx, left);
            }
        }
        let canvas = if self.canvas.rect.width() > 0.0 { self.canvas.rect } else { ctx.content_rect() };
        let leave = (1.0 - left / crate::notice_card::OUT_SECS).max(0.0) as f32;
        let card = crate::notice_card::Card { kind, title: &said, body: "", actions: &[], left: Some((left / total) as f32), motion };
        let below = crate::notice_card::taken_above(ctx, None);
        let below = if below > 0.0 { below - canvas.min.y } else { 0.0 };
        crate::notice_card::show(ctx, egui::Id::unique("toast"), canvas, below, &card, leave);
    }
}
