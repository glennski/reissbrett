//! `motion.export {format: "gif" | "mp4" | "webm"}`: one layer (a frame) drawn at the times of a
//! motion clip and written as an animated GIF, an H.264 MP4 or a VP9 WebM (RSB-24, after FigCraft's
//! GIF and video export). Every frame is the document as [`super::document_at`] has it at that time,
//! drawn as a PNG export draws it, over one area that holds every frame.
//!
//! Drawing and encoding take a while, so the call is split: [`RenderedExport::prepare`] reads what
//! it needs from the session and refuses what can't work, and [`RenderedExport::run`] does the rest
//! on whatever thread it is given, reporting its progress. The desktop window runs it on a worker.

use serde_json::Value;

use crate::params::{get, string};

const CMD: &str = "motion.export";

/// The format `p` asks for: `format`, else the extension of `path`, in lower case.
pub(super) fn format_of(p: &Value) -> Option<String> {
    string(p, "format")
        .or_else(|| string(p, "path").and_then(|p| std::path::Path::new(&p).extension().map(|e| e.to_string_lossy().into_owned())))
        .map(|f| f.to_ascii_lowercase())
}

/// Whether a command call is one that draws and encodes frames.
pub fn is_rendered_export(cmd: &str, p: &Value) -> bool {
    cmd == CMD && get(p, "path").is_none_or(|v| v.is_null() || v.is_string()) && matches!(format_of(p).as_deref(), Some("gif" | "mp4" | "webm"))
}

#[cfg(target_arch = "wasm32")]
mod web {
    use serde_json::Value;

    use crate::{Result, Session, bad};

    /// The browser build has no encoders: nothing is prepared.
    pub enum RenderedExport {}

    impl RenderedExport {
        pub fn prepare(_: &Session, _: &Value) -> Result<RenderedExport> {
            Err(bad(super::CMD, "GIF, MP4 and WebM export need the desktop app or reissbrett-cli: the browser version has no encoder for them"))
        }

        pub fn run(self, _: &mut dyn FnMut(u32, u32) -> bool) -> Result<Value> {
            match self {}
        }
    }
}
#[cfg(target_arch = "wasm32")]
pub use web::RenderedExport;

#[cfg(not(target_arch = "wasm32"))]
pub use native::RenderedExport;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use base64::Engine as _;
    use reissbrett_color::ColorProfile;
    use reissbrett_doc::{Document, ExportFormat, ExportSetting, ExportSize, MotionClip, NodeId};
    use reissbrett_format::video_write::{Format, Writer, check};
    use reissbrett_geom::Rect;
    use serde_json::{Value, json};

    use super::super::document_at;
    use super::super::export::{pick_clip, usable_tracks};
    use super::{CMD, format_of};
    use crate::cmd::file::{backdrop_layers, drawn_layers, export_area, export_setting, quality_param};
    use crate::params::{f64_of, get, req_targets, string};
    use crate::{EngineError, Result, Session, bad};

    /// The most frames one video renders (a minute at 60 frames a second), and one GIF.
    const MAX_FRAMES: u32 = 3600;
    const MAX_GIF_FRAMES: u32 = 1000;
    /// The most pixels one export renders over all its frames, so a huge one is refused up front.
    const MAX_PIXELS: u64 = 2_000_000_000;
    const MAX_GIF_PIXELS: u64 = 256 << 20;
    const MAX_FPS: u32 = 60;
    /// Most GIF players slow down a frame shorter than 20 ms.
    const MAX_GIF_FPS: u32 = 50;
    const DEFAULT_QUALITY: u8 = 80;

    /// A checked `motion.export` of frames, with its own copy of the document.
    pub struct RenderedExport {
        /// The clip doesn't loop in this copy, so its end reads as the end and not as the start.
        doc: Document,
        clip: MotionClip,
        frame: NodeId,
        format: Format,
        fps: u32,
        quality: u8,
        /// Whether what is written repeats (a GIF) or is taken to (a video of a looping clip): the
        /// last frame then stays short of the end, which is the start again.
        repeats: bool,
        scale: f64,
        schedule: Vec<Slot>,
        path: Option<PathBuf>,
        warnings: Vec<String>,
    }

    /// One frame: the clip's time it shows, and from when to when (ms).
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Slot {
        at: f64,
        start: f64,
        end: f64,
    }

    /// The frames of `duration` ms at `fps` a second. What plays once ends on the clip's end state;
    /// a last frame shorter than `shortest` ms joins the one before it.
    fn schedule(duration: u32, fps: u32, shortest: f64, repeats: bool) -> Vec<Slot> {
        let (duration, step) = (f64::from(duration.max(1)), 1000.0 / f64::from(fps.max(1)));
        let mut count = ((duration / step - 1e-9).ceil() as u32).max(1);
        if count > 1 && duration - f64::from(count - 1) * step < shortest {
            count -= 1;
        }
        (0..count)
            .map(|i| {
                let (start, last) = (f64::from(i) * step, i + 1 == count);
                let at = if last && !repeats { duration } else { start };
                Slot { at, start, end: if last { duration } else { start + step } }
            })
            .collect()
    }

    fn name(format: Format) -> &'static str {
        match format {
            Format::Gif => "gif",
            Format::Mp4 => "mp4",
            Format::Webm => "webm",
        }
    }

    /// A whole number from 1 to `max`, `default` when `key` is absent.
    fn whole(p: &Value, key: &str, default: u32, max: u32) -> Result<u32> {
        match get(p, key) {
            None | Some(Value::Null) => Ok(default),
            Some(v) => f64_of(v)
                .filter(|n| n.fract() == 0.0 && *n >= 1.0 && *n <= f64::from(max))
                .map(|n| n as u32)
                .ok_or_else(|| bad(CMD, format!("`{key}` must be a whole number from 1 to {max}"))),
        }
    }

    /// The layer whose pictures are written: the one named, else the only top-level layer of a
    /// page that holds something the clip animates (of `current`, when it has any).
    fn frame_of(s: &Session, p: &Value, doc: &Document, clip: &MotionClip) -> Result<NodeId> {
        if get(p, "ids").is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty)) {
            let ids = req_targets(CMD, s, p)?;
            return match ids.as_slice() {
                [one] if doc.node(*one).is_some_and(|n| !n.is_page()) => Ok(*one),
                _ => Err(bad(CMD, "`ids` must name one layer, the frame to export")),
            };
        }
        let page = s.page()?;
        let tops: BTreeSet<(bool, NodeId)> = clip
            .tracks
            .iter()
            .filter_map(|t| {
                let on = doc.page_of(t.node)?;
                let top = std::iter::once(t.node).chain(doc.ancestors(t.node)).take_while(|&n| n != on).last()?;
                Some((on != page, top))
            })
            .collect();
        let here = tops.iter().next().is_some_and(|t| !t.0);
        let tops: Vec<NodeId> = tops.into_iter().filter(|t| !here || !t.0).map(|t| t.1).collect();
        match tops.as_slice() {
            [one] => Ok(*one),
            [] => Err(bad(CMD, format!("clip \"{}\" animates no layer: there is no animation to export", clip.name))),
            several => {
                let names: Vec<String> = several.iter().take(5).filter_map(|i| doc.node(*i)).map(|n| format!("\"{}\"", n.name)).collect();
                Err(bad(CMD, format!("`ids` is needed: the clip animates {} frames ({})", several.len(), names.join(", "))))
            }
        }
    }

    impl RenderedExport {
        /// Reads the call and refuses what can't be exported, without drawing a frame.
        pub fn prepare(s: &Session, p: &Value) -> Result<RenderedExport> {
            crate::cmd::refuse_unknown_params(CMD, p)?;
            crate::board::refuse_on_board(s, CMD)?;
            let format = match format_of(p).as_deref() {
                Some("gif") => Format::Gif,
                Some("mp4") => Format::Mp4,
                Some("webm") => Format::Webm,
                _ => return Err(bad(CMD, "`format`: gif|mp4|webm")),
            };
            let doc = s.doc()?;
            let clip = pick_clip(doc, p)?;
            let frame = frame_of(s, p, doc, &clip)?;
            let scope: BTreeSet<NodeId> = doc.subtree(frame).into_iter().collect();
            let mut warnings = Vec::new();
            usable_tracks(doc, &clip, Some(&scope), &mut warnings)?;

            let gif = format == Format::Gif;
            let fps = whole(p, "fps", if gif { 25 } else { 30 }, if gif { MAX_GIF_FPS } else { MAX_FPS })?;
            let quality = quality_param(CMD, p)?.unwrap_or(DEFAULT_QUALITY);
            let looping = match get(p, "loop") {
                None | Some(Value::Null) => clip.looping,
                Some(Value::Bool(b)) if gif => *b,
                Some(Value::Bool(_)) => return Err(bad(CMD, "`loop` is for GIF: a video file has no loop setting, the player decides")),
                Some(v) => return Err(bad(CMD, format!("`loop` must be true or false, not {v}"))),
            };
            let scale = match get(p, "scale") {
                None | Some(Value::Null) => 1.0,
                Some(v) => f64_of(v)
                    .filter(|x| *x > 0.0 && *x <= ExportSize::MAX_SCALE)
                    .ok_or_else(|| bad(CMD, format!("`scale` must be above 0 and at most {}", ExportSize::MAX_SCALE)))?,
            };
            let repeats = if gif { looping } else { clip.looping };
            let limit = if gif { MAX_GIF_FRAMES } else { MAX_FRAMES };
            // Counted before the frames are listed.
            let count = (u64::from(clip.duration) * u64::from(fps)).div_ceil(1000);
            if count > u64::from(limit) {
                return Err(bad(
                    CMD,
                    format!(
                        "{count} frames ({} ms at {fps} fps) is more than the {limit} one {} export renders: lower the frame rate or shorten the clip",
                        clip.duration,
                        name(format).to_ascii_uppercase()
                    ),
                ));
            }
            let schedule = schedule(clip.duration, fps, if gif { 20.0 } else { 1.0 }, repeats);
            let mut doc = doc.clone();
            if let Some(c) = doc.motion_clip_mut(clip.id) {
                c.looping = false;
            }
            let job = RenderedExport {
                doc,
                clip,
                frame,
                format,
                fps,
                quality,
                repeats,
                scale,
                schedule,
                path: string(p, "path").map(PathBuf::from),
                warnings,
            };
            // Said now, not after the frames are drawn (writing checks it again).
            if let Some(path) = &job.path {
                crate::file_access::allow(path, crate::file_access::Access::Write)?;
            }
            // The frame as it starts already shows a size nothing can hold.
            let start = document_at(&job.doc, job.clip.id, 0.0)?;
            if let Some(area) = export_area(&start, &[job.frame], &job.setting()?) {
                job.fits(area)?;
            }
            Ok(job)
        }

        fn setting(&self) -> Result<ExportSetting> {
            let mut setting = export_setting(CMD, ExportSetting::default(), &json!({}))?;
            setting.format = ExportFormat::Png;
            Ok(setting)
        }

        /// The picture size of `area`, when it and all the frames of it are within the limits.
        fn fits(&self, area: Rect) -> Result<(u32, u32)> {
            let (w, h) = reissbrett_render::area_pixels(area, self.scale);
            let (w, h) = (w.min(f64::from(u32::MAX)) as u32, h.min(f64::from(u32::MAX)) as u32);
            check(self.format, w, h, self.fps, self.quality).map_err(|e| bad(CMD, e))?;
            let (frames, max) = (self.schedule.len() as u64, if self.format == Format::Gif { MAX_GIF_PIXELS } else { MAX_PIXELS });
            if u64::from(w).saturating_mul(u64::from(h)).saturating_mul(frames) > max {
                return Err(bad(
                    CMD,
                    format!(
                        "{frames} frames of {w} × {h} pixels is more than one {} export renders ({max} pixels in all): use a smaller scale, a lower frame rate or a shorter clip",
                        name(self.format).to_ascii_uppercase()
                    ),
                ));
            }
            Ok((w, h))
        }

        /// How many frames there are.
        pub fn frames(&self) -> u32 {
            self.schedule.len() as u32
        }

        /// Draws and encodes the frames, writing the file (or returning it as base64 `data`): the
        /// command's result. `progress` hears the steps done and in all (each frame is measured,
        /// then drawn) and returns false to stop: then nothing is written.
        pub fn run(self, progress: &mut dyn FnMut(u32, u32) -> bool) -> Result<Value> {
            let stopped = || EngineError::Disabled(CMD.into(), "the export was stopped: no file was written".into());
            let setting = self.setting()?;
            let ids = [self.frame];
            let steps = 2 * self.frames();
            let mut done = 0;
            let mut step = |progress: &mut dyn FnMut(u32, u32) -> bool| {
                done += 1;
                progress(done, steps)
            };
            let mut area: Option<Rect> = None;
            for slot in &self.schedule {
                let now = document_at(&self.doc, self.clip.id, slot.at)?;
                if let Some(a) = export_area(&now, &ids, &setting) {
                    let grown = area.map_or(a, |b| b.union(a));
                    self.fits(grown)?;
                    area = Some(grown);
                }
                if !step(progress) {
                    return Err(stopped());
                }
            }
            let area = area.ok_or_else(|| EngineError::Disabled(CMD.into(), "nothing to export".into()))?;
            let (width, height) = self.fits(area)?;
            let drawn = drawn_layers(&self.doc, &ids, &setting);
            reissbrett_render::check_export_depth(&self.doc, &drawn).map_err(|e| EngineError::Other(e.to_string()))?;
            let backdrop = backdrop_layers(&self.doc, &ids);
            let encode_err = |e: String| EngineError::Other(format!("{} export failed: {e}", name(self.format).to_ascii_uppercase()));
            let mut writer = Writer::new(self.format, width, height, self.fps, self.quality, self.repeats).map_err(encode_err)?;
            let conversion = self.doc.color_profile.conversion_to(ColorProfile::Srgb);
            let (mut first, mut changes, mut see_through, mut translucent) = (None, false, false, false);
            // A GIF's delays are whole hundredths of a second: rounding the running time keeps them
            // from drifting.
            let cs = |ms: f64| (ms / 10.0).round() as u32;
            for slot in &self.schedule {
                let now = document_at(&self.doc, self.clip.id, slot.at)?;
                let mut pix = reissbrett_render::render_area_over(&now, &drawn, &backdrop, area, self.scale)
                    .ok_or_else(|| EngineError::Other("render failed (empty or too large)".into()))?;
                conversion.apply_pixels(pix.data_mut());
                let rgba = reissbrett_render::to_rgba8(&pix);
                see_through |= rgba.chunks_exact(4).any(|px| px.last() != Some(&255));
                translucent |= rgba.chunks_exact(4).any(|px| !matches!(px.last(), Some(0 | 255)));
                match &first {
                    None => first = Some(rgba.clone()),
                    Some(f) => changes |= *f != rgba,
                }
                writer.push(rgba, cs(slot.end).saturating_sub(cs(slot.start)).max(2)).map_err(encode_err)?;
                if !step(progress) {
                    return Err(stopped());
                }
            }
            if !changes {
                return Err(bad(
                    CMD,
                    format!(
                        "clip \"{}\" changes nothing in this frame at {} frames a second: there is no animation to export",
                        self.clip.name, self.fps
                    ),
                ));
            }
            let mut warnings = self.warnings.clone();
            match self.format {
                Format::Gif if translucent => warnings.push(
                    "GIF pixels are either opaque or clear: semi-transparent pixels (soft edges, a fading layer over nothing) lose their transparency"
                        .into(),
                ),
                Format::Mp4 | Format::Webm if see_through => {
                    warnings.push("the video has no transparency: what is see-through in the frame shows over white".into());
                }
                _ => {}
            }
            let (width, height) = writer.size();
            let bytes = writer.finish(u64::from(self.clip.duration.max(1))).map_err(encode_err)?;
            let node = self.doc.node(self.frame).map(|n| n.name.clone());
            let mut out = json!({
                "format": name(self.format),
                "clip": {"id": self.clip.id, "name": self.clip.name, "duration": self.clip.duration, "loop": self.clip.looping},
                "frame": {"id": self.frame, "name": node},
                "frames": self.frames(),
                "fps": self.fps,
                "width": width,
                "height": height,
                "warnings": warnings,
                "bytes": bytes.len(),
            });
            if self.format == Format::Gif {
                out["loop"] = json!(self.repeats);
            }
            match &self.path {
                Some(path) => {
                    // Written beside the file and renamed: a failed write leaves no part of a file.
                    crate::file_access::write(path, &bytes)?;
                    out["path"] = json!(path.to_string_lossy());
                }
                None => out["data"] = json!(base64::engine::general_purpose::STANDARD.encode(&bytes)),
            }
            Ok(out)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::schedule;

        #[test]
        fn frames_cover_the_clip_and_end_on_its_end_state_when_it_plays_once() {
            let once = schedule(1000, 10, 1.0, false);
            assert_eq!(once.len(), 10);
            assert_eq!((once[0].at, once[1].at, once[9].at, once[9].start, once[9].end), (0.0, 100.0, 1000.0, 900.0, 1000.0));
            let looping = schedule(1000, 10, 1.0, true);
            assert_eq!(looping[9].at, 900.0);
            // A last part too short for a GIF frame joins the one before.
            let short = schedule(1010, 10, 20.0, true);
            assert_eq!((short.len(), short[9].end), (10, 1010.0));
            assert_eq!(schedule(1, 30, 1.0, false).len(), 1);
        }
    }
}
