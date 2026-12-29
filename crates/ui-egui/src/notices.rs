//! Notifications: every message the app showed at the bottom of the window, kept for the session
//! so one missed while it showed can be read again (#2946). A bell in the tab bar, beside the
//! theme toggle, carries a dot while some are unread and opens the list; closing the list marks
//! them read.
//!
//! - Each message says where it came from: the app (the person's own actions, shown plain),
//!   automation (a control-channel call: the agent's and MCP's tool calls, and scripts) or the
//!   server (account, sync, sharing and publishing). The same message from the same origin again
//!   is one entry, moved to the top and unread again, with a count of how often it showed.
//! - The toast is the live region: it is read out when it appears, with its origin when it is not
//!   the app's own. Messages never replace an error a command returns; they are shown beside it.
//! - A window that only presents (`view_only`) has no tab bar and so no bell: its messages show as
//!   toasts and are kept, but the list can't be opened there (the control channel refuses it).
//! - From the keyboard the bell opens the list and Tab walks the messages (each Copy link names its
//!   message); Escape closes it and returns to the bell. The bell is a stop of the Tab order, after
//!   the theme toggle and before the main menu (Tab on from the toolbar reaches it); the tab bar is
//!   no F6 region, as none of its controls is, and the canvas keeps Tab for itself, so from the
//!   canvas F6 goes to a region first.

use std::collections::VecDeque;

use egui::accesskit::Role;
use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::a11y;
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::popover::{Hold, Open, Popover};
use crate::theme::{Tokens, regular};
use crate::{FigApp, widgets};

/// The oldest messages go past this many.
const KEEP: usize = 200;
const WIDTH: f32 = 320.0;
const LIST_HEIGHT: f32 = 360.0;

/// The bell's widget id.
pub(crate) fn bell_id() -> egui::Id {
    egui::Id::unique("notices_bell")
}

/// The list's egui area.
pub(crate) fn list_id() -> egui::Id {
    egui::Id::unique("notices")
}

/// Where a message came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// The app itself, answering the person's own action.
    #[default]
    App,
    /// A control-channel call: the agent's and MCP's tool calls, and scripts.
    Automation,
    /// The server or a live session: account, sync, sharing, publishing.
    Server,
}

impl Origin {
    /// Its name in the list and for a screen reader; `None` for the app's own messages, which
    /// need none.
    fn label(self) -> Option<&'static str> {
        match self {
            Origin::App => None,
            Origin::Automation => Some(tr("Automation")),
            Origin::Server => Some(tr("Server")),
        }
    }

    /// Its name for `ui.inspect`.
    fn key(self) -> &'static str {
        match self {
            Origin::App => "app",
            Origin::Automation => "automation",
            Origin::Server => "server",
        }
    }
}

/// One message, when it was last shown (Unix seconds) and how often it was shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub at: u64,
    pub read: bool,
    pub origin: Origin,
    /// How often this message from this origin showed (1 for a message shown once).
    pub count: usize,
}

impl Notice {
    /// What a screen reader says for the message: its origin, how often it showed and whether it
    /// is unread, besides the text.
    fn spoken(&self) -> String {
        let mut s = match self.origin.label() {
            Some(origin) => trf("{origin}: {text}", &[("origin", &origin), ("text", &self.text)]),
            None => self.text.clone(),
        };
        if self.count > 1 {
            s = trn("{text}, {n} times", self.count, &[("text", &s)]);
        }
        if !self.read {
            s.push_str(tr(", unread"));
        }
        s
    }
}

/// The session's messages, oldest first, and the list while it is open.
#[derive(Default)]
pub struct Notices {
    list: VecDeque<Notice>,
    pop: Option<Popover>,
    /// The origin of the newest message, which the toast on screen shows.
    latest: Origin,
}

impl Notices {
    /// Keep `text` from the app itself, shown at `at`.
    pub fn push(&mut self, text: &str, at: u64) {
        self.push_from(Origin::App, text, at);
    }

    /// Keep `text` from `origin`, shown at `at`. The same message from the same origin again (a
    /// retry, a repeated click, an agent looping) is one entry, moved to the top, unread again,
    /// with its count raised, instead of a list filled with copies.
    pub fn push_from(&mut self, origin: Origin, text: &str, at: u64) {
        let mut count = 1;
        if let Some(i) = self.list.iter().position(|n| n.origin == origin && n.text == text) {
            count = self.list.remove(i).map_or(1, |n| n.count.saturating_add(1));
        } else if self.list.len() == KEEP {
            self.list.pop_front();
        }
        self.list.push_back(Notice { text: text.to_owned(), at, read: false, origin, count });
        self.latest = origin;
    }

    /// What a screen reader is told when the toast showing `text` appears: the text, with its
    /// origin in front when it is not the app's own.
    pub fn said(&self, text: &str) -> String {
        match self.latest.label() {
            Some(origin) => trf("{origin}: {text}", &[("origin", &origin), ("text", &text)]),
            None => text.to_owned(),
        }
    }

    pub fn unread(&self) -> usize {
        self.list.iter().filter(|n| !n.read).count()
    }

    pub fn is_open(&self) -> bool {
        self.pop.is_some()
    }

    /// Open or close the list; closing it (also when it was closed) marks every message read.
    pub fn set_open(&mut self, open: bool) {
        if !open {
            self.pop = None;
            self.list.iter_mut().for_each(|n| n.read = true);
        } else if self.pop.is_none() {
            self.pop = Some(Popover::with_id(list_id(), tr("Notifications")).width(WIDTH).pad(12.0));
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// The control channel's view (`ui.inspect` → `notices`), newest first.
    pub fn inspect(&self) -> Value {
        let items: Vec<_> =
            self.list.iter().rev().map(|n| json!({"text": n.text, "at": n.at, "read": n.read, "origin": n.origin.key(), "count": n.count})).collect();
        json!({"open": self.is_open(), "unread": self.unread(), "items": items})
    }
}

/// The bell, its centre at `center`, and the list it opens; returns the bell's rect.
pub fn bell(app: &mut FigApp, ui: &mut Ui, t: &Tokens, center: egui::Pos2, size: f32, icon: f32) -> Rect {
    let r = Rect::from_center_size(center, Vec2::splat(size));
    let unread = app.ui.notices.unread();
    let tip = if unread == 0 { tr("Notifications").to_owned() } else { trf("Notifications, {n} unread", &[("n", &unread)]) };
    let resp = ui.interact(r, bell_id(), Sense::click()).on_hover_text(tip.as_str());
    // The design's 32 pt round plate inside the 44 pt target.
    crate::anim::wash_on(ui, &resp, app.ui.notices.is_open(), r.shrink(6.0), egui::CornerRadius::same(16), t.hover);
    let glyph = Rect::from_center_size(r.center(), Vec2::splat(icon));
    icons::paint(ui.painter(), glyph, Icon::Bell, t.icon);
    if unread > 0 {
        ui.painter().circle(glyph.right_top() + vec2(-2.0, 3.0), 3.5, t.accent_text, egui::Stroke::new(1.5, t.tab_bar));
    }
    if resp.clicked() {
        let open = !app.ui.notices.is_open();
        app.ui.notices.set_open(open);
    }
    a11y::menu_button(&resp, &tip, app.ui.notices.is_open());
    if app.ui.notices.is_open() {
        // A keyboard user who opened the list moves into it, and back to the bell when it closes.
        a11y::popup(&mut app.ui.nav, resp.id, list_id());
    }
    list(app, ui.ctx(), t, r);
    r
}

/// The open list under the bell at `anchor`.
pub(crate) fn list(app: &mut FigApp, ctx: &egui::Context, t: &Tokens, anchor: Rect) {
    let Some(mut pop) = app.ui.notices.pop.take() else { return };
    let at = pos2((anchor.max.x - WIDTH).max(8.0), anchor.max.y + 4.0);
    let notices = &mut app.ui.notices;
    let mut clear = false;
    let mut copy = None;
    let close = pop.show(ctx, Open::At(at), Hold { rects: &[anchor], escape: false }, |ui| {
        if notices.list.is_empty() {
            ui.label(egui::RichText::new(tr("No notifications")).color(t.text_secondary));
            return;
        }
        egui::ScrollArea::vertical().max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            for (i, n) in notices.list.iter().enumerate().rev() {
                if row(ui, t, i, n) {
                    copy = Some(n.text.clone());
                }
            }
        });
        ui.add_space(8.0);
        clear = widgets::button(ui, tr("Clear all"), false, true).clicked();
    });
    notices.pop = Some(pop);
    if let Some(text) = copy {
        // Through the app, which keeps an injected (control channel) click off the system clipboard.
        app.clipboard_set_text(&text);
    }
    let notices = &mut app.ui.notices;
    if clear {
        notices.clear();
    }
    if close {
        notices.set_open(false);
    }
}

/// A message: a dot while unread, its origin (when it is not the app's own), its text (selectable),
/// when it showed and how often, and a Copy link; true when Copy was clicked. A screen reader
/// reads the row as one list item (origin, text, count, unread); Copy is named "Copy" and carries
/// the message as its description, so Tab through the list says which message each one copies.
fn row(ui: &mut Ui, t: &Tokens, i: usize, n: &Notice) -> bool {
    let mut copy = false;
    ui.push_id(i, |ui| {
        ui.horizontal_top(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
            if !n.read {
                ui.painter().circle_filled(dot.center(), 3.0, t.accent_text);
            }
            ui.vertical(|ui| {
                a11y::container(ui, Role::ListItem, &n.spoken());
                ui.set_width(WIDTH - 2.0 * 12.0 - 8.0 - 12.0);
                if let Some(origin) = n.origin.label() {
                    ui.label(egui::RichText::new(origin).font(regular(11.0)).color(t.text_secondary));
                }
                ui.add(egui::Label::new(egui::RichText::new(&n.text).font(regular(12.0)).color(t.text)).selectable(true).wrap());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(crate::canvas::comments::ago_long(n.at)).font(regular(11.0)).color(t.text_secondary));
                    if n.count > 1 {
                        ui.label(egui::RichText::new(trf("×{n}", &[("n", &n.count)])).font(regular(11.0)).color(t.text_secondary));
                    }
                    let resp = ui.link(egui::RichText::new(tr("Copy")).font(regular(11.0)));
                    a11y::link(&resp, tr("Copy"));
                    a11y::describe(&resp, &n.text);
                    if resp.gained_focus() {
                        // Tab walks the messages: the one it reaches scrolls into view.
                        resp.scroll_to_me(None);
                    }
                    copy = resp.clicked();
                });
                a11y::container_bounds(ui, ui.min_rect());
            });
        });
        ui.add_space(6.0);
    });
    copy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_moves_the_newest_and_the_oldest_go_past_the_limit() {
        let mut n = Notices::default();
        n.push("a", 1);
        n.set_open(true);
        n.set_open(false);
        n.push("b", 2);
        n.push("a", 3);
        assert_eq!(n.list.len(), 2, "the same message again is one entry");
        assert_eq!(n.list.back().map(|x| x.text.as_str()), Some("a"), "and it moves to the top");
        assert_eq!(n.unread(), 2, "shown again, it is unread again");
        for i in 0..KEEP + 5 {
            n.push(&i.to_string(), 3);
        }
        assert!(n.list.len() <= KEEP);
        assert!(n.list.iter().all(|x| x.text != "a"), "the oldest went first");
    }

    #[test]
    fn a_repeat_is_one_entry_with_a_count_and_each_origin_keeps_its_own() {
        let mut n = Notices::default();
        for at in 1..=3 {
            n.push_from(Origin::Server, "Offline", at);
        }
        n.push_from(Origin::App, "Offline", 4);
        assert_eq!(n.list.len(), 2, "one entry for each origin");
        let server = n.list.iter().find(|x| x.origin == Origin::Server).unwrap();
        assert_eq!((server.count, server.at), (3, 3), "counted, and as of the last time");
        assert!(n.list.iter().find(|x| x.origin == Origin::App).is_some_and(|x| x.count == 1));
        n.clear();
        n.push_from(Origin::Server, "Offline", 5);
        assert_eq!(n.list.back().map(|x| x.count), Some(1), "cleared, it counts from the start");
    }

    #[test]
    fn what_is_said_names_the_origin_the_count_and_whether_it_is_unread() {
        let mut n = Notices::default();
        n.push_from(Origin::Automation, "Export failed", 1);
        n.push_from(Origin::Automation, "Export failed", 2);
        let said = n.list.back().unwrap().spoken();
        assert!(said.contains("Export failed") && said.contains("Automation") && said.contains('2') && said.contains("unread"), "{said}");
        n.set_open(true);
        n.set_open(false);
        let read = n.list.back().unwrap().spoken();
        assert!(!read.contains("unread") && read.len() < said.len(), "{read}");
        // The toast of the newest message names a foreign origin; an app message needs none.
        assert!(n.said("Export failed").len() > "Export failed".len());
        n.push("Saved", 3);
        assert_eq!(n.said("Saved"), "Saved");
    }
}
