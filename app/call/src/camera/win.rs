//! Cameras on Windows, through Media Foundation, which turns whatever they give into one form.

use super::{HIGH, Snap, WIDE};
use crate::device::{Device, Gone, Running};
use crate::yuv::{Yuv, from_nv12};
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}, mpsc};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::core::{GUID, Interface, PWSTR, Result as R};

/// Windows N comes without Media Foundation. Asked for by name when a camera is wanted, so the app still opens there.
mod late {
    use super::{IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSourceReader, R};
    use std::ffi::c_void;
    use windows::Win32::{Foundation::E_NOTIMPL, System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}};
    use windows::core::{HRESULT, Interface, PCSTR, PCWSTR, s, w};
    fn find(lib: PCWSTR, name: PCSTR) -> R<unsafe extern "system" fn() -> isize> {
        unsafe { GetProcAddress(LoadLibraryExW(lib, None, LOAD_LIBRARY_SEARCH_SYSTEM32)?, name).ok_or_else(|| windows::core::Error::new(E_NOTIMPL, "Media Foundation is missing")) }
    }
    type Raw = *mut c_void;
    pub unsafe fn start(version: u32, flags: u32) -> R<()> { unsafe { let f: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(w!("mfplat.dll"), s!("MFStartup"))?); f(version, flags).ok() } }
    pub unsafe fn stop() -> R<()> { unsafe { let f: unsafe extern "system" fn() -> HRESULT = std::mem::transmute(find(w!("mfplat.dll"), s!("MFShutdown"))?); f().ok() } }
    pub unsafe fn attributes(n: u32) -> R<IMFAttributes> { unsafe {
        let f: unsafe extern "system" fn(*mut Raw, u32) -> HRESULT = std::mem::transmute(find(w!("mfplat.dll"), s!("MFCreateAttributes"))?);
        let mut p: Raw = std::ptr::null_mut(); f(&mut p, n).ok()?; Ok(IMFAttributes::from_raw(p))
    } }
    pub unsafe fn kind() -> R<IMFMediaType> { unsafe {
        let f: unsafe extern "system" fn(*mut Raw) -> HRESULT = std::mem::transmute(find(w!("mfplat.dll"), s!("MFCreateMediaType"))?);
        let mut p: Raw = std::ptr::null_mut(); f(&mut p).ok()?; Ok(IMFMediaType::from_raw(p))
    } }
    pub unsafe fn sources(a: &IMFAttributes, p: *mut *mut Option<IMFActivate>, n: *mut u32) -> R<()> { unsafe {
        let f: unsafe extern "system" fn(Raw, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT = std::mem::transmute(find(w!("mf.dll"), s!("MFEnumDeviceSources"))?);
        f(a.as_raw(), p, n).ok()
    } }
    pub unsafe fn reader(src: &IMFMediaSource, a: &IMFAttributes) -> R<IMFSourceReader> { unsafe {
        let f: unsafe extern "system" fn(Raw, Raw, *mut Raw) -> HRESULT = std::mem::transmute(find(w!("mfreadwrite.dll"), s!("MFCreateSourceReaderFromMediaSource"))?);
        let mut p: Raw = std::ptr::null_mut(); f(src.as_raw(), a.as_raw(), &mut p).ok()?; Ok(IMFSourceReader::from_raw(p))
    } }
}
struct Mf;
impl Mf { fn new() -> Mf { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); let _ = late::start(MF_VERSION, MFSTARTUP_LITE); } Mf } }
impl Drop for Mf { fn drop(&mut self) { unsafe { let _ = late::stop(); CoUninitialize(); } } }
fn text(a: &IMFActivate, k: &GUID) -> Option<String> { unsafe { let (mut p, mut n) = (PWSTR::null(), 0); a.GetAllocatedString(k, &mut p, &mut n).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s } }
fn all() -> R<Vec<(Device, IMFActivate)>> {
    unsafe {
        let a = late::attributes(1)?;
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        late::sources(&a, &mut p, &mut n)?;
        let v = (0..n as usize).filter_map(|i| { let x = (*p.add(i)).take()?; Some((Device { id: text(&x, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?, name: text(&x, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)? }, x)) }).collect();
        CoTaskMemFree(Some(p as _));
        Ok(v)
    }
}
pub fn list() -> R<Vec<Device>> { let _m = Mf::new(); Ok(all()?.into_iter().map(|d| d.0).collect()) }

const FIRST: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
fn begin(id: &str) -> R<(IMFMediaSource, IMFSourceReader)> {
    unsafe {
        let l = all()?;
        let (_, a) = l.iter().find(|d| d.0.id == id).or(l.first()).ok_or_else(|| windows::core::Error::new(MF_E_NOT_FOUND, "no camera"))?;
        let src: IMFMediaSource = a.ActivateObject()?;
        let o = late::attributes(1)?;
        o.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let r = late::reader(&src, &o)?;
        // The kind nearest to what is wanted, quick ones first.
        let mut best: Option<(i64, IMFMediaType)> = None;
        for n in 0..400 {
            let Ok(t) = r.GetNativeMediaType(FIRST, n) else { break };
            let (Ok(s), Ok(f)) = (t.GetUINT64(&MF_MT_FRAME_SIZE), t.GetUINT64(&MF_MT_FRAME_RATE)) else { continue };
            let (w, h, fps) = ((s >> 32) as i64, (s & 0xffff_ffff) as i64, (f >> 32) as i64 / (f & 0xffff_ffff).max(1) as i64);
            let score = -(w * h - (WIDE * HIGH) as i64).abs() / 100 - if fps < 24 { 9000 } else { 0 } - if fps > 31 { 40 } else { 0 } - if w > 1920 { 90_000 } else { 0 };
            if best.as_ref().is_none_or(|b| score > b.0) { best = Some((score, t)); }
        }
        if let Some((_, t)) = best { r.SetCurrentMediaType(FIRST, None, &t)?; }
        let t = late::kind()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        r.SetCurrentMediaType(FIRST, None, &t)?;
        Ok((src, r))
    }
}
struct End(Arc<AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, Relaxed); } }
pub fn open(id: &str, mut see: Snap, gone: Gone) -> Result<Running, String> {
    let (id, stop) = (id.to_string(), Arc::new(AtomicBool::new(false)));
    let end = End(stop.clone());
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("call-camera".into()).spawn(move || {
        let _m = Mf::new();
        let (src, r) = match begin(&id) {
            Ok(x) => x,
            Err(e) => { let c = e.code(); let _ = tx.send(Err(if c.0 as u32 == 0x8007_0005 { "privacy".into() } else if c == MF_E_HW_MFT_FAILED_START_STREAMING || c == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED { "busy".into() } else { e.message() })); return; }
        };
        let mut out = Yuv::default();
        let mut told = false;
        let mut run = || -> R<()> { unsafe {
            while !stop.load(Relaxed) {
                let (mut flags, mut s) = (0, None);
                r.ReadSample(FIRST, 0, None, Some(&mut flags), None, Some(&mut s))?;
                if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 { return Err(windows::core::Error::new(MF_E_END_OF_STREAM, "the camera is gone")); }
                let Some(s): Option<IMFSample> = s else { continue };
                if !told { told = true; let _ = tx.send(Ok(())); }
                let t = r.GetCurrentMediaType(FIRST)?;
                let z = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (w, h) = ((z >> 32) as usize, (z & 0xffff_ffff) as usize);
                let b = s.ConvertToContiguousBuffer()?;
                if let Ok(two) = b.cast::<IMF2DBuffer>() {
                    let (mut p, mut pitch) = (std::ptr::null_mut(), 0);
                    two.Lock2D(&mut p, &mut pitch)?;
                    if pitch > 0 && pitch as usize >= w { let k = pitch as usize; let d = std::slice::from_raw_parts(p, k * h * 3 / 2); from_nv12(d, k, &d[k * h..], k, w, h, &mut out); see(&mut out); }
                    two.Unlock2D()?;
                } else {
                    let (mut p, mut n) = (std::ptr::null_mut(), 0);
                    b.Lock(&mut p, None, Some(&mut n))?;
                    if n as usize >= w * h * 3 / 2 { let d = std::slice::from_raw_parts(p, n as usize); from_nv12(d, w, &d[w * h..], w, w, h, &mut out); see(&mut out); }
                    b.Unlock()?;
                }
            }
            Ok(())
        } };
        let e = run();
        unsafe { let _ = src.Shutdown(); }
        if let Err(e) = e { let m = if e.code().0 as u32 == 0x8007_0005 { "privacy".into() } else if e.code() == MF_E_HW_MFT_FAILED_START_STREAMING { "busy".into() } else { e.message() }; if !told { let _ = tx.send(Err(m)); } else if !stop.load(Relaxed) { gone(m); } }
    }).map_err(|e| e.to_string())?;
    rx.recv().map_err(|_| "the camera did not answer".to_string())??;
    Ok(Running(Box::new(end)))
}
