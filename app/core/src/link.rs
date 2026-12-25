//! Where a link leads: which well-known site it is, what can be told from the address alone, and what the server found there.

use std::{collections::HashMap, path::{Path, PathBuf}};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{brands::BRANDS, date, disk, lang::t, text};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Post, Film, Song, File, Folder, Paper, Sheet, Deck, Form, Meet, Place, Picture, Page, App, Chat, Task, Code, Design, Game, Shop }
/// `mark` is a letter of the font Be Brands, or `\0` when only the site's own icon will do. `many`: its icon has several colours, so the real one is nicer when it is there.
pub struct Brand { pub name: &'static str, pub kind: Kind, pub mark: char, pub ink: u32, pub night: u32, pub many: bool, pub at: &'static [&'static str] }
impl Kind {
    /// What it is, for a card that has no better words.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Post => t("Post", "Bài đăng"), Kind::Film => "Video", Kind::Song => t("Music", "Nhạc"), Kind::File => t("File", "Tệp"), Kind::Folder => t("Folder", "Thư mục"), Kind::Paper => t("Document", "Tài liệu"), Kind::Sheet => t("Spreadsheet", "Bảng tính"),
            Kind::Deck => t("Slides", "Bản trình chiếu"), Kind::Form => t("Form", "Biểu mẫu"), Kind::Meet => t("Meeting", "Cuộc họp"), Kind::Place => t("Place", "Địa điểm"), Kind::Picture => t("Picture", "Hình ảnh"), Kind::Page => t("Web page", "Trang web"),
            Kind::App => t("App", "Ứng dụng"), Kind::Chat => t("Chat", "Trò chuyện"), Kind::Task => t("Task", "Công việc"), Kind::Code => t("Code", "Mã nguồn"), Kind::Design => t("Design", "Thiết kế"), Kind::Game => t("Game", "Trò chơi"), Kind::Shop => t("Shop", "Mua sắm"),
        }
    }
}

/// The host without `www.`, and the path with what follows it.
fn parts(url: &str) -> (String, &str) {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..cut].rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_ascii_lowercase();
    (host.strip_prefix("www.").map(str::to_string).unwrap_or(host), &rest[cut..])
}
pub fn site(url: &str) -> String { parts(url).0 }
pub fn brand(url: &str) -> Option<&'static Brand> {
    let (host, path) = parts(url);
    let path = path.strip_prefix('/').unwrap_or("");
    let mut best: Option<(usize, &'static Brand)> = None;
    for b in BRANDS {
        for a in b.at {
            let (h, p) = a.split_once('/').unwrap_or((a, ""));
            let host_fits = host.strip_suffix(h).is_some_and(|x| x.is_empty() || x.ends_with('.'));
            if !host_fits || !path.starts_with(p) || !p.is_empty() && path[p.len()..].starts_with(|c: char| c.is_alphanumeric()) { continue; }
            if best.is_none_or(|x| x.0 < a.len()) { best = Some((a.len(), b)); }
        }
    }
    best.map(|x| x.1)
}

/// `%C3%A1` as á. What does not make sense that way stays as it is.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] == b'%' && let (Some(x), Some(y)) = (hex(i + 1), hex(i + 2)) && x * 16 + y >= 0x20 { out.push((x * 16 + y) as u8); i += 3; } else { out.push(b[i]); i += 1; }
    }
    String::from_utf8(out).ok().filter(|s| !s.contains(|c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))).unwrap_or_else(|| s.to_string())
}
/// An address as people read it: no `https://www.`, no ballast at the end, and its middle left out when it is long.
pub fn short(url: &str) -> String {
    let (host, path) = parts(url);
    let bare = path.split(['?', '#']).next().unwrap_or("");
    let more = &path[bare.len()..];
    // What only counts visitors says nothing to a reader.
    let more = if more.starts_with('?') && more[1..].split('&').all(|p| ["utm_", "si=", "s=", "t=", "usp=", "fbclid=", "igsh=", "igshid=", "ref=", "ref_src=", "feature=", "gclid="].iter().any(|k| p.starts_with(k))) { "" } else { more };
    let s = decode(&format!("{host}{}{more}", bare.trim_end_matches('/')));
    let n = s.chars().count();
    if n <= 58 { return s; }
    let c: Vec<char> = s.chars().collect();
    format!("{}…{}", c[..40].iter().collect::<String>(), c[n - 14..].iter().collect::<String>())
}
/// The name of what is behind a link, as far as the address gives it away. This is all there is without a connection, or when the page is closed.
pub fn guess(url: &str) -> Option<String> {
    let (host, path) = parts(url);
    let whole = path.split(['?', '#']).next().unwrap_or("");
    let p: Vec<String> = whole.split('/').filter(|x| !x.is_empty()).map(decode).collect();
    let at = |n: usize| p.get(n).map(String::as_str);
    let name = brand(url).map_or("", |b| b.name);
    let words = |s: &str| {
        let s = s.rsplit_once('.').filter(|x| matches!(x.1, "html" | "htm" | "php" | "aspx")).map_or(s, |x| x.0);
        let w: Vec<&str> = s.split(['-', '_', '+', ' ']).filter(|w| !w.is_empty()).collect();
        // Real words, not a number of a page.
        let real = w.iter().filter(|w| w.chars().all(char::is_alphabetic)).count();
        (real >= 2 && real * 2 >= w.len()).then(|| { let s = w.join(" "); let mut c = s.chars(); c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect()) })
    };
    match name {
        "X" | "Threads" | "Instagram" | "TikTok" | "Bluesky" => {
            let who = if name == "Bluesky" { at(1) } else { at(0) }.filter(|a| !matches!(*a, "i" | "p" | "reel" | "reels" | "home" | "search" | "explore" | "hashtag" | "intent" | "share" | "stories" | "t" | "post"))?;
            Some(format!("@{}", who.trim_start_matches('@')))
        }
        "GitHub" | "GitLab" | "Bitbucket" if host.starts_with("gist") => None,
        "GitHub" | "GitLab" | "Bitbucket" => {
            let own = p.iter().filter(|x| *x != "-").collect::<Vec<_>>();
            let base = format!("{}/{}", own.first()?, own.get(1)?);
            Some(match (own.get(2).map(|s| s.as_str()), own.get(3)) { (Some("pull" | "issues" | "merge_requests" | "discussions" | "pull-requests"), Some(n)) if n.parse::<u32>().is_ok() => format!("{base} #{n}"), (Some("blob" | "tree" | "src"), Some(_)) if own.len() > 4 => own.last()?.to_string(), _ => base })
        }
        "Reddit" => at(0).filter(|a| *a == "r").and(at(1)).map(|r| at(4).and_then(&words).unwrap_or_else(|| format!("r/{r}"))),
        "Google Maps" => at(2).filter(|_| at(1) == Some("place")).map(|x| x.replace('+', " ")),
        "Notion" => { let l = p.last()?; let cut = l.char_indices().rev().nth(31).map_or(0, |x| x.0); let l = if l.len() > 32 && l[cut..].chars().all(|c| c.is_ascii_hexdigit()) { l[..cut].trim_end_matches('-') } else { l }; (!l.is_empty() && l.len() < 32).then(|| l.replace('-', " ")) }
        "Figma" => at(2).filter(|_| matches!(at(0), Some("file" | "design" | "proto" | "board" | "slides" | "make"))).map(|x| x.replace('-', " ")),
        "Linear" => at(2).filter(|_| at(1) == Some("issue")).map(|k| at(3).and_then(&words).map_or(k.to_string(), |w| format!("{k} {w}"))),
        "Jira" => at(1).filter(|_| at(0) == Some("browse")).map(str::to_string),
        "Trello" => at(2).and_then(&words),
        "Wikipedia" => at(1).filter(|_| at(0) == Some("wiki")).map(|x| x.replace('_', " ")),
        "Steam" => at(2).filter(|_| at(0) == Some("app")).map(|x| x.replace('_', " ").trim().to_string()),
        "npm" => at(1).filter(|_| at(0) == Some("package")).map(|a| if a.starts_with('@') { format!("{a}/{}", at(2).unwrap_or("")) } else { a.into() }),
        "crates.io" => at(1).filter(|_| at(0) == Some("crates")).or_else(|| at(0).filter(|_| host == "docs.rs")).map(str::to_string),
        "Google Docs" | "Google Sheets" | "Google Slides" | "Google Forms" | "Google Drive" | "YouTube" | "Spotify" | "Discord" | "Slack" | "Zoom" | "Google Meet" | "Facebook" | "OneDrive" | "SharePoint" => None,
        _ => {
            let l = p.last()?;
            // A file by its name.
            if let Some((a, e)) = l.rsplit_once('.') && a.len() > 1 && matches!(e.to_ascii_lowercase().as_str(), "pdf" | "zip" | "png" | "jpg" | "jpeg" | "webp" | "gif" | "mp4" | "mp3" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" | "txt" | "md" | "rar" | "7z" | "exe" | "apk" | "dmg" | "psd" | "blend") { return Some(l.replace('+', " ")); }
            words(l)
        }
    }.map(|s| text::truncate(s.trim(), 120)).filter(|s| !s.is_empty())
}

/// What the server found behind a link.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Card {
    pub title: String, pub description: String, pub site: String, pub by: String, pub on: Option<i64>, pub image: bool, pub icon: bool, pub big: bool, pub closed: bool,
    /// A post has pictures or a film that the card cannot show.
    pub more: bool,
    /// What the site answered when it did not want to tell, such as "429".
    pub why: String,
    /// When it was fetched and when it was last looked at.
    pub at: i64, pub used: i64,
}
impl Card {
    pub fn read(v: &Value) -> Card {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let b = |k: &str| v[k].is_string() || v[k] == Value::Bool(true);
        Card { title: s("title"), description: s("description"), site: s("site"), by: s("by"), on: v["on"].as_i64(), image: b("image"), icon: b("icon"), big: b("big"), closed: b("closed"), more: b("more"), why: s("why"), at: date::now(), used: date::now() }
    }
    fn old(&self) -> bool { let age = date::now() - self.at; age > if !self.why.is_empty() { 600_000 } else if self.title.is_empty() { 3_600_000 } else { 14 * 86_400_000 } || age < 0 }
}

/// Doors that sites keep open for everybody who wants to show their pages. Where one turns the server away, because many
/// share its address, the app asks there itself. Nothing but these is ever asked, whatever the server says.
pub fn may_ask(url: &str) -> bool { ["https://publish.x.com/oembed?", "https://www.youtube.com/oembed?", "https://vimeo.com/api/oembed.json?", "https://www.dailymotion.com/services/oembed?", "https://soundcloud.com/oembed?", "https://open.spotify.com/oembed?", "https://www.tiktok.com/oembed?", "https://www.reddit.com/oembed?", "https://www.flickr.com/services/oembed/?", "https://speakerdeck.com/oembed.json?", "https://www.ted.com/services/v1/oembed.json?"].iter().any(|d| url.starts_with(d)) && url.len() < 4000 && !url.contains(char::is_whitespace) }

/// The cards that are known, kept on disk so a room looks the same at once when it is opened again.
#[derive(Default)]
pub struct Cards { map: HashMap<String, Card>, file: PathBuf, tried: HashMap<String, i64>, dirty: bool }
const KEEP: usize = 900;
impl Cards {
    pub fn load(dir: &Path) -> Cards { let file = dir.join("links.json"); let mut map: HashMap<String, Card> = disk::load(&file).unwrap_or_default();
        // Version 1.6.0 kept cards that said no more than "X".
        map.retain(|u, c| !c.description.is_empty() || c.title.is_empty() || brand(u).is_none_or(|b| !b.name.eq_ignore_ascii_case(&c.title)));
        Cards { map, file, ..Cards::default() } }
    pub fn get(&self, url: &str) -> Option<&Card> { self.map.get(url) }
    /// Whether somebody should ask the server now. Says so once, and again a while later when there was no answer.
    pub fn wants(&mut self, url: &str) -> bool {
        if self.map.get(url).is_some_and(|c| !c.old()) || url.len() > 2000 { return false; }
        let now = date::now();
        if self.tried.get(url).is_some_and(|t| (0..30_000).contains(&(now - t))) { return false; }
        self.tried.insert(url.into(), now);
        true
    }
    /// No answer yet: a new card is on its way, or the last try is only seconds ago.
    pub fn waits(&self, url: &str) -> bool { !self.map.contains_key(url) && self.tried.get(url).is_none_or(|t| date::now() - t < 12_000) }
    pub fn put(&mut self, url: &str, c: Card) { self.map.insert(url.into(), c); self.dirty = true; }
    pub fn forget(&mut self, url: &str) { self.tried.remove(url); if let Some(c) = self.map.get_mut(url) { c.at = 0; } }
    /// What to write, when there is something new.
    pub fn to_save(&mut self) -> Option<(PathBuf, Vec<u8>)> {
        if !std::mem::take(&mut self.dirty) { return None; }
        if self.map.len() > KEEP { let mut l: Vec<_> = self.map.iter().map(|(k, c)| (c.at.max(c.used), k.clone())).collect(); l.sort(); for (_, k) in l.into_iter().take(self.map.len() - KEEP * 4 / 5) { self.map.remove(&k); } }
        Some((self.file.clone(), serde_json::to_vec(&self.map).ok()?))
    }
    pub fn clear(&mut self) { self.map.clear(); self.tried.clear(); self.dirty = false; }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Id;
    use serde_json::json;
    #[test]
    fn knows_where_it_leads() {
        for (u, want) in [
            ("https://x.com/a/status/1", Some(("X", Kind::Post))), ("https://mobile.twitter.com/a", Some(("X", Kind::Post))), ("https://netflix.com/x.com", Some(("Netflix", Kind::Film))), ("https://fox.com/", None), ("https://notx.com", None),
            ("https://www.youtube.com/watch?v=1", Some(("YouTube", Kind::Film))), ("https://music.youtube.com/watch?v=1", Some(("YouTube Music", Kind::Song))), ("HTTPS://YOUTU.BE/1", Some(("YouTube", Kind::Film))),
            ("https://drive.google.com/file/d/1/view", Some(("Google Drive", Kind::File))), ("https://drive.google.com/drive/folders/1", Some(("Google Drive", Kind::Folder))), ("https://drive.google.com/drive/u/0/folders/1", Some(("Google Drive", Kind::Folder))),
            ("https://docs.google.com/document/d/1/edit", Some(("Google Docs", Kind::Paper))), ("https://docs.google.com/spreadsheets/d/1", Some(("Google Sheets", Kind::Sheet))), ("https://docs.google.com/presentation/d/1", Some(("Google Slides", Kind::Deck))), ("https://forms.gle/1", Some(("Google Forms", Kind::Form))),
            ("https://maps.app.goo.gl/1", Some(("Google Maps", Kind::Place))), ("https://www.google.com/maps/place/x", Some(("Google Maps", Kind::Place))), ("https://www.google.com/search?q=maps", Some(("Google", Kind::Page))), ("https://goo.gl/mapsy", Some(("Google", Kind::Page))),
            ("https://team.notion.site/a", Some(("Notion", Kind::Paper))), ("https://ben.atlassian.net/wiki/x", Some(("Confluence", Kind::Paper))), ("https://ben.atlassian.net/browse/A-1", Some(("Jira", Kind::Task))), ("https://store.steampowered.com/app/1", Some(("Steam", Kind::Game))),
            ("https://x.com@evil.vn/a", None), ("https://x.com.evil.vn/", None), ("https://evil.vn/?u=https://x.com", None), ("http://localhost:8787/", None), ("", None), ("https://", None),
        ] { assert_eq!(brand(u).map(|b| (b.name, b.kind)), want, "{u}"); }
        // Every address in the table finds its own line, and every line has a mark or asks for the site's own.
        for b in BRANDS { for a in b.at { assert_eq!(brand(&format!("https://{a}")).map(|x| (x.name, x.kind)), Some((b.name, b.kind)), "{a}"); } assert!(b.mark != '\0' || b.many, "{}", b.name); }
    }
    #[test]
    fn short_and_guessed() {
        for (u, want) in [
            ("https://www.a.vn/", "a.vn"), ("https://a.vn/b?utm_source=x&utm_medium=y", "a.vn/b"), ("https://a.vn/b?q=1", "a.vn/b?q=1"), ("https://vi.wikipedia.org/wiki/C%C3%A1_thu", "vi.wikipedia.org/wiki/Cá_thu"), ("https://a.vn/%E2%80%AEx", "a.vn/%E2%80%AEx"), ("https://a.vn/%FF%0A", "a.vn/%FF%0A"),
            ("https://a.vn/một/hai/ba/bốn/năm/sáu/bảy/tám/chín/mười/mười-một/mười-hai", "a.vn/một/hai/ba/bốn/năm/sáu/bảy/tám/chín…i-một/mười-hai"),
        ] { assert_eq!(short(u), want); }
        for (u, want) in [
            ("https://x.com/bentau/status/1", Some("@bentau")), ("https://x.com/i/spaces/1", None), ("https://www.tiktok.com/@ben/video/1", Some("@ben")), ("https://bsky.app/profile/mai.vn/post/1", Some("@mai.vn")), ("https://instagram.com/p/abc", None),
            ("https://github.com/raft/oar", Some("raft/oar")), ("https://github.com/raft/oar/pull/12#x", Some("raft/oar #12")), ("https://github.com/raft/oar/blob/main/src/a.rs", Some("a.rs")), ("https://github.com/raft", None), ("https://gitlab.com/a/b/-/issues/4", Some("a/b #4")),
            ("https://team.notion.so/Ke-hoach-0123456789abcdef0123456789abcdef", Some("Ke hoach")), ("https://notion.so/0123456789abcdef0123456789abcdef", None), ("https://www.figma.com/design/KEY/Man-hinh-be?node-id=1", Some("Man hinh be")), ("https://linear.app/be/issue/BE-12/sua-loi-luoi", Some("BE-12 Sua loi luoi")),
            ("https://www.google.com/maps/place/C%E1%BA%A3ng+c%C3%A1/@1,2", Some("Cảng cá")), ("https://vi.wikipedia.org/wiki/C%C3%A1_thu", Some("Cá thu")), ("https://store.steampowered.com/app/42/Raft_Night/", Some("Raft Night")), ("https://www.reddit.com/r/godot/comments/1/my_first_boat/", Some("My first boat")), ("https://www.reddit.com/r/godot", Some("r/godot")),
            ("https://docs.google.com/document/d/abc/edit", None), ("https://a.vn/tin-tuc/ca-map-an-luoi-123.html", Some("Ca map an luoi 123")), ("https://a.vn/p/8f3a-22", None), ("https://a.vn/ban%20do.pdf", Some("ban do.pdf")), ("https://a.vn", None), ("", None), ("https://www.npmjs.com/package/@a/b", Some("@a/b")),
        ] { assert_eq!(guess(u).as_deref(), want, "{u}"); }
        // Nothing that can be written in an address breaks it.
        let bits = ["https://", "www.", "x.com", "é", "%", "%C3", "/", "?", "#", "@", ":", "-", "notion.so/", "0123456789abcdef0123456789abcdefg", "…", "github.com/", "日本", "."];
        for n in 0..30_000usize { let (mut k, mut s) = (n * 7919 + 5, String::new()); for _ in 0..7 { s += bits[k % bits.len()]; k = k / bits.len() + n; } let _ = (brand(&s), short(&s), guess(&s), site(&s)); }
    }
    #[test]
    fn cards_are_kept() {
        let d = std::env::temp_dir().join(format!("rm-links-{}", std::process::id()));
        let mut c = Cards::load(&d);
        assert!(c.wants("https://a.vn") && !c.wants("https://a.vn") && c.waits("https://a.vn"));
        c.put("https://a.vn", Card::read(&serde_json::json!({"title": "Một", "image": "https://a.vn/x.png", "icon": null, "on": 5})));
        assert!(!c.wants("https://a.vn") && !c.waits("https://a.vn"));
        let (f, b) = c.to_save().unwrap(); assert!(c.to_save().is_none()); disk::write(&f, &b).unwrap();
        let mut c = Cards::load(&d); let x = c.get("https://a.vn").unwrap(); assert!(x.image && !x.icon && x.title == "Một" && x.on == Some(5)); assert!(!c.wants("https://a.vn"));
        c.forget("https://a.vn"); assert!(c.wants("https://a.vn"));
        for n in 0..KEEP + 50 { c.put(&format!("https://a.vn/{n}"), Card { at: n as i64, ..Card::default() }); }
        c.to_save(); assert!(c.map.len() <= KEEP && c.get(&format!("https://a.vn/{}", KEEP + 49)).is_some() && c.get("https://a.vn/0").is_none());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn only_known_doors_are_asked() {
        for u in ["https://publish.x.com/oembed?url=https%3A%2F%2Fx.com%2Fa%2Fstatus%2F1", "https://www.reddit.com/oembed?url=x"] { assert!(may_ask(u), "{u}"); }
        for u in ["http://publish.x.com/oembed?url=x", "https://publish.x.com.evil.vn/oembed?url=x", "https://publish.x.com/other", "https://127.0.0.1/", "https://publish.x.com/oembed?a b", ""] { assert!(!may_ask(u), "{u}"); }
    }
    #[test]
    fn a_card_that_only_says_x_is_not_kept() {
        let dir = std::env::temp_dir().join(format!("raftmates-links-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Cards::load(&dir);
        for (u, v) in [("https://x.com/a/status/1", json!({"title": "X"})), ("https://x.com/a/status/2", json!({"title": "Mai (@mai)"})), ("https://x.com/a/status/3", json!({"title": "", "why": "429"}))] { c.put(u, Card::read(&v)); }
        let (f, d) = c.to_save().unwrap();
        std::fs::write(&f, &d).unwrap();
        let c = Cards::load(&dir);
        assert!(c.get("https://x.com/a/status/1").is_none() && c.get("https://x.com/a/status/2").is_some());
        assert_eq!(c.get("https://x.com/a/status/3").unwrap().why, "429");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
