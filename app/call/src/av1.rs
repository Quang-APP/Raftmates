//! AV1 with libaom, the makers' own library, in the shape browsers use for calls.

use crate::wire::Kind;
use crate::yuv::{Shown, Yuv};
use libaom_sys as a;

pub struct Encoder { ctx: Box<a::aom_codec_ctx_t>, cfg: a::aom_codec_enc_cfg_t, pub w: usize, pub h: usize, kbps: u32, kind: Kind, n: i64, last: i64 }
unsafe impl Send for Encoder {}

/// One packed picture.
pub struct Packed { pub key: bool, pub spare: bool, pub data: Vec<u8> }

impl Encoder {
    pub fn new(kind: Kind, w: usize, h: usize, kbps: u32) -> Option<Encoder> {
        unsafe {
            let face = a::aom_codec_av1_cx();
            let mut c: a::aom_codec_enc_cfg_t = std::mem::zeroed();
            if a::aom_codec_enc_config_default(face, &mut c, a::AOM_USAGE_REALTIME) != a::AOM_CODEC_OK { return None; }
            let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
            // At most half of the computer: whoever shares usually works or plays on it too.
            let threads = (cores / 2).clamp(1, if w * h > 1600 * 900 { 4 } else { 2 });
            c.g_w = w as u32;
            c.g_h = h as u32;
            c.g_threads = threads as u32;
            c.g_timebase = a::aom_rational { num: 1, den: 1000 };
            c.g_lag_in_frames = 0;
            c.g_pass = a::AOM_RC_ONE_PASS;
            c.rc_end_usage = a::AOM_CBR;
            c.rc_target_bitrate = kbps;
            c.rc_min_quantizer = 2;
            c.rc_max_quantizer = if kind == Kind::Screen { 58 } else { 56 };
            c.rc_undershoot_pct = 50;
            c.rc_overshoot_pct = 50;
            c.rc_buf_sz = 1000;
            c.rc_buf_initial_sz = 600;
            c.rc_buf_optimal_sz = 600;
            c.rc_dropframe_thresh = 0;
            c.kf_mode = a::AOM_KF_DISABLED;
            let mut ctx: Box<a::aom_codec_ctx_t> = Box::new(std::mem::zeroed());
            if a::aom_codec_enc_init_ver(&mut *ctx, face, &c, 0, a::AOM_ENCODER_ABI_VERSION as i32) != a::AOM_CODEC_OK { return None; }
            let e = Encoder { ctx, cfg: c, w, h, kbps, kind, n: 0, last: -1 };
            let screen = kind == Kind::Screen;
            let mut e = e;
            for (k, v) in [
                (a::AOME_SET_CPUUSED, if w * h > 1920 * 1200 || threads == 1 { 11 } else if screen { 10 } else { 9 }), (a::AV1E_SET_TUNE_CONTENT, screen as i32), (a::AV1E_SET_ROW_MT, 1), (a::AV1E_SET_TILE_COLUMNS, if w >= 1600 && threads > 2 { 2 } else { 1 }),
                (a::AV1E_SET_AQ_MODE, 3), (a::AV1E_SET_ENABLE_PALETTE, screen as i32), (a::AV1E_SET_ENABLE_ORDER_HINT, 0), (a::AV1E_SET_ENABLE_OBMC, 0), (a::AV1E_SET_ENABLE_WARPED_MOTION, 0), (a::AV1E_SET_ENABLE_GLOBAL_MOTION, 0),
                (a::AV1E_SET_ENABLE_REF_FRAME_MVS, 0), (a::AV1E_SET_ENABLE_TPL_MODEL, 0), (a::AV1E_SET_COEFF_COST_UPD_FREQ, 3), (a::AV1E_SET_MODE_COST_UPD_FREQ, 3), (a::AV1E_SET_MV_COST_UPD_FREQ, 3), (a::AV1E_SET_DELTAQ_MODE, 0),
                (a::AOME_SET_MAX_INTRA_BITRATE_PCT, 600), (a::AV1E_SET_COLOR_PRIMARIES, 1), (a::AV1E_SET_TRANSFER_CHARACTERISTICS, 1), (a::AV1E_SET_MATRIX_COEFFICIENTS, 1),
            ] { a::aom_codec_control(&mut *e.ctx, k as i32, v as std::os::raw::c_int); }
            e.layers();
            Some(e)
        }
    }
    pub fn rate(&mut self, kbps: u32) {
        let kbps = kbps.max(60);
        // Small changes are not worth a new start of its bookkeeping.
        if kbps.abs_diff(self.kbps) * 20 < self.kbps { return; }
        self.kbps = kbps;
        self.cfg.rc_target_bitrate = kbps;
        unsafe { a::aom_codec_enc_config_set(&mut *self.ctx, &self.cfg); }
        self.layers();
    }
    /// The pictures that count get the larger part.
    fn layers(&mut self) {
        unsafe {
            let mut p: a::aom_svc_params = std::mem::zeroed();
            (p.number_spatial_layers, p.number_temporal_layers) = (1, 2);
            (p.scaling_factor_num[0], p.scaling_factor_den[0]) = (1, 1);
            for i in 0..2 { p.max_quantizers[i] = self.cfg.rc_max_quantizer as i32; p.min_quantizers[i] = self.cfg.rc_min_quantizer as i32; }
            (p.framerate_factor[0], p.framerate_factor[1]) = (2, 1);
            // Each entry counts the ones before it too.
            (p.layer_target_bitrate[0], p.layer_target_bitrate[1]) = (self.kbps as i32 * 6 / 10, self.kbps as i32);
            a::aom_codec_control(&mut *self.ctx, a::AV1E_SET_SVC_PARAMS as i32, &mut p as *mut _);
        }
    }
    /// `ms` counts from any start. `spare` pictures are never built upon, so a slow line can leave them out.
    pub fn pack(&mut self, p: &Yuv, ms: i64, key: bool) -> Option<Packed> {
        if (p.w, p.h) != (self.w, self.h) { *self = Encoder::new(self.kind, p.w, p.h, self.kbps)?; }
        unsafe {
            let mut img: a::aom_image_t = std::mem::zeroed();
            if a::aom_img_wrap(&mut img, a::AOM_IMG_FMT_I420, p.w as u32, p.h as u32, 1, p.y.as_ptr() as *mut u8).is_null() { return None; }
            img.planes = [p.y.as_ptr() as *mut u8, p.u.as_ptr() as *mut u8, p.v.as_ptr() as *mut u8];
            img.stride = [p.w as i32, p.w as i32 / 2, p.w as i32 / 2];
            img.cp = 1;
            img.tc = 1;
            img.mc = 1;
            let key = key || self.last < 0;
            if key { self.n = 0; }
            let spare = self.n % 2 == 1;
            let flags = if key { a::AOM_EFLAG_FORCE_KF } else { 0 };
            // Two layers in time: every other picture is built on by nobody.
            let mut layer = a::aom_svc_layer_id { spatial_layer_id: 0, temporal_layer_id: spare as i32 };
            a::aom_codec_control(&mut *self.ctx, a::AV1E_SET_SVC_LAYER_ID as i32, &mut layer as *mut _);
            let mut refs: a::aom_svc_ref_frame_config = std::mem::zeroed();
            refs.reference[0] = 1;
            refs.refresh[0] = !spare as i32;
            a::aom_codec_control(&mut *self.ctx, a::AV1E_SET_SVC_REF_FRAME_CONFIG as i32, &mut refs as *mut _);
            let at = ms.max(self.last + 1);
            let long = if self.last < 0 { 33 } else { (at - self.last).clamp(1, 200) };
            self.last = at;
            self.n += 1;
            if a::aom_codec_encode(&mut *self.ctx, &img, at, long as _, flags as _) != a::AOM_CODEC_OK { self.last = -1; return None; }
            let mut it: a::aom_codec_iter_t = std::ptr::null();
            let mut out = Packed { key: false, spare, data: vec![] };
            while let Some(p) = a::aom_codec_get_cx_data(&mut *self.ctx, &mut it).as_ref() {
                if p.kind != a::AOM_CODEC_CX_FRAME_PKT { continue; }
                let f = &p.data.frame;
                out.key |= f.flags & a::AOM_FRAME_IS_KEY != 0;
                out.data.extend_from_slice(std::slice::from_raw_parts(f.buf as *const u8, f.sz as usize));
            }
            (!out.data.is_empty()).then_some(out)
        }
    }
}
impl Drop for Encoder { fn drop(&mut self) { unsafe { a::aom_codec_destroy(&mut *self.ctx); } } }

/// Whether a packed picture stands on its own: then it brings the description of the whole stream along.
pub fn is_key(data: &[u8]) -> bool {
    let mut at = 0;
    while at < data.len() {
        let h = data[at];
        let kind = h >> 3 & 15;
        if kind == 1 { return true; }
        at += 1 + (h >> 2 & 1) as usize;
        if h & 2 == 0 { return false; }
        let (mut n, mut s) = (0usize, 0);
        loop { let Some(b) = data.get(at) else { return false }; at += 1; n |= ((b & 127) as usize) << s; s += 7; if b & 128 == 0 || s > 28 { break; } }
        at += n;
    }
    false
}

pub struct Decoder { ctx: Box<a::aom_codec_ctx_t>, threads: u32 }
unsafe impl Send for Decoder {}
impl Decoder {
    pub fn new(threads: u32) -> Option<Decoder> {
        unsafe {
            let mut ctx: Box<a::aom_codec_ctx_t> = Box::new(std::mem::zeroed());
            let c = a::aom_codec_dec_cfg_t { threads, w: 0, h: 0, allow_lowbitdepth: 1 };
            if a::aom_codec_dec_init_ver(&mut *ctx, a::aom_codec_av1_dx(), &c, 0, a::AOM_DECODER_ABI_VERSION as i32) != a::AOM_CODEC_OK { return None; }
            a::aom_codec_control(&mut *ctx, a::AV1D_SET_ROW_MT as i32, 1 as std::os::raw::c_uint);
            Some(Decoder { ctx, threads })
        }
    }
    /// Unpacks one picture into `out`. `Err`: broken, a fresh start is needed. A picture may also be missing without being broken.
    pub fn unpack(&mut self, data: &[u8], out: &mut Shown) -> Result<bool, ()> {
        if data.is_empty() { return Err(()); }
        unsafe {
            if a::aom_codec_decode(&mut *self.ctx, data.as_ptr(), data.len(), std::ptr::null_mut()) != a::AOM_CODEC_OK {
                // After a fault it is made anew, so that nothing of the broken picture lives on.
                if let Some(d) = Decoder::new(self.threads) { *self = d; }
                return Err(());
            }
            let mut it: a::aom_codec_iter_t = std::ptr::null();
            let mut got = false;
            while let Some(p) = a::aom_codec_get_frame(&mut *self.ctx, &mut it).as_ref() { got |= copy(p, out); }
            Ok(got)
        }
    }
}
impl Drop for Decoder { fn drop(&mut self) { unsafe { a::aom_codec_destroy(&mut *self.ctx); } } }

unsafe fn copy(p: &a::aom_image_t, out: &mut Shown) -> bool {
    let (w, h) = (p.d_w as usize & !1, p.d_h as usize & !1);
    if p.fmt != a::AOM_IMG_FMT_I420 || p.bit_depth != 8 || w == 0 || h == 0 || w > 8192 || h > 8192 || p.planes[..3].iter().any(|p| p.is_null()) { return false; }
    out.w = w;
    out.h = h;
    out.y.resize(w * h, 0);
    out.uv.resize(w * h / 2, 0);
    let row = |k: usize, r: usize, n: usize| unsafe { std::slice::from_raw_parts(p.planes[k].offset(r as isize * p.stride[k] as isize), n) };
    for r in 0..h { out.y[r * w..][..w].copy_from_slice(row(0, r, w)); }
    for r in 0..h / 2 { for ((o, u), v) in out.uv[r * w..][..w].chunks_exact_mut(2).zip(row(1, r, w / 2)).zip(row(2, r, w / 2)) { o[0] = *u; o[1] = *v; } }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    /// A made-up desk with lines of "text" that scroll.
    fn desk(w: usize, h: usize, t: usize) -> Yuv {
        let mut p = Yuv::default();
        p.size(w, h);
        for y in 0..h { for x in 0..w {
            let (row, col) = ((y + t * 3) / 18, x / 9);
            let ink = (y + t * 3) % 18 < 12 && x % 9 < 7 && (row * 7919 + col * 104729) % 5 != 0 && ((x * 31 + (y + t * 3) % 18 * 17 + row * col) % 7) < 3;
            p.y[y * w + x] = if ink { 40 } else { 225 };
        } }
        p
    }
    fn psnr(a: &[u8], b: &[u8]) -> f64 { let e: f64 = a.iter().zip(b).map(|(a, b)| { let d = *a as f64 - *b as f64; d * d }).sum::<f64>() / a.len() as f64; 10.0 * (65025.0 / e.max(1e-9)).log10() }

    #[test]
    fn a_screen_comes_out_as_it_went_in_and_spare_pictures_can_go_missing() {
        let (w, h) = (1280, 720);
        let mut e = Encoder::new(Kind::Screen, w, h, 4000).unwrap();
        let (mut all, mut half) = (Decoder::new(2).unwrap(), Decoder::new(2).unwrap());
        let (mut s, mut t) = (Shown::default(), Shown::default());
        let (mut bytes, mut took, mut un) = (0, 0.0, 0.0);
        let (mut a, mut b) = (0.0, 0.0);
        let frames: Vec<Yuv> = (0..60).map(|n| desk(w, h, n / 4)).collect();
        for (n, f) in frames.iter().enumerate() {
            let at = Instant::now();
            let p = e.pack(f, n as i64 * 33, false).unwrap();
            took += at.elapsed().as_secs_f64();
            assert_eq!((p.key, p.spare, is_key(&p.data)), (n == 0, n % 2 == 1, n == 0));
            bytes += p.data.len();
            let at = Instant::now();
            assert_eq!(all.unpack(&p.data, &mut s), Ok(true));
            un += at.elapsed().as_secs_f64();
            if !p.spare { assert_eq!(half.unpack(&p.data, &mut t), Ok(true)); if n > 10 { b += psnr(&f.y, &t.y) / 25.0; } }
            if n > 10 { a += psnr(&f.y, &s.y) / 49.0; }
        }
        println!("720p text: {:.0} kb/s, packing {:.1} ms, unpacking {:.1} ms, {a:.1} dB, without the spare ones {b:.1} dB", bytes as f64 * 0.008 / 2.0, took * 1000.0 / 60.0, un * 1000.0 / 60.0);
        assert!(a > 30.0 && b > 30.0);
        // A new size starts over by itself.
        let p = e.pack(&desk(640, 360, 1), 3000, false).unwrap();
        assert!(p.key && all.unpack(&p.data, &mut s) == Ok(true) && (s.w, s.h) == (640, 360));
        e.rate(500);
        assert!(e.pack(&desk(640, 360, 2), 3033, true).unwrap().key);
    }
    #[test]
    fn rubbish_does_not_harm() {
        let mut d = Decoder::new(2).unwrap();
        let mut s = Shown::default();
        let mut e = Encoder::new(Kind::Camera, 320, 240, 300).unwrap();
        let good = e.pack(&desk(320, 240, 0), 0, true).unwrap().data;
        let mut seed = 77u32;
        for n in 0..300 {
            let mut b = good.clone();
            for _ in 0..1 + n % 9 { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; let l = b.len(); b[seed as usize % l] = (seed >> 9) as u8; }
            if n % 7 == 0 { b.truncate(seed as usize % b.len() + 1); }
            let _ = d.unpack(&b, &mut s);
        }
        assert_eq!(d.unpack(&good, &mut s), Ok(true));
        assert_eq!((s.w, s.h), (320, 240));
    }
}
