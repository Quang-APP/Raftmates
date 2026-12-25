//! What two computers in a call say to each other: once through the group's server to find each other, and after that directly.

use serde::{Deserialize, Serialize};

/// One stay in a call. The same person coming back, or coming from a second computer, gets a new one.
pub type Leg = String;

pub fn token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Passed on by the server. `g` changes whenever a side starts its connection over, `of` is the other side's `g` as this side knows it.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Hello {
    pub g: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// Name, password and certificate print; missing when only addresses are added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<[String; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c: Vec<String>,
}

/// What a computer sends besides its voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind { Screen, Camera }

/// Between the two engines, on the channel where nothing gets lost.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "t")]
pub enum Note {
    /// Which of the other's pictures this side wants to see, and how tall they are shown here.
    #[serde(rename = "w")] Watch { s: bool, c: bool, h: u32 },
    /// Whom this side reaches without help, so that others know whom to ask to pass things on.
    #[serde(rename = "l")] Links { l: Vec<Leg> },
    #[serde(rename = "b")] Bye,
    /// Anything of the app: a flying emoji, a sound, a drawing.
    #[serde(rename = "a")] App { d: serde_json::Value },
}

/// A packet on its way through a third computer: who it is for (going there) or from (coming back), and the packet.
pub fn wrap(leg: &str, packet: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(1 + leg.len() + packet.len());
    v.push(leg.len() as u8);
    v.extend_from_slice(leg.as_bytes());
    v.extend_from_slice(packet);
    v
}
pub fn unwrap(b: &[u8]) -> Option<(&str, &[u8])> {
    let n = *b.first()? as usize;
    Some((std::str::from_utf8(b.get(1..1 + n)?).ok()?, &b[1 + n..]))
}
