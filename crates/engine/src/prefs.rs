use super::{Arc, BTreeMap, Deserialize, Document, NodeId, Serialize, Value, cmd, live, online, plugins};

/// The smallest and largest interface size, relative to the system's display scale (1.0 is the
/// system's own size).
pub const UI_SCALE_MIN: f64 = 0.75;

pub const UI_SCALE_MAX: f64 = 3.0;

/// `scale` kept between [`UI_SCALE_MIN`] and [`UI_SCALE_MAX`]; not a finite number: `None`.
/// The interface sizes Preferences offers, relative to the system's scale (the keys step through
/// them; `pref.uiScale` takes any size up to [`UI_SCALE_MAX`]).
pub const UI_SCALE_SIZES: [f64; 8] = [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// The shortest and longest cap for building up one screen of an agent's work (seconds).
pub const MIN_AGENT_PREVIEW_SECONDS: u32 = 5;
pub const MAX_AGENT_PREVIEW_SECONDS: u32 = 600;

pub fn clamp_ui_scale(scale: f64) -> Option<f64> {
    scale.is_finite().then(|| scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX))
}

/// Reads the saved interface size. Anything but a number reads as 1 (the system's size) and a
/// number out of range is clamped, so a settings file edited by hand never costs the other
/// preferences.
fn read_ui_scale<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<f64, D::Error> {
    Ok(Value::deserialize(d)?.as_f64().and_then(clamp_ui_scale).unwrap_or(1.0))
}

/// App-wide preferences that commands read (nudge amounts, behaviours).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub nudge_small: f64,
    pub nudge_big: f64,
    pub keep_tool: bool,
    pub rename_duplicates: bool,
    pub highlight_on_hover: bool,
    pub number_keys_opacity: bool,
    pub show_dimensions: bool,
    /// A mouse wheel zooms the canvas about the pointer, and Cmd/Ctrl+wheel scrolls it (off: the
    /// other way round). Trackpads are unchanged.
    pub scroll_wheel_zoom: bool,
    /// Wheel zoom goes the other way: Cmd/Ctrl+wheel (and a plain mouse wheel with Scroll wheel
    /// zoom on) zooms out where it would zoom in. A trackpad pinch is unchanged.
    pub invert_zoom: bool,
    /// The scroll wheel over the number field that has the keyboard steps it as the arrow keys do
    /// (Shift: the big step). Off: the wheel only scrolls the panels.
    pub wheel_steps_fields: bool,
    /// "system" by default; an explicit "light" or "dark" choice stays saved.
    pub theme: String,
    /// The widths of the main window's left and right panels (the interface keeps them within its
    /// limits; other windows have their own while they are open).
    pub panel_widths: (f32, f32),
    /// The main window's side panels, closed by their toggles (Layers and the inspector).
    pub left_collapsed: bool,
    pub right_collapsed: bool,
    /// The height asked for the main window's pages list, dragged at its lower edge (`None`: a
    /// share of the panel; the interface keeps it within its limits).
    pub pages_height: Option<f32>,
    /// The interface language: a language code ("en", "es", "pt-BR") or "system" (the OS or browser
    /// language). Languages without a catalog show English.
    pub language: String,
    /// The name comments are signed with (and whose comments count as yours).
    pub user_name: String,
    /// Reduce motion: the interface's own animations are off (the system's setting turns them off
    /// too). Prototype transitions still play.
    pub reduce_motion: bool,
    /// The navigation bar at the window's edge (Main menu, File, Assets, Variables) hides: the
    /// canvas takes its width, and it shows over the layers panel while the pointer is at that edge.
    pub nav_bar_auto_hide: bool,
    /// How large the whole interface is drawn, relative to the system's display scale: 1.0 is the
    /// system's own size, 1.25 a quarter larger (kept between [`UI_SCALE_MIN`] and
    /// [`UI_SCALE_MAX`]). The canvas zoom is separate.
    #[serde(deserialize_with = "read_ui_scale")]
    pub ui_scale: f64,
    /// The desktop's first start hasn't been answered yet: the home screen offers a server to sign
    /// in to, until someone signs in or continues without (`account.setup`). Off for profiles that
    /// existed before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub server_setup_pending: bool,
    /// Files that have a path are saved by themselves a few seconds after they change (the app's
    /// timer; off: only File ▸ Save writes them).
    pub auto_save: bool,
    /// The desktop app starts on the Home screen instead of reopening the files open when it last
    /// quit.
    pub start_on_home: bool,
    /// `figcraft://` invite links open this app (`collab.registerLinks`); `None`: on for installed
    /// builds, off for development builds.
    pub invite_links: Option<bool>,
    /// Installed plugins (Plugins menu), in menu order.
    #[serde(serialize_with = "plugins::persisted")]
    pub plugins: Vec<plugins::InstalledPlugin>,
    /// Plugins' own settings (`setting_set`), by plugin id, then key: JSON values, capped per
    /// plugin.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_settings: BTreeMap<String, BTreeMap<String, Value>>,
    /// The origins the user allowed each plugin to send requests to, by plugin id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_origins: BTreeMap<String, std::collections::BTreeSet<String>>,
    /// The plugin directory browsed last (`ws://host:port/`, never with a key).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_directory: Option<String>,
    /// The server files are shared through online (Share ▸ Online, join codes; Publish to server
    /// suggests it too): `wss://host/`, never with a key. [`live::DEFAULT_SERVER`] unless the user
    /// chose another; empty: online sharing is off (saved as empty, so it stays off).
    pub publish_server: String,
    /// Recently opened or saved files, newest first (File ▸ Open recent; at most
    /// [`cmd::file::MAX_RECENT`]).
    pub recent_files: Vec<String>,
    /// The app's folders for files on this computer (`folders.*`): which path is in which. Nothing
    /// on disk is moved.
    #[serde(skip_serializing_if = "reissbrett_collab::folders::Folders::is_unused", deserialize_with = "crate::folders::read")]
    pub local_folders: reissbrett_collab::folders::Folders,
    /// The files open when the desktop app last quit, in tab order: the next start opens them again
    /// ([`Session::reopen_files`](crate::Session::reopen_files)).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open_files: Vec<String>,
    /// Which of [`open_files`](Self::open_files) was in front.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front_file: Option<String>,
    /// Where each file was left when its tab closed or the app quit, the most recently left first,
    /// at most [`MAX_FILE_VIEWS`](crate::MAX_FILE_VIEWS): opening it again shows that page at that
    /// view ([`Session::remember_views`](crate::Session::remember_views)).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_views: Vec<crate::FileView>,
    /// The files you put on a server without its key, with their owner tokens (passwords: see
    /// [`online`]), most recently opened first, at most [`online::MAX_ONLINE_FILES`].
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "online::read")]
    pub online_files: Vec<online::OnlineFile>,
    /// The documents you allowed downloading fonts for ([`crate::fonts::consent`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub font_consents: Vec<crate::fonts::consent::FontConsent>,
    /// The Getting started tips on the home screen were closed (Help ▸ Getting started shows them
    /// again).
    pub getting_started_dismissed: bool,
    /// A prototype's Open link — to a website or to the mail app — that the viewer's own click,
    /// press, drag or key fired opens without first telling them that it leaves the prototype
    /// (the notice's "Don't show this again"; `proto.linkNotice` shows it again). A link a delay
    /// or the pointer passing over a layer fired still shows the notice (#1096).
    pub link_notice_skipped: bool,
    /// How each home screen section shows its files, by section id (`"recents"`): `"grid"` (cards
    /// with the picture each file carries) or `"list"` (a table). Missing: the grid.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub home_views: BTreeMap<String, String>,
    /// What the home screen's recent files are ordered by: `"modified"`, `"name"` or `"created"`.
    pub home_sort: String,
    /// Which way: `"desc"` (newest first, Z to A) or `"asc"`.
    pub home_order: String,
    /// The colour picker's contrast row judges at AAA instead of AA.
    pub contrast_aaa: bool,
    /// The View menu's toggles turned on or off (rulers, pixel grid, snapping…), by command id:
    /// files opened or made later start with them. Missing: the toggle's default.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub view: BTreeMap<String, bool>,
    /// Design review ignores, by document path: whole rule ids and `rule@layer` entries.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub design_review_ignored: BTreeMap<String, Vec<String>>,
    /// The board canvas's background grid (`board.grid`).
    #[serde(deserialize_with = "crate::board_grid::read")]
    pub board_grid: crate::board_grid::BoardGrid,
    /// A dotted grid shows on the design canvas behind the page's layers (`pref.canvasDots`), as a
    /// view setting of this app: it is not part of the file and not in exports or covers. On by
    /// default, also for settings saved before it existed. Boards have their own (`board.grid`).
    pub canvas_dots: bool,
    /// The dots near the pointer light up while it moves over the canvas (`pref.dotHighlight`;
    /// off with reduced motion). On by default, also for settings saved before it existed.
    pub dot_highlight: bool,
    /// While an attached AI agent changes the file, the canvas shows the change only after the
    /// agent's cursor has arrived and drawn the area in its colour (`pref.agentPreview`; needs
    /// `view.agentCursors`, and is off with reduced motion). A view setting of this app: the file,
    /// the agent's results, saving and exports always have the change at once. On by default, also
    /// for settings saved before it existed.
    pub agent_preview: bool,
    /// The longest one screen (a top-level layer) of an agent's work takes to build up on the
    /// canvas, in seconds (`pref.agentPreviewSeconds`; [`MIN_AGENT_PREVIEW_SECONDS`] to
    /// [`MAX_AGENT_PREVIEW_SECONDS`]). A build with many elements is sped up to stay within it.
    pub agent_preview_seconds: u32,
    /// Recently run actions (the Actions palette's Recents), newest first, at most
    /// [`MAX_RECENT_ACTIONS`]. Entries are `command:<id>`, `plugin:<plugin>/<command>` or
    /// `widget:<plugin>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_actions: Vec<String>,
    /// The team libraries you added (`library.add`) or checked (`library.check`), as hashes of
    /// their links (which carry tokens), newest first, at most
    /// [`MAX_TEAM_LIBRARIES`](crate::library_server::MAX_TEAM_LIBRARIES): only these are checked
    /// for updates by themselves. A file naming another one doesn't contact its server (#1097).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_libraries: Vec<String>,
    /// The user's own keys, by command id (`pref.shortcut`): each list replaces the command's
    /// default keys on every platform (`[]`: no shortcut). [`crate::keymap::set_custom`] puts them
    /// in force.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::keymap::read_custom")]
    pub shortcuts: BTreeMap<String, Vec<String>>,
}

/// Recently run actions kept for the Actions palette (newest first).
pub const MAX_RECENT_ACTIONS: usize = 5;

impl Default for Prefs {
    fn default() -> Self {
        Self {
            nudge_small: 1.0,
            nudge_big: 10.0,
            keep_tool: false,
            rename_duplicates: false,
            highlight_on_hover: true,
            number_keys_opacity: true,
            show_dimensions: true,
            scroll_wheel_zoom: false,
            invert_zoom: false,
            wheel_steps_fields: false,
            theme: "system".into(),
            panel_widths: (240.0, 240.0),
            left_collapsed: false,
            right_collapsed: false,
            pages_height: None,
            language: "system".into(),
            user_name: cmd::comment::DEFAULT_AUTHOR.into(),
            reduce_motion: false,
            nav_bar_auto_hide: false,
            ui_scale: 1.0,
            auto_save: false,
            start_on_home: false,
            server_setup_pending: false,
            invite_links: None,
            plugins: Vec::new(),
            plugin_settings: BTreeMap::new(),
            plugin_origins: BTreeMap::new(),
            plugin_directory: None,
            publish_server: live::DEFAULT_SERVER.into(),
            recent_files: Vec::new(),
            local_folders: Default::default(),
            open_files: Vec::new(),
            front_file: None,
            file_views: Vec::new(),
            online_files: Vec::new(),
            font_consents: Vec::new(),
            getting_started_dismissed: false,
            link_notice_skipped: false,
            home_views: BTreeMap::new(),
            home_sort: "modified".into(),
            home_order: "desc".into(),
            contrast_aaa: false,
            view: BTreeMap::new(),
            design_review_ignored: BTreeMap::new(),
            board_grid: Default::default(),
            canvas_dots: true,
            dot_highlight: true,
            agent_preview: true,
            agent_preview_seconds: crate::agent_preview::SCREEN_CAP as u32,
            recent_actions: Vec::new(),
            team_libraries: Vec::new(),
            shortcuts: BTreeMap::new(),
        }
    }
}

/// A request from a command to the UI (open a dialog or panel, show a message). Programmatic
/// callers ignore them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UiRequest {
    pub kind: String,
    pub data: Value,
}

/// What Edit ▸ Set default properties keeps: the properties new layers drawn with the tools take,
/// as Copy properties copies them (fills, strokes and their settings, effects, opacity, blend,
/// corners; for text also the font, size, line height and letter spacing). One set for shapes
/// (rectangles, ellipses, polygons and stars), set from any layer but text, and one for text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DefaultProps {
    /// For new rectangles, ellipses, polygons and stars.
    pub shape: Option<Value>,
    /// For new text.
    pub text: Option<Value>,
}

/// Clipboard contents (internal; the UI mirrors to the system clipboard).
#[derive(Clone, Debug, Default)]
pub struct Clipboard {
    /// Copied subtrees: (root, nodes) in z-order.
    pub nodes: Vec<(NodeId, Vec<reissbrett_doc::Node>)>,
    pub images: std::collections::BTreeMap<String, reissbrett_doc::ImageData>,
    /// Copied properties (Copy properties / Paste properties).
    pub props: Option<Value>,
    /// The file the copied properties came from: their style and variable ids name its styles and
    /// variables, and in another file the same ids can name unrelated ones.
    pub props_source_doc: u64,
    /// A copied fill or stroke row (`fill.copy`, `stroke.copy`): whether it's a fill, and the paint.
    pub paint: Option<(bool, reissbrett_color::Paint)>,
    /// The stroke settings (`weight`, alignment, sides…) copied with a stroke's paint.
    pub stroke: Option<reissbrett_doc::StrokeProps>,
    /// The image data the copied paint names, carried so a paste into another file has it.
    pub paint_images: std::collections::BTreeMap<String, reissbrett_doc::ImageData>,
    /// The file the copied paint came from: a pattern's node id only means anything there.
    pub paint_source_doc: u64,
    /// A copied effect row (`effect.copy`).
    pub effect: Option<reissbrett_doc::Effect>,
    /// The page-space bounds of the copied selection.
    pub bounds: Option<reissbrett_geom::Rect>,
    pub source_doc: u64,
    /// Copied component/set roots, excluding cuts and originals discarded by undo (ids are reused).
    pub copied_components: std::collections::BTreeSet<NodeId>,
    /// Monotonic generation of the copied layers (contents, images, bounds and source). A UI
    /// clipboard mirror records it, so a later programmatic copy that never touched the system
    /// clipboard is not mistaken for the user's own copy just because the text still matches.
    pub layers_generation: u64,
    /// The document copied from (pastes into other files follow its mains) and its file path.
    pub source: Option<Arc<Document>>,
    pub source_path: Option<String>,
}
