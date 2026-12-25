//! Cameras. Pictures arrive in the form the encoder wants, no larger than 1280 x 720.

use crate::device::{Device, Gone, Running};
use crate::yuv::Yuv;

#[cfg(target_os = "linux")]
mod v4l;
#[cfg(windows)]
mod win;

pub type Snap = Box<dyn FnMut(&mut Yuv) + Send>;
/// What is asked of a camera; it may give the next best it has.
const WIDE: usize = 1280;
const HIGH: usize = 720;

pub fn list() -> Vec<Device> {
    if made_up() { return vec![Device { id: "made-up".into(), name: "Made up".into() }]; }
    #[cfg(target_os = "linux")]
    return v4l::list();
    #[cfg(windows)]
    return win::list().unwrap_or_default();
    #[cfg(not(any(windows, target_os = "linux")))]
    vec![]
}
/// The empty id takes the first camera.
pub fn open(id: &str, f: Snap, gone: Gone) -> Result<Running, String> {
    if made_up() { return Ok(pretend(f)); }
    #[cfg(target_os = "linux")]
    return v4l::open(id, f, gone);
    #[cfg(windows)]
    return win::open(id, f, gone);
    #[cfg(not(any(windows, target_os = "linux")))]
    { let _ = (id, f, gone); Err("not on this system".into()) }
}
/// For trying things out where there is no camera: a ball that wanders over a wall of colours.
fn made_up() -> bool { std::env::var_os("RAFTMATES_MADE_UP_CAMERA").is_some() }
fn pretend(mut f: Snap) -> Running {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct End(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for End { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::Relaxed); } }
    let end = End(stop.clone());
    std::thread::spawn(move || {
        let mut y = Yuv::default();
        y.size(WIDE, HIGH);
        let mut n = 0f32;
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            let (cx, cy) = (640. + 400. * (n * 0.03).sin(), 360. + 200. * (n * 0.047).cos());
            for (i, p) in y.y.iter_mut().enumerate() { let (x, v) = ((i % WIDE) as f32, (i / WIDE) as f32); *p = if (x - cx).hypot(v - cy) < 90. { 220 } else { 40 + (x / 12.) as u8 + (v / 14.) as u8 }; }
            for (i, (u, v)) in y.u.iter_mut().zip(&mut y.v).enumerate() { *u = 90 + (i % (WIDE / 2) / 8) as u8; *v = 160 - (i / (WIDE / 2) / 6) as u8; }
            f(&mut y);
            n += 1.;
            std::thread::sleep(std::time::Duration::from_millis(33));
        }
    });
    Running(Box::new(end))
}
/// Many cameras pack each picture as a photo.
#[cfg(any(target_os = "linux", test))]
fn photo(d: &[u8], buf: &mut Vec<u8>, out: &mut Yuv) -> bool {
    use zune_jpeg::{JpegDecoder, zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions}};
    let mut j = JpegDecoder::new_with_options(ZCursor::new(d), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::BGRA).set_max_width(4096).set_max_height(4096).set_strict_mode(false));
    if j.decode_headers().is_err() { return false; }
    let (Some(i), Some(n)) = (j.info(), j.output_buffer_size()) else { return false };
    let (w, h) = (i.width as usize, i.height as usize);
    if n != w * h * 4 || w < 16 || h < 16 { return false; }
    buf.resize(n, 0);
    if j.decode_into(buf).is_err() { return false; }
    crate::yuv::from_bgra(buf, w * 4, w & !1, h & !1, out);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_photo_becomes_a_picture() {
        // 32 x 32 points of one orange, made by a camera's kind of packer.
        let j = include_bytes!("orange.jpg");
        let (mut b, mut y) = (vec![], Yuv::default());
        assert!(photo(j, &mut b, &mut y));
        assert_eq!((y.w, y.h), (32, 32));
        let mut s = Default::default();
        crate::yuv::show(&y, &mut s);
        let p = crate::yuv::to_bgra(&s);
        assert!((p[0] as i32 - 53).abs() < 8 && (p[1] as i32 - 107).abs() < 8 && (p[2] as i32 - 255).abs() < 8, "{:?}", &p[..3]);
        assert!(!photo(&j[..200], &mut b, &mut y) || y.w == 32);
        assert!(!photo(b"nothing", &mut b, &mut y));
    }
}
