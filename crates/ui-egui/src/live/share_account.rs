//! The Share popover of a file of the account (`docs/server-accounts.md`, "Sharing a file with
//! people" and "Links to a place in a file"): a link to the place you are at (the file, the layers
//! selected, or the canvas position; the branch when one is shown), who has access and in what
//! role, the invitations that wait for an address, and the form to invite more.
//!
//! The panel only asks and shows. Every change goes through a command (`link.make`,
//! `account.access.*`), so a script or an agent does the same; the server decides who may change
//! what, and what it refuses is shown as it said it. This server sends no email: the panel says so
//! where an invitation is made, instead of letting it look as if a message went out.

use egui::Ui;
use reissbrett_engine::live::{split_emails, valid_email};
use serde_json::{Value, json};

use crate::a11y;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;
use crate::{Done, FigApp};

const LIST: &str = "account.access.list";
const INVITE: &str = "account.access.invite";

/// What a link can be to, in the order of the buttons (`link.make`'s `target`).
const TARGETS: [&str; 3] = ["file", "selection", "view"];

/// The roles a person can be given, the most first (the order of the buttons).
const ROLES: [&str; 3] = ["edit", "comment", "view"];

/// What the panel remembers between frames (this run only).
#[derive(Default)]
pub struct AccessUi {
    /// The file whose list was asked for (once; `None` asks again).
    requested: Option<String>,
    /// What the server said about the file `list_file`.
    list: Option<Value>,
    list_file: String,
    /// Which place the link is to (an index of [`TARGETS`]), and whether it opens the Inspect tab.
    target: usize,
    dev: bool,
    /// The addresses typed for an invitation, and the role they get (an index of [`ROLES`]).
    emails: String,
    role: usize,
}

/// What a click asked for, done after the frame is drawn.
enum Act {
    Fetch,
    Copy { app_link: bool },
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

/// The panel for the open file of the account.
pub fn account_ui(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    let Some(file) = app.session.live().account.clone() else { return };
    let ctx = ui.ctx().clone();
    let mut st = std::mem::take(&mut app.ui.live.access);
    let mut acts: Vec<Act> = Vec::new();
    if st.requested.as_deref() != Some(file.as_str()) {
        st.requested = Some(file.clone());
        acts.push(Act::Fetch);
    }
    let selected = app.session.selection().len();
    let on_branch = app.session.ds().ok().is_some_and(|d| d.branch_of.is_some());
    let inviting = app.session.waiting_for(INVITE);
    let list = st.list.clone().filter(|_| st.list_file == file);

    // The link to the place.
    ui.label(egui::RichText::new(tr("Link to this place")).font(semibold(12.0)));
    let places = [tr("File"), tr("Selection"), tr("View")];
    if let Some(i) = widgets::segmented_text(ui, &places, st.target) {
        st.target = i;
    }
    if on_branch {
        widgets::label(ui, tr("It opens this branch, not the main file."), t.text_secondary);
    }
    let nothing = TARGETS[st.target.min(2)] == "selection" && selected == 0;
    if nothing {
        widgets::label(ui, tr("Select layers to link to them."), t.text_secondary);
    }
    if widgets::checkbox(ui, st.dev, tr("For developers: opens the Inspect tab")) {
        st.dev = !st.dev;
    }
    ui.horizontal(|ui| {
        if widgets::button(ui, tr("Copy link"), true, !nothing).on_hover_text(tr("A link that opens in the browser")).clicked() {
            acts.push(Act::Copy { app_link: false });
        }
        if widgets::button(ui, tr("Copy app link"), false, !nothing).on_hover_text(tr("A link that opens in the Reißbrett app")).clicked() {
            acts.push(Act::Copy { app_link: true });
        }
    });
    widgets::label(
        ui,
        tr("The link holds no password. Whoever opens it signs in, and only an account this file is shared with gets in."),
        t.text_secondary,
    );
    widgets::separator(ui);

    // Who has access.
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr("Who has access")).font(semibold(12.0)));
        if ui.add(egui::Link::new(egui::RichText::new(tr("Refresh")).font(regular(11.0)))).clicked() {
            st.requested = None;
        }
    });
    let Some(list) = list else {
        let waiting = app.session.waiting_for(LIST);
        widgets::label(ui, if waiting { tr("Asking the server…") } else { tr("The list of people couldn't be read.") }, t.text_secondary);
        app.ui.live.access = st;
        run(app, &ctx, &file, acts);
        return;
    };
    let can_manage = list["canManage"].as_bool().unwrap_or(false);
    egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
        people(ui, t, &list, can_manage, &mut acts);
        if can_manage {
            invitations(ui, t, &list, &mut acts);
        }
    });

    // Invite.
    if can_manage {
        widgets::separator(ui);
        ui.label(egui::RichText::new(tr("Invite by email")).font(semibold(12.0)));
        let typed = split_emails(&st.emails);
        let wrong = typed.iter().find(|e| !valid_email(e)).cloned();
        let mut enter = false;
        ui.horizontal(|ui| {
            let id = egui::Id::new(("share_invite_emails", &file));
            let resp = widgets::text_input(ui, id, &mut st.emails, 236.0, tr("name@example.com, …"));
            a11y::text(&resp, tr("Email addresses to invite"), &st.emails);
            enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        let roles: Vec<&str> = ROLES.iter().map(|r| role_name(r)).collect();
        if let Some(i) = widgets::segmented_text(ui, &roles, st.role.min(2)) {
            st.role = i;
        }
        let ready = !typed.is_empty() && wrong.is_none() && !inviting;
        if let Some(w) = &wrong {
            widgets::label(ui, &trf("{email} isn't an email address", &[("email", w)]), t.danger);
        }
        let go = widgets::button(ui, tr("Invite"), true, ready).clicked() || (enter && ready);
        if go {
            acts.push(Act::Invite { emails: typed, role: ROLES[st.role.min(2)].to_string() });
        }
        // The server sends no email: say so where an invitation is made.
        widgets::label(
            ui,
            tr(
                "This server sends no email. A person you invite finds the file when they sign in with that address: tell them yourself, for example with the link above.",
            ),
            t.text_secondary,
        );
    }
    app.ui.live.access = st;
    run(app, &ctx, &file, acts);
}

/// The owner and the people who were given a role.
fn people(ui: &mut Ui, t: &Tokens, list: &Value, can_manage: bool, acts: &mut Vec<Act>) {
    for p in list["people"].as_array().into_iter().flatten() {
        let (account, name, role) =
            (p["account"].as_str().unwrap_or_default(), p["name"].as_str().unwrap_or_default(), p["role"].as_str().unwrap_or("view"));
        let you = p["you"].as_bool().unwrap_or(false);
        let shown = if you { trf("{name} (you)", &[("name", &name)]) } else { name.to_string() };
        ui.label(egui::RichText::new(shown).font(regular(11.0)).color(t.text));
        if let Some(email) = p["email"].as_str().filter(|e| !e.is_empty()) {
            widgets::label(ui, email, t.text_secondary);
        }
        if role == "owner" {
            widgets::label(ui, tr("Owner"), t.text_secondary);
        } else if can_manage {
            let roles: Vec<&str> = ROLES.iter().map(|r| role_name(r)).collect();
            let at = ROLES.iter().position(|r| *r == role).unwrap_or(2);
            if let Some(i) = widgets::segmented_text(ui, &roles, at).filter(|i| *i != at) {
                acts.push(Act::SetRole(json!({"account": account, "role": ROLES[i]})));
            }
            let label = if you { tr("Leave") } else { tr("Remove") };
            let resp = widgets::button(ui, label, false, true);
            a11y::button(&resp, &trf("{action} {name}", &[("action", &label), ("name", &name)]));
            if resp.clicked() {
                acts.push(Act::Remove(account.to_string()));
            }
        } else {
            widgets::label(ui, role_name(role), t.text_secondary);
            if you {
                let resp = widgets::button(ui, tr("Leave"), false, true);
                a11y::button(&resp, &trf("{action} {name}", &[("action", &tr("Leave")), ("name", &name)]));
                if resp.clicked() {
                    acts.push(Act::Remove(account.to_string()));
                }
            }
        }
        ui.add_space(4.0);
    }
}

/// The invitations that wait for an address.
fn invitations(ui: &mut Ui, t: &Tokens, list: &Value, acts: &mut Vec<Act>) {
    let waiting = list["invitations"].as_array().map(Vec::as_slice).unwrap_or_default();
    if waiting.is_empty() {
        return;
    }
    ui.label(egui::RichText::new(tr("Invited")).font(semibold(12.0)));
    for i in waiting {
        let (id, email, role) = (i["id"].as_str().unwrap_or_default(), i["email"].as_str().unwrap_or_default(), i["role"].as_str().unwrap_or("view"));
        ui.label(egui::RichText::new(email).font(regular(11.0)).color(t.text));
        let expired = i["state"] == "expired";
        let (state, color) = if expired {
            (tr("The invitation expired. Send it again to renew it."), t.danger)
        } else {
            (tr("Waiting: no email was sent; they see the file when they sign in with this address."), t.text_secondary)
        };
        widgets::label(ui, state, color);
        let roles: Vec<&str> = ROLES.iter().map(|r| role_name(r)).collect();
        let at = ROLES.iter().position(|r| *r == role).unwrap_or(2);
        if let Some(n) = widgets::segmented_text(ui, &roles, at).filter(|n| *n != at) {
            acts.push(Act::SetRole(json!({"invitation": id, "role": ROLES[n]})));
        }
        ui.horizontal(|ui| {
            let resend = widgets::button(ui, tr("Send again"), false, true);
            a11y::button(&resend, &trf("{action} {email}", &[("action", &tr("Send again")), ("email", &email)]));
            if resend.clicked() {
                acts.push(Act::Resend(id.to_string()));
            }
            let revoke = widgets::button(ui, tr("Revoke"), false, true);
            a11y::button(&revoke, &trf("{action} {email}", &[("action", &tr("Revoke")), ("email", &email)]));
            if revoke.clicked() {
                acts.push(Act::Revoke(id.to_string()));
            }
        });
        ui.add_space(4.0);
    }
}

/// After a change: ask the server for the list again.
fn again() -> Done {
    Box::new(|app: &mut FigApp, _: &egui::Context, _: Value| app.ui.live.access.requested = None)
}

/// Do what the frame asked for.
fn run(app: &mut FigApp, ctx: &egui::Context, file: &str, acts: Vec<Act>) {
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
                if let Some(made) = app.run("link.make", json!({"target": target, "dev": dev})) {
                    let key = if app_link { "deepLink" } else { "link" };
                    if let Some(link) = made[key].as_str() {
                        app.clipboard_set_text(link);
                        app.toast(if app_link {
                            tr("Link copied: it opens the file in Reißbrett")
                        } else {
                            tr("Link copied: it opens the file in the browser")
                        });
                    }
                }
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
                    app.ui.live.access.requested = None;
                    app.toast(tr("Invitation renewed. No email is sent."));
                }),
            ),
            Act::Invite { emails, role } => app.run_background(
                ctx,
                INVITE,
                json!({"id": file, "emails": emails, "role": role}),
                Box::new(|app: &mut FigApp, _: &egui::Context, v: Value| {
                    app.ui.live.access.requested = None;
                    let failed: Vec<&Value> = v["failed"].as_array().into_iter().flatten().collect();
                    // What could not be invited stays in the field, to be fixed.
                    app.ui.live.access.emails = failed.iter().filter_map(|f| f["email"].as_str()).collect::<Vec<_>>().join(", ");
                    match failed.first() {
                        None => app.toast(tr("Invitations saved. No email is sent: the people see the file when they sign in with that address.")),
                        Some(f) => {
                            let why = f["reason"].as_str().unwrap_or_default().to_string();
                            app.toast(trf("Some addresses couldn't be invited: {why}", &[("why", &why)]));
                        }
                    }
                }),
            ),
        }
    }
}
