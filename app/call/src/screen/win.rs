//! Screens and windows of Windows, through the same way the system's own tools use since the version of 2018.

use super::{Over, See, Source, Still, What};
use crate::device::Running;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}, mpsc};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, IInspectable, Interface};

type R<T> = windows::core::Result<T>;
fn say(e: windows::core::Error) -> String { e.message() }
struct Ro;
impl Ro { fn new() -> Ro { unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); } Ro } }
impl Drop for Ro { fn drop(&mut self) { unsafe { RoUninitialize() } } }

unsafe extern "system" fn add_screen(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL { unsafe { (*(to.0 as *mut Vec<HMONITOR>)).push(m); } true.into() }
unsafe extern "system" fn add_window(w: HWND, to: LPARAM) -> BOOL { unsafe { (*(to.0 as *mut Vec<HWND>)).push(w); } true.into() }
pub fn sources() -> Vec<Source> {
    let mut v = vec![];
    unsafe {
        let mut l: Vec<HMONITOR> = vec![];
        let _ = EnumDisplayMonitors(None, None, Some(add_screen), LPARAM(&mut l as *mut _ as isize));
        for m in &l {
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(*m, &mut i as *mut _ as *mut MONITORINFO).as_bool() { continue; }
            let r = i.monitorInfo.rcMonitor;
            v.push(Source { id: format!("m:{}", m.0 as isize), what: What::Screen, name: String::from_utf16_lossy(&i.szDevice).trim_end_matches('\0').trim_start_matches("\\\\.\\").to_string(), w: (r.right - r.left) as usize, h: (r.bottom - r.top) as usize });
        }
        let mut l: Vec<HWND> = vec![];
        let _ = EnumWindows(Some(add_window), LPARAM(&mut l as *mut _ as isize));
        for w in l {
            if !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() || GetAncestor(w, GA_ROOT) != w { continue; }
            let mut pid = 0;
            GetWindowThreadProcessId(w, Some(&mut pid));
            if pid == std::process::id() || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 { continue; }
            // Some programs of the system keep a window that nobody sees.
            let mut hidden = 0u32;
            if DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut hidden as *mut _ as _, 4).is_ok() && hidden != 0 { continue; }
            let mut n = [0u16; 256];
            let k = GetWindowTextW(w, &mut n) as usize;
            let mut r = RECT::default();
            if k == 0 || GetWindowRect(w, &mut r).is_err() || r.right - r.left < 80 || r.bottom - r.top < 60 { continue; }
            v.push(Source { id: format!("w:{}", w.0 as isize), what: What::Window, name: String::from_utf16_lossy(&n[..k]), w: (r.right - r.left) as usize, h: (r.bottom - r.top) as usize });
        }
    }
    v
}

fn item(id: &str) -> Result<GraphicsCaptureItem, String> {
    let f = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(say)?;
    let (k, n) = id.split_once(':').ok_or("no such source")?;
    let n: isize = n.parse().map_err(|_| "no such source")?;
    unsafe { if k == "m" { f.CreateForMonitor(HMONITOR(n as _)) } else { f.CreateForWindow(HWND(n as _)) } }.map_err(say)
}
fn device() -> R<(ID3D11Device, ID3D11DeviceContext)> {
    let make = |t: D3D_DRIVER_TYPE| unsafe {
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(None, t, windows::Win32::Foundation::HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
        Ok((d.unwrap(), c.unwrap()))
    };
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))
}
/// Copies from the graphics card into memory that can be read. One copy waits its turn, so nothing stands still for it.
struct Copy { d: ID3D11Device, c: ID3D11DeviceContext, into: Vec<ID3D11Texture2D>, w: u32, h: u32, n: usize }
impl Copy {
    fn take(&mut self, t: &ID3D11Texture2D, w: u32, h: u32, see: &mut dyn FnMut(Still)) -> R<()> {
        unsafe {
            let mut full = D3D11_TEXTURE2D_DESC::default();
            t.GetDesc(&mut full);
            let (w, h) = (w.min(full.Width), h.min(full.Height));
            if (w, h) != (self.w, self.h) || self.into.is_empty() {
                let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0 };
                self.into.clear();
                for _ in 0..2 { let mut x = None; self.d.CreateTexture2D(&d, None, Some(&mut x))?; self.into.extend(x); }
                (self.w, self.h, self.n) = (w, h, 0);
            }
            let b = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            self.c.CopySubresourceRegion(&self.into[self.n % 2], 0, 0, 0, 0, t, 0, Some(&b));
            self.c.Flush();
            self.n += 1;
            // The very first has none before it.
            let from = &self.into[if self.n == 1 { 0 } else { self.n % 2 }];
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.c.Map(from, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            see(Still { data: std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * (h as usize - 1) + w as usize * 4), stride: m.RowPitch as usize, w: w as usize, h: h as usize });
            self.c.Unmap(from, 0);
            Ok(())
        }
    }
}
struct End(Arc<AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, Relaxed); } }

pub fn watch(id: &str, fps: u32, mut see: See, over: Over) -> Result<Running, String> {
    let (id, stop) = (id.to_string(), Arc::new(AtomicBool::new(false)));
    let end = End(stop.clone());
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("call-screen".into()).spawn(move || {
        let _r = Ro::new();
        let mut told = false;
        let mut run = || -> Result<(), String> {
            if !GraphicsCaptureSession::IsSupported().unwrap_or(false) { return Err("this Windows is too old to share a screen".into()); }
            let it = item(&id)?;
            let (d, c) = device().map_err(say)?;
            let dx: IDXGIDevice = d.cast().map_err(say)?;
            let rt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dx) }.map_err(say)?.cast().map_err(say)?;
            let mut size = it.Size().map_err(say)?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size).map_err(say)?;
            let s = pool.CreateCaptureSession(&it).map_err(say)?;
            // The yellow frame around it can be left out on newer ones; without the right to do so it simply stays.
            let _ = s.SetIsBorderRequired(false);
            let _ = s.SetIsCursorCaptureEnabled(true);
            let (wake, woken) = mpsc::sync_channel::<()>(1);
            let wake2 = Mutex::new(wake.clone());
            pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| { let _ = wake2.lock().map(|w| w.try_send(())); Ok(()) })).map_err(say)?;
            let closed = Arc::new(AtomicBool::new(false));
            let (c2, wake) = (closed.clone(), Mutex::new(wake));
            it.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| { c2.store(true, Relaxed); let _ = wake.lock().map(|w| w.try_send(())); Ok(()) })).map_err(say)?;
            s.StartCapture().map_err(say)?;
            let begun = Instant::now();
            let mut copy = Copy { d, c, into: vec![], w: 0, h: 0, n: 0 };
            let step = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
            let mut next = Instant::now();
            let mut last: Option<(ID3D11Texture2D, Direct3D11CaptureFrame)> = None;
            while !stop.load(Relaxed) && !closed.load(Relaxed) {
                let quiet = woken.recv_timeout(Duration::from_millis(150)).is_err();
                if !told && quiet && begun.elapsed() > Duration::from_secs(2) { return Err("no picture came".into()); }
                if quiet {
                    // Nothing moves any more: hand over the copy that still waits.
                    if let Some((t, _)) = &last { let (w, h) = (copy.w, copy.h); copy.take(t, w, h, &mut *see).map_err(say)?; last = None; }
                    continue;
                }
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                let mut f = None;
                while let Ok(x) = pool.TryGetNextFrame() { f = Some(x); }
                let Some(f) = f else { continue };
                next = (next + step).max(Instant::now());
                let now = f.ContentSize().map_err(say)?;
                let t: ID3D11Texture2D = unsafe { f.Surface().and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>()).and_then(|s| s.GetInterface()) }.map_err(say)?;
                if now.Width > 1 && now.Height > 1 { copy.take(&t, now.Width as u32, now.Height as u32, &mut *see).map_err(say)?; if !told { told = true; let _ = tx.send(Ok(())); } }
                if now != size && now.Width > 0 && now.Height > 0 { size = now; last = None; drop(t); drop(f); pool.Recreate(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size).map_err(say)?; } else { last = Some((t, f)); }
            }
            let _ = s.Close();
            let _ = pool.Close();
            if closed.load(Relaxed) { Err("closed".into()) } else { Ok(()) }
        };
        let Err(why) = run() else { return };
        if told { if !stop.load(Relaxed) { over(why); } return; }
        // Older systems, remote desktops and some drivers cannot do it that way. The old one takes more work, but it runs everywhere.
        let step = Duration::from_secs_f64(1.0 / fps.clamp(1, 30) as f64);
        while !stop.load(Relaxed) {
            let t = Instant::now();
            let Some((w, h, b)) = grab(&id, false) else { if told { over("closed".into()); } else { let _ = tx.send(Err(why)); } return };
            see(Still { data: &b, stride: w * 4, w, h });
            if !told { told = true; let _ = tx.send(Ok(())); }
            std::thread::sleep(step.saturating_sub(t.elapsed()).max(Duration::from_millis(4)));
        }
    }).map_err(|e| e.to_string())?;
    rx.recv().map_err(|_| "the system did not answer".to_string())??;
    Ok(Running(Box::new(end)))
}

/// A quick look for the list, in the old way that needs no device.
pub fn glance(id: &str) -> Option<(usize, usize, Vec<u8>)> { grab(id, true) }
fn grab(id: &str, small: bool) -> Option<(usize, usize, Vec<u8>)> {
    let (k, n) = id.split_once(':')?;
    let n: isize = n.parse().ok()?;
    unsafe {
        let (win, r) = if k == "m" {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(HMONITOR(n as _), &mut i).as_bool() { return None; }
            (None, i.rcMonitor)
        } else { let mut r = RECT::default(); GetWindowRect(HWND(n as _), &mut r).ok()?; (Some(HWND(n as _)), r) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w < 2 || h < 2 { return None; }
        // Small at once: a list of twenty windows should not wait for twenty large pictures.
        let k = if small { (480.0 / w as f32).min(1.0) } else { 1.0 };
        let (tw, th) = if win.is_some() { (w, h) } else { (((w as f32 * k) as i32).max(2), ((h as f32 * k) as i32).max(2)) };
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, tw, th);
        let old = SelectObject(dc, bmp.into());
        let ok = match win {
            Some(x) => windows::Win32::Storage::Xps::PrintWindow(x, dc, windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(2)).as_bool(),
            None if !small => {
                let ok = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT).is_ok();
                // The pointer is not part of what lies on the screen.
                let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
                if GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING {
                    let mut i = ICONINFO::default();
                    if GetIconInfo(HICON(c.hCursor.0), &mut i).is_ok() {
                        let _ = DrawIconEx(dc, c.ptScreenPos.x - r.left - i.xHotspot as i32, c.ptScreenPos.y - r.top - i.yHotspot as i32, HICON(c.hCursor.0), 0, 0, 0, None, DI_NORMAL);
                        for b in [i.hbmMask, i.hbmColor] { if !b.is_invalid() { let _ = DeleteObject(b.into()); } }
                    }
                }
                ok
            }
            None => { SetStretchBltMode(dc, HALFTONE); StretchBlt(dc, 0, 0, tw, th, Some(screen), r.left, r.top, w, h, SRCCOPY).as_bool() }
        };
        let mut b = vec![0u8; (tw * th * 4) as usize];
        let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: tw, biHeight: -th, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        SelectObject(dc, old);
        let got = GetDIBits(dc, bmp, 0, th as u32, Some(b.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        (ok && got > 0).then_some((tw as usize, th as usize, b))
    }
}
