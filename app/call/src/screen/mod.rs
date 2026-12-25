//! What can be shown to the others: whole screens and single windows.

use crate::device::Running;

#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win;
#[cfg(target_os = "linux")]
mod x11;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What { Screen, Window }
/// A sign of a program: as wide as high, blue-green-red and how much it covers.
#[derive(Clone, PartialEq, Debug)]
pub struct Badge { pub size: usize, pub data: Vec<u8> }
#[derive(Clone, PartialEq, Debug)]
pub struct Source {
    pub id: String,
    pub what: What,
    pub name: String,
    /// Which program a window belongs to, and its process, so that its sound can go along alone.
    pub app: String,
    pub pid: Option<u32>,
    pub badge: Option<Badge>,
    pub w: usize,
    pub h: usize,
}
impl Source {
    /// The system asks which one itself, and names none before.
    pub fn asks(&self) -> bool { self.id.starts_with("ask") }
}

/// One picture of a screen, blue-green-red and a spare byte for each point.
pub struct Still<'a> { pub data: &'a [u8], pub stride: usize, pub w: usize, pub h: usize }
pub type See = Box<dyn FnMut(Still) + Send>;
/// Told why it ended, when it did so by itself: the window was closed, or somebody stopped it in the system's own bar.
pub type Over = Box<dyn FnOnce(String) + Send>;

#[cfg(target_os = "linux")]
pub fn on_wayland() -> bool { std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) }
/// What there is to choose from.
pub fn sources() -> Vec<Source> {
    #[cfg(target_os = "linux")]
    return if on_wayland() { wayland::sources() } else { x11::sources().unwrap_or_default() };
    #[cfg(windows)]
    return win::sources();
    #[cfg(not(any(windows, target_os = "linux")))]
    vec![]
}
/// Hands over pictures until the answer is dropped, at most `fps` in a second.
pub fn watch(id: &str, fps: u32, see: See, over: Over) -> Result<Running, String> {
    #[cfg(target_os = "linux")]
    return if id.starts_with("ask") { wayland::watch(id, fps, see, over) } else { x11::watch(id, fps, see, over) };
    #[cfg(windows)]
    return win::watch(id, fps, see, over);
    #[cfg(not(any(windows, target_os = "linux")))]
    { let _ = (id, fps, see, over); Err("not on this system".into()) }
}
/// A single picture, for choosing.
pub fn glance(id: &str) -> Option<(usize, usize, Vec<u8>)> {
    #[cfg(target_os = "linux")]
    return if id.starts_with("ask") { None } else { x11::glance(id).ok() };
    #[cfg(windows)]
    return win::glance(id);
    #[cfg(not(any(windows, target_os = "linux")))]
    { let _ = id; None }
}
