//! Pictures as the encoder wants them (brightness in full, colour at half size), made from what screens and cameras give.

/// A picture in memory: brightness, then blue and red differences, all without gaps between the rows. BT.709, limited range.
#[derive(Clone, Default, PartialEq)]
pub struct Yuv { pub w: usize, pub h: usize, pub y: Vec<u8>, pub u: Vec<u8>, pub v: Vec<u8> }
impl Yuv {
    pub fn size(&mut self, w: usize, h: usize) { self.w = w; self.h = h; self.y.resize(w * h, 16); self.u.resize(w / 2 * (h / 2), 128); self.v.resize(w / 2 * (h / 2), 128); }
}

/// The picture for the graphics card: brightness, and both colours side by side.
#[derive(Clone, Default)]
pub struct Shown { pub w: usize, pub h: usize, pub y: Vec<u8>, pub uv: Vec<u8> }

/// The size a picture is sent in: no higher than `most`, and even.
pub fn fit(w: usize, h: usize, most: usize) -> (usize, usize) {
    if h <= most || most == 0 { return ((w & !1).max(2), (h & !1).max(2)); }
    (((w * most + h / 2) / h & !1).max(2), most & !1)
}

/// Shrinks blue-green-red-anything rows by averaging everything that falls on a point, which keeps small text readable.
pub fn shrink(src: &[u8], stride: usize, w: usize, h: usize, tw: usize, th: usize, out: &mut Vec<u8>) {
    out.resize(tw * th * 4, 0);
    if w == tw * 2 && h == th * 2 {
        for (y, o) in out.chunks_exact_mut(tw * 4).enumerate() {
            let (a, b) = (&src[y * 2 * stride..][..w * 4], &src[(y * 2 + 1) * stride..][..w * 4]);
            for ((o, a), b) in o.chunks_exact_mut(4).zip(a.chunks_exact(8)).zip(b.chunks_exact(8)) { for c in 0..4 { o[c] = ((a[c] as u16 + a[c + 4] as u16 + b[c] as u16 + b[c + 4] as u16 + 2) >> 2) as u8; } }
        }
        return;
    }
    // First down the columns into one long row of sums, then along it.
    let (fx, fy) = (w as f32 / tw as f32, h as f32 / th as f32);
    let spans: Vec<(usize, usize, f32, f32)> = (0..tw).map(|x| { let (a, b) = (x as f32 * fx, ((x + 1) as f32 * fx).min(w as f32)); let (i, j) = (a as usize, (b.ceil() as usize).min(w)); (i, j, 1.0 - (a - i as f32), 1.0 - (j as f32 - b)) }).collect();
    let mut sum = vec![0f32; w * 4];
    for (ty, o) in out.chunks_exact_mut(tw * 4).enumerate() {
        let (a, b) = (ty as f32 * fy, ((ty + 1) as f32 * fy).min(h as f32));
        let (i, j) = (a as usize, (b.ceil() as usize).min(h));
        sum.fill(0.0);
        for y in i..j {
            let k = if y == i { 1.0 - (a - i as f32) } else if y == j - 1 { 1.0 - (j as f32 - b) } else { 1.0 };
            for (s, p) in sum.iter_mut().zip(&src[y * stride..][..w * 4]) { *s += *p as f32 * k; }
        }
        for (o, (i, j, k0, k1)) in o.chunks_exact_mut(4).zip(&spans) {
            let mut c = [0f32; 4];
            for x in *i..*j { let k = if x == *i { *k0 } else if x == *j - 1 { *k1 } else { 1.0 }; for n in 0..4 { c[n] += sum[x * 4 + n] * k; } }
            for n in 0..4 { o[n] = (c[n] / (fx * fy) + 0.5) as u8; }
        }
    }
}

/// Shrinks a single plane by averaging, as `shrink` does for all colours at once.
pub fn plane(src: &[u8], w: usize, h: usize, out: &mut [u8], tw: usize, th: usize) {
    let (fx, fy) = (w as f32 / tw as f32, h as f32 / th as f32);
    let mut sum = vec![0f32; w];
    for (ty, o) in out.chunks_exact_mut(tw).take(th).enumerate() {
        let (a, b) = (ty as f32 * fy, ((ty + 1) as f32 * fy).min(h as f32));
        let (i, j) = (a as usize, (b.ceil() as usize).clamp(a as usize + 1, h));
        sum.fill(0.0);
        for y in i..j { let k = if j - i == 1 { fy } else if y == i { 1.0 - (a - i as f32) } else if y == j - 1 { 1.0 - (j as f32 - b) } else { 1.0 }; for (s, p) in sum.iter_mut().zip(&src[y * w..][..w]) { *s += *p as f32 * k; } }
        for (x, o) in o.iter_mut().enumerate() {
            let (a, b) = (x as f32 * fx, ((x + 1) as f32 * fx).min(w as f32));
            let (i, j) = (a as usize, (b.ceil() as usize).clamp(a as usize + 1, w));
            let mut c = 0.0;
            for n in i..j { c += sum[n] * if j - i == 1 { fx } else if n == i { 1.0 - (a - i as f32) } else if n == j - 1 { 1.0 - (j as f32 - b) } else { 1.0 }; }
            *o = (c / (fx * fy) + 0.5).min(255.0) as u8;
        }
    }
}

/// Blue-green-red-anything to the encoder's form. Width and height have to be even.
pub fn from_bgra(src: &[u8], stride: usize, w: usize, h: usize, out: &mut Yuv) {
    out.size(w, h);
    let (cw, _) = (w / 2, h / 2);
    for y in (0..h).step_by(2) {
        let (a, b) = (&src[y * stride..][..w * 4], &src[(y + 1) * stride..][..w * 4]);
        for (k, row) in [a, b].into_iter().enumerate() {
            for (o, p) in out.y[(y + k) * w..][..w].iter_mut().zip(row.chunks_exact(4)) { *o = ((p[2] as u32 * 11966 + p[1] as u32 * 40254 + p[0] as u32 * 4064 + (16 << 16) + 32768) >> 16) as u8; }
        }
        let (u, v) = (&mut out.u[y / 2 * cw..][..cw], &mut out.v[y / 2 * cw..][..cw]);
        for (((u, v), a), b) in u.iter_mut().zip(v).zip(a.chunks_exact(8)).zip(b.chunks_exact(8)) {
            let s = |c: usize| (a[c] as i32 + a[c + 4] as i32 + b[c] as i32 + b[c + 4] as i32) as i32;
            let (b, g, r) = (s(0), s(1), s(2));
            *u = ((-6596 * r - 22188 * g + 28784 * b + (128 << 18) + (1 << 17)) >> 18) as u8;
            *v = ((28784 * r - 26144 * g - 2640 * b + (128 << 18) + (1 << 17)) >> 18) as u8;
        }
    }
}
/// What webcams often give: two points share their colour. Uses the camera's own BT.601 colours as they are close enough once converted.
pub fn from_yuyv(src: &[u8], stride: usize, w: usize, h: usize, out: &mut Yuv) {
    let (w, h) = (w & !1, h & !1);
    out.size(w, h);
    let cw = w / 2;
    for y in 0..h {
        let row = &src[y * stride..][..w * 2];
        for (o, p) in out.y[y * w..][..w].chunks_exact_mut(2).zip(row.chunks_exact(4)) { o[0] = p[0]; o[1] = p[2]; }
        if y % 2 == 0 {
            let next = &src[(y + 1) * stride..][..w * 2];
            for (((u, v), p), q) in out.u[y / 2 * cw..][..cw].iter_mut().zip(&mut out.v[y / 2 * cw..][..cw]).zip(row.chunks_exact(4)).zip(next.chunks_exact(4)) { *u = ((p[1] as u16 + q[1] as u16 + 1) >> 1) as u8; *v = ((p[3] as u16 + q[3] as u16 + 1) >> 1) as u8; }
        }
    }
    recolour(out);
}
/// Brightness, then both colours side by side at half size.
pub fn from_nv12(y: &[u8], ys: usize, uv: &[u8], us: usize, w: usize, h: usize, out: &mut Yuv) {
    let (w, h) = (w & !1, h & !1);
    out.size(w, h);
    let cw = w / 2;
    for r in 0..h { out.y[r * w..][..w].copy_from_slice(&y[r * ys..][..w]); }
    for r in 0..h / 2 { for ((u, v), p) in out.u[r * cw..][..cw].iter_mut().zip(&mut out.v[r * cw..][..cw]).zip(uv[r * us..][..w].chunks_exact(2)) { *u = p[0]; *v = p[1]; } }
    recolour(out);
}
/// From the colours of cameras (BT.601, limited range) to those of screens (BT.709).
fn recolour(p: &mut Yuv) {
    let cw = p.w / 2;
    for y in 0..p.h / 2 {
        let (top, bot) = p.y[y * 2 * p.w..][..p.w * 2].split_at_mut(p.w);
        let (us, vs) = (&mut p.u[y * cw..][..cw], &mut p.v[y * cw..][..cw]);
        for (((u, v), a), b) in us.iter_mut().zip(vs).zip(top.chunks_exact_mut(2)).zip(bot.chunks_exact_mut(2)) {
            let (cb, cr) = (*u as i32 - 128, *v as i32 - 128);
            let d = (-7577 * cb - 13599 * cr + 32768) >> 16;
            for l in a.iter_mut().chain(b) { *l = (*l as i32 + d).clamp(16, 235) as u8; }
            *u = ((66766 * cb + 7513 * cr + 32768 >> 16) + 128).clamp(16, 240) as u8;
            *v = ((4917 * cb + 67194 * cr + 32768 >> 16) + 128).clamp(16, 240) as u8;
        }
    }
}
/// Turns a picture around its middle axis, as people know themselves from the mirror.
pub fn mirror(p: &mut Yuv) { for (b, w) in [(&mut p.y, p.w), (&mut p.u, p.w / 2), (&mut p.v, p.w / 2)] { for r in b.chunks_exact_mut(w.max(1)) { r.reverse(); } } }

pub fn show(p: &Yuv, out: &mut Shown) {
    out.w = p.w;
    out.h = p.h;
    out.y.clone_from(&p.y);
    out.uv.resize(p.u.len() * 2, 128);
    for ((o, u), v) in out.uv.chunks_exact_mut(2).zip(&p.u).zip(&p.v) { o[0] = *u; o[1] = *v; }
}
/// Back to blue-green-red, for a still and for tests.
pub fn to_bgra(p: &Shown) -> Vec<u8> {
    let mut o = vec![255; p.w * p.h * 4];
    for y in 0..p.h { for x in 0..p.w {
        let (l, c) = (1.1643836 * (p.y[y * p.w + x] as f32 - 16.0), (y / 2 * (p.w / 2) + x / 2) * 2);
        let (u, v) = (p.uv[c] as f32 - 128.0, p.uv[c + 1] as f32 - 128.0);
        for (k, f) in [l + 2.1124 * u, l - 0.2132 * u - 0.5329 * v, l + 1.7927 * v].into_iter().enumerate() { o[(y * p.w + x) * 4 + k] = (f + 0.5).clamp(0.0, 255.0) as u8; }
    } }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_survive_the_way_there_and_back() {
        for c in [[0, 0, 0], [255, 255, 255], [40, 60, 220], [200, 90, 10], [30, 180, 60], [128, 128, 128]] {
            let src: Vec<u8> = (0..16 * 8).flat_map(|_| [c[0], c[1], c[2], 255]).collect();
            let (mut y, mut s) = (Yuv::default(), Shown::default());
            from_bgra(&src, 64, 16, 8, &mut y);
            show(&y, &mut s);
            let b = to_bgra(&s);
            for k in 0..3 { assert!((b[k] as i32 - c[k] as i32).abs() <= 3, "{c:?} {:?}", &b[..3]); }
        }
    }
    #[test]
    fn a_cameras_red_stays_red() {
        // Red as a camera writes it: 81, 90, 240.
        let src: Vec<u8> = (0..16 * 8 / 2).flat_map(|_| [81, 90, 81, 240]).collect();
        let (mut y, mut s) = (Yuv::default(), Shown::default());
        from_yuyv(&src, 32, 16, 8, &mut y);
        show(&y, &mut s);
        let b = to_bgra(&s);
        assert!(b[2] > 235 && b[1] < 20 && b[0] < 20, "{:?}", &b[..3]);
    }
    #[test]
    fn shrinking_averages() {
        let (w, h) = (300, 200);
        let src: Vec<u8> = (0..w * h).flat_map(|i| { let v = if (i % w + i / w) % 2 == 0 { 255 } else { 0 }; [v, v, v, 255] }).collect();
        let mut o = vec![];
        for (tw, th) in [(150, 100), (100, 66), (222, 148)] {
            shrink(&src, w * 4, w, h, tw, th, &mut o);
            assert_eq!(o.len(), tw * th * 4);
            let mean = o.chunks_exact(4).map(|p| p[0] as f32).sum::<f32>() / (tw * th) as f32;
            assert!((mean - 127.5).abs() < 3.0, "{tw} {mean}");
        }
        let one: Vec<u8> = src.chunks_exact(4).map(|p| p[0]).collect();
        for (tw, th) in [(150, 100), (160, 90), (300, 150)] { let mut o = vec![0; tw * th]; plane(&one, w, h, &mut o, tw, th); let mean = o.iter().map(|p| *p as f32).sum::<f32>() / o.len() as f32; assert!((mean - 127.5).abs() < 3.0, "{tw} {mean}"); }
        assert_eq!(fit(3840, 2160, 1080), (1920, 1080));
        assert_eq!(fit(1366, 769, 1080), (1366, 768));
        assert_eq!(fit(3440, 1440, 1080), (2580, 1080));
    }
}
