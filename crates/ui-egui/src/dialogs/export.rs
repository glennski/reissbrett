use crate::dialogs::DialogExt;
use crate::i18n::tr_noop;
use crate::panels::quality_field::quality_field;

use super::{
    Align2, Context, CornerRadius, ExportFormat, ExportSetting, ExportSize, FigApp, Path, RichText, Sense, Stroke, Tokens, Value, export_files,
    export_jobs, export_layers, exportable_layers, json, regular, save_one, suggested_name, tr, trf, trn, vec2, window,
};

/// A `.fig` Save as result is an export; only native saves report that the document was saved.
pub(crate) fn file_saved(app: &mut FigApp, result: &Value) {
    if result["format"] == "fig" {
        fig_exported(app, result);
    } else {
        app.toast(trf("Saved {name}", &[("name", &result_file_name(result))]));
    }
}

fn result_file_name(result: &Value) -> String {
    match result["path"].as_str() {
        Some(p) => Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
        // A download (#969).
        None => result["name"].as_str().unwrap_or_default().to_owned(),
    }
}

/// The `.fig` result stays an export: native save state is unchanged, and omissions are reported.
pub(crate) fn fig_exported(app: &mut FigApp, result: &Value) {
    let file = result_file_name(result);
    let left_out = result["warnings"].as_array().map_or(0, Vec::len);
    let message = match left_out {
        0 => trf("Exported {name}", &[("name", &file)]),
        n => trn("Exported {name}; {n} kinds of content were left out", n, &[("name", &file)]),
    };
    app.toast(with_fonts_note(crate::export_panel::with_motion_note(message, result), result));
}

/// The families of the embedded fonts a whole-file export left out (`embeddedFontsLoss`), by name.
fn fonts_left_out(result: &Value) -> Vec<&str> {
    result["embeddedFontsLoss"].as_array().into_iter().flatten().filter_map(|f| f["family"].as_str()).collect()
}

/// `message` with the fonts the file embeds that the export left out, named: the family must be
/// installed where the exported file is opened.
fn with_fonts_note(message: String, result: &Value) -> String {
    let families = fonts_left_out(result);
    if families.is_empty() {
        return message;
    }
    let list = families.join(", ");
    let note = trn("The embedded font {families} was left out: install it where the file is opened", families.len(), &[("families", &list)]);
    trf("{message}. {note}", &[("message", &message), ("note", &note)])
}

/// What the Export dialog says next to the `.fig` row about the fonts the file embeds, which that
/// format cannot carry (`None`: the file embeds none).
fn embedded_fonts_notice(doc: &reissbrett_doc::Document) -> Option<String> {
    let families = doc.embedded_fonts.families();
    (!families.is_empty()).then(|| {
        let list = families.join(", ");
        trn(
            "A .fig export leaves out the font this file embeds: {families}. Install it where the file is opened.",
            families.len(),
            &[("families", &list)],
        )
    })
}

/// Save the whole file as `.fig`; the toast says how much was left out.
fn save_fig(app: &mut FigApp, name: &str) {
    let filename = format!("{}.fig", reissbrett_engine::cmd::file::slug_file_name(name));
    if app.services.downloads() {
        if let Some(mut r) = app.run("file.export", json!({"format": "fig"}))
            && app.download(&filename, &r)
        {
            r["name"] = json!(filename);
            fig_exported(app, &r);
        }
        return;
    }
    app.pick_save(tr("Export"), &filename, &["fig"], |app, p| {
        if let Some(r) = app.run("file.export", json!({"format": "fig", "path": p.to_string_lossy()})) {
            fig_exported(app, &r);
            // The optional separate Markdown export: each context text as a .md file beside it.
            if app.ui.context.markdown_copy && r["contextLoss"].as_array().is_some_and(|a| !a.is_empty()) {
                crate::context_panel::write_markdown_beside(app, &p.to_string_lossy());
            }
        }
    });
}

/// The words that tell an export of a file with motion clips that it holds the layers at rest
/// (images, SVG, PDF and XML have no animation); `None` when the file has no clip.
fn motion_notice_text(doc: &reissbrett_doc::Document) -> Option<&'static str> {
    (!doc.motion.is_empty()).then(|| tr("This file's motion clips are left out of these exports, which show the layers as they are at rest."))
}

/// Write clip `clip` with `motion.export` as `format`, through a save dialog (or a download), and say
/// what it left out. SVG draws `selection` (empty: the current page); CSS and JSON take the clip.
fn save_motion(app: &mut FigApp, format: &'static str, clip: u64, name: &str, selection: Vec<reissbrett_doc::NodeId>) {
    let file = format!("{}.{format}", reissbrett_engine::cmd::file::slug_file_name(name));
    let mut params = json!({"format": format, "clip": clip});
    if format == "svg" && !selection.is_empty() {
        params["ids"] = json!(selection);
    }
    if app.services.downloads() {
        if let Some(r) = app.run("motion.export", params)
            && app.download(&file, &r)
        {
            app.toast(motion_exported(&file, &r));
        }
        return;
    }
    app.pick_save(tr("Export"), &file, &[format], move |app, p| {
        params["path"] = json!(p.to_string_lossy());
        if let Some(r) = app.run("motion.export", params) {
            let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            app.toast(motion_exported(&name, &r));
        }
    });
}

/// The toast of a motion export: the file, and the first things it left out or approximated.
pub(crate) fn motion_exported(file: &str, result: &Value) -> String {
    let message = trf("Exported {name}", &[("name", &file)]);
    let notes: Vec<&str> = result["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3).collect();
    if notes.is_empty() {
        return message;
    }
    trf("{message}. {note}", &[("message", &message), ("note", &notes.join(" · "))])
}

/// The motion export formats the Export dialog offers: the command's `format` and its row.
const MOTION_FORMATS: [(&str, &str); 3] =
    [("svg", tr_noop("Animated SVG")), ("css", tr_noop("CSS keyframes")), ("json", tr_noop("Motion data (JSON)"))];

/// What the Export dialog was asked to do.
enum ExportChoice {
    /// A motion clip in one of [`MOTION_FORMATS`].
    Motion(&'static str, u64),
    /// A motion clip drawn frame by frame (one of [`VIDEO_FORMATS`]), at a rate, a quality and
    /// whether a GIF repeats.
    Frames(&'static str, u64, (u32, u8, bool)),
    /// Every layer with export settings, with those settings.
    Layers,
    /// The layers together as one file.
    Once(ExportSetting),
    /// The layers as PNGs in an app project's folders (`file.exportLayers {layout}`).
    App(&'static str),
    /// The whole file as `.fig` (experimental).
    Fig,
}

/// The app project layouts the Export dialog offers: `layout`, its row and the files it writes.
const APP_LAYOUTS: [(&str, &str, &str); 3] = [
    ("flutter", tr_noop("Flutter: 1x, 2x and 3x"), tr_noop("name.png, 2.0x/name.png and 3.0x/name.png")),
    ("ios", tr_noop("iOS image set: 1x, 2x and 3x"), tr_noop("name.imageset/ with name.png, name@2x.png, name@3x.png and Contents.json")),
    ("android", tr_noop("Android: mdpi to xxxhdpi"), tr_noop("drawable-mdpi/ to drawable-xxxhdpi/, at 1x, 1.5x, 2x, 3x and 4x")),
];

/// The formats that draw a frame of the clip at its times.
const VIDEO_FORMATS: [(&str, &str); 3] = [("gif", tr_noop("GIF")), ("mp4", tr_noop("MP4 video")), ("webm", tr_noop("WebM video"))];
const FRAME_RATES: [u32; 7] = [10, 15, 24, 25, 30, 50, 60];

/// The frame rate, quality and GIF repeat of [`VIDEO_FORMATS`] (kept while the app runs); a GIF
/// repeats as the clip does (`repeats`) until it is chosen.
fn frame_options(ui: &mut egui::Ui, ctx: &Context, t: &Tokens, repeats: bool) -> (u32, u8, bool) {
    let [rate_id, quality_id, repeat_id] = ["fps", "quality", "repeat"].map(|k| egui::Id::unique(("export_dialog_motion", k)));
    let mut fps: u32 = ctx.data(|d| d.get_temp(rate_id)).unwrap_or(30);
    let quality: u8 = ctx.data(|d| d.get_temp(quality_id)).unwrap_or(80);
    let repeat: bool = ctx.data(|d| d.get_temp(repeat_id)).unwrap_or(repeats);
    let caption = |ui: &mut egui::Ui, s: &str| {
        ui.label(RichText::new(s).font(regular(11.0)).color(t.text_secondary));
    };
    let rate = |n: u32| trf("{n} fps", &[("n", &n)]);
    caption(ui, tr("Frame rate"));
    let resp = egui::ComboBox::from_id_salt(rate_id).width(300.0).selected_text(rate(fps)).show_ui(ui, |ui| {
        for n in FRAME_RATES {
            if ui.selectable_label(n == fps, rate(n)).clicked() {
                fps = n;
                ctx.data_mut(|d| d.insert_temp(rate_id, n));
            }
        }
    });
    crate::a11y::combo(&resp.response, tr("Frame rate"), &rate(fps), crate::a11y::menu_open(&resp.response));
    caption(ui, tr("Animation quality"));
    if let Some(q) = quality_field(ui, egui::Id::unique("export_dialog_motion_quality_field"), quality, tr("Animation quality")) {
        ctx.data_mut(|d| d.insert_temp(quality_id, q));
    }
    if crate::widgets::checkbox(ui, repeat, tr("Repeat the GIF")) {
        ctx.data_mut(|d| d.insert_temp(repeat_id, !repeat));
    }
    ui.add_space(4.0);
    (fps, quality, repeat)
}

/// The Export dialog: the layers' own export settings when they have some, and one-off presets for
/// the selection (or the page) as one file.
pub(super) fn export_dialog(app: &mut FigApp, ctx: &Context) {
    let t = Tokens::get(ctx);
    let mut open = true;
    let sel = app.session.selection();
    let Ok(ds) = app.session.ds() else {
        app.ui.export_preview = false;
        return;
    };
    let (doc, page) = (ds.doc.clone(), ds.page);
    let ids = if sel.is_empty() { doc.node(page).map(|p| p.children.clone()).unwrap_or_default() } else { sel.clone() };
    // The clip the Animation rows export (kept while the app runs).
    let clip_id = egui::Id::unique("export_dialog_motion_clip");
    let clip = ctx.data(|d| d.get_temp::<u64>(clip_id)).and_then(|c| doc.motion_clip(c)).or_else(|| doc.motion.first());
    let clip = clip.map(|c| (c.id, c.name.clone()));
    let selection = sel.clone();
    // With nothing selected, every layer on the page that has export settings.
    let with_settings = if sel.is_empty() { exportable_layers(&doc, page) } else { sel };
    let jobs = export_jobs(&doc, &with_settings);
    let print = app.ui.pdf_print;
    // The JPG quality the one-off JPG export takes (kept while the app runs; PNG and the other
    // formats have no quality, so the others keep the default, which is not written).
    let quality_id = egui::Id::unique("export_dialog_jpg_quality");
    let quality: u8 = ctx.data(|d| d.get_temp(quality_id)).unwrap_or(ExportSetting::DEFAULT_QUALITY);
    let preset = |size: f64, format| ExportSetting {
        size: ExportSize::Scale { value: size },
        format,
        print,
        quality: if format == ExportFormat::Jpg { quality } else { ExportSetting::DEFAULT_QUALITY },
        ..Default::default()
    };
    let presets = [
        preset(1.0, ExportFormat::Png),
        preset(2.0, ExportFormat::Png),
        preset(3.0, ExportFormat::Png),
        preset(2.0, ExportFormat::Jpg),
        preset(2.0, ExportFormat::Webp),
        preset(1.0, ExportFormat::Svg),
        preset(1.0, ExportFormat::Pdf),
        preset(1.0, ExportFormat::VectorDrawable),
    ];
    let mut choice = None;
    // The dialog grows with the file (layers with settings, context entries): it scrolls inside the
    // screen, so its last lines (the context notice and the Markdown option) stay reachable.
    let max_height = (ctx.content_rect().height() - 120.0).max(160.0);
    window(tr("Export"), ctx).show_dialog(ctx, tr("Export"), &mut open, |ui| {
        ui.set_width(320.0);
        egui::ScrollArea::vertical().id_salt("export_dialog_scroll").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
            let caption = |ui: &mut egui::Ui, s: &str| {
                ui.label(RichText::new(s).font(regular(11.0)).color(t.text_secondary));
            };
            let divider = |ui: &mut egui::Ui| {
                ui.add_space(10.0);
                let (r, _) = ui.allocate_exact_size(vec2(320.0, 1.0), Sense::hover());
                ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.border));
                ui.add_space(10.0);
            };
            let row_tip = |ui: &mut egui::Ui, label: &str, tip: Option<&str>| {
                let (r, resp) = ui.allocate_exact_size(vec2(320.0, 30.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                crate::anim::wash(ui, &resp, r, CornerRadius::same(crate::theme::RADIUS_CONTROL), t.hover);
                ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, label, regular(12.0), t.text);
                match tip {
                    Some(tip) => resp.on_hover_text(tip).clicked(),
                    None => resp.clicked(),
                }
            };
            let row = |ui: &mut egui::Ui, label: &str| row_tip(ui, label, None);
            // A .fig export leaves the context entries out: said here, the list is below the formats.
            crate::context_panel::loss_hint(ui, &t, &doc);
            if let Some(text) = motion_notice_text(&doc) {
                let resp = ui.add(egui::Label::new(RichText::new(text).font(regular(11.0)).color(t.text)).wrap());
                crate::a11y::label(&resp, text);
                ui.add_space(6.0);
            }
            if !jobs.is_empty() {
                caption(ui, tr("With the layers' export settings"));
                const SHOWN: usize = 6;
                for j in jobs.iter().take(SHOWN) {
                    ui.label(RichText::new(&j.file).font(regular(12.0)).color(t.text));
                }
                if jobs.len() > SHOWN {
                    caption(ui, &trn("and {n} more", jobs.len() - SHOWN, &[]));
                }
                ui.add_space(6.0);
                let layers = jobs.iter().map(|j| j.id).collect::<std::collections::BTreeSet<_>>().len();
                let label = trn("Export {n} layers", layers, &[]);
                if crate::widgets::button(ui, &label, true, true).clicked() {
                    choice = Some(ExportChoice::Layers);
                }
                divider(ui);
            }
            caption(ui, &trn("{n} layers as one file", ids.len(), &[]));
            ui.add_space(4.0);
            for p in &presets {
                let label = if p.format.is_raster() { format!("{} @{}", p.format.label(), p.size.label()) } else { p.format.label().to_string() };
                if row_tip(ui, &label, crate::export_panel::format_tip(p.format)) {
                    choice = Some(ExportChoice::Once(p.clone()));
                }
                // The fields of a format sit under its own row, not under all of them.
                match p.format {
                    ExportFormat::Jpg => {
                        caption(ui, tr("JPG quality"));
                        if let Some(q) = quality_field(ui, egui::Id::unique("export_dialog_jpg_quality_field"), quality, tr("Quality")) {
                            ctx.data_mut(|d| d.insert_temp(quality_id, q));
                        }
                        ui.add_space(6.0);
                    }
                    ExportFormat::Pdf => {
                        caption(ui, tr("PDF print options"));
                        if let Some(next) = crate::export_panel::print_options(ui, egui::Id::unique("export_dialog_print"), &print) {
                            app.ui.pdf_print = next;
                        }
                        ui.add_space(6.0);
                    }
                    _ => {}
                }
            }
            if let Some((id, name)) = &clip {
                divider(ui);
                caption(ui, tr("Animation"));
                ui.add_space(4.0);
                if doc.motion.len() > 1 {
                    let resp = egui::ComboBox::from_id_salt(clip_id).width(300.0).selected_text(name).show_ui(ui, |ui| {
                        for c in &doc.motion {
                            if ui.selectable_label(c.id == *id, &c.name).clicked() {
                                ctx.data_mut(|d| d.insert_temp(clip_id, c.id));
                            }
                        }
                    });
                    crate::a11y::combo(&resp.response, tr("Motion clip"), name, crate::a11y::menu_open(&resp.response));
                    ui.add_space(4.0);
                }
                for (format, label) in MOTION_FORMATS {
                    if row(ui, tr(label)) {
                        choice = Some(ExportChoice::Motion(format, *id));
                    }
                }
                let note = |ui: &mut egui::Ui, hint: &str| {
                    let resp = ui.add(egui::Label::new(RichText::new(hint).font(regular(11.0)).color(t.text_secondary)).wrap());
                    crate::a11y::label(&resp, hint);
                };
                note(ui, tr("SVG draws the selection, or else the page. CSS and JSON hold every layer the clip animates."));
                ui.add_space(8.0);
                if cfg!(target_arch = "wasm32") {
                    note(ui, tr("GIF and video export need the desktop app."));
                } else {
                    let repeats = doc.motion_clip(*id).is_some_and(|c| c.looping);
                    let options = frame_options(ui, ctx, &t, repeats);
                    for (format, label) in VIDEO_FORMATS {
                        if row(ui, tr(label)) {
                            choice = Some(ExportChoice::Frames(format, *id, options));
                        }
                    }
                    note(ui, tr("GIF and video draw the selected layer, or else the one frame that moves."));
                }
            }
            divider(ui);
            caption(ui, &trn("{n} layers as PNGs in an app project's folders", ids.len(), &[]));
            ui.add_space(4.0);
            for (layout, label, tip) in APP_LAYOUTS {
                if row_tip(ui, tr(label), Some(tr(tip))) {
                    choice = Some(ExportChoice::App(layout));
                }
            }
            divider(ui);
            caption(ui, tr("The whole file"));
            ui.add_space(4.0);
            if row(ui, tr(".fig (experimental)")) {
                choice = Some(ExportChoice::Fig);
            }
            caption(ui, tr("Other apps may not open every .fig file exported here."));
            if let Some(text) = embedded_fonts_notice(&doc) {
                let resp = ui.add(egui::Label::new(RichText::new(&text).font(regular(11.0)).color(t.text)).wrap());
                crate::a11y::label(&resp, &text);
            }
            // A .fig file has no place for the file's context entries: which ones are left out.
            let downloads = app.services.downloads();
            crate::context_panel::loss_notice(ui, &t, &doc, (!downloads).then_some(&mut app.ui.context.markdown_copy));
            // The row the keyboard moved to comes into view.
            let focused = ui.memory(|m| m.focused()).and_then(|id| ui.ctx().read_response(id));
            if let Some(r) = focused
                && r.layer_id == ui.layer_id()
                && r.gained_focus()
            {
                r.scroll_to_me(None);
            }
        });
    });
    let close = choice.is_some() || !open;
    match choice {
        Some(ExportChoice::Layers) => export_layers(app, &with_settings, false),
        Some(ExportChoice::Frames(format, id, (fps, quality, repeat))) => {
            let name = doc.motion_clip(id).map_or("motion", |c| c.name.as_str());
            let file = format!("{}.{format}", reissbrett_engine::cmd::file::slug_file_name(name));
            let mut params = json!({"format": format, "clip": id, "fps": fps, "quality": quality});
            if format == "gif" {
                // A GIF player slows down faster frame rates.
                params["fps"] = json!(fps.min(50));
                params["loop"] = json!(repeat);
            }
            if let [one] = selection.as_slice() {
                params["ids"] = json!([one]);
            }
            crate::motion_export::save(app, params, file);
        }
        Some(ExportChoice::Motion(format, id)) => {
            let name = doc.motion_clip(id).map_or("motion", |c| c.name.as_str());
            save_motion(app, format, id, name, selection)
        }
        Some(ExportChoice::Once(s)) if !ids.is_empty() => save_one(app, &ids, &s, &suggested_name(&doc, &ids, &s, "Export")),
        Some(ExportChoice::App(layout)) if !ids.is_empty() => export_files(app, json!({"ids": ids, "layout": layout})),
        Some(ExportChoice::Once(_) | ExportChoice::App(_)) => app.toast(tr("Nothing to export")),
        Some(ExportChoice::Fig) => save_fig(app, &doc.name),
        None => {}
    }
    if close {
        app.ui.export_preview = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_motion_clips_tells_its_exports_leave_them_out() {
        let mut doc = reissbrett_doc::Document::new("motion");
        assert!(motion_notice_text(&doc).is_none(), "a file without clips has nothing to say");
        doc.motion.push(reissbrett_doc::MotionClip::new(doc.next_motion_id(), "Intro", 1000));
        assert!(motion_notice_text(&doc).is_some_and(|t| t.contains("motion clips")));
    }

    #[test]
    fn the_export_dialog_offers_the_animation_of_a_file_with_motion_clips() {
        let mut u = crate::layers_drag_tests::Ui::new(reissbrett_engine::Session::new());
        u.ctx.enable_accesskit();
        u.app.ui.export_preview = true;
        let labels = |u: &mut crate::layers_drag_tests::Ui| {
            let mut nodes = Vec::new();
            for _ in 0..3 {
                nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
            }
            nodes.iter().filter_map(|(_, n)| n.label().map(str::to_string)).collect::<Vec<_>>()
        };
        assert!(!labels(&mut u).iter().any(|l| l == "Animated SVG"), "no clip, no animation rows");
        u.app.session.execute("motion.clip.create", &json!({"name": "Intro"})).expect("a clip");
        let shown = labels(&mut u);
        for row in ["Animated SVG", "CSS keyframes", "Motion data (JSON)"] {
            assert!(shown.iter().any(|l| l == row), "{row} in {shown:?}");
        }

        // Tab to a row and press Enter: the save dialog is asked for the clip's file.
        let asked = Picker::default();
        u.app.services = Box::new(asked.clone());
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let mut reached = false;
        for _ in 0..80 {
            u.frame(vec![key(egui::Key::Tab)]);
            let tree = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
            reached = tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label() == Some("CSS keyframes"));
            if reached {
                break;
            }
        }
        assert!(reached, "Tab reaches the animation rows");
        // The rows are past the dialog's fold: the keyboard brings the one it is on into view.
        for _ in 0..30 {
            u.frame(vec![]);
        }
        let row = u.ctx.memory(|m| m.focused()).and_then(|id| u.ctx.read_response(id)).expect("the focused row");
        assert!(row.interact_rect.height() >= row.rect.height() - 0.5, "out of view: {:?} of {:?}", row.interact_rect, row.rect);
        u.frame(vec![key(egui::Key::Enter)]);
        assert_eq!(*asked.0.lock().unwrap(), ["intro.css"]);
    }

    /// Records the file names the save dialog is asked for, and picks none.
    #[derive(Clone, Default)]
    struct Picker(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl crate::Services for Picker {
        fn pick_save(&mut self, _title: &str, name: &str, _exts: &[&str]) -> crate::DialogFuture {
            self.0.lock().unwrap().push(name.into());
            Box::pin(std::future::ready(None))
        }
    }

    fn doc_embedding(family: &str) -> reissbrett_doc::Document {
        let bytes = reissbrett_text::synthetic::font(family, Some(0));
        let mut list = reissbrett_doc::EmbeddedFonts::default();
        let font = reissbrett_doc::EmbeddedFont {
            hash: reissbrett_format::content_hash(&bytes),
            families: vec![family.to_string()],
            name: family.to_string(),
            bytes: std::sync::Arc::new(bytes),
        };
        list.insert(font).expect("a small font fits");
        let mut doc = reissbrett_doc::Document::new("fonts");
        doc.embedded_fonts = std::sync::Arc::new(list);
        doc
    }

    #[test]
    fn a_file_with_embedded_fonts_names_them_beside_the_fig_row_and_in_the_toast() {
        let plain = reissbrett_doc::Document::new("plain");
        assert!(embedded_fonts_notice(&plain).is_none(), "a file without embedded fonts has nothing to say");
        let doc = doc_embedding("Reissbrett Export Hint");
        assert!(embedded_fonts_notice(&doc).is_some_and(|t| t.contains("Reissbrett Export Hint") && t.contains(".fig")));

        let result = json!({"warnings": ["x"], "embeddedFontsLoss": [{"family": "Reissbrett Export Hint", "bytes": 10}]});
        let toast = with_fonts_note("Exported a.fig".to_string(), &result);
        assert!(toast.starts_with("Exported a.fig") && toast.contains("Reissbrett Export Hint"), "{toast}");
        assert_eq!(with_fonts_note("Exported a.fig".to_string(), &json!({"warnings": []})), "Exported a.fig");
    }

    #[test]
    fn the_export_dialog_shows_the_embedded_fonts_hint_for_a_file_that_embeds_fonts() {
        let mut u = crate::layers_drag_tests::Ui::new(reissbrett_engine::Session::new());
        u.app.session.doc_mut().unwrap().embedded_fonts = doc_embedding("Reissbrett Export Dialog").embedded_fonts;
        u.ctx.enable_accesskit();
        u.app.ui.export_preview = true;
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes;
        }
        let hint =
            nodes.iter().filter_map(|(_, n)| n.label()).find(|l| l.contains("Reissbrett Export Dialog") && l.contains(".fig export leaves out"));
        assert!(hint.is_some(), "the hint is in the dialog and named for screen readers");
    }
}
