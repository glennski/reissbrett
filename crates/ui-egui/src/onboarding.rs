//! The desktop's first start (RSB-31 to 33): the home screen asks for a server and a sign-in, or
//! to continue without. Two steps (address; email and password), a waiting card and a failure card.
//! It stands where the home screen is while `account.setup` says the question is open; everything it
//! does is a command (`account.connect`, `account.disconnect`, `account.setup`), and the address and
//! email are the ones Preferences ▸ Server account shows.

use egui::{Align2, CornerRadius, Id, Key, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::FigApp;
use crate::a11y;
use crate::anim;
use crate::i18n::{tr, tr_noop, trf};
use crate::icons::Icon;
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

const CONNECT: &str = "account.connect";

/// The card's width, its inner margin and the height of its fields and buttons.
const CARD_W: f32 = 480.0;
const PAD: i8 = 28;
const ROW: f32 = 40.0;
/// The room the app's mark takes above the card.
const MARK_H: f32 = 66.0;

const NO_ADDRESS: &str = tr_noop("Enter the address of your server.");
const BAD_ADDRESS: &str = tr_noop("That isn't a server address. Enter something like reissbrett.example.com.");
const NO_LOGIN: &str = tr_noop("Enter your email and password.");
const WRONG_LOGIN: &str = tr_noop("The email or password is wrong. Check both and try again.");
const UNREACHABLE: &str = tr_noop("The server couldn't be reached. Check the address or your connection.");

/// Where the question stands. The address, email and password are in `ui.account`.
#[derive(Default)]
pub struct Setup {
    /// The address was taken: the second step, email and password.
    login: bool,
    /// What the field of the step shown says is wrong.
    error: Option<&'static str>,
    /// A sign-in was sent from here and its outcome isn't shown yet.
    sent: bool,
    /// Why the server couldn't be used: the failure card.
    failed: Option<String>,
    /// The password is shown as it is.
    reveal: bool,
    /// The step that was handed the keyboard.
    focused: Option<Step>,
    /// The card's height when last drawn, which centres it.
    height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Address,
    SignIn,
    SigningIn,
    Failed,
}

impl Step {
    fn id(self) -> &'static str {
        match self {
            Step::Address => "address",
            Step::SignIn => "signIn",
            Step::SigningIn => "signingIn",
            Step::Failed => "failed",
        }
    }
}

/// Whether the first-start question is open, so the home screen asks it.
pub fn pending(app: &FigApp) -> bool {
    app.session.prefs.server_setup_pending && app.session.live.server_account.info.is_none()
}

fn step(app: &FigApp) -> Step {
    match &app.ui.setup {
        _ if app.session.waiting_for(CONNECT) => Step::SigningIn,
        s if s.failed.is_some() => Step::Failed,
        s if s.login => Step::SignIn,
        _ => Step::Address,
    }
}

/// The host (and port) of the address typed, once it reads as one.
fn host(app: &mut FigApp) -> String {
    let origin = app.session.server_address(&app.ui.account.url).unwrap_or_default();
    origin.split_once("://").map_or(origin.as_str(), |(_, host)| host).to_string()
}

/// The sign-in sent from here has its answer and isn't connected: a refused login goes back to the
/// form (address and email kept, the password gone), anything else to the failure card.
fn settle(app: &mut FigApp) {
    if !app.ui.setup.sent || app.session.waiting_for(CONNECT) {
        return;
    }
    app.ui.setup.sent = false;
    let Some(why) = app.session.live.server_account.problem.clone().or_else(|| app.ui.last_error.clone()) else { return };
    if why.contains(reissbrett_engine::account::CHECK_CREDENTIALS) {
        app.ui.account.password.clear();
        app.ui.setup.error = Some(WRONG_LOGIN);
        app.ui.setup.focused = None;
    } else {
        // The password stays, in memory only, so trying again is one press.
        app.ui.setup.failed = Some(why);
    }
}

/// Check the address and go on to email and password.
fn next(app: &mut FigApp) {
    let url = app.ui.account.url.trim().to_string();
    let setup = &mut app.ui.setup;
    if url.is_empty() {
        setup.error = Some(NO_ADDRESS);
    } else if app.session.server_address(&url).is_err() {
        setup.error = Some(BAD_ADDRESS);
    } else {
        app.ui.account.url = url;
        setup.error = None;
        setup.login = true;
    }
    // A refused address keeps the keyboard in its field.
    setup.focused = None;
}

fn sign_in(app: &mut FigApp, ctx: &egui::Context) {
    if app.session.waiting_for(CONNECT) {
        return;
    }
    let email = app.ui.account.email.trim().to_string();
    app.ui.setup.failed = None;
    if email.is_empty() || app.ui.account.password.is_empty() {
        app.ui.setup.error = Some(NO_LOGIN);
        app.ui.setup.focused = None;
        return;
    }
    app.ui.setup.error = None;
    app.ui.setup.reveal = false;
    app.ui.setup.sent = true;
    app.ui.last_error = None;
    let params = json!({"url": app.ui.account.url, "email": email, "password": app.ui.account.password});
    let done: crate::Done = Box::new(|app, _, _| {
        app.ui.account.password.clear();
        app.ui.setup = Setup::default();
    });
    app.run_background(ctx, CONNECT, params, done);
}

/// Back to the address: it and the email stay, the password doesn't.
fn change_address(app: &mut FigApp) {
    app.ui.account.password.clear();
    app.ui.setup = Setup::default();
}

/// Continue without signing in, from any step. A sign-in under way is given up, so an answer that
/// comes late doesn't connect.
fn skip(app: &mut FigApp, ctx: &egui::Context) {
    if app.session.waiting_for(CONNECT) {
        app.cancel_background(CONNECT);
        app.run_background(ctx, "account.disconnect", json!({}), Box::new(|_, _, _| {}));
    }
    change_address(app);
    app.run("account.setup", json!({"pending": false}));
    app.ui.home_view.section = crate::home::Section::Recents;
}

pub fn show(app: &mut FigApp, ui: &mut Ui) {
    settle(app);
    let t = Tokens::get(ui.ctx());
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas)).show(ui, |ui| {
        let view = ui.max_rect().height();
        // A small window scrolls the page: both ways in stay reachable.
        egui::ScrollArea::vertical().id_salt("server_setup").auto_shrink([false, false]).show(ui, |ui| {
            let full = ui.available_width();
            mark(ui, &t, full);
            ui.add_space(((view - app.ui.setup.height) / 2.0 - MARK_H).max(8.0));
            let width = CARD_W.min(full - 32.0);
            let top = ui.cursor().min;
            let room = Rect::from_min_size(pos2(top.x + (full - width) / 2.0, top.y), vec2(width, f32::INFINITY));
            let drawn = ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                egui::Frame::NONE
                    .fill(t.glass_dialog)
                    .stroke(Stroke::new(1.0, t.edge))
                    .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                    .inner_margin(egui::Margin::same(PAD))
                    .show(ui, |ui| {
                        ui.set_width(width - 2.0 * f32::from(PAD) - 2.0);
                        ui.spacing_mut().item_spacing = vec2(0.0, 14.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        card(app, ui, &t);
                    });
            });
            let height = drawn.response.rect.height();
            if (height - app.ui.setup.height).abs() > 0.5 {
                app.ui.setup.height = height;
                ui.ctx().request_repaint();
            }
            ui.add_space(24.0);
        });
    });
}

fn mark(ui: &mut Ui, t: &Tokens, full: f32) {
    let (row, _) = ui.allocate_exact_size(vec2(full, MARK_H), Sense::hover());
    let x = if crate::i18n::right_to_left() { row.max.x - 164.0 } else { row.min.x + 32.0 };
    crate::theme::paint_app_icon(ui, Rect::from_min_size(pos2(x, row.min.y + 24.0), vec2(32.0, 32.0)));
    crate::theme::paint_wordmark(ui.painter(), pos2(x + 44.0, row.min.y + 40.0), 21.0, t);
}

fn card(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    let ctx = ui.ctx().clone();
    let now = step(app);
    let fresh = app.ui.setup.focused.replace(now) != Some(now);
    match now {
        Step::Address => address(app, ui, t, fresh),
        Step::SignIn => login(app, ui, t, fresh),
        Step::SigningIn => {
            title(ui, t, tr("Signing in…"));
            let server = host(app);
            crate::loading::busy_line(ui, &trf("Signing you in to {server}.", &[("server", &server)]));
        }
        Step::Failed => {
            title(ui, t, tr("Connection failed"));
            let why = app.ui.setup.failed.clone().unwrap_or_default();
            if reissbrett_engine::live::is_offline(&why) {
                error(ui, t, tr(UNREACHABLE));
            } else {
                error(ui, t, &why);
            }
            let again = action(ui, tr("Try again"), true);
            if fresh {
                again.request_focus();
            }
            if again.clicked() {
                sign_in(app, &ctx);
            }
            if action(ui, tr("Change server URL"), false).clicked() {
                change_address(app);
            }
        }
    }
    // On every step, waiting and failure too.
    if action(ui, tr("Continue without signing in"), false).clicked() {
        skip(app, &ctx);
    }
    if now == Step::Address {
        ui.label(RichText::new(tr("You can sign in later in Preferences.")).font(regular(12.0)).color(t.text_secondary));
    }
}

fn address(app: &mut FigApp, ui: &mut Ui, t: &Tokens, fresh: bool) {
    title(ui, t, tr("Connect to Reißbrett"));
    body(ui, t, tr("Sign in to your Reißbrett server so your files are synced on this device."));
    label(ui, t, tr("Server URL"));
    let resp = field(ui, Id::unique("setup_url"), tr("Server URL"), &mut app.ui.account.url, false, 0.0);
    if fresh {
        resp.request_focus();
    }
    if resp.changed() {
        app.ui.setup.error = None;
    }
    if let Some(why) = app.ui.setup.error {
        error(ui, t, tr(why));
    }
    let enter = entered(ui, &resp);
    if action(ui, tr("Next"), true).clicked() || enter {
        next(app);
    }
}

fn login(app: &mut FigApp, ui: &mut Ui, t: &Tokens, fresh: bool) {
    let ctx = ui.ctx().clone();
    if action(ui, tr("Change server URL"), false).clicked() {
        change_address(app);
    }
    title(ui, t, tr("Sign in to your server"));
    let server = host(app);
    body(ui, t, &server);
    if app.session.server_address(&app.ui.account.url).is_ok_and(|origin| origin.starts_with("http://")) {
        ui.label(RichText::new(tr(crate::server_account::PLAIN_HTTP)).font(regular(12.0)).color(t.warning));
    }
    label(ui, t, tr("Email"));
    let email = field(ui, Id::unique("setup_email"), tr("Email"), &mut app.ui.account.email, false, 0.0);
    label(ui, t, tr("Password"));
    let reveal = app.ui.setup.reveal;
    let password = field(ui, Id::unique("setup_password"), tr("Password"), &mut app.ui.account.password, !reveal, ROW);
    let end = Rect::from_min_max(pos2(password.rect.max.x, password.rect.min.y), pos2(password.rect.max.x + ROW, password.rect.max.y));
    let eye = Rect::from_center_size(end.center(), vec2(24.0, 24.0));
    let (icon, tip) = if reveal { (Icon::EyeOff, tr("Hide password")) } else { (Icon::Eye, tr("Show password")) };
    if widgets::icon_button_at(ui, Id::unique("setup_reveal"), eye, icon, tip) {
        app.ui.setup.reveal = !reveal;
    }
    if fresh {
        if app.ui.account.email.is_empty() { email.request_focus() } else { password.request_focus() }
    }
    if email.changed() || password.changed() {
        app.ui.setup.error = None;
    }
    if let Some(why) = app.ui.setup.error {
        error(ui, t, tr(why));
    }
    if entered(ui, &email) {
        password.request_focus();
    }
    let enter = entered(ui, &password);
    if action(ui, tr("Sign in"), true).clicked() || enter {
        sign_in(app, &ctx);
    }
}

/// Enter was pressed in this field (which gives up the keyboard for it).
fn entered(ui: &Ui, resp: &Response) -> bool {
    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn title(ui: &mut Ui, t: &Tokens, text: &str) {
    let resp = ui.label(RichText::new(text).font(semibold(24.0)).color(t.text));
    a11y::heading(&resp, text, 1);
}

fn body(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).font(regular(14.0)).color(t.text_secondary));
}

fn label(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).font(regular(13.0)).color(t.text_secondary));
}

/// What went wrong, in words, announced to screen readers.
fn error(ui: &mut Ui, t: &Tokens, text: &str) {
    let resp = ui.label(RichText::new(text).font(regular(13.0)).color(t.danger_text));
    a11y::live_status(&resp, text);
}

/// A full-width field, typed into in place. `trailing` is kept free at its end for a button; the
/// returned response's rectangle is the editor's, up to that room.
fn field(ui: &mut Ui, id: Id, name: &str, text: &mut String, secret: bool, trailing: f32) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let radius = CornerRadius::same(crate::theme::RADIUS_CONTROL);
    ui.painter().rect_filled(rect, radius, t.field);
    widgets::paint_field_edge(ui, rect, &t);
    let editor = Rect::from_min_max(rect.min, pos2(rect.max.x - trailing, rect.max.y));
    let mut resp = widgets::field_editor(ui, editor, id, text, "", secret);
    // Screen readers hear dots too while the password is hidden.
    let shown = if secret { "•".repeat(text.chars().count()) } else { text.clone() };
    a11y::text(&resp, name, &shown);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, t.focus), StrokeKind::Inside);
    }
    resp.rect = editor;
    resp
}

/// A full-width button.
fn action(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    a11y::button(&resp, text);
    let (rest, lit, ink) =
        if primary { (t.accent, t.accent_hover, t.accent_on) } else { (t.field, if t.dark { t.hover } else { t.pressed }, t.text) };
    let radius = crate::theme::RADIUS_CONTROL;
    ui.painter().rect_filled(rect, CornerRadius::same(radius), anim::mix(rest, lit, anim::hover(ui, &resp, true)));
    if !primary {
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
    }
    if anim::keyboard_focus(ui, &resp) {
        anim::focus_ring(ui.painter(), rect, radius, t.focus);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, widgets::elide_font(ui, text, rect.width() - 24.0, regular(13.0)), regular(13.0), ink);
    resp
}

/// The question for `ui.inspect`: the step and what it shows (never the password); null once it is
/// answered.
pub fn inspect(app: &FigApp) -> Value {
    if !pending(app) {
        return Value::Null;
    }
    let s = &app.ui.setup;
    let error = s.failed.clone().or_else(|| s.error.map(|e| tr(e).to_string()));
    json!({
        "step": step(app).id(),
        "url": app.ui.account.url,
        "email": app.ui.account.email,
        "passwordShown": s.reveal,
        "error": error,
    })
}
