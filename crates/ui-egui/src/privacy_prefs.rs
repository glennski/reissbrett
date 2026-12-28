//! Preferences ▸ Privacy (RSB-131): every way the app can reach a server outside this computer, when
//! it does, what it sends, and the switches that take the permission back.
//!
//! The window states what is there, in plain words, and offers a switch only where the app has a
//! setting to switch: the icon libraries (allowed by a click, never by a command, and taken back
//! here), online sharing (the server address in Preferences, empty is off). Font downloads are
//! allowed per file and source ([`reissbrett_engine::fonts::consent`]): their permissions are listed
//! here and revoked one by one. It does not invent switches: the account, team libraries and the AI agent have their own places to
//! connect and disconnect, which it names.

use egui::Ui;

use crate::FigApp;
use crate::a11y;
use crate::i18n::{tr, trf};
use crate::theme::Tokens;
use crate::widgets;
use reissbrett_engine::fonts;
#[cfg(not(target_arch = "wasm32"))]
use reissbrett_engine::icons;

/// The browser build has no icon libraries and no AI agent.
const WEB: bool = cfg!(target_arch = "wasm32");

/// The places the app can reach out to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Share ▸ Online, and joining a shared file: the server of Preferences.
    Sharing,
    /// Preferences ▸ Server account.
    Account,
    /// A library published on a server, added by its link.
    TeamLibraries,
    /// The font store (desktop) or the font hosts (browser).
    Fonts,
    /// The npm registry (desktop only).
    Icons,
    /// The provider of the Agent tab (desktop only).
    Agent,
}

impl Kind {
    /// Every kind this build has, in the order the section lists them.
    pub(crate) fn all() -> Vec<Kind> {
        let mut all = vec![Kind::Sharing, Kind::Account, Kind::TeamLibraries, Kind::Fonts];
        if !WEB {
            all.extend([Kind::Icons, Kind::Agent]);
        }
        all
    }

    /// The name the list gives it.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Kind::Sharing => tr("Online sharing"),
            Kind::Account => tr("Server account"),
            Kind::TeamLibraries => tr("Team libraries"),
            Kind::Fonts => tr("Font downloads"),
            Kind::Icons => tr("Icon libraries"),
            Kind::Agent => tr("AI agent"),
        }
    }

    /// When the app contacts it.
    fn when(self) -> &'static str {
        match self {
            Kind::Sharing => tr("Only when you share a file online or join one. Nothing is sent at start-up."),
            Kind::Account => tr("Only after you sign in. While you are signed in, the app uses that server for the account's files."),
            Kind::TeamLibraries => tr("Only when you add a library by its link or check libraries for updates."),
            Kind::Fonts => tr("Only when you download a font, after you allowed it for that file. Nothing is requested at start-up."),
            Kind::Icons => tr("Only when you download or update a library, after you allowed it. A library you have works offline."),
            Kind::Agent => {
                tr("Only when you send a message in the Agent tab. A command-line agent runs as its own program with its own connections.")
            }
        }
    }

    /// What it sends.
    fn sends(self) -> &'static str {
        match self {
            Kind::Sharing => tr("The file's content and your name. It is not end-to-end encrypted: whoever runs the server can read it."),
            Kind::Account => tr("Your sign-in and the files you open or save through the account."),
            Kind::TeamLibraries => tr("A request for the library. The server sees your internet address."),
            Kind::Fonts => tr("The font file you ask for. The hosts see your internet address."),
            Kind::Icons => tr("The package you ask for. The host sees your internet address."),
            Kind::Agent => {
                tr("Your messages and what the agent reads of your file, to the provider you chose. Your API key stays in this app's settings.")
            }
        }
    }
}

/// The host part of `url` (`wss://collab.example.com:8080/x` is `collab.example.com:8080`).
pub(crate) fn host_of(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default().to_string()
}

/// Where the app would go for `kind` now: the hosts, or why there are none.
pub(crate) fn hosts(app: &FigApp, kind: Kind) -> String {
    match kind {
        Kind::Sharing => host_of(&app.session.prefs.publish_server),
        Kind::Account => app.session.live.server_account.info.as_ref().map(|i| host_of(&i.server)).unwrap_or_default(),
        Kind::TeamLibraries => tr("the server named in the library's link").to_string(),
        Kind::Fonts => fonts::web::FONT_HOSTS.map(host_of).join(", "),
        Kind::Icons => "registry.npmjs.org".to_string(),
        Kind::Agent => agent_host(app),
    }
}

/// The provider's host when one is connected, else empty.
#[cfg(not(target_arch = "wasm32"))]
fn agent_host(app: &FigApp) -> String {
    app.chat.agents.active().filter(|p| p.ready() && !p.kind.is_cli()).map(|p| host_of(&p.base_url)).unwrap_or_default()
}

/// The browser build has no AI agent.
#[cfg(target_arch = "wasm32")]
fn agent_host(_: &FigApp) -> String {
    String::new()
}

/// Whether the permission for `kind` is on, for the kinds that have a switch.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn allowed(kind: Kind) -> Option<bool> {
    (kind == Kind::Icons).then(icons::downloads_allowed)
}

/// The browser build has no switch.
#[cfg(target_arch = "wasm32")]
pub(crate) fn allowed(_: Kind) -> Option<bool> {
    None
}

/// The state line under a kind's name: what is on now.
pub(crate) fn state(app: &FigApp, kind: Kind) -> String {
    let host = hosts(app, kind);
    match kind {
        Kind::Sharing if host.is_empty() => tr("Off: the server address is empty, so files are shared on the local network only.").to_string(),
        Kind::Sharing => trf("On, once you share: files go to {host}. Empty the server address to switch it off.", &[("host", &host)]),
        Kind::Account if host.is_empty() => tr("Off: you are not signed in. Nothing is sent.").to_string(),
        Kind::Account => trf("Signed in: the app uses {host}. Disconnect in the Server account section to stop.", &[("host", &host)]),
        Kind::TeamLibraries => tr("Nothing is asked until you add or check a library.").to_string(),
        Kind::Fonts => match app.session.font_consents().count() {
            0 => trf("Off: nothing is downloaded from {host} until you allow it.", &[("host", &host)]),
            n => trf("On for the files you allowed: {n}. Only they download from {host}.", &[("n", &n), ("host", &host)]),
        },
        Kind::Icons => switch_state(kind, &host),
        Kind::Agent => agent_state(app, &host),
    }
}

/// The state of a kind with a switch.
fn switch_state(kind: Kind, host: &str) -> String {
    if allowed(kind).unwrap_or(false) {
        trf("On: it asks {host} when you download. Switch it off to stop; what you have stays.", &[("host", &host)])
    } else {
        trf("Off: nothing is downloaded from {host} until you allow it.", &[("host", &host)])
    }
}

/// The state of the AI agent: the provider connected in the Agent tab, if the app knows one.
#[cfg(not(target_arch = "wasm32"))]
fn agent_state(app: &FigApp, host: &str) -> String {
    match app.chat.agents.active().filter(|p| p.ready()) {
        Some(p) if p.kind.is_cli() => trf("{name} runs on this computer as its own program.", &[("name", &p.name)]),
        Some(p) => trf("Connected to {name} ({host}). Disconnect it in the Agent tab to stop.", &[("name", &p.name), ("host", &host)]),
        None => tr("No provider is connected, so nothing is sent. You connect one in the Agent tab.").to_string(),
    }
}

/// The browser build has no AI agent: nothing is sent.
#[cfg(target_arch = "wasm32")]
fn agent_state(_: &FigApp, _: &str) -> String {
    tr("No provider is connected, so nothing is sent. You connect one in the Agent tab.").to_string()
}

/// Turn the icon libraries' permission on or off, from the user's own click. Only the app's
/// interface calls this: no command can allow a download, so an agent cannot.
#[cfg(not(target_arch = "wasm32"))]
fn switch(app: &mut FigApp, on: bool) {
    let result = if on { icons::allow_downloads() } else { icons::disallow_downloads() };
    match result {
        // The toast is read out too.
        Ok(()) if on => app.toast(tr("Icon library downloads are allowed").to_string()),
        Ok(()) => app.toast(tr("Icon library downloads are off").to_string()),
        Err(e) => app.show_error(e),
    }
}

/// The browser build has no switch ([`allowed`]).
#[cfg(target_arch = "wasm32")]
fn switch(_: &mut FigApp, _: bool) {}

/// The section, drawn inside Preferences.
pub fn section(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(8.0);
    ui.label(tr("Privacy"));
    let intro = tr(
        "Reißbrett has no telemetry and contacts no server until you ask it to. These are all the places it can reach, and what you can switch off.",
    );
    ui.add(egui::Label::new(egui::RichText::new(intro).font(crate::theme::regular(11.0)).color(t.text_secondary)).wrap());
    for kind in Kind::all() {
        ui.add_space(4.0);
        row(app, ui, kind);
    }
    ui.add_space(4.0);
    details(app, ui);
}

/// One kind: its name, its state line (a live region) and its switch.
fn row(app: &mut FigApp, ui: &mut Ui, kind: Kind) {
    let t = Tokens::get(ui.ctx());
    ui.label(kind.title());
    if let Some(on) = allowed(kind)
        && widgets::checkbox(ui, on, tr("Allow icon library downloads"))
    {
        switch(app, !on);
    }
    let line = state(app, kind);
    let resp = ui.add(egui::Label::new(egui::RichText::new(&line).font(crate::theme::regular(11.0)).color(t.text_secondary)).wrap());
    a11y::live_status(&resp, &line);
    if kind == Kind::Fonts {
        permissions(app, ui);
    }
}

/// The files font downloads were allowed for, each with a Revoke button (`font.revokeConsent`).
fn permissions(app: &mut FigApp, ui: &mut Ui) {
    let consents: Vec<(String, String, String)> =
        app.session.font_consents().map(|c| (c.document.clone(), c.name.clone(), c.provider.clone())).collect();
    if consents.is_empty() {
        return;
    }
    let id = egui::Id::unique("font_permissions");
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if widgets::disclosure(ui, tr("Manage permissions"), open) {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if !open {
        return;
    }
    let t = Tokens::get(ui.ctx());
    for (document, name, provider) in consents {
        ui.horizontal(|ui| {
            let source = fonts::consent::source_name(&provider);
            let what = trf("{name} · {source}", &[("name", &name), ("source", &source)]);
            ui.label(egui::RichText::new(&what).font(crate::theme::regular(11.0)).color(t.text_secondary)).on_hover_text(&document);
            let revoke = widgets::button(ui, tr("Revoke"), false, true);
            a11y::named_button(&revoke, &trf("Revoke: {what}", &[("what", &what)]));
            if revoke.clicked() {
                app.run("font.revokeConsent", serde_json::json!({"document": document, "provider": provider}));
            }
        });
    }
}

/// The fold that shows when each one is contacted, what it sends and where to.
fn details(app: &mut FigApp, ui: &mut Ui) {
    let id = egui::Id::unique("privacy_details");
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if widgets::disclosure(ui, tr("When it is contacted and what is sent"), open) {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if !open {
        return;
    }
    let t = Tokens::get(ui.ctx());
    for kind in Kind::all() {
        ui.add_space(4.0);
        ui.label(kind.title());
        let host = hosts(app, kind);
        let lines = [
            (!host.is_empty()).then(|| trf("Where: {host}", &[("host", &host)])),
            Some(trf("When: {when}", &[("when", &kind.when())])),
            Some(trf("Sent: {sends}", &[("sends", &kind.sends())])),
        ];
        for line in lines.into_iter().flatten() {
            ui.add(egui::Label::new(egui::RichText::new(line).font(crate::theme::regular(11.0)).color(t.text_secondary)).wrap());
        }
    }
}
