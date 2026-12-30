//! Makes pictures and videos small before they are sent. Pictures are drawn again as WebP, which also takes out where a
//! photo was made. Videos are shrunk with ffmpeg where the computer has it.

use std::{io::{Cursor, Read}, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::Ordering::Relaxed, time::Duration};

use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage, imageops::FilterType};
use serde_json::{Map, Value, json};

use crate::{io::Progress, lang::t, model::*};

pub const SIDE: u32 = 2560;
pub const THUMB: u32 = 720;
/// The most pixels a picture may have, so a prepared file can't fill the memory.
const PIXELS: u64 = 120_000_000;
const ANIMATION_BYTES: u64 = 64 << 20;
fn animation_frames(w: u32, h: u32) -> usize {
    let frame = u64::from(w).saturating_mul(u64::from(h)).saturating_mul(4);
    (ANIMATION_BYTES / frame.max(1)).min(400) as usize
}

pub struct Ready { pub data: Vec<u8>, pub name: String, pub kind: FileKind, pub width: Option<u32>, pub height: Option<u32>, pub duration: Option<f64>, pub hash: Option<String>, pub thumb: Option<Vec<u8>>, pub before: u64 }
impl Ready {
    pub fn meta(&self, thumb: Option<Id>) -> Map<String, Value> {
        let v = json!({"name": self.name, "kind": self.kind, "width": self.width, "height": self.height, "duration": self.duration, "hash": self.hash, "thumbId": thumb, "originalSize": self.before});
        v.as_object().cloned().unwrap_or_default().into_iter().filter(|x| !x.1.is_null()).collect()
    }
}
fn ext(name: &str) -> String { name.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase()) }
pub fn kind_of(name: &str) -> FileKind {
    match ext(name).as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => FileKind::Image,
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" => FileKind::Video,
        "mp3" | "m4a" | "ogg" | "opus" | "wav" | "flac" | "aac" => FileKind::Audio,
        _ => FileKind::File,
    }
}
fn rename(n: &str, e: &str) -> String { format!("{}.{e}", n.rsplit_once('.').filter(|x| x.1.len() <= 5 && !x.0.is_empty()).map_or(n, |x| x.0)) }
fn fit(w: u32, h: u32, max: u32) -> (u32, u32) { let k = (max as f64 / w.max(h).max(1) as f64).min(1.0); (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1)) }

/// Reads a picture the right way up.
pub fn decode(data: &[u8]) -> Option<DynamicImage> {
    let r = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut d = r.into_decoder().ok()?;
    let (w, h) = d.dimensions();
    if w as u64 * h as u64 > PIXELS || w == 0 || h == 0 { return None; }
    let turn = d.orientation().ok();
    let mut i = DynamicImage::from_decoder(d).ok()?;
    if let Some(x) = turn { i.apply_orientation(x); }
    Some(i)
}
/// A picture for the screen at no more than `max` on its longer side: blue, green, red, alpha, as the graphics card wants it.
/// Moving pictures come as several frames with how long each one stays.
pub fn frames(data: &[u8], max: u32) -> Option<Vec<(RgbaImage, u32)>> {
    let flip = |mut i: RgbaImage| { for p in i.chunks_exact_mut(4) { p.swap(0, 2); } i };
    let small = |i: RgbaImage| { let (w, h) = fit(i.width(), i.height(), max); if (w, h) == i.dimensions() { i } else { resize(&i, w, h) } };
    if image::guess_format(data).ok() == Some(ImageFormat::Gif) {
        let d = image::codecs::gif::GifDecoder::new(Cursor::new(data)).ok()?;
        let (w, h) = d.dimensions();
        if w as u64 * h as u64 > PIXELS / 4 { return None; }
        let (sw, sh) = fit(w, h, max);
        let mut out: Vec<(RgbaImage, u32)> = vec![];
        for f in d.into_frames().take(animation_frames(sw, sh)) {
            let Ok(f) = f else { break };
            let ms = f.delay().numer_denom_ms();
            out.push((flip(small(f.into_buffer())), (ms.0 / ms.1.max(1)).max(20)));
        }
        return (!out.is_empty()).then_some(out);
    }
    if data.get(12..16) == Some(b"VP8X") && data.get(20).is_some_and(|f| f & 2 != 0) && let Ok(d) = image::codecs::webp::WebPDecoder::new(Cursor::new(data)) {
        let (w, h) = d.dimensions();
        if w as u64 * h as u64 > PIXELS / 4 { return None; }
        let (sw, sh) = fit(w, h, max);
        let out: Vec<_> = d.into_frames().take(animation_frames(sw, sh)).map_while(Result::ok).map(|f| { let ms = f.delay().numer_denom_ms(); (flip(small(f.into_buffer())), (ms.0 / ms.1.max(1)).max(20)) }).collect();
        if !out.is_empty() { return Some(out); }
    }
    Some(vec![(flip(small(decode(data)?.into_rgba8())), 0)])
}
pub fn resize(i: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    // Halving first is quick, and the last step is the careful one.
    if i.width() > w * 4 { let half = image::imageops::thumbnail(i, w * 2, h * 2); return image::imageops::resize(&half, w, h, FilterType::CatmullRom); }
    image::imageops::resize(i, w, h, FilterType::CatmullRom)
}
/// WebP. Screenshots with few colours are often smaller, and sharper, without loss.
pub fn webp(i: &RgbaImage, quality: f32) -> Option<Vec<u8>> {
    let take = |f: &dyn Fn(*mut *mut u8) -> usize| { let mut p: *mut u8 = std::ptr::null_mut(); let n = f(&mut p); if n == 0 || p.is_null() { return None; } let v = unsafe { std::slice::from_raw_parts(p, n) }.to_vec(); unsafe { libwebp_sys::WebPFree(p.cast()) }; Some(v) };
    let (w, h, line) = (i.width() as i32, i.height() as i32, i.width() as i32 * 4);
    let lossy = take(&|o| unsafe { libwebp_sys::WebPEncodeRGBA(i.as_ptr(), w, h, line, quality, o) })?;
    if few_colours(i) && let Some(x) = take(&|o| unsafe { libwebp_sys::WebPEncodeLosslessRGBA(i.as_ptr(), w, h, line, o) }) && x.len() <= lossy.len() * 5 / 4 { return Some(x); }
    Some(lossy)
}
fn few_colours(i: &RgbaImage) -> bool { let mut seen = std::collections::HashSet::new(); let step = (i.len() / 4 / 20_000).max(1); for p in i.pixels().step_by(step) { seen.insert(p.0); if seen.len() > 3000 { return false; } } true }
/// A few bytes that become a soft preview while the real picture loads.
fn hash(i: &RgbaImage) -> String { let (w, h) = fit(i.width(), i.height(), 90); let s = image::imageops::thumbnail(i, w, h); b64(&thumbhash::rgba_to_thumb_hash(w as usize, h as usize, s.as_raw())) }
pub fn soft(hash: &str) -> Option<RgbaImage> { let (w, h, mut d) = thumbhash::thumb_hash_to_rgba(&un64(hash)?).ok()?; for p in d.chunks_exact_mut(4) { p.swap(0, 2); } RgbaImage::from_raw(w as u32, h as u32, d) }
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64(d: &[u8]) -> String { let mut s = String::new(); for c in d.chunks(3) { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; for i in 0..4 { s.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); } } s }
pub fn un64(s: &str) -> Option<Vec<u8>> { let (mut out, mut n, mut bits) = (vec![], 0u32, 0); for c in s.bytes().filter(|c| *c != b'=') { n = n << 6 | B64.iter().position(|x| *x == c)? as u32; bits += 6; if bits >= 8 { bits -= 8; out.push((n >> bits) as u8); } } Some(out) }

pub fn picture(data: Vec<u8>, name: &str) -> Ready {
    let before = data.len() as u64;
    let kind = image::guess_format(&data).ok();
    let Some(i) = decode(&data) else { return Ready { name: name.into(), kind: FileKind::File, width: None, height: None, duration: None, hash: None, thumb: None, before, data } };
    let gif = kind == Some(ImageFormat::Gif);
    let (sw, sh) = (i.width(), i.height());
    let (w, h) = fit(sw, sh, SIDE);
    let mut full = i.into_rgba8();
    if (w, h) != (sw, sh) { full = resize(&full, w, h); }
    let soft = hash(&full);
    let thumb = (w.max(h) > THUMB * 5 / 4 || gif && before > 300_000).then(|| { let (a, b) = fit(w, h, THUMB); webp(&resize(&full, a, b), 76.0) }).flatten();
    let (mut out, mut called) = (None, name.to_string());
    // A GIF may move, so it stays as it is.
    if !gif && let Some(x) = webp(&full, if kind == Some(ImageFormat::Png) { 90.0 } else { 82.0 }) {
        let plain = matches!(kind, Some(ImageFormat::Png | ImageFormat::WebP));
        if !(plain && w == sw && x.len() as u64 >= before) { (out, called) = (Some(x), rename(name, "webp")); }
    }
    let (w, h) = if gif { (sw, sh) } else { (w, h) };
    Ready { data: out.unwrap_or(data), name: called, kind: FileKind::Image, width: Some(w), height: Some(h), duration: None, hash: Some(soft), thumb, before }
}
/// A square for someone's round picture.
pub fn face(data: &[u8]) -> Option<Vec<u8>> {
    let i = decode(data)?.into_rgba8();
    let s = i.width().min(i.height());
    let cut = image::imageops::crop_imm(&i, (i.width() - s) / 2, (i.height() - s) / 2, s, s).to_image();
    webp(&resize(&cut, 256, 256), 84.0)
}

/// The longer side of an emoji. It is shown at 20 to 48 points, so this stays sharp on the finest screens.
pub const EMOJI: u32 = 128;
/// The server takes no more than this.
pub const EMOJI_MAX: usize = 256_000;
/// A picture of any size, made into an emoji: empty edges cut off, drawn small, saved as WebP. One that moves keeps moving.
/// Gives the file and its size on screen.
pub fn emoji(data: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let bad = || t("This picture can't be read", "Không đọc được ảnh này").to_string();
    let mut l = frames(data, 320).ok_or_else(bad)?;
    for f in &mut l { for p in f.0.chunks_exact_mut(4) { p.swap(0, 2); } }
    // The part that shows something in at least one frame.
    let (w, h) = l[0].0.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (i, _) in &l { for (x, y, p) in i.enumerate_pixels() { if p.0[3] > 8 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1); } } }
    if x1 <= x0 || y1 <= y0 { return Err(t("This picture is empty", "Ảnh này trống trơn").into()); }
    for f in &mut l { f.0 = image::imageops::crop_imm(&f.0, x0, y0, x1 - x0, y1 - y0).to_image(); }
    let (w, h) = (x1 - x0, y1 - y0);
    if l.len() == 1 {
        let (a, b) = fit(w, h, EMOJI);
        let s = if (a, b) == (w, h) { l.remove(0).0 } else { resize(&l[0].0, a, b) };
        for q in [90.0, 75.0, 50.0] { if let Some(d) = webp(&s, q) && d.len() <= EMOJI_MAX { return Ok((d, a, b)); } }
        return Err(bad());
    }
    // Fewer and smaller frames, until it is light enough to sit in every comment.
    for (side, most, q) in [(EMOJI, 60, 78.0), (96, 48, 70.0), (72, 36, 60.0), (56, 24, 45.0)] {
        let (a, b) = fit(w, h, side);
        let k = l.len().div_ceil(most);
        let v: Vec<(RgbaImage, u32)> = l.chunks(k).map(|c| (resize(&c[0].0, a, b), c.iter().map(|f| f.1).sum())).collect();
        if let Some(d) = moving(&v, q) && d.len() <= EMOJI_MAX * if side == 56 { 1 } else { 3 } / if side == 56 { 1 } else { 5 } { return Ok((d, a, b)); }
    }
    Err(t("This moving picture is too heavy", "Ảnh động này nặng quá").into())
}
/// Several pictures as one WebP that plays for ever.
fn moving(l: &[(RgbaImage, u32)], quality: f32) -> Option<Vec<u8>> {
    use libwebp_sys::*;
    let (w, h) = l.first()?.0.dimensions();
    let mut c = WebPConfig::new_with_preset(WebPPreset::WEBP_PRESET_PICTURE, quality).ok()?;
    c.method = 4;
    // SAFETY: every pointer comes from the library itself and is given back to it, also when a step fails.
    unsafe {
        let mut o: WebPAnimEncoderOptions = std::mem::zeroed();
        if WebPAnimEncoderOptionsInitInternal(&mut o, WEBP_MUX_ABI_VERSION as i32) == 0 { return None; }
        (o.anim_params.loop_count, o.minimize_size, o.allow_mixed) = (0, 1, 1);
        let e = WebPAnimEncoderNewInternal(w as i32, h as i32, &o, WEBP_MUX_ABI_VERSION as i32);
        if e.is_null() { return None; }
        let (mut at, mut fine) = (0i32, true);
        for (i, ms) in l {
            let Ok(mut p) = WebPPicture::new() else { fine = false; break };
            (p.width, p.height, p.use_argb) = (w as i32, h as i32, 1);
            fine = i.dimensions() == (w, h) && WebPPictureImportRGBA(&mut p, i.as_ptr(), w as i32 * 4) != 0 && WebPAnimEncoderAdd(e, &mut p, at, &c) != 0;
            WebPPictureFree(&mut p);
            if !fine { break; }
            at += (*ms).clamp(20, 10_000) as i32;
        }
        let mut out = None;
        if fine && WebPAnimEncoderAdd(e, std::ptr::null_mut(), at, std::ptr::null()) != 0 {
            let mut d: WebPData = std::mem::zeroed();
            if WebPAnimEncoderAssemble(e, &mut d) != 0 && !d.bytes.is_null() { out = Some(std::slice::from_raw_parts(d.bytes, d.size).to_vec()); }
            WebPDataClear(&mut d);
        }
        WebPAnimEncoderDelete(e);
        out
    }
}

// ---- video
fn tool(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.into() };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(&file)).find(|p| p.is_file())
}
fn command(p: &Path) -> Command {
    let mut c = Command::new(p);
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Info { pub width: u32, pub height: u32, pub seconds: f64, pub codec: String }
fn probe(p: &Path) -> Option<Info> {
    let o = command(&tool("ffprobe")?).args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,codec_name:stream_side_data=rotation:format=duration", "-of", "json"]).arg(p).stdout(Stdio::piped()).output().ok()?;
    let v: Value = serde_json::from_slice(&o.stdout).ok()?;
    let s = &v["streams"][0];
    let (mut w, mut h) = (s["width"].as_u64()? as u32, s["height"].as_u64()? as u32);
    if s["side_data_list"].as_array().is_some_and(|l| l.iter().any(|x| x["rotation"].as_i64().is_some_and(|r| r % 180 != 0))) { std::mem::swap(&mut w, &mut h); }
    Some(Info { width: w, height: h, seconds: v["format"]["duration"].as_str()?.parse().ok()?, codec: s["codec_name"].as_str().unwrap_or("").into() })
}
/// A size and bit rate that look right and still fit the limit.
pub fn plan(w: u32, h: u32, seconds: f64) -> Option<(u32, u32, u64)> {
    let room = (MAX_FILE as f64 * 0.92 * 8.0) / seconds.max(1.0) - 128_000.0;
    for (side, ideal) in [(1920u32, 3_800_000.0), (1280, 2_000_000.0), (960, 1_100_000.0), (640, 600_000.0)] {
        if seconds > 60.0 && side == 1920 { continue; }
        let (a, b) = fit(w, h, side);
        let want = (ideal * (a as f64 * b as f64 / (side as f64 * side as f64 * 9.0 / 16.0)).min(1.3)).max(250_000.0);
        if room >= want * 0.6 { return Some(((a / 2).max(1) * 2, (b / 2).max(1) * 2, want.min(room) as u64)); }
    }
    None
}
pub fn video(path: &Path, name: &str, tell: &Progress) -> Result<Ready, String> {
    let size = std::fs::metadata(path).map_err(|_| cant_read())?.len();
    let read = |p: &Path| std::fs::read(p).map_err(|_| cant_read());
    let info = probe(path);
    let mut out = Ready { data: vec![], name: name.into(), kind: FileKind::Video, width: None, height: None, duration: None, hash: None, thumb: None, before: size };
    let ff = tool("ffmpeg");
    if let Some(i) = &info { (out.width, out.height, out.duration) = (Some(i.width), Some(i.height), Some(i.seconds)); }
    if let (Some(ff), Some(i)) = (&ff, &info) {
        let o = command(ff).args(["-v", "error", "-ss", &format!("{:.2}", (i.seconds * 0.1).min(1.0)), "-i"]).arg(path).args(["-frames:v", "1", "-vf", &format!("scale='min({THUMB},iw)':-2"), "-f", "image2pipe", "-c:v", "png", "-"]).stdout(Stdio::piped()).output();
        if let Ok(o) = o && let Some(p) = decode(&o.stdout) { let p = p.into_rgba8(); out.hash = Some(hash(&p)); out.thumb = webp(&p, 76.0); }
        let Some((w, h, rate)) = plan(i.width, i.height, i.seconds) else { return Err(t("This video is too long to store for free. Paste a YouTube or Drive link instead.", "Video dài quá nên không lưu miễn phí được. Hãy dán link YouTube hoặc Drive.").into()) };
        let now = size as f64 * 8.0 / i.seconds.max(0.1);
        let fine = i.codec == "h264" && ext(name) == "mp4" && now < rate as f64 * 1.5 && size <= MAX_FILE;
        if !fine {
            let tmp = std::env::temp_dir().join(format!("raftmates-{}.mp4", Id::new()));
            let made = convert(ff, path, &tmp, i, (w, h, rate), tell);
            let r = match made { Ok(()) => read(&tmp), Err(e) => Err(e) };
            let _ = std::fs::remove_file(&tmp);
            match r {
                Ok(d) if (d.len() as u64) < size || size > MAX_FILE || i.codec != "h264" => { if d.len() as u64 > MAX_FILE { return Err(too_big()); } (out.width, out.height, out.name, out.data) = (Some(w), Some(h), rename(name, "mp4"), d); return Ok(out); }
                Err(e) if tell.stop.load(Relaxed) => return Err(e),
                _ => {}
            }
        }
    }
    if size > MAX_FILE { return Err(too_big()); }
    out.data = read(path)?;
    Ok(out)
}
fn convert(ff: &Path, from: &Path, to: &Path, i: &Info, (w, h, rate): (u32, u32, u64), tell: &Progress) -> Result<(), String> {
    let bad = || t("This video can't be read", "Không đọc được video này").to_string();
    let k = |n: u64| format!("{}k", n / 1000);
    let mut c = command(ff).args(["-v", "error", "-y", "-i"]).arg(from).args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &format!("scale={w}:{h}"), "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-b:v", &k(rate), "-maxrate", &k(rate * 3 / 2), "-bufsize", &k(rate * 2), "-c:a", "aac", "-b:a", "128k", "-map_metadata", "-1", "-movflags", "+faststart", "-progress", "pipe:1"]).arg(to).stdout(Stdio::piped()).spawn().map_err(|_| bad())?;
    let mut o = c.stdout.take().ok_or_else(bad)?;
    tell.total.store(1000, Relaxed);
    let (mut buf, mut text) = ([0u8; 1024], String::new());
    loop {
        if tell.stop.load(Relaxed) { let _ = c.kill(); let _ = c.wait(); return Err(String::new()); }
        match o.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => text.push_str(&String::from_utf8_lossy(&buf[..n])) }
        if let Some(us) = text.rmatch_indices("out_time_us=").next().and_then(|(at, _)| text[at + 12..].lines().next()?.trim().parse::<f64>().ok()) { tell.sent.store((us / 1e6 / i.seconds.max(0.1) * 1000.0).clamp(0.0, 1000.0) as u64, Relaxed); }
        if text.len() > 4000 { let mut n = text.len() - 1000; while !text.is_char_boundary(n) { n += 1; } text.drain(..n); }
    }
    for _ in 0..200 { match c.try_wait() { Ok(Some(s)) => return if s.success() { Ok(()) } else { Err(bad()) }, _ => std::thread::sleep(Duration::from_millis(50)) } }
    let _ = c.kill();
    Err(bad())
}
fn cant_read() -> String { t("This file can't be read", "Không đọc được file này").into() }
fn too_big() -> String { t("This file is too large (60 MB at most). Paste a YouTube or Drive link instead.", "File quá lớn (tối đa 60 MB). Hãy dán link YouTube hoặc Drive.").into() }
/// Any file, made ready to send.
pub fn file(path: &Path, tell: &Progress) -> Result<Ready, String> {
    let name = path.file_name().map_or("file".into(), |n| n.to_string_lossy().to_string());
    let m = std::fs::metadata(path).map_err(|_| cant_read())?;
    if m.is_dir() { return Err(t("A folder can't be sent. Zip it first.", "Không gửi được thư mục. Hãy nén thành zip trước.").into()); }
    if m.len() == 0 { return Err(t("This file is empty", "File này trống").into()); }
    match kind_of(&name) {
        FileKind::Video => video(path, &name, tell),
        k => {
            if m.len() > MAX_FILE * if k == FileKind::Image { 3 } else { 1 } { return Err(too_big()); }
            let data = std::fs::read(path).map_err(|_| cant_read())?;
            let r = if k == FileKind::Image { picture(data, &name) } else { Ready { data, name, kind: k, width: None, height: None, duration: None, hash: None, thumb: None, before: m.len() } };
            if r.data.len() as u64 > MAX_FILE { Err(too_big()) } else { Ok(r) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn photo(w: u32, h: u32) -> RgbaImage { RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 7 % 251) as u8 ^ (y % 13) as u8, (y * 3 % 241) as u8, ((x + y) % 255) as u8, 255])) }
    fn png(i: &RgbaImage) -> Vec<u8> { let mut o = Cursor::new(vec![]); i.write_to(&mut o, ImageFormat::Png).unwrap(); o.into_inner() }
    #[test]
    fn a_big_picture_gets_small() {
        let p = png(&photo(4000, 1000));
        let n = p.len();
        let r = picture(p, "ảnh.chụp.PNG");
        assert_eq!((r.kind, r.width, r.height), (FileKind::Image, Some(2560), Some(640)));
        assert_eq!(r.name, "ảnh.chụp.webp");
        assert!(r.data.len() < n && r.before == n as u64);
        assert_eq!(image::guess_format(&r.data).unwrap(), ImageFormat::WebP);
        let t = decode(r.thumb.as_ref().unwrap()).unwrap();
        assert_eq!((t.width(), t.height()), (720, 180));
        let s = soft(r.hash.as_ref().unwrap()).unwrap();
        assert!(s.width() == 32 && s.height() < 16);
        assert_eq!(r.meta(None).get("thumbId"), None);
    }
    #[test]
    fn flat_pictures_stay_sharp() {
        let i = RgbaImage::from_fn(600, 400, |x, y| if (x / 20 + y / 20) % 2 == 0 { image::Rgba([255, 107, 53, 255]) } else { image::Rgba([255, 255, 255, 0]) });
        let r = picture(png(&i), "a.png");
        assert!(r.thumb.is_none());
        let back = decode(&r.data).unwrap().into_rgba8();
        assert_eq!(back.get_pixel(5, 5), i.get_pixel(5, 5));
        assert_eq!(back.get_pixel(25, 5).0[3], 0);
    }
    #[test]
    fn a_turned_photo_stands_up() {
        // A JPEG with the EXIF note "turn me by 90 degrees".
        let mut o = Cursor::new(vec![]);
        DynamicImage::ImageRgba8(photo(80, 40)).to_rgb8().write_to(&mut o, ImageFormat::Jpeg).unwrap();
        let j = o.into_inner();
        let exif: &[u8] = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut d = j[..2].to_vec();
        d.extend([0xff, 0xe1]); d.extend(((exif.len() + 2) as u16).to_be_bytes()); d.extend(exif); d.extend(&j[2..]);
        let r = picture(d, "IMG.jpg");
        assert_eq!((r.width, r.height), (Some(40), Some(80)));
        assert!(!r.data.windows(4).any(|w| w == b"Exif"));
    }
    #[test]
    fn broken_and_odd_files() {
        let r = picture(b"not a picture at all".to_vec(), "x.png");
        assert_eq!((r.kind, r.name.as_str(), r.data.len()), (FileKind::File, "x.png", 20));
        assert!(frames(b"junk", 100).is_none() && face(b"junk").is_none() && soft("!!").is_none() && soft("").is_none());
        assert_eq!([kind_of("a.MP4"), kind_of("b.pdf"), kind_of("c"), kind_of("d.Flac")], [FileKind::Video, FileKind::File, FileKind::File, FileKind::Audio]);
        for n in 0..20 { let d: Vec<u8> = (0..n).map(|x| (x * 37) as u8).collect(); assert_eq!(un64(&b64(&d)).unwrap(), d); }
        let dir = std::env::temp_dir().join(format!("raftmates-shrink-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("e.txt"), b"").unwrap();
        assert!(file(&dir, &Progress::default()).is_err() && file(&dir.join("e.txt"), &Progress::default()).is_err() && file(&dir.join("none"), &Progress::default()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn moving_pictures_keep_moving() {
        let mut o = vec![];
        { let mut e = image::codecs::gif::GifEncoder::new(&mut o); for n in 0..3 { e.encode_frame(image::Frame::from_parts(RgbaImage::from_pixel(60, 30, image::Rgba([n * 80, 0, 200, 255])), 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap(); } }
        let f = frames(&o, 30).unwrap();
        assert_eq!((f.len(), f[0].0.dimensions(), f[1].1), (3, (30, 15), 100));
        assert_eq!(f[2].0.get_pixel(3, 3).0[0], 200, "blue comes first");
        assert_eq!(picture(o.clone(), "x.gif").data, o);
        assert_eq!(decode(&face(&o).unwrap()).unwrap().width(), 256);
    }
    #[test]
    fn a_huge_picture_becomes_a_light_emoji() {
        // A 24-megapixel photo and a drawing lost in a sea of nothing.
        let p = png(&photo(6000, 4000));
        let (d, w, h) = emoji(&p).unwrap();
        assert_eq!((w, h), (128, 85));
        assert!(d.len() < 12_000 && p.len() > 1_000_000, "{} of {}", d.len(), p.len());
        let i = RgbaImage::from_fn(2000, 2000, |x, y| if (900..1100).contains(&x) && (950..1050).contains(&y) { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        let (d, w, h) = emoji(&png(&i)).unwrap();
        assert!((w, h) == (32, 16) || (w, h) == (33, 17) || (w, h) == (34, 18), "{w} {h}: cut to what shows");
        assert!(d.len() < 1000);
        // Small ones are not blown up, and see-through stays see-through.
        let s = RgbaImage::from_fn(40, 40, |x, y| if (x as i32 - 20).pow(2) + (y as i32 - 20).pow(2) < 390 { image::Rgba([0, 90, 200, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        let (d, w, h) = emoji(&png(&s)).unwrap();
        assert_eq!((w, h), (39, 39));
        assert_eq!(decode(&d).unwrap().into_rgba8().get_pixel(0, 0).0[3], 0);
        assert!(emoji(&png(&RgbaImage::new(50, 50))).is_err() && emoji(b"<svg/>").is_err() && emoji(b"").is_err());
    }
    #[test]
    fn a_moving_emoji_keeps_moving_and_gets_light() {
        let mut o = vec![];
        { let mut e = image::codecs::gif::GifEncoder::new_with_speed(&mut o, 30); for n in 0..90u32 { let mut i = photo(400, 300); for p in i.pixels_mut() { p.0[0] = p.0[0].wrapping_add((n * 9) as u8); } e.encode_frame(image::Frame::from_parts(i, 0, 0, image::Delay::from_numer_denom_ms(40, 1))).unwrap(); } }
        let (d, w, h) = emoji(&o).unwrap();
        assert!(d.len() <= EMOJI_MAX * 3 / 5 && o.len() > 2_000_000, "{} of {}", d.len(), o.len());
        let f = frames(&d, 500).unwrap();
        assert_eq!(f[0].0.dimensions(), (w, h));
        assert!(f.len() > 10 && f.len() <= 60, "{}", f.len());
        let long: u32 = f.iter().map(|x| x.1).sum();
        assert!((long as i32 - 3600).abs() <= 400, "{long} ms: the pace stays");
    }
    #[test]
    fn plans() {
        assert_eq!(plan(1920, 1080, 30.0), Some((1920, 1080, 3_800_000)));
        assert_eq!(plan(3840, 2160, 120.0).map(|p| (p.0, p.1)), Some((1280, 720)));
        assert_eq!(plan(1080, 1920, 20.0).map(|p| (p.0, p.1)), Some((1080, 1920)));
        assert_eq!(plan(1920, 1080, 7200.0), None);
    }
    #[test]
    fn a_video_is_shrunk() {
        let Some(ff) = tool("ffmpeg") else { return };
        let dir = std::env::temp_dir().join(format!("raftmates-video-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("quay màn hình.mkv");
        assert!(command(&ff).args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:d=2:r=30", "-f", "lavfi", "-i", "sine=d=2", "-c:v", "mpeg4", "-b:v", "9M", "-c:a", "aac"]).arg(&p).status().unwrap().success());
        let tell = Progress::default();
        let r = file(&p, &tell).unwrap();
        assert_eq!((r.name.as_str(), r.width, r.height), ("quay màn hình.mp4", Some(1280), Some(720)));
        assert!((r.duration.unwrap() - 2.0).abs() < 0.2 && r.thumb.is_some() && r.hash.is_some());
        assert!((r.data.len() as u64) < r.before, "{} {}", r.data.len(), r.before);
        assert_eq!(&r.data[4..8], b"ftyp");
        let q = dir.join("ok.mp4");
        std::fs::write(&q, &r.data).unwrap();
        assert_eq!(file(&q, &tell).unwrap().data, r.data, "a good file is left alone");
        tell.stop.store(true, Relaxed);
        assert!(file(&p, &tell).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod allocation_tests {
    use super::*;
    #[test]
    fn animated_decode_has_a_byte_budget_not_only_a_frame_count() {
        for (w,h) in [(1,1),(96,96),(512,512),(1100,1100),(2560,2560),(2560,1440)] {
            assert!(animation_frames(w,h) <= 400);
            assert!((animation_frames(w,h) as u64) * u64::from(w) * u64::from(h) * 4 <= ANIMATION_BYTES);
        }
        assert_eq!(animation_frames(512,512),64);
        assert_eq!(animation_frames(2560,2560),2);
    }
}
