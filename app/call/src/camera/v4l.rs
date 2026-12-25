//! Cameras on Linux, straight from the kernel.

use super::{HIGH, Snap, WIDE};
use crate::device::{Device, Gone, Running};
use crate::yuv::{Yuv, from_nv12, from_yuyv};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}};

const CAPTURE: u32 = 1;
const MAPPED: u32 = 1;
const fn four(s: &[u8; 4]) -> u32 { u32::from_le_bytes(*s) }
const MJPG: u32 = four(b"MJPG");
const YUYV: u32 = four(b"YUYV");
const NV12: u32 = four(b"NV12");
#[repr(C, align(8))]
struct Buf { index: u32, kind: u32, used: u32, rest: [u32; 13], offset: u64, len: u32, more: [u32; 3] }
const _: () = assert!(size_of::<Buf>() == 88);
fn ask<T>(f: &File, what: u64, x: &mut T) -> Result<(), std::io::Error> { loop { if unsafe { libc::ioctl(f.as_raw_fd(), what as _, x as *mut T) } == 0 { return Ok(()); } let e = std::io::Error::last_os_error(); if e.kind() != std::io::ErrorKind::Interrupted { return Err(e); } } }

pub fn list() -> Vec<Device> {
    let mut v = vec![];
    for n in 0..64 {
        let path = format!("/dev/video{n}");
        let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&path) else { continue };
        let mut c = [0u32; 26];
        if ask(&f, 0x8068_5600, &mut c).is_err() { continue; }
        // Some have a second door that only gives remarks on the pictures.
        let can = if c[21] & 0x8000_0000 != 0 { c[22] } else { c[21] };
        if can & CAPTURE == 0 || can & 0x0400_0000 == 0 { continue; }
        let name: Vec<u8> = c[4..12].iter().flat_map(|x| x.to_le_bytes()).take_while(|b| *b != 0).collect();
        v.push(Device { id: path, name: String::from_utf8_lossy(&name).into_owned() });
    }
    v
}
struct End(Arc<AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, Relaxed); } }
struct Map(*mut u8, usize);
unsafe impl Send for Map {}
impl Drop for Map { fn drop(&mut self) { unsafe { libc::munmap(self.0.cast(), self.1); } } }

pub fn open(id: &str, mut see: Snap, gone: Gone) -> Result<Running, String> {
    let path = if id.is_empty() { list().first().ok_or("no camera")?.id.clone() } else { id.to_string() };
    let say = |e: std::io::Error| if e.raw_os_error() == Some(libc::EBUSY) { "busy".to_string() } else { e.to_string() };
    let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).map_err(say)?;
    let mut got = None;
    // Photos fit through the cable at full speed, the plain kinds often only when small.
    for (k, w, h) in [(MJPG, WIDE, HIGH), (NV12, WIDE, HIGH), (YUYV, 640, 480), (MJPG, 640, 480), (YUYV, WIDE, HIGH)] {
        let mut x = [0u32; 52];
        (x[0], x[2], x[3], x[4], x[5]) = (CAPTURE, w as u32, h as u32, k, 1);
        if ask(&f, 0xc0d0_5605, &mut x).is_ok() && x[4] == k && x[2] >= 160 && x[3] >= 120 && x[2] <= 4096 && x[3] <= 4096 { got = Some((k, x[2] as usize, x[3] as usize, x[6] as usize)); break; }
    }
    let (kind, w, h, stride) = got.ok_or("this camera speaks a language of its own")?;
    let mut p = [0u32; 51];
    (p[0], p[3], p[4]) = (CAPTURE, 1, 30);
    let _ = ask(&f, 0xc0cc_5616, &mut p);
    let mut r = [4u32, CAPTURE, MAPPED, 0, 0];
    ask(&f, 0xc014_5608, &mut r).map_err(say)?;
    let mut maps = vec![];
    for i in 0..r[0] {
        let mut b = Buf { index: i, kind: CAPTURE, used: 0, rest: [0; 13], offset: 0, len: 0, more: [0; 3] };
        b.rest[11] = MAPPED;
        ask(&f, 0xc058_5609, &mut b).map_err(say)?;
        let at = unsafe { libc::mmap(std::ptr::null_mut(), b.len as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), b.offset as libc::off_t) };
        if at == libc::MAP_FAILED { return Err("no memory for the camera".into()); }
        maps.push(Map(at.cast(), b.len as usize));
        ask(&f, 0xc058_560f, &mut b).map_err(say)?;
    }
    let mut on = CAPTURE as i32;
    ask(&f, 0x4004_5612, &mut on).map_err(say)?;
    let stop = Arc::new(AtomicBool::new(false));
    let end = End(stop.clone());
    std::thread::Builder::new().name("call-camera".into()).spawn(move || {
        let (mut out, mut buf, mut idle) = (Yuv::default(), vec![], 0);
        while !stop.load(Relaxed) {
            let mut l = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let n = unsafe { libc::poll(&mut l, 1, 200) };
            if n == 0 { idle += 1; if idle > 25 { break; } continue; }
            idle = 0;
            let mut b = Buf { index: 0, kind: CAPTURE, used: 0, rest: [0; 13], offset: 0, len: 0, more: [0; 3] };
            b.rest[11] = MAPPED;
            if n < 0 || l.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 || ask(&f, 0xc058_5611, &mut b).is_err() { break; }
            let m = &maps[b.index as usize % maps.len()];
            let d = unsafe { std::slice::from_raw_parts(m.0, m.1) };
            let ok = match kind {
                MJPG => super::photo(&d[..(b.used as usize).min(d.len())], &mut buf, &mut out),
                NV12 => { let s = stride.max(w); d.len() >= s * h * 3 / 2 && { from_nv12(d, s, &d[s * h..], s, w, h, &mut out); true } }
                _ => { let s = stride.max(w * 2); d.len() >= s * h && { from_yuyv(d, s, w, h, &mut out); true } }
            };
            let _ = ask(&f, 0xc058_560f, &mut b);
            if ok { see(&mut out); }
        }
        let mut off = CAPTURE as i32;
        let _ = ask(&f, 0x4004_5613, &mut off);
        if !stop.load(Relaxed) { gone("the camera is gone".into()); }
    }).map_err(|e| e.to_string())?;
    Ok(Running(Box::new(end)))
}
