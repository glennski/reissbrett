//! UI frame benchmarks on large documents (ignored by default; `cargo xtask bench` runs them in
//! release): the whole UI drawn headless through egui, timing idle frames, hovering, panning and a
//! layers panel with every screen expanded. Also the per-document-version caches that keep those
//! frames cheap: they must follow edits, undo, page switches and the layers panel's state.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, vec2};
use reissbrett_doc::{Document, NodeId};
use reissbrett_engine::Session;
use serde_json::json;

use crate::{FigApp, NoServices};

const SCREEN: (f32, f32) = (1920.0, 1080.0);

struct Bench {
    ctx: egui::Context,
    app: FigApp,
    time: f64,
    last: Cost,
}

/// What one frame cost beyond its build time: what the renderer is handed.
#[derive(Clone, Copy, Default)]
struct Cost {
    /// Building the UI (`App::ui`), ms.
    ui_ms: f64,
    /// Tessellating its shapes, ms.
    tess_ms: f64,
    vertices: usize,
    /// Texture updates, and the bytes they carry.
    uploads: usize,
    upload_bytes: usize,
    /// The frame asked for the next one at once.
    repaint: bool,
}

/// [`Cost`] over a run of frames.
#[derive(Clone, Copy, Default)]
struct Run {
    mean: f64,
    p95: f64,
    max: f64,
    tess: f64,
    vertices: usize,
    uploads: usize,
    upload_kib: usize,
    repaints: usize,
}

impl Bench {
    fn new(layers: usize) -> Self {
        let (doc, _) = reissbrett_engine::synthetic::large_document(layers).unwrap();
        Self::with_document(doc)
    }

    fn with_document(doc: Document) -> Self {
        reissbrett_text::scan_system_fonts();
        let mut b = Self {
            ctx: crate::framework::headless_context(),
            app: FigApp::new(Session::with_document(doc), Box::new(NoServices)),
            time: 0.0,
            last: Cost::default(),
        };
        // Measured as the desktop app runs it, with menus and panels moving.
        crate::motion::enable(&b.ctx);
        // Fonts install on the first frame; the next ones lay out and settle.
        for _ in 0..4 {
            b.frame(vec![]);
        }
        b
    }

    /// One UI frame with `events`; returns its wall time in ms.
    fn frame(&mut self, events: Vec<Event>) -> f64 {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SCREEN.0, SCREEN.1))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let t = Instant::now();
        let app = &mut self.app;
        app.before_input(&self.ctx);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let images = out.textures_delta.set.values().flatten();
        let (uploads, upload_bytes) =
            images.fold((0, 0), |(n, bytes), d| (n + 1, bytes + d.image.width() * d.image.height() * d.image.bytes_per_pixel()));
        let repaint = out.viewport_output.values().any(|v| v.repaint_delay.is_zero());
        let t = Instant::now();
        let meshes = self.ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let tess_ms = t.elapsed().as_secs_f64() * 1000.0;
        let vertices = meshes
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum();
        self.last = Cost { ui_ms: ms, tess_ms, vertices, uploads, upload_bytes, repaint };
        // No GPU here to take the texture uploads.
        out.textures_delta.clear();
        ms
    }

    /// `n` frames, events from `ev(i)`, and what they cost.
    fn run(&mut self, n: usize, mut ev: impl FnMut(usize) -> Vec<Event>) -> Run {
        let mut ms = Vec::with_capacity(n);
        let mut run = Run::default();
        for i in 0..n {
            self.frame(ev(i));
            let c = self.last;
            ms.push(c.ui_ms);
            run.tess += c.tess_ms / n as f64;
            run.vertices = run.vertices.max(c.vertices);
            run.uploads += c.uploads;
            run.upload_kib += c.upload_bytes / 1024;
            run.repaints += usize::from(c.repaint);
        }
        run.mean = ms.iter().sum::<f64>() / n as f64;
        ms.sort_by(f64::total_cmp);
        run.p95 = ms.get((n * 95).div_ceil(100).saturating_sub(1)).copied().unwrap_or_default();
        run.max = ms.last().copied().unwrap_or_default();
        run
    }

    /// `n` frames of nothing after the UI settled: what a scene costs while it only shows.
    fn settled(&mut self, n: usize) -> Run {
        for _ in 0..30 {
            self.frame(vec![]);
        }
        self.run(n, |_| vec![])
    }

    /// Mean frame ms over `n` frames, events from `ev(i)`.
    fn mean(&mut self, n: usize, ev: impl Fn(usize) -> Vec<Event>) -> f64 {
        (0..n).map(|i| self.frame(ev(i))).sum::<f64>() / n as f64
    }

    fn canvas_point(&self, i: usize) -> Pos2 {
        let r = self.app.canvas.rect;
        let (fx, fy) = ((i * 7919 % 1000) as f32 / 1000.0, (i * 104_729 % 1000) as f32 / 1000.0);
        Pos2::new(r.min.x + 20.0 + (r.width() - 40.0) * fx, r.min.y + 20.0 + (r.height() - 40.0) * fy)
    }
}

/// Build and print a synthetic UI benchmark report for the given layer count; it makes no
/// assertions.
fn report(layers: usize) {
    let mut b = Bench::new(layers);
    let mut rows: Vec<(&str, f64)> = Vec::new();
    rows.push(("idle frame, nothing selected", b.mean(30, |_| vec![])));
    let hover = |b: &Bench, i: usize| vec![Event::PointerMoved(b.canvas_point(i))];
    let pts: Vec<Vec<Event>> = (0..60).map(|i| hover(&b, i)).collect();
    rows.push(("hover over the canvas", b.mean(60, |i| pts[i].clone())));
    let wheel = |d: f32| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Unknown,
        delta: vec2(0.0, d),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    };
    let centre = b.app.canvas.rect.center();
    rows.push(("pan (wheel) over the canvas", b.mean(60, |i| vec![Event::PointerMoved(centre), wheel(if i % 20 < 10 { -40.0 } else { 40.0 })])));
    // One layer selected: the design panel shows its properties.
    let screen = b.app.session.doc().ok().and_then(|d| d.node(b.app.session.page().ok()?)?.children.get(1).copied());
    let first = screen.and_then(|s| b.app.session.doc().ok()?.node(s)?.children.last().copied());
    b.app.session.set_selection(first.into_iter().collect());
    rows.push(("idle frame, one layer selected", b.mean(30, |_| vec![])));
    b.app.session.set_selection(vec![]);
    b.app.ui.right_tab = crate::RightTab::Prototype;
    rows.push(("idle frame, Prototype tab", b.mean(30, |_| vec![])));
    b.app.ui.right_tab = crate::RightTab::Design;
    // Every screen expanded in the layers panel.
    let page = b.app.session.page().unwrap();
    let screens = b.app.session.doc().unwrap().node(page).unwrap().children.clone();
    b.app.ui.expanded.extend(screens);
    b.frame(vec![]);
    rows.push(("idle frame, every screen expanded in layers", b.mean(30, |_| vec![])));
    let panel = Pos2::new(150.0, 600.0);
    rows.push(("scroll the expanded layers panel", b.mean(60, |i| vec![Event::PointerMoved(panel), wheel(if i % 30 < 15 { -60.0 } else { 60.0 })])));
    b.app.ui.layer_search = true;
    b.app.ui.layer_filter = "item".into();
    b.frame(vec![]);
    rows.push(("idle frame, layers filtered by name", b.mean(30, |_| vec![])));
    b.app.ui.layer_search = false;
    b.app.ui.layer_filter.clear();
    // Long lists from the keyboard: every layer expanded, the arrows walking the rows, a layer at
    // the bottom of the list revealed, everything collapsed.
    let open: Vec<NodeId> = b.app.session.doc().unwrap().nodes().filter(|n| !n.children.is_empty()).map(|n| n.id).collect();
    b.app.ui.expanded.extend(open);
    rows.push(("first frame, every layer expanded", b.frame(vec![])));
    let top = b.app.session.doc().ok().and_then(|d| d.node(page)?.children.last().copied());
    b.app.session.set_selection(top.into_iter().collect());
    b.frame(vec![]);
    b.frame(key(Key::F6, Modifiers::SHIFT));
    rows.push(("arrow key down the expanded layers", b.mean(30, |_| key(Key::ArrowDown, Modifiers::NONE))));
    b.app.ui.expanded.clear();
    b.frame(vec![]);
    b.app.session.set_selection(bottom_layer(&b.app.session).into_iter().collect());
    rows.push(("reveal a layer at the bottom of the list", b.frame(vec![])));
    b.app.run("layers.collapseAll", json!({}));
    rows.push(("collapse all layers", b.frame(vec![])));
    println!("UI frame ms — {layers} layers ({})", if cfg!(debug_assertions) { "debug" } else { "release" });
    for (name, v) in rows {
        println!("| {name:<44} | {v:>8.2} |");
    }
}

/// The shell's own scenes: overlays, panel resize, zoom, selection changes and the motion timeline.
fn report_shell(layers: usize) {
    let mut b = Bench::new(layers);
    let mut rows: Vec<(&str, Run)> = Vec::new();
    rows.push(("idle", b.settled(60)));
    let page = b.app.session.page().unwrap();
    let screen = b.app.session.doc().unwrap().node(page).unwrap().children[1];
    let leaves = b.app.session.doc().unwrap().node(screen).unwrap().children.clone();
    b.app.session.set_selection(vec![leaves[0]]);
    rows.push(("idle, one layer selected", b.settled(60)));
    let at = b.app.canvas.rect.center();
    rows.push(("hover the canvas", b.run(60, |i| vec![Event::PointerMoved(at + vec2((i % 40) as f32 * 8.0, (i % 17) as f32 * 6.0))])));
    rows.push(("zoom the canvas", b.run(60, |i| vec![Event::PointerMoved(at), Event::Zoom(if i % 20 < 10 { 1.05 } else { 1.0 / 1.05 })])));
    rows.push(("change the selection", {
        let mut ms = Vec::new();
        for i in 0..60 {
            b.app.session.set_selection(vec![leaves[i % leaves.len()]]);
            ms.push(b.run(1, |_| vec![]));
        }
        average(&ms)
    }));
    // The Design panel's edge, dragged out and back.
    let panel = b.app.ui.right_panel_rect.unwrap();
    let edge = Pos2::new(panel.min.x, panel.center().y);
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    b.frame(vec![Event::PointerMoved(edge)]);
    b.frame(vec![press(edge, true)]);
    rows.push(("resize the Design panel", b.run(60, |i| vec![Event::PointerMoved(edge - vec2((i % 30) as f32 * 6.0, 0.0))])));
    b.frame(vec![press(edge, false)]);
    b.app.ui.context_menu = Some((at, vec![leaves[0]]));
    rows.push(("context menu open", b.settled(60)));
    b.app.ui.context_menu = None;
    b.app.ui.preferences = true;
    rows.push(("Preferences open", b.settled(60)));
    b.app.ui.preferences = false;
    b.app.open_picker(crate::colorpicker::PickerTarget::PageBackground, None);
    rows.push(("colour picker open", b.settled(60)));
    crate::colorpicker::close(&mut b.app);
    b.app.ui.motion.open = true;
    rows.push(("motion timeline open", b.settled(60)));
    println!("Shell frames — {layers} layers ({}, {}x{})", if cfg!(debug_assertions) { "debug" } else { "release" }, SCREEN.0, SCREEN.1);
    println!("| scene | ui mean ms | ui p95 ms | ui max ms | tessellate ms | vertices | uploads | upload KiB | repaints |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for (name, r) in rows {
        println!(
            "| {name} | {:.2} | {:.2} | {:.2} | {:.2} | {} | {} | {} | {} |",
            r.mean, r.p95, r.max, r.tess, r.vertices, r.uploads, r.upload_kib, r.repaints
        );
    }
    println!("canvas render (worker thread, last): {:.2} ms", b.app.ui.render_ms);
}

/// The mean of one-frame runs, with their 95th percentile and worst.
fn average(runs: &[Run]) -> Run {
    let n = runs.len().max(1);
    let mut ms: Vec<f64> = runs.iter().map(|r| r.mean).collect();
    ms.sort_by(f64::total_cmp);
    Run {
        mean: ms.iter().sum::<f64>() / n as f64,
        p95: ms.get((n * 95).div_ceil(100).saturating_sub(1)).copied().unwrap_or_default(),
        max: ms.last().copied().unwrap_or_default(),
        tess: runs.iter().map(|r| r.tess).sum::<f64>() / n as f64,
        vertices: runs.iter().map(|r| r.vertices).max().unwrap_or_default(),
        uploads: runs.iter().map(|r| r.uploads).sum(),
        upload_kib: runs.iter().map(|r| r.upload_kib).sum(),
        repaints: runs.iter().map(|r| r.repaints).sum(),
    }
}

/// A key press and release.
fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers },
        Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers },
    ]
}

/// The first screen's header title: the layers panel lists the top of the stack first, so it is
/// near the bottom of the list.
fn bottom_layer(s: &Session) -> Option<NodeId> {
    let doc = s.doc().ok()?;
    let screen = *doc.node(s.page().ok()?)?.children.get(1)?;
    let header = *doc.node(screen)?.children.first()?;
    doc.node(header)?.children.first().copied()
}

#[test]
fn a_layer_revealed_at_the_bottom_of_10k_layers_gets_the_keyboard_on_its_row() {
    let mut b = Bench::new(10_000);
    let title = bottom_layer(&b.app.session).unwrap();
    b.app.ui.expanded.clear();
    b.app.session.set_selection(vec![title]);
    // The list scrolls there (animated over a few frames).
    for _ in 0..40 {
        b.frame(vec![]);
    }
    let doc = b.app.session.doc().unwrap();
    assert!(doc.ancestors(title).iter().filter(|a| doc.node(**a).is_some_and(|n| !n.is_page())).all(|a| b.app.ui.expanded.contains(a)));
    // F6 to the layers panel lands on the row, which is only drawn when it was scrolled into view.
    b.frame(key(Key::F6, Modifiers::SHIFT));
    b.frame(vec![]);
    assert_eq!(crate::a11y::focused_name(&b.ctx), "Title");
    // The arrows walk on from it and the keyboard follows.
    b.frame(key(Key::ArrowUp, Modifiers::NONE));
    for _ in 0..3 {
        b.frame(vec![]);
    }
    let sel = b.app.session.selection();
    assert!(sel.len() == 1 && sel != vec![title], "the row above is selected");
    let above = b.app.session.doc().unwrap().node(sel[0]).unwrap().name.clone();
    assert_eq!(crate::a11y::focused_name(&b.ctx), above);
}

/// The synthetic design system with `icons` icon components (plus its component sets) and
/// `instances` instances using it.
fn design_system(icons: usize, instances: usize) -> (Document, reissbrett_engine::synthetic_ds::DesignSystem, Vec<NodeId>) {
    let spec = reissbrett_engine::synthetic_ds::DsSpec { icons, ..reissbrett_engine::synthetic_ds::DsSpec::FULL };
    reissbrett_engine::synthetic_ds::design_system_with_instances(&spec, instances).unwrap()
}

/// Build a test mouse-wheel event for the given vertical delta.
fn wheel(d: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Unknown,
        delta: vec2(0.0, d),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    }
}

/// UI frames with a large design system: the Assets panel listing its components and the Design
/// panel of an instance with many properties.
fn report_components(icons: usize, instances: usize) {
    let (doc, ds, inst) = design_system(icons, instances);
    let assets = icons + ds.sets().len();
    let mut b = Bench::with_document(doc);
    b.app.ui.left_tab = crate::LeftTab::Assets;
    let mut rows: Vec<(&str, f64)> = Vec::new();
    rows.push(("Assets panel: first frame (thumbnails in view)", b.frame(vec![])));
    for _ in 0..20 {
        b.frame(vec![]);
    }
    rows.push(("Assets panel: idle frame", b.mean(30, |_| vec![])));
    let panel = Pos2::new(150.0, 600.0);
    rows.push(("Assets panel: scrolling", b.mean(120, |i| vec![Event::PointerMoved(panel), wheel(if i % 60 < 30 { -400.0 } else { 400.0 })])));
    // Edit one component: only its thumbnail renders again.
    let glyph = b.app.session.doc().ok().and_then(|d| d.node(*ds.icons.first()?)?.children.first().copied());
    let _ = b.app.session.execute("node.set", &json!({"ids": [glyph], "props": {"opacity": 0.5}}));
    rows.push(("Assets panel: frame after editing a component", b.mean(30, |_| vec![])));
    // An instance with many properties selected (a nav: variants, booleans, exposed instances), the
    // layers panel showing.
    b.app.ui.left_tab = crate::LeftTab::File;
    let nav = inst.iter().copied().find(|i| {
        b.app.session.doc().ok().and_then(|d| match &d.node(*i)?.kind {
            reissbrett_doc::NodeKind::Instance { component, .. } => reissbrett_engine::components::variant_set(d, *component),
            _ => None,
        }) == Some(ds.nav)
    });
    if let Some(p) = nav.and_then(|n| b.app.session.doc().ok()?.page_of(n)) {
        let _ = b.app.session.execute("page.select", &json!({"id": p}));
    }
    b.app.session.set_selection(nav.into_iter().collect());
    b.frame(vec![]);
    rows.push(("Design panel: an instance with many properties", b.mean(30, |_| vec![])));
    b.app.session.set_selection(vec![ds.button]);
    b.frame(vec![]);
    rows.push(("Design panel: a 72-variant component set", b.mean(30, |_| vec![])));
    println!("UI frame ms — {assets} assets, {instances} instances ({})", if cfg!(debug_assertions) { "debug" } else { "release" });
    for (name, v) in rows {
        println!("| {name:<48} | {v:>8.2} |");
    }
}

#[test]
#[ignore = "benchmark: cargo xtask bench"]
fn perf_ui_frames() {
    let sizes: Vec<usize> = std::env::var("REISSBRETT_BENCH_LAYERS")
        .ok()
        .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![1000, 10_000]);
    for n in sizes {
        report(n);
        report_shell(n);
    }
    report_components(2000, 2000);
}

#[test]
fn the_assets_panel_renders_thumbnails_in_view_and_only_changed_ones_again() {
    let (doc, ds, _) = design_system(300, 20);
    let mut b = Bench::with_document(doc);
    b.app.ui.left_tab = crate::LeftTab::Assets;
    for _ in 0..12 {
        b.frame(vec![]);
    }
    let first = crate::assets_panel::cached_thumbnails(&b.ctx);
    assert!(!first.is_empty(), "thumbnails in view render");
    assert!(first.len() < 60, "only the tiles in view (and a row around): {} of {}", first.len(), 300 + ds.sets().len());
    // Scrolling down renders the newly shown tiles.
    let panel = Pos2::new(150.0, 600.0);
    for _ in 0..20 {
        b.frame(vec![Event::PointerMoved(panel), wheel(-600.0)]);
    }
    let scrolled = crate::assets_panel::cached_thumbnails(&b.ctx);
    assert!(scrolled.iter().any(|id| !first.contains(id)), "tiles further down got thumbnails");
    // Editing one component drops just its thumbnail (after the refresh interval).
    // (An icon no component set uses: those show it too.)
    let icon = *scrolled.iter().find(|id| ds.icons.iter().skip(4).any(|i| i == *id)).unwrap();
    let glyph = b.app.session.doc().unwrap().node(icon).unwrap().children[0];
    b.app.session.execute("node.set", &json!({"ids": [glyph], "props": {"opacity": 0.5}})).unwrap();
    for _ in 0..40 {
        b.frame(vec![]);
    }
    let after = crate::assets_panel::cached_thumbnails(&b.ctx);
    let kept = scrolled.iter().filter(|id| **id != icon && after.contains(id)).count();
    assert_eq!(kept, scrolled.len() - 1, "unchanged thumbnails stay cached");
}

#[test]
fn bench_harness_draws_frames() {
    let mut b = Bench::new(200);
    assert!(b.frame(vec![]) >= 0.0);
    assert!(b.app.canvas.rect.width() > 100.0, "the canvas was laid out");
}

/// Layer rows through the panel's cache, in a frame of `ctx` (the cache lives in its memory).
fn rows(ctx: &egui::Context, doc: &Arc<Document>, page: NodeId, expanded: &BTreeSet<NodeId>, filter: &str) -> Arc<Vec<crate::layers::Row>> {
    let mut out = Arc::new(Vec::new());
    ctx.run_ui(RawInput::default(), |ui| out = crate::layers::rows_for(ui, doc, page, expanded, filter)).textures_delta.clear();
    out
}

fn ids(rows: &[crate::layers::Row]) -> Vec<NodeId> {
    rows.iter().map(|r| r.id).collect()
}

#[test]
fn layer_rows_follow_edits_undo_pages_expansion_and_filter() {
    let ctx = crate::framework::headless_context();
    let mut s = Session::new();
    let page = s.page().unwrap();
    let frame = s.execute("node.create", &json!({"type": "frame", "x": 0, "y": 0, "width": 100, "height": 100})).unwrap()["id"].as_u64().unwrap();
    let frame = NodeId(frame);
    let rect = NodeId(
        s.execute("node.create", &json!({"type": "rectangle", "parent": frame, "x": 0, "y": 0, "width": 10, "height": 10})).unwrap()["id"]
            .as_u64()
            .unwrap(),
    );
    let mut expanded = BTreeSet::new();
    let doc1 = s.ds().unwrap().doc.clone();
    let first = rows(&ctx, &doc1, page, &expanded, "");
    assert_eq!(ids(&first), vec![frame]);
    assert!(Arc::ptr_eq(&first, &rows(&ctx, &doc1, page, &expanded, "")), "same inputs: the cached rows");
    // Expanding shows the children.
    expanded.insert(frame);
    assert_eq!(ids(&rows(&ctx, &doc1, page, &expanded, "")), vec![frame, rect]);
    // An edit adds a row; undo takes it away again.
    let ell =
        NodeId(s.execute("node.create", &json!({"type": "ellipse", "x": 200, "y": 0, "width": 10, "height": 10})).unwrap()["id"].as_u64().unwrap());
    let doc2 = s.ds().unwrap().doc.clone();
    assert_eq!(ids(&rows(&ctx, &doc2, page, &expanded, "")), vec![ell, frame, rect]);
    s.undo().unwrap();
    let undone = s.ds().unwrap().doc.clone();
    assert_eq!(ids(&rows(&ctx, &undone, page, &expanded, "")), vec![frame, rect]);
    // The filter lists matches only.
    assert_eq!(ids(&rows(&ctx, &doc2, page, &expanded, "ellipse")), vec![ell]);
    assert_eq!(ids(&rows(&ctx, &doc2, page, &expanded, "")), vec![ell, frame, rect]);
    // Another page (added after the undo: no ellipse).
    s.execute("page.add", &json!({})).unwrap();
    let p2 = s.page().unwrap();
    assert_ne!(p2, page);
    let doc3 = s.ds().unwrap().doc.clone();
    assert!(rows(&ctx, &doc3, p2, &expanded, "").is_empty());
    assert_eq!(ids(&rows(&ctx, &doc3, page, &expanded, "")), vec![frame, rect]);
    // Collapsing hides the children again.
    expanded.clear();
    assert_eq!(ids(&rows(&ctx, &doc3, page, &expanded, "")), vec![frame]);
}

#[test]
fn prototype_sources_follow_edits_and_undo() {
    let ctx = crate::framework::headless_context();
    let mut s = Session::new();
    let page = s.page().unwrap();
    let id = |v: serde_json::Value| NodeId(v["id"].as_u64().unwrap());
    let a = id(s.execute("node.create", &json!({"type": "frame", "x": 0, "y": 0, "width": 100, "height": 100})).unwrap());
    let b = id(s.execute("node.create", &json!({"type": "frame", "x": 200, "y": 0, "width": 100, "height": 100})).unwrap());
    let before = s.ds().unwrap().doc.clone();
    assert!(crate::proto_canvas::sources(&ctx, &before, page).is_empty());
    s.execute("proto.interaction.add", &json!({"ids": [a], "dest": b})).unwrap();
    let after = s.ds().unwrap().doc.clone();
    assert_eq!(*crate::proto_canvas::sources(&ctx, &after, page), vec![a]);
    assert!(Arc::ptr_eq(&crate::proto_canvas::sources(&ctx, &after, page), &crate::proto_canvas::sources(&ctx, &after, page)));
    s.undo().unwrap();
    let undone = s.ds().unwrap().doc.clone();
    assert!(crate::proto_canvas::sources(&ctx, &undone, page).is_empty());
}

#[test]
fn the_assets_grid_lays_out_only_the_tiles_in_view() {
    let (doc, ds, _) = design_system(2000, 20);
    let mut b = Bench::with_document(doc);
    b.app.ui.left_tab = crate::LeftTab::Assets;
    b.ctx.enable_accesskit();
    b.frame(vec![]);
    b.frame(vec![]);
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))), ..Default::default() };
    let app = &mut b.app;
    let out = b.ctx.run_ui(input, |ui| app.ui(ui));
    let nodes = out.platform_output.accesskit_update.expect("an AccessKit update").nodes;
    let buttons = nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Button).count();
    let assets = 2000 + ds.sets().len();
    assert!(buttons < 120, "{buttons} buttons for {assets} assets");
}
