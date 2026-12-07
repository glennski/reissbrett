//! The Share dialog of a file of the account (`docs/server-accounts.md`, "Sharing a file with
//! people" and "Links to a place in a file"), in the order the design fixes: the title, the link to
//! the place you are at (readable and selectable, with its own Copy button; the file, the layers
//! selected or the canvas position, and the branch when one is shown), who has access and in what
//! role, and the invitation by email as a section of its own.
//!
//! The dialog only asks and shows. Every change goes through a command (`link.make`,
//! `account.access.*`), so a script or an agent does the same; the server decides who may change
//! what, and what it refuses is shown as it said it. Copying a link never changes who has access.
//! This server sends no email: the dialog says so where an invitation is made, instead of letting
//! it look as if a message went out, and a pending invitation is shown as pending, never as access.

use std::time::Duration;

use egui::{Align, CornerRadius, Layout, Margin, Rect, RichText, Sense, Ui, UiBuilder, pos2, vec2};
use reissbrett_engine::live::{Status, initials, split_emails, valid_email};
use serde_json::{Value, json};

use crate::a11y;
use crate::i18n::{tr, trf, trn};
use crate::right::{menu_check, menu_item, menu_popup};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{self, CONTROL_FONT, FIELD_H, FIELD_RADIUS, INSET};
use crate::{Done, FigApp};

const LIST: &str = "account.access.list";
const INVITE: &str = "account.access.invite";

/// The commands that change who has access; the dialog watches them for a refusal to show.
const CHANGES: [&str; 5] = [INVITE, "account.access.setRole", "account.access.remove", "account.access.revoke", "account.access.resend"];

/// What a link can be to, in the order of the menu (`link.make`'s `target`).
const TARGETS: [&str; 3] = ["file", "selection", "view"];

/// The roles a person can be given, the most first.
const ROLES: [&str; 3] = ["edit", "comment", "view"];

/// The dialog's content width: the design's 680 pt dialog less its 24 pt inset on each side.
const WIDTH: f32 = 632.0;
/// The space between two sections (the design's 24 pt).
const SECTION_GAP: f32 = 24.0;
/// A person's avatar.
const AVATAR: f32 = 32.0;
/// A person's row in the list of people.
const ROW_H: f32 = 56.0;
/// The role control at the end of a row and in the invitation form.
const ROLE_W: f32 = 168.0;
/// How long a Copy button says "Copied" (seconds): long enough to read, then it is a button again.
const COPIED_SECS: f64 = 1.4;

/// Which link was copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Browser,
    App,
}

/// What the dialog remembers between frames (this run only). It belongs to one file: another file
/// in front starts it again, so nothing of the file before (an address typed, a result, a list of
/// people) is shown for this one.
#[derive(Default)]
pub struct AccessUi {
    /// The dialog shows.
    pub open: bool,
    /// The file this state is for.
    file: String,
    /// Put the keyboard in the first control on the next frame.
    focus: bool,
    /// The file whose list was asked for (once; `None` asks again).
    requested: Option<String>,
    /// What the server said about the file `list_file`.
    list: Option<Value>,
    list_file: String,
    /// Which place the link is to (an index of [`TARGETS`]), and whether it opens the Inspect tab.
    target: usize,
    dev: bool,
    /// The link for the place, with what it was made for (it is made again when the place changes,
    /// not every frame): `link.make`'s answer, or why it could not be made (empty: nothing is
    /// selected, which the dialog says in its own words).
    link: Option<(String, Result<Value, String>)>,
    /// The link copied last and when (UI clock).
    copied: Option<(Which, f64)>,
    /// The addresses typed for an invitation, and the role they get (an index of [`ROLES`]).
    emails: String,
    role: usize,
    /// What the last change of access came to, to show in the dialog (text, a refusal).
    note: Option<(String, bool)>,
    /// A change was asked for; `Some(the last error then)`. When nothing is on its way any more and
    /// the last error is another, the change was refused and the dialog says so.
    watch: Option<Option<String>>,
}

/// What a click asked for, done after the frame is drawn.
enum Act {
    Fetch,
    Copy { app_link: bool },
    CopyId,
    SetRole(Value),
    Remove(String),
    Revoke(String),
    Resend(String),
    Invite { emails: Vec<String>, role: String },
}

/// What a role is called.
fn role_name(role: &str) -> &'static str {
    match role {
        "owner" => tr("Owner"),
        "edit" => tr("Can edit"),
        "comment" => tr("Can comment"),
        _ => tr("Can view"),
    }
}

/// Who a row of the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Who {
    /// A person with a role in the file (`you`: this account).
    Person { account: String, you: bool },
    /// An invitation that waits for its address to sign in: not access yet.
    Invited { id: String, expired: bool },
}

/// One row of the list of people.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    who: Who,
    name: String,
    email: String,
    role: String,
}

impl Row {
    fn owner(&self) -> bool {
        matches!(self.who, Who::Person { .. }) && self.role == "owner"
    }
}

/// What can be done to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    SetRole,
    /// Take this person's access away.
    Remove,
    /// Take your own access away.
    Leave,
    Resend,
    /// Withdraw an invitation: another action than removing access.
    Revoke,
}

/// The rows of the server's list (`account.access.list`): people first, then invitations (only
/// for whoever manages the file; the server tells others nothing of them).
fn rows(list: &Value, can_manage: bool) -> Vec<Row> {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let people = list["people"].as_array().into_iter().flatten().map(|p| Row {
        who: Who::Person { account: text(p, "account"), you: p["you"].as_bool().unwrap_or(false) },
        name: text(p, "name"),
        email: text(p, "email"),
        role: p["role"].as_str().unwrap_or("view").to_string(),
    });
    let invited = list["invitations"].as_array().into_iter().flatten().filter(|_| can_manage).map(|i| Row {
        who: Who::Invited { id: text(i, "id"), expired: i["state"] == "expired" },
        name: text(i, "email"),
        email: text(i, "email"),
        role: i["role"].as_str().unwrap_or("view").to_string(),
    });
    people.chain(invited).collect()
}

/// What can be done to `row`: the owner's access can't be changed or taken away by accident, an
/// invitation can be sent again or withdrawn, and a person who may not manage the file can only
/// give up their own access.
fn actions(row: &Row, can_manage: bool) -> Vec<Action> {
    match (&row.who, can_manage) {
        (Who::Person { .. }, _) if row.owner() => Vec::new(),
        (Who::Person { you: true, .. }, true) => vec![Action::SetRole, Action::Leave],
        (Who::Person { .. }, true) => vec![Action::SetRole, Action::Remove],
        (Who::Person { you: true, .. }, false) => vec![Action::Leave],
        (Who::Person { .. }, false) => Vec::new(),
        (Who::Invited { .. }, true) => vec![Action::SetRole, Action::Resend, Action::Revoke],
        (Who::Invited { .. }, false) => Vec::new(),
    }
}

/// The open file is a file of the account in a session that is live: the Share button opens this
/// dialog for it, not the popover for a code or a local network.
pub fn is_account_file(app: &FigApp) -> bool {
    let live = app.session.live();
    live.status == Status::Live && live.share.is_none() && live.account.is_some()
}

/// Show the dialog (the Share button).
pub fn open(app: &mut FigApp) {
    let a = &mut app.ui.live.access;
    a.focus = !a.open;
    a.open = true;
}

/// The key of the place the link is to: the link is made again when it changes.
fn link_key(app: &FigApp, st: &AccessUi) -> String {
    let target = TARGETS[st.target.min(2)];
    let Ok(ds) = app.session.ds() else { return String::new() };
    let place = match target {
        "file" => String::new(),
        "selection" => format!("{:?}{:?}", ds.page, app.session.selection()),
        _ => format!("{:?}{:?}{:?}{:?}", ds.page, ds.view.cx, ds.view.cy, ds.view.zoom),
    };
    format!("{target}|{}|{:?}|{place}", st.dev, ds.branch_of)
}

/// A label in the dialog's own style: semibold, as a section's title.
fn heading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).font(semibold(12.0)).color(t.text));
}

/// A short state shown as a chip: the branch, how many layers, who may open the file.
fn chip(ui: &mut Ui, t: &Tokens, text: &str) -> egui::Response {
    let shown = widgets::elide_font(ui, text, 220.0, semibold(11.0));
    let galley = ui.painter().layout_no_wrap(shown.clone(), semibold(11.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 2.0 * INSET, FIELD_H), Sense::hover());
    a11y::label(&resp, text);
    ui.painter().rect_filled(rect, CornerRadius::same(FIELD_RADIUS), t.pressed);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.text);
    if shown != text { resp.on_hover_text(text) } else { resp }
}

/// A field that shows `text` and can be selected and copied but not changed: the link.
fn readonly_field(ui: &mut Ui, t: &Tokens, rect: Rect, id: egui::Id, text: &str, hint: &str, name: &str) -> egui::Response {
    let radius = CornerRadius::same(FIELD_RADIUS);
    ui.painter().rect_filled(rect, radius, t.field);
    let inset = widgets::content_inset(rect.width());
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(inset, 0.0))));
    let mut shown: &str = text;
    let resp = child.add(
        egui::TextEdit::singleline(&mut shown)
            .id(id)
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_CENTER)
            .font(regular(CONTROL_FONT))
            .hint_text(RichText::new(hint).font(regular(CONTROL_FONT)).color(t.text_tertiary))
            .desired_width((rect.width() - 2.0 * inset).max(0.0))
            .min_size(vec2(0.0, rect.height())),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0, crate::theme::ACCENT), egui::StrokeKind::Inside);
    } else if ui.rect_contains_pointer(rect) {
        ui.painter().rect_stroke(rect, radius, egui::Stroke::new(1.0, t.field_hover_border), egui::StrokeKind::Inside);
    }
    a11y::text(&resp, name, text);
    a11y::describe(&resp, tr("Read only: select it to copy, or use the button"));
    resp
}

/// The dialog, drawn every frame while it is open (with the other dialogs).
pub fn dialog(app: &mut FigApp, ctx: &egui::Context) {
    if !app.ui.live.access.open {
        return;
    }
    let file = if is_account_file(app) { app.session.live().account.clone() } else { None };
    let Some(file) = file else {
        // The file left the session (another tab in front, the connection ended): nothing of it stays.
        app.ui.live.access = AccessUi::default();
        return;
    };
    let t = Tokens::get(ctx);
    let mut st = std::mem::take(&mut app.ui.live.access);
    if st.file != file {
        st = AccessUi { open: true, focus: true, file: file.clone(), ..AccessUi::default() };
    }
    // A change that was asked for and was refused says so in the dialog, not only in a toast.
    if let Some(before) = st.watch.clone()
        && !CHANGES.iter().any(|c| app.session.waiting_for(c))
    {
        st.watch = None;
        if let Some(e) = app.ui.last_error.clone().filter(|e| Some(e) != before.as_ref()) {
            st.note = Some((trf("Not saved: {why}", &[("why", &e)]), true));
        }
    }
    let mut acts: Vec<Act> = Vec::new();
    if st.requested.as_deref() != Some(file.as_str()) {
        st.requested = Some(file.clone());
        acts.push(Act::Fetch);
    }
    let screen = ctx.content_rect();
    let width = (screen.width() - 96.0).clamp(280.0, WIDTH);
    let max_h = (screen.height() - 160.0).max(240.0);
    let title = if app.ui.right_tab == crate::RightTab::Inspect { tr("Share in Developer Mode") } else { tr("Share") };
    let id = egui::Id::unique("Share account file");
    let mut open = true;
    let shown = crate::dialogs::top_window(title, ctx, vec2(0.0, 56.0)).id(id).open(&mut open).show(ctx, |ui| {
        ui.set_width(width);
        // What doesn't fit scrolls; the title and its close button stay.
        egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            content(app, ui, &t, &mut st, &file, &mut acts);
        });
    });
    crate::dialogs::name_close_button(ctx, egui::LayerId::new(egui::Order::Middle, id), shown.map(|w| w.response.rect), title);
    st.open = open;
    app.ui.live.access = st;
    run(app, ctx, &file, acts);
}

/// What is inside the dialog.
fn content(app: &mut FigApp, ui: &mut Ui, t: &Tokens, st: &mut AccessUi, file: &str, acts: &mut Vec<Act>) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    ui.spacing_mut().item_spacing = vec2(8.0, widgets::LABEL_GAP);
    if let Some((_, at)) = st.copied {
        if now - at >= COPIED_SECS {
            st.copied = None;
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(COPIED_SECS - (now - at)));
        }
    }
    let selection = app.session.selection();
    let branch = app.session.ds().ok().filter(|d| d.branch_of.is_some()).map(|d| d.doc.name.clone());
    let layer = match selection.as_slice() {
        [one] => app.session.doc().ok().and_then(|d| d.node(*one)).map(|n| n.name.clone()),
        _ => None,
    };

    // 1. The link to the place.
    let target = TARGETS[st.target.min(2)];
    heading(
        ui,
        t,
        match target {
            "selection" => tr("Link to selection"),
            "view" => tr("Link to view"),
            _ => tr("Link to file"),
        },
    );
    let key = link_key(app, st);
    if st.link.as_ref().is_none_or(|(made_for, _)| *made_for != key) {
        let made = if target == "selection" && selection.is_empty() {
            Err(String::new())
        } else {
            app.session.execute("link.make", &json!({"target": target, "dev": st.dev})).map_err(|e| e.to_string())
        };
        st.link = Some((key, made));
    }
    let link = st.link.as_ref().and_then(|(_, r)| r.as_ref().ok()).and_then(|v| v["link"].as_str()).map(str::to_string);
    let problem = st.link.as_ref().and_then(|(_, r)| r.as_ref().err()).filter(|e| !e.is_empty()).cloned();
    let (copy_label, copied_label) = (tr("Copy link"), tr("Copied"));
    let button_w = [copy_label, copied_label]
        .iter()
        .map(|l| ui.painter().layout_no_wrap((*l).to_string(), regular(CONTROL_FONT), t.text).size().x)
        .fold(0.0, f32::max)
        + 2.0 * INSET
        + 4.0;
    ui.horizontal(|ui| {
        let field_w = (ui.available_width() - button_w - ui.spacing().item_spacing.x).max(120.0);
        let (rect, _) = ui.allocate_exact_size(vec2(field_w, FIELD_H), Sense::hover());
        readonly_field(ui, t, rect, egui::Id::unique("share_link"), link.as_deref().unwrap_or_default(), tr("No link yet"), tr("Link"));
        let just = st.copied.is_some_and(|(c, _)| c == Which::Browser);
        let resp = widgets::button(ui, if just { copied_label } else { copy_label }, true, link.is_some());
        if std::mem::take(&mut st.focus) {
            resp.request_focus();
        }
        if resp.clicked() {
            acts.push(Act::Copy { app_link: false });
        }
    });
    // What the link is to, and a way to change it.
    ui.horizontal_wrapped(|ui| {
        if let Some(b) = &branch {
            chip(ui, t, &trf("Branch {name}", &[("name", b)]));
        }
        let what = match target {
            "selection" if selection.is_empty() => tr("Selection").to_string(),
            "selection" => trn("{n} layers", selection.len(), &[]),
            "view" => tr("View").to_string(),
            _ => tr("File").to_string(),
        };
        chip(ui, t, &what);
        if let Some(name) = &layer.filter(|_| target == "selection") {
            let shown = widgets::elide(ui, name, 240.0);
            ui.label(RichText::new(shown).font(regular(CONTROL_FONT)).color(t.text_secondary)).on_hover_text(name);
        }
        let change = widgets::dropdown(ui, tr("Change target"), 148.0, None);
        a11y::combo(
            &change,
            tr("Change target"),
            match target {
                "selection" => tr("Selection"),
                "view" => tr("View"),
                _ => tr("File"),
            },
            a11y::menu_open(&change),
        );
        menu_popup(&change).width(200.0).show(|ui| {
            for (i, label) in [tr("File"), tr("Selection"), tr("View")].into_iter().enumerate() {
                if menu_check(ui, st.target == i, label, "") {
                    st.target = i;
                    ui.close();
                }
            }
        });
    });
    if let Some(p) = &problem {
        widgets::label(ui, p, t.danger_text);
    } else if target == "selection" && selection.is_empty() {
        widgets::label(ui, tr("Select layers to link to them."), t.text_secondary);
    }
    if branch.is_some() {
        widgets::label(ui, tr("It opens this branch, not the main file."), t.text_secondary);
    }
    widgets::label(
        ui,
        tr("The link holds no password. Whoever opens it signs in, and only an account this file is shared with gets in."),
        t.text_secondary,
    );
    if widgets::checkbox(ui, st.dev, tr("For developers: opens the Inspect tab")) {
        st.dev = !st.dev;
    }
    ui.add_space(SECTION_GAP - widgets::LABEL_GAP);

    // 2. Who has access.
    ui.horizontal(|ui| {
        heading(ui, t, tr("Who has access"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // No public access: the file is open only to the people listed.
            chip(ui, t, tr("Private")).on_hover_text(tr("Only the people listed here can open this file. A link gives nobody access."));
            let refresh = ui.add(egui::Link::new(RichText::new(tr("Refresh")).font(regular(11.0))));
            a11y::link(&refresh, tr("Refresh"));
            if refresh.clicked() {
                st.requested = None;
            }
        });
    });
    let list = st.list.clone().filter(|_| st.list_file == file);
    let mut can_manage = false;
    match &list {
        None => {
            let waiting = app.session.waiting_for(LIST);
            widgets::label(ui, if waiting { tr("Asking the server…") } else { tr("The list of people couldn't be read.") }, t.text_secondary);
            if !waiting && widgets::button(ui, tr("Try again"), false, true).clicked() {
                st.requested = None;
            }
        }
        Some(list) => {
            can_manage = list["canManage"].as_bool().unwrap_or(false);
            people_card(ui, t, &rows(list, can_manage), can_manage, acts);
        }
    }
    widgets::label(ui, tr("File permissions also apply to signed-in MCP clients. Developer access only reads."), t.text_secondary);

    // 3. Invite by email: a section of its own, only for whoever manages the file.
    if can_manage {
        ui.add_space(SECTION_GAP - widgets::LABEL_GAP);
        invite_form(app, ui, t, st, file, acts);
    }
    if let Some((text, refused)) = &st.note {
        let resp = ui.label(RichText::new(text).font(regular(11.0)).color(if *refused { t.danger_text } else { t.text_secondary }));
        // Read out when it appears: the result of a change may come after the keyboard has moved on.
        a11y::live_status(&resp, text);
    }
    ui.add_space(SECTION_GAP - widgets::LABEL_GAP);

    // 4. Other ways in.
    ui.horizontal_wrapped(|ui| {
        let just = st.copied.is_some_and(|(c, _)| c == Which::App);
        if widgets::button(ui, if just { tr("Copied") } else { tr("Copy app link") }, false, link.is_some())
            .on_hover_text(tr("A link that opens in the Reißbrett app"))
            .clicked()
        {
            acts.push(Act::Copy { app_link: true });
        }
        if widgets::button(ui, tr("Copy file ID"), false, true)
            .on_hover_text(tr("The ID of this file on the server, for scripts, the command line and bug reports"))
            .clicked()
        {
            acts.push(Act::CopyId);
        }
        if widgets::button(ui, tr("Join with a code…"), false, true).clicked() {
            crate::live::open_join(app, "");
        }
    });
}

/// The people with access and the invitations that wait, in a card of their own.
fn people_card(ui: &mut Ui, t: &Tokens, rows: &[Row], can_manage: bool, acts: &mut Vec<Act>) {
    egui::Frame::NONE.fill(t.field).corner_radius(CornerRadius::same(16)).inner_margin(Margin::symmetric(0, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in rows {
            row_ui(ui, t, row, can_manage, acts);
        }
    });
}

/// What a row says under the name.
fn row_note(row: &Row) -> String {
    match &row.who {
        Who::Invited { expired: true, .. } => tr("The invitation expired. Send it again to renew it.").to_string(),
        Who::Invited { .. } => trf("{email} · Invitation pending", &[("email", &row.email)]),
        Who::Person { .. } if row.owner() => tr("File owner").to_string(),
        Who::Person { .. } => row.email.clone(),
    }
}

/// One row: the avatar, the name and what is under it, and at the end the role (a menu to change it
/// and the other actions, or just the role when there is nothing to change).
fn row_ui(ui: &mut Ui, t: &Tokens, row: &Row, can_manage: bool, acts: &mut Vec<Act>) {
    let todo = actions(row, can_manage);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let center = pos2(r.min.x + INSET + AVATAR / 2.0, r.center().y);
    ui.painter().circle_filled(center, AVATAR / 2.0, t.pressed);
    ui.painter().text(center, egui::Align2::CENTER_CENTER, initials(&row.name), semibold(12.0), t.text);
    let you = matches!(row.who, Who::Person { you: true, .. });
    let name = if you { trf("{name} (you)", &[("name", &row.name)]) } else { row.name.clone() };
    let text_x = center.x + AVATAR / 2.0 + INSET;
    let end = if todo.is_empty() { r.max.x - INSET - 96.0 } else { r.max.x - INSET - ROLE_W } - INSET;
    let width = (end - text_x).max(40.0);
    let name_shown = widgets::elide_font(ui, &name, width, semibold(12.0));
    let note = row_note(row);
    let note_shown = widgets::elide_font(ui, &note, width, regular(11.0));
    let note_color = match row.who {
        Who::Invited { expired: true, .. } => t.danger_text,
        _ => t.text_secondary,
    };
    let top = ui.painter().text(pos2(text_x, r.center().y - 9.0), egui::Align2::LEFT_CENTER, &name_shown, semibold(12.0), t.text);
    let bottom = ui.painter().text(pos2(text_x, r.center().y + 9.0), egui::Align2::LEFT_CENTER, &note_shown, regular(11.0), note_color);
    if name_shown != name || note_shown != note {
        let both = Rect::from_min_max(top.min, bottom.max);
        ui.interact(both, ui.scope_id().with(("share_row_text", &row.name)), Sense::hover()).on_hover_text(format!("{name}\n{note}"));
    }
    let role = role_name(&row.role);
    if todo.is_empty() {
        // Nothing to change (the owner, or you may not manage the file): the role as text.
        ui.painter().text(pos2(r.max.x - INSET, r.center().y), egui::Align2::RIGHT_CENTER, role, regular(CONTROL_FONT), t.text_secondary);
        return;
    }
    let control = Rect::from_min_size(pos2(r.max.x - INSET - ROLE_W, r.center().y - FIELD_H / 2.0), vec2(ROLE_W, FIELD_H));
    let resp = ui.scope_builder(UiBuilder::new().max_rect(control), |ui| widgets::dropdown(ui, role, ROLE_W, None)).inner;
    a11y::combo(&resp, &trf("{role} · {name}", &[("role", &role), ("name", &row.name)]), role, a11y::menu_open(&resp));
    let header = match row.who {
        Who::Invited { .. } => trf("{name} · Invitation pending", &[("name", &row.name)]),
        Who::Person { .. } => trf("{name} · File access", &[("name", &row.name)]),
    };
    menu_popup(&resp).width(280.0).show(|ui| {
        widgets::label(ui, &header, t.text_secondary);
        for action in &todo {
            match (action, &row.who) {
                (Action::SetRole, who) => {
                    for offered in ROLES {
                        if menu_check(ui, row.role == offered, role_name(offered), "") {
                            acts.push(Act::SetRole(match who {
                                Who::Person { account, .. } => json!({"account": account, "role": offered}),
                                Who::Invited { id, .. } => json!({"invitation": id, "role": offered}),
                            }));
                            ui.close();
                        }
                    }
                }
                (Action::Remove | Action::Leave, Who::Person { account, .. }) => {
                    ui.separator();
                    let label = if *action == Action::Leave { tr("Leave") } else { tr("Remove access") };
                    if menu_item(ui, label, "") {
                        acts.push(Act::Remove(account.clone()));
                        ui.close();
                    }
                }
                (Action::Resend, Who::Invited { id, .. }) => {
                    ui.separator();
                    if menu_item(ui, tr("Send again"), "") {
                        acts.push(Act::Resend(id.clone()));
                        ui.close();
                    }
                }
                (Action::Revoke, Who::Invited { id, .. }) => {
                    let clicked = menu_item(ui, tr("Revoke invitation"), "");
                    if clicked {
                        acts.push(Act::Revoke(id.clone()));
                        ui.close();
                    }
                }
                _ => {}
            }
        }
    });
}

/// The invitation by email: addresses, the role they get and Invite; a wrong address is named
/// where it is typed and keeps Invite off.
fn invite_form(app: &mut FigApp, ui: &mut Ui, t: &Tokens, st: &mut AccessUi, file: &str, acts: &mut Vec<Act>) {
    heading(ui, t, tr("Invite by email"));
    let inviting = app.session.waiting_for(INVITE);
    let typed = split_emails(&st.emails);
    let wrong = typed.iter().find(|e| !valid_email(e)).cloned();
    let invite_w = ui.painter().layout_no_wrap(tr("Invite").to_string(), regular(CONTROL_FONT), t.text).size().x + 2.0 * INSET + 4.0;
    let narrow = ui.available_width() < 460.0;
    let mut enter = false;
    let field = |ui: &mut Ui, w: f32, st: &mut AccessUi| {
        let id = egui::Id::unique(("share_invite_emails", file));
        let before = st.emails.len();
        let resp = widgets::text_input(ui, id, &mut st.emails, w, tr("Email addresses, separated by commas"));
        a11y::text(&resp, tr("Email addresses to invite"), &st.emails);
        if st.emails.len() != before {
            st.note = None;
        }
        resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    };
    let roles: Vec<&str> = ROLES.iter().map(|r| role_name(r)).collect();
    let role_menu = |ui: &mut Ui, st: &mut AccessUi| {
        let resp = widgets::dropdown(ui, roles[st.role.min(2)], ROLE_W, None);
        a11y::combo(
            &resp,
            &trf("{role} · {name}", &[("role", &roles[st.role.min(2)]), ("name", &tr("Invite by email"))]),
            roles[st.role.min(2)],
            a11y::menu_open(&resp),
        );
        menu_popup(&resp).width(220.0).show(|ui| {
            for (i, label) in roles.iter().enumerate() {
                if menu_check(ui, st.role == i, label, "") {
                    st.role = i;
                    ui.close();
                }
            }
        });
    };
    let ready = !typed.is_empty() && wrong.is_none() && !inviting;
    let mut go = false;
    if narrow {
        let full = ui.available_width();
        enter = field(ui, full, st);
        ui.horizontal(|ui| {
            role_menu(ui, st);
            go = widgets::button(ui, tr("Invite"), true, ready).clicked();
        });
    } else {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - ROLE_W - invite_w - 2.0 * ui.spacing().item_spacing.x).max(120.0);
            enter = field(ui, w, st);
            role_menu(ui, st);
            go = widgets::button(ui, tr("Invite"), true, ready).clicked();
        });
    }
    if let Some(w) = &wrong {
        let resp = ui.label(RichText::new(trf("{email} isn't an email address", &[("email", w)])).font(regular(11.0)).color(t.danger_text));
        a11y::live_status(&resp, &trf("{email} isn't an email address", &[("email", w)]));
    }
    if go || (enter && ready) {
        acts.push(Act::Invite { emails: typed, role: ROLES[st.role.min(2)].to_string() });
    }
    widgets::label(ui, tr("Invitations and permissions are managed separately from the link."), t.text_secondary);
    // The server sends no email: say so where an invitation is made.
    widgets::label(
        ui,
        tr(
            "This server sends no email. A person you invite finds the file when they sign in with that address: tell them yourself, for example with the link above.",
        ),
        t.text_secondary,
    );
}

/// After a change: ask the server for the list again.
fn again() -> Done {
    Box::new(|app: &mut FigApp, _: &egui::Context, _: Value| app.ui.live.access.requested = None)
}

/// The label of the place a link is to, for what the toast says was copied.
fn place_name(target: &str) -> &'static str {
    match target {
        "selection" => tr("Link to selection"),
        "view" => tr("Link to view"),
        _ => tr("Link to file"),
    }
}

/// Do what the frame asked for.
fn run(app: &mut FigApp, ctx: &egui::Context, file: &str, acts: Vec<Act>) {
    let change = acts.iter().any(|a| !matches!(a, Act::Fetch | Act::Copy { .. } | Act::CopyId));
    if change {
        app.ui.live.access.watch = Some(app.ui.last_error.clone());
    }
    for act in acts {
        match act {
            Act::Fetch => {
                let of = file.to_string();
                app.run_background(
                    ctx,
                    LIST,
                    json!({"id": file}),
                    Box::new(move |app: &mut FigApp, _: &egui::Context, v: Value| {
                        let a = &mut app.ui.live.access;
                        a.list = Some(v);
                        a.list_file = of;
                    }),
                );
            }
            Act::Copy { app_link } => {
                let (target, dev) = (TARGETS[app.ui.live.access.target.min(2)], app.ui.live.access.dev);
                // Made again now: what is copied is the place as it is now.
                if let Some(made) = app.run("link.make", json!({"target": target, "dev": dev})) {
                    let key = if app_link { "deepLink" } else { "link" };
                    if let Some(link) = made[key].as_str() {
                        let what = place_name(target);
                        let done =
                            if app_link { trf("{what} copied as an app link", &[("what", &what)]) } else { trf("{what} copied", &[("what", &what)]) };
                        if app.copy_with_notice(link, what, &done) {
                            let now = ctx.input(|i| i.time);
                            app.ui.live.access.copied = Some((if app_link { Which::App } else { Which::Browser }, now));
                        }
                    }
                }
            }
            Act::CopyId => {
                app.copy_with_notice(file, tr("File ID"), tr("File ID copied"));
            }
            Act::SetRole(mut params) => {
                params["id"] = json!(file);
                app.run_background(ctx, "account.access.setRole", params, again());
            }
            Act::Remove(account) => {
                app.run_background(ctx, "account.access.remove", json!({"id": file, "account": account}), again());
            }
            Act::Revoke(invitation) => {
                app.run_background(ctx, "account.access.revoke", json!({"id": file, "invitation": invitation}), again());
            }
            Act::Resend(invitation) => app.run_background(
                ctx,
                "account.access.resend",
                json!({"id": file, "invitation": invitation}),
                Box::new(|app: &mut FigApp, _: &egui::Context, _: Value| {
                    let a = &mut app.ui.live.access;
                    a.requested = None;
                    a.note = Some((tr("Invitation renewed. No email is sent.").to_string(), false));
                    app.toast(tr("Invitation renewed. No email is sent."));
                }),
            ),
            Act::Invite { emails, role } => app.run_background(
                ctx,
                INVITE,
                json!({"id": file, "emails": emails, "role": role}),
                Box::new(|app: &mut FigApp, _: &egui::Context, v: Value| {
                    let failed: Vec<&Value> = v["failed"].as_array().into_iter().flatten().collect();
                    // What could not be invited stays in the field, to be fixed.
                    let kept = failed.iter().filter_map(|f| f["email"].as_str()).collect::<Vec<_>>().join(", ");
                    let note = match failed.first() {
                        None => (
                            tr("Invitations saved. No email is sent: the people see the file when they sign in with that address.").to_string(),
                            false,
                        ),
                        Some(f) => {
                            let why = f["reason"].as_str().unwrap_or_default().to_string();
                            (trf("Some addresses couldn't be invited: {why}", &[("why", &why)]), true)
                        }
                    };
                    let a = &mut app.ui.live.access;
                    a.requested = None;
                    a.emails = kept;
                    a.note = Some(note.clone());
                    app.toast(note.0);
                }),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Value {
        json!({
            "canManage": true,
            "people": [
                {"account": "a1", "name": "Glenn", "role": "owner", "you": true},
                {"account": "a2", "name": "Alex", "email": "alex@example.com", "role": "view"},
            ],
            "invitations": [{"id": "i1", "email": "robin@example.com", "role": "view", "state": "pending"}],
        })
    }

    #[test]
    fn an_invitation_is_listed_after_the_people_and_is_never_access() {
        let all = rows(&list(), true);
        assert_eq!(all.len(), 3);
        assert!(matches!(all[2].who, Who::Invited { .. }), "the invitation comes last");
        assert!(all.iter().filter(|r| matches!(r.who, Who::Person { .. })).all(|r| r.email != "robin@example.com"), "it isn't a person");
        assert_eq!(rows(&list(), false).len(), 2, "whoever may not manage the file is told of no invitation");
    }

    #[test]
    fn the_owner_cannot_be_changed_or_removed_and_an_invitation_is_withdrawn_not_removed() {
        let all = rows(&list(), true);
        assert!(actions(&all[0], true).is_empty(), "the owner's access stays");
        assert!(actions(&all[1], true).contains(&Action::Remove));
        let invited = actions(&all[2], true);
        assert!(invited.contains(&Action::Revoke) && invited.contains(&Action::Resend) && !invited.contains(&Action::Remove));
    }

    #[test]
    fn without_the_right_to_manage_only_your_own_access_can_be_given_up() {
        let all = rows(
            &json!({"people": [{"account": "a2", "name": "Alex", "role": "edit", "you": true}, {"account": "a3", "name": "Sam", "role": "view"}]}),
            false,
        );
        assert_eq!(actions(&all[0], false), vec![Action::Leave]);
        assert!(actions(&all[1], false).is_empty());
    }
}
