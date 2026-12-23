//! Writing rendered frames as an animated GIF, an H.264 MP4 or a VP9 WebM, for the motion export
//! (desktop only: the browser build carries no video encoders). The MP4 and WebM writers follow
//! FigCraft's `video.rs` (MIT/Apache-2.0), without its sound tracks.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use craft_color::{Matrix, Range, Ycbcr8};
use craft_media::matroska;

/// The most pixels a written picture has on a side.
pub const MAX_SIDE: u32 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gif,
    Mp4,
    Webm,
}

/// A file being written, one frame at a time.
pub struct Writer {
    drawn: (usize, usize),
    coded: (usize, usize),
    fps: u32,
    frames: u64,
    inner: Inner,
}

enum Inner {
    Gif { encoder: Box<image::codecs::gif::GifEncoder<Sink>>, out: Rc<RefCell<Vec<u8>>> },
    Mp4 { encoder: Box<craft_video::h264::Encoder>, packets: Vec<craft_video::h264::Packet>, conv: Ycbcr8 },
    Webm { encoder: Box<craft_video::vp9::Vp9Encoder>, mux: Box<matroska::MkvWriter<std::io::Cursor<Vec<u8>>>>, held: Option<(i64, bool, Vec<u8>)> },
}

/// Where the GIF encoder writes, so the bytes can be taken back once it is dropped.
struct Sink(Rc<RefCell<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Nanoseconds one frame shows.
fn frame_ns(fps: u32) -> u64 {
    (1e9 / f64::from(fps.max(1))).round() as u64
}

fn h264_config(width: u32, height: u32, fps: u32, quality: u8) -> craft_video::h264::EncoderConfig {
    use craft_video::h264::{EncoderConfig, PacketFormat, RateControl};
    let mut cfg = EncoderConfig::new(width, height, fps, 1);
    cfg.format = PacketFormat::LengthPrefixed;
    // No reordering: samples are written in presentation order.
    cfg.bframes = 0;
    // The encoder's default rate factor (23) at quality 80; above it, towards the finest rate a
    // level permits for this size and frame rate; below it, up to the coarsest.
    let q = f32::from(quality.clamp(1, 100));
    let crf = if q > 80.0 {
        let finest = (0..23u8)
            .find(|&crf| {
                cfg.rate = RateControl::Crf(f32::from(crf));
                cfg.level_idc().is_ok()
            })
            .unwrap_or(23);
        23.0 - (23.0 - f32::from(finest)) * (q - 80.0) / 20.0
    } else {
        23.0 + 28.0 * (80.0 - q) / 79.0
    };
    cfg.rate = RateControl::Crf(crf);
    cfg
}

/// Why `format` can't hold pictures of this size at this rate, checked before a frame is drawn.
pub fn check(format: Format, width: u32, height: u32, fps: u32, quality: u8) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(format!("the picture would be {width} × {height} pixels; it can be up to {MAX_SIDE} a side: use a smaller scale"));
    }
    if format == Format::Mp4 {
        let even = |n: u32| n.next_multiple_of(2);
        h264_config(even(width), even(height), fps, quality).level_idc().map_err(|e| {
            format!(
                "H.264 has no level for {width} × {height} pixels at {fps} frames a second ({e}): use a smaller scale, a lower frame rate or WebM"
            )
        })?;
    }
    Ok(())
}

impl Writer {
    /// A file of `width` × `height` frames at `fps` frames a second. `quality` is 1 to 100;
    /// `looping` is a GIF's repeat.
    pub fn new(format: Format, width: u32, height: u32, fps: u32, quality: u8, looping: bool) -> Result<Writer, String> {
        check(format, width, height, fps, quality)?;
        // MP4 and WebM hold 4:2:0 pictures: an odd side is coded one pixel larger.
        let coded = match format {
            Format::Gif => (width, height),
            Format::Mp4 | Format::Webm => (width.next_multiple_of(2), height.next_multiple_of(2)),
        };
        let inner = match format {
            Format::Gif => {
                let out = Rc::new(RefCell::new(Vec::new()));
                // The palette's sampling: 1 looks at every pixel, 30 at the fewest.
                let speed = 30 - (i32::from(quality.clamp(1, 100)) - 1) * 29 / 99;
                let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(Sink(out.clone()), speed);
                // Without the repeat block a GIF plays once.
                if looping {
                    encoder.set_repeat(image::codecs::gif::Repeat::Infinite).map_err(|e| e.to_string())?;
                }
                Inner::Gif { encoder: Box::new(encoder), out }
            }
            Format::Mp4 => {
                let encoder = craft_video::h264::Encoder::new(h264_config(coded.0, coded.1, fps, quality)).map_err(|e| e.to_string())?;
                Inner::Mp4 { encoder: Box::new(encoder), packets: Vec::new(), conv: Ycbcr8::new(Matrix::Bt709, Range::Limited) }
            }
            Format::Webm => {
                let config = craft_video::vp9::EncoderConfig {
                    width: coded.0,
                    height: coded.1,
                    frame_rate: f64::from(fps),
                    quality: quality.clamp(1, 100),
                    ..Default::default()
                };
                let mut spec = matroska::TrackSpec::new(matroska::TrackKind::Video, "V_VP9");
                spec.video_size = Some(coded);
                spec.default_duration_ns = Some(frame_ns(fps));
                // A tick is a thousandth of a frame, so a last frame cut short still has a length.
                let opts = matroska::MuxOptions { doc_type: "webm".into(), timestamp_scale: (frame_ns(fps) / 1000).max(1), ..Default::default() };
                let mux = matroska::MkvWriter::new(std::io::Cursor::new(Vec::new()), vec![spec], opts).map_err(|e| e.to_string())?;
                Inner::Webm { encoder: Box::new(craft_video::vp9::Vp9Encoder::new(config)), mux: Box::new(mux), held: None }
            }
        };
        Ok(Writer { drawn: (width as usize, height as usize), coded: (coded.0 as usize, coded.1 as usize), fps, frames: 0, inner })
    }

    /// The size of the pictures the file holds.
    pub fn size(&self) -> (u32, u32) {
        (self.coded.0 as u32, self.coded.1 as u32)
    }

    /// The next frame: `width` × `height` straight RGBA pixels, row by row. `delay_cs` is how long
    /// a GIF shows it, in hundredths of a second. MP4 and WebM have no transparency: what isn't
    /// opaque shows over white.
    pub fn push(&mut self, rgba: Vec<u8>, delay_cs: u32) -> Result<(), String> {
        let ((w, h), (cw, ch)) = (self.drawn, self.coded);
        if rgba.len() != w * h * 4 {
            return Err(format!("a frame of {w} × {h} pixels takes {} bytes, not {}", w * h * 4, rgba.len()));
        }
        // A pixel over white, the picture's edge repeated into the padding.
        let px = |x: usize, y: usize| -> [u8; 3] {
            let i = (y.min(h - 1) * w + x.min(w - 1)) * 4;
            let a = u32::from(rgba.get(i + 3).copied().unwrap_or(0));
            std::array::from_fn(|c| ((u32::from(rgba.get(i + c).copied().unwrap_or(0)) * a + 255 * (255 - a) + 127) / 255) as u8)
        };
        match &mut self.inner {
            Inner::Gif { encoder, .. } => {
                let picture = image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("the frame has the wrong size")?;
                let delay = image::Delay::from_numer_denom_ms(delay_cs.saturating_mul(10), 1);
                encoder.encode_frame(image::Frame::from_parts(picture, 0, 0, delay)).map_err(|e| e.to_string())?;
            }
            Inner::Mp4 { encoder, packets, conv } => {
                let (mut luma, mut blue, mut red) = (vec![0u8; cw * ch], vec![0u8; cw * ch / 4], vec![0u8; cw * ch / 4]);
                for by in (0..ch).step_by(2) {
                    for bx in (0..cw).step_by(2) {
                        let mut sum = [0u32; 3];
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let [r, g, b] = px(bx + dx, by + dy);
                            if let Some(y) = luma.get_mut((by + dy) * cw + bx + dx) {
                                *y = conv.rgb_to_ycbcr(r, g, b)[0];
                            }
                            sum = [sum[0] + u32::from(r), sum[1] + u32::from(g), sum[2] + u32::from(b)];
                        }
                        let mean = |c: u32| ((c + 2) / 4) as u8;
                        let [_, cb, cr] = conv.rgb_to_ycbcr(mean(sum[0]), mean(sum[1]), mean(sum[2]));
                        let c = by / 2 * (cw / 2) + bx / 2;
                        if let (Some(u), Some(v)) = (blue.get_mut(c), red.get_mut(c)) {
                            (*u, *v) = (cb, cr);
                        }
                    }
                }
                let frame = craft_video::h264::YuvFrame { y: &luma, u: &blue, v: &red, y_stride: cw, uv_stride: cw / 2 };
                packets.extend(encoder.encode(&frame, self.frames as i64).map_err(|e| e.to_string())?);
            }
            Inner::Webm { encoder, mux, held } => {
                let mut opaque = Vec::with_capacity(cw * ch * 4);
                for y in 0..ch {
                    for x in 0..cw {
                        let [r, g, b] = px(x, y);
                        opaque.extend_from_slice(&[r, g, b, 255]);
                    }
                }
                let (luma, cb, cr) = craft_video::vp9::rgba_to_yuv420(&opaque, cw as u32, ch as u32, false);
                let data = encoder.encode_yuv420(&luma, &cb, &cr);
                // A profile 0 frame header: the frame_type bit is 0 for a key frame.
                let key = data.first().is_some_and(|b| b & 0b0000_1100 == 0);
                // The frame before shows a whole frame: one follows it.
                if let Some((pts, key, data)) = held.take() {
                    mux.write_frame(0, pts, key, &data, Some(frame_ns(self.fps))).map_err(|e| e.to_string())?;
                }
                let at = i64::try_from(self.frames.saturating_mul(frame_ns(self.fps))).map_err(|e| e.to_string())?;
                *held = Some((at, key, data));
            }
        }
        self.frames += 1;
        Ok(())
    }

    /// The finished file. An MP4 or WebM plays for `millis`: the last frame ends there, within its
    /// own frame (a GIF's length is the sum of its delays).
    pub fn finish(self, millis: u64) -> Result<Vec<u8>, String> {
        if self.frames == 0 {
            return Err("a video needs at least one frame".into());
        }
        let (coded, fps, frames) = (self.coded, self.fps, self.frames);
        match self.inner {
            Inner::Gif { encoder, out } => {
                // Dropping the encoder writes the GIF's end.
                drop(encoder);
                Ok(out.take())
            }
            Inner::Webm { mut mux, held, .. } => {
                if let Some((pts, key, data)) = held {
                    let tick = (frame_ns(fps) / 1000).max(1);
                    let shows = millis.saturating_mul(1_000_000).saturating_sub(u64::try_from(pts).unwrap_or(0)).clamp(tick, frame_ns(fps));
                    mux.write_frame(0, pts, key, &data, Some(shows)).map_err(|e| e.to_string())?;
                }
                Ok(mux.finish().map_err(|e| e.to_string())?.into_inner())
            }
            Inner::Mp4 { mut encoder, mut packets, .. } => {
                use craft_media::isobmff::{AvcConfig, Brand, Mp4Writer, SampleEntry, TrackConfig, WriteSample, WriterOptions};
                // Ticks of a frame: the track counts `fps × 1000` a second, a millisecond `fps` ticks.
                const FRAME: u64 = 1000;
                let err = |e: &dyn std::fmt::Display| e.to_string();
                packets.extend(encoder.flush());
                let full = frames * FRAME;
                let total = millis.saturating_mul(u64::from(fps)).clamp(full - FRAME + 1, full);
                let last = u32::try_from(total - (full - FRAME)).map_err(|e| err(&e))?;
                let avcc = AvcConfig::parse(&encoder.avcc()).map_err(|e| err(&e))?;
                let side = |s: usize| u16::try_from(s).map_err(|e| err(&e));
                let entry = SampleEntry::avc(avcc, side(coded.0)?, side(coded.1)?);
                let mut mux = Mp4Writer::new(std::io::Cursor::new(Vec::new()), WriterOptions::new(Brand::Mp4)).map_err(|e| err(&e))?;
                let timescale = fps.checked_mul(FRAME as u32).ok_or("the frame rate is too high")?;
                let track = mux.add_track(TrackConfig::new(entry, timescale)).map_err(|e| err(&e))?;
                let count = packets.len();
                for (i, p) in packets.iter().enumerate() {
                    let duration = if i + 1 == count { last } else { FRAME as u32 };
                    mux.write_sample(track, WriteSample { data: &p.data, duration, composition_offset: 0, is_sync: p.keyframe })
                        .map_err(|e| err(&e))?;
                }
                Ok(mux.finish().map_err(|e| err(&e))?.into_inner())
            }
        }
    }
}
