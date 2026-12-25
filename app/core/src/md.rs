//! Markdown, the way the app shows it. Texts are stored as Markdown with four additions that carry an id, so a later
//! rename never breaks them: `@[Name](user:ID)`, `#[BE-12](issue:ID)`, `![name](file:ID)` and `:[name](emoji:ID)`.

use std::ops::Range;

use crate::model::Id;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Look { pub bold: bool, pub italic: bool, pub strike: bool, pub code: bool, /** A link in `<>`: whoever wrote it wants no card for it. */ pub quiet: bool }
#[derive(Clone, PartialEq, Debug)]
pub enum Target { Url(String), User(Id), Issue(Id), Page(Id), Number(i64), File(Id), Emoji(Id) }
/// A run of text that looks the same, and where it stands in the source.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece { pub text: String, pub at: Range<usize>, pub look: Look, pub to: Option<Target> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Marker { Bullet, Number(u32), Task(bool) }
#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    Para(Vec<Piece>),
    Heading(u8, Vec<Piece>),
    /// `line` is the line in the source, so a click can tick its box.
    Item { depth: u8, marker: Marker, line: usize, body: Vec<Piece> },
    Quote(Vec<Block>),
    Code { lang: String, text: String },
    Table(Vec<Vec<Vec<Piece>>>),
    File(Id, String),
    /// Web addresses that stand on lines of their own.
    Links(Vec<String>),
    Rule,
}

pub fn safe_url(u: &str) -> Option<&str> {
    let u = u.trim();
    let low = u.get(..8.min(u.len())).unwrap_or("").to_ascii_lowercase();
    let ok = (low.starts_with("http://") || low.starts_with("https://")) && u.len() > 10 || low.starts_with("mailto:") && u.contains('@');
    (ok && u.len() <= 2048 && !u.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"".contains(c))).then_some(u)
}
fn unescape(s: &str) -> String {
    let (mut out, mut esc) = (String::new(), false);
    for c in s.chars() { if c == '\\' && !esc { esc = true; } else { out.push(c); esc = false; } }
    out
}
pub fn escape_name(s: &str) -> String { s.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]").replace('\n', " ") }
pub fn user_token(name: &str, id: Id) -> String { format!("@[{}](user:{id})", escape_name(name)) }
pub fn issue_token(key: &str, id: Id) -> String { format!("#[{}](issue:{id})", escape_name(key)) }
pub fn page_token(title: &str, id: Id) -> String { format!("#[{}](page:{id})", escape_name(title)) }
pub fn emoji_token(name: &str, id: Id) -> String { format!(":[{}](emoji:{id})", escape_name(name)) }
pub fn file_token(name: &str, id: Id) -> String { format!("![{}](file:{id})", escape_name(name)) }

/// `[text](target)` at the start of `s`: the text, the target and the whole length.
fn bracket(s: &str) -> Option<(&str, &str, usize)> {
    let (b, mut i, mut depth) = (s.as_bytes(), 1, 1);
    if b.first() != Some(&b'[') { return None; }
    while i < b.len() && depth > 0 {
        match b[i] { b'\\' => i += 1, b'[' => depth += 1, b']' => depth -= 1, _ => {} }
        i += 1;
    }
    if depth > 0 || b.get(i) != Some(&b'(') { return None; }
    let (text, rest) = (&s[1..i - 1], &s[i + 1..]);
    let mut open = 0;
    let end = rest.char_indices().find(|&(_, c)| { match c { '(' => open += 1, ')' if open == 0 => return true, ')' => open -= 1, '\n' => return true, _ => {} } false }).filter(|&(_, c)| c == ')')?.0;
    // A title after the address is allowed and left out.
    let to = rest[..end].trim().split(" \"").next().unwrap_or("").trim().trim_start_matches('<').trim_end_matches('>');
    Some((text, to, i + 1 + end + 1))
}
/// One of the additions at the start of `s`.
pub fn token(s: &str) -> Option<(Target, String, usize)> {
    let kind = s.as_bytes().first()?;
    if !matches!(kind, b'@' | b'#' | b'!' | b':') { return None; }
    let (text, to, len) = bracket(&s[1..])?;
    let (what, id) = to.split_once(':')?;
    let id = Id::parse(id)?;
    let target = match (kind, what) { (b'@', "user") => Target::User(id), (b'#', "issue") => Target::Issue(id), (b'#', "page") => Target::Page(id), (b'!', "file") => Target::File(id), (b':', "emoji") => Target::Emoji(id), _ => return None };
    Some((target, unescape(text), len + 1))
}

struct Scan<'a> { src: &'a str, key: Option<&'a str>, out: Vec<Piece>, marks: Vec<Range<usize>> }
impl Scan<'_> {
    fn push(&mut self, at: Range<usize>, look: Look, to: &Option<Target>) {
        if at.is_empty() { return; }
        let text = &self.src[at.clone()];
        if let Some(p) = self.out.last_mut() && p.look == look && p.to == *to && p.at.end == at.start && !matches!(to, Some(Target::User(_) | Target::Issue(_) | Target::Page(_) | Target::Number(_) | Target::Emoji(_))) {
            p.text.push_str(text);
            p.at.end = at.end;
            return;
        }
        self.out.push(Piece { text: text.into(), at, look, to: to.clone() });
    }
    fn run(&mut self, r: Range<usize>, look: Look, to: &Option<Target>, depth: u8) {
        let (b, src) = (self.src.as_bytes(), self.src);
        let (mut i, mut from) = (r.start, r.start);
        let before = |i: usize| src[r.start..i].chars().next_back();
        while i < r.end {
            let rest = &src[i..r.end];
            // (length used, whether it was shown)
            let used = match b[i] {
                b'\\' if rest.len() > 1 && b[i + 1].is_ascii_punctuation() => {
                    self.push(from..i, look, to);
                    self.marks.push(i..i + 1);
                    self.push(i + 1..i + 2, look, to);
                    2
                }
                b'`' => {
                    let n = rest.bytes().take_while(|c| *c == b'`').count();
                    match close_ticks(&rest[n..], n) {
                        Some(end) => {
                            self.push(from..i, look, to);
                            let (s, e) = (i + n, i + n + end);
                            self.marks.push(i..s);
                            self.marks.push(e..e + n);
                            self.push(s..e, Look { code: true, ..look }, to);
                            n + end + n
                        }
                        None => { i += n; continue; }
                    }
                }
                b'@' | b'#' | b'!' | b':' if rest.len() > 1 && b[i + 1] == b'[' => match token(rest) {
                    Some((target, name, len)) => {
                        self.push(from..i, look, to);
                        let shown = match target { Target::User(_) => format!("@{name}"), Target::Emoji(_) => format!(":{name}:"), _ => name };
                        self.out.push(Piece { text: shown, at: i..i + len, look, to: Some(target) });
                        len
                    }
                    None => 0,
                },
                b'[' if to.is_none() && depth < 6 => match bracket(rest).and_then(|(t, u, l)| safe_url(u).map(|u| (t.len(), u.to_string(), l))) {
                    Some((text, url, len)) if text > 0 => {
                        self.push(from..i, look, to);
                        self.marks.push(i..i + 1);
                        self.run(i + 1..i + 1 + text, look, &Some(Target::Url(url)), depth + 1);
                        self.marks.push(i + 1 + text..i + len);
                        len
                    }
                    _ => 0,
                },
                b'*' | b'_' | b'~' if depth < 6 => {
                    let c = b[i];
                    let n = if rest.len() > 1 && b[i + 1] == c { 2 } else { 1 };
                    let opens = rest[n..].chars().next().is_some_and(|x| !x.is_whitespace()) && (c == b'*' || c == b'~' || before(i).is_none_or(|x| !x.is_alphanumeric()));
                    match (opens && !(c == b'~' && n == 1)).then(|| close_mark(&rest[n..], c, n)).flatten() {
                        Some(end) => {
                            self.push(from..i, look, to);
                            self.marks.push(i..i + n);
                            let look = match (c, n) { (b'~', _) => Look { strike: true, ..look }, (_, 2) => Look { bold: true, ..look }, _ => Look { italic: true, ..look } };
                            self.run(i + n..i + n + end, look, to, depth + 1);
                            self.marks.push(i + n + end..i + 2 * n + end);
                            2 * n + end
                        }
                        None => { i += n; continue; }
                    }
                }
                b'h' | b'H' if to.is_none() && before(i).is_none_or(|x| !x.is_alphanumeric()) => match bare_url(rest) {
                    Some(len) => {
                        let angle = i > r.start && b[i - 1] == b'<' && b.get(i + len) == Some(&b'>') && i + len < r.end;
                        self.push(from..if angle { i - 1 } else { i }, look, to);
                        if angle { self.marks.push(i - 1..i); self.marks.push(i + len..i + len + 1); }
                        self.push(i..i + len, Look { quiet: angle, ..look }, &Some(Target::Url(rest[..len].into())));
                        len + usize::from(angle)
                    }
                    None => 0,
                },
                c if to.is_none() && c.is_ascii_alphabetic() && self.key.is_some() && before(i).is_none_or(|x| !x.is_alphanumeric() && x != '-' && x != '/') => match issue_number(rest, self.key.unwrap_or("")) {
                    Some((n, len)) => { self.push(from..i, look, to); self.push(i..i + len, look, &Some(Target::Number(n))); len }
                    None => 0,
                },
                _ => 0,
            };
            if used > 0 { i += used; from = i; } else { i += src[i..].chars().next().map_or(1, char::len_utf8); }
        }
        self.push(from.min(r.end)..r.end, look, to);
    }
}
fn close_ticks(s: &str, n: usize) -> Option<usize> {
    let (b, mut i) = (s.as_bytes(), 0);
    while i < b.len() {
        if b[i] == b'`' { let l = b[i..].iter().take_while(|c| **c == b'`').count(); if l == n && i > 0 { return Some(i); } i += l; } else { i += 1; }
    }
    None
}
fn close_mark(s: &str, c: u8, n: usize) -> Option<usize> {
    let (b, mut i) = (s.as_bytes(), 0);
    while i < b.len() {
        if b[i] == b'\\' { i += 2; continue; }
        if b[i] == b'`' { let l = b[i..].iter().take_while(|c| **c == b'`').count(); i += l + close_ticks(&s[i + l..], l).map_or(0, |e| e + l); continue; }
        if b[i] == c {
            let l = b[i..].iter().take_while(|x| **x == c).count();
            let word = s[i + l..].chars().next().is_some_and(|x| x.is_alphanumeric());
            let fits = i > 0 && !s[..i].ends_with(char::is_whitespace) && (c != b'_' || !word);
            // `***` closes an inner single mark and the outer double one.
            if fits && (l == n || l == 3) { return Some(if l == 3 && n == 2 { i + 1 } else { i }); }
            i += l;
            continue;
        }
        i += 1;
    }
    None
}
fn bare_url(s: &str) -> Option<usize> {
    let low = s.get(..8).or(s.get(..7))?.to_ascii_lowercase();
    if !low.starts_with("http://") && !low.starts_with("https://") { return None; }
    let mut end = s.find(|c: char| c.is_whitespace() || c.is_control() || "<>\"`|".contains(c)).unwrap_or(s.len());
    loop {
        let u = &s[..end];
        let last = u.chars().next_back()?;
        if ".,;:!?'*_~]".contains(last) || last == ')' && u.matches(')').count() > u.matches('(').count() { end -= last.len_utf8(); } else { break; }
    }
    safe_url(&s[..end]).map(|_| end)
}
fn issue_number(s: &str, key: &str) -> Option<(i64, usize)> {
    if key.is_empty() || !s.get(..key.len())?.eq_ignore_ascii_case(key) || s.as_bytes().get(key.len()) != Some(&b'-') { return None; }
    let digits = s[key.len() + 1..].bytes().take_while(u8::is_ascii_digit).count();
    let end = key.len() + 1 + digits;
    if digits == 0 || digits > 7 || s[end..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '-') { return None; }
    Some((s[key.len() + 1..end].parse().ok()?, end))
}

/// The pieces of one line or paragraph, and the ranges of the signs that only give shape. `key` turns `BE-12` into a link.
pub fn inline(src: &str, key: Option<&str>) -> (Vec<Piece>, Vec<Range<usize>>) {
    let mut s = Scan { src, key, out: vec![], marks: vec![] };
    if src.len() > 20_000 { s.push(0..src.len(), Look::default(), &None); } else { s.run(0..src.len(), Look::default(), &None, 0); }
    s.marks.sort_by_key(|m| m.start);
    (s.out, s.marks)
}

pub fn list_item(l: &str) -> Option<(usize, Marker, usize)> {
    let ind = l.len() - l.trim_start_matches(' ').len();
    let s = &l[ind..];
    let (mut marker, mut skip) = match s.as_bytes().first()? {
        b'-' | b'*' | b'+' => (Marker::Bullet, 1),
        c if c.is_ascii_digit() => { let n = s.bytes().take_while(u8::is_ascii_digit).count(); if n > 9 || !matches!(s.as_bytes().get(n), Some(b'.' | b')')) { return None; } (Marker::Number(s[..n].parse().ok()?), n + 1) }
        _ => return None,
    };
    let rest = &s[skip..];
    if !rest.is_empty() && !rest.starts_with(' ') { return None; }
    skip += rest.len() - rest.trim_start_matches(' ').len();
    if marker == Marker::Bullet && let Some(x) = s[skip..].strip_prefix('[') && let Some(c) = x.as_bytes().first() && matches!(c, b' ' | b'x' | b'X') && x[1..].starts_with(']') && (x.len() == 2 || x[2..].starts_with(' ')) {
        marker = Marker::Task(*c != b' ');
        skip += (3 + usize::from(x.len() > 2)).min(s.len() - skip);
    }
    Some((ind, marker, ind + skip))
}
fn fence(l: &str) -> Option<&str> { let s = l.trim_start(); let n = s.bytes().take_while(|c| *c == b'`').count().max(s.bytes().take_while(|c| *c == b'~').count()); (n >= 3).then(|| &s[..n]) }
fn rule(l: &str) -> bool { let s: String = l.split_whitespace().collect(); s.len() >= 3 && ["-", "*", "_"].iter().any(|c| s.chars().all(|x| x.to_string() == *c)) }
fn heading(l: &str) -> Option<(u8, &str)> {
    let s = l.trim_start();
    let n = s.bytes().take_while(|c| *c == b'#').count();
    if !(1..=6).contains(&n) || l.len() - s.len() > 3 || !s[n..].starts_with(' ') { return None; }
    Some((n.min(3) as u8, s[n..].trim().trim_end_matches('#').trim_end()))
}
fn cells(l: &str) -> Vec<&str> { l.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(str::trim).collect() }
fn table_rule(l: &str) -> bool { l.contains('|') && l.contains("--") && cells(l).iter().all(|c| !c.is_empty() && c.chars().all(|x| x == '-' || x == ':')) }

pub fn parse(src: &str, key: Option<&str>) -> Vec<Block> { parse_lines(src, key).0 }
/// Also gives the line each block begins on.
pub fn parse_lines(src: &str, key: Option<&str>) -> (Vec<Block>, Vec<usize>) { let lines: Vec<&str> = src.lines().collect(); blocks(&lines, 0, key, 0) }
/// The headings of a text: how deep, what they say, and on which line they stand.
pub fn headings(src: &str) -> Vec<(u8, String, usize)> {
    let mut code: Option<&str> = None;
    src.lines().enumerate().filter_map(|(n, l)| {
        if let Some(f) = code { if l.trim().starts_with(f) { code = None; } return None; }
        if let Some(f) = fence(l) { code = Some(f); return None; }
        let (d, s) = heading(l)?;
        let s: String = inline(s, None).0.into_iter().map(|p| p.text).collect();
        (!s.trim().is_empty()).then(|| (d, s.trim().to_string(), n))
    }).collect()
}
fn blocks(ls: &[&str], first: usize, key: Option<&str>, depth: u8) -> (Vec<Block>, Vec<usize>) {
    let mut out = vec![];
    // The line each block of `out` begins on; `held` is where the open paragraph began.
    let (mut at, mut held, mut was): (Vec<usize>, usize, usize) = (vec![], 0, 0);
    let mut buf: Vec<&str> = vec![];
    fn flush(buf: &mut Vec<&str>, out: &mut Vec<Block>, key: Option<&str>) { if !buf.is_empty() { para(&buf.join("\n"), out, key); buf.clear(); } }
    // Where each open list level starts, so two or four spaces both work.
    let mut levels: Vec<usize> = vec![];
    let mut i = 0;
    while i < ls.len() {
        let l = ls[i];
        if at.len() < out.len() { let n = out.len(); if held < was { at.push(first + held); } at.resize(n, first + was); }
        if buf.is_empty() { held = i; }
        was = i;
        if let Some(f) = fence(l) {
            flush(&mut buf, &mut out, key);
            let lang = l.trim()[f.len()..].trim().split_whitespace().next().unwrap_or("").to_string();
            let mut body = vec![];
            i += 1;
            while i < ls.len() && !ls[i].trim().starts_with(f) { body.push(ls[i]); i += 1; }
            i += 1;
            out.push(Block::Code { lang, text: body.join("\n") });
            continue;
        }
        if l.trim().is_empty() { flush(&mut buf, &mut out, key); if ls.get(i + 1).is_none_or(|n| list_item(n).is_none() && !n.starts_with("  ")) { levels.clear(); } i += 1; continue; }
        if let Some((n, s)) = heading(l) { flush(&mut buf, &mut out, key); levels.clear(); out.push(Block::Heading(n, inline(s, key).0)); i += 1; continue; }
        if rule(l) { flush(&mut buf, &mut out, key); out.push(Block::Rule); i += 1; continue; }
        if l.trim_start().starts_with('>') && depth < 5 {
            flush(&mut buf, &mut out, key);
            let start = i;
            while i < ls.len() && ls[i].trim_start().starts_with('>') { i += 1; }
            let inner: Vec<&str> = ls[start..i].iter().map(|x| { let x = &x.trim_start()[1..]; x.strip_prefix(' ').unwrap_or(x) }).collect();
            out.push(Block::Quote(blocks(&inner, first + start, key, depth + 1).0));
            continue;
        }
        if buf.is_empty() && l.contains('|') && ls.get(i + 1).is_some_and(|n| table_rule(n)) {
            let cols = cells(l).len();
            let mut rows = vec![];
            let mut k = i;
            while k < ls.len() && ls[k].contains('|') { if k != i + 1 { let mut r: Vec<_> = cells(ls[k]).into_iter().map(|c| inline(c, key).0).collect(); r.resize(cols, vec![]); rows.push(r); } k += 1; }
            out.push(Block::Table(rows));
            i = k;
            continue;
        }
        if let Some((ind, marker, skip)) = list_item(l) {
            flush(&mut buf, &mut out, key);
            while levels.last().is_some_and(|x| *x > ind) { levels.pop(); }
            if levels.last().is_none_or(|x| ind > *x + 1) { levels.push(ind); }
            let mut body = l[skip.min(l.len())..].to_string();
            // Lines that are only moved in belong to the item above.
            while let Some(n) = ls.get(i + 1) && n.starts_with("  ") && !n.trim().is_empty() && list_item(n).is_none() && fence(n).is_none() && !n.trim_start().starts_with('>') { body.push('\n'); body.push_str(n.trim()); i += 1; }
            let (mut files, mut text) = (vec![], vec![]);
            for p in inline(&body, key).0 { match p.to { Some(Target::File(id)) => files.push(Block::File(id, p.text)), _ => text.push(p) } }
            out.push(Block::Item { depth: (levels.len() as u8).saturating_sub(1).min(8), marker, line: first + i - body.matches('\n').count(), body: text });
            out.extend(files);
            i += 1;
            continue;
        }
        buf.push(l);
        i += 1;
    }
    if at.len() < out.len() { let n = out.len(); if held < was { at.push(first + held); } at.resize(n, first + was); }
    let n = buf.is_empty();
    flush(&mut buf, &mut out, key);
    if !n { at.resize(out.len(), first + held); }
    (out, at)
}
/// A paragraph; files in it stand on their own between the text before and after.
fn para(s: &str, out: &mut Vec<Block>, key: Option<&str>) {
    let mut cur: Vec<Piece> = vec![];
    let end = |cur: &mut Vec<Piece>, out: &mut Vec<Block>| {
        if let Some(p) = cur.last_mut() { p.text.truncate(p.text.trim_end().len()); }
        if let Some(p) = cur.first_mut() { p.text = p.text.trim_start().into(); }
        cur.retain(|p| !p.text.is_empty());
        if !cur.is_empty() { out.push(Block::Para(std::mem::take(cur))); }
    };
    for p in inline(s, key).0 {
        match p.to {
            Some(Target::File(id)) => { end(&mut cur, out); out.push(Block::File(id, p.text)); }
            Some(Target::Url(ref u)) if !p.look.quiet && *u == p.text && u.starts_with("http") && s[..p.at.start].rsplit('\n').next().is_none_or(|x| x.trim().is_empty()) && s[p.at.end..].split('\n').next().is_none_or(|x| x.trim().is_empty()) => {
                end(&mut cur, out);
                if let Some(Block::Links(l)) = out.last_mut() { if !l.contains(u) { l.push(p.text); } } else { out.push(Block::Links(vec![p.text])); }
            }
            _ => cur.push(p),
        }
    }
    end(&mut cur, out);
}

/// The text with the box on one line ticked or cleared.
pub fn toggle_task(src: &str, line: usize) -> Option<String> {
    let mut ls: Vec<String> = src.split('\n').map(Into::into).collect();
    let l = ls.get_mut(line)?;
    let at = l.find("[ ]").or_else(|| l.find("[x]")).or_else(|| l.find("[X]"))?;
    let on = l[at..].starts_with("[ ]");
    l.replace_range(at..at + 3, if on { "[x]" } else { "[ ]" });
    Some(ls.join("\n"))
}
/// Finished and all boxes of a text.
pub fn tasks(src: &str) -> (usize, usize) {
    let (mut done, mut all, mut code) = (0, 0, false);
    for l in src.lines() {
        if fence(l).is_some() { code = !code; continue; }
        if !code && let Some((_, Marker::Task(on), _)) = list_item(l.trim_start_matches(['>', ' '])) { all += 1; done += usize::from(on); }
    }
    (done, all)
}
/// What a person reads, on one line.
pub fn plain(src: &str) -> String {
    fn text(ps: &[Piece], out: &mut String) { for p in ps { out.push_str(&p.text); } out.push(' '); }
    fn walk(bs: &[Block], out: &mut String) {
        for b in bs {
            match b {
                Block::Para(p) | Block::Heading(_, p) | Block::Item { body: p, .. } => text(p, out),
                Block::Quote(b) => walk(b, out),
                Block::Code { text, .. } | Block::File(_, text) => { out.push_str(text); out.push(' '); }
                Block::Table(rows) => for c in rows.iter().flatten() { text(c, out) },
                Block::Links(l) => for u in l { out.push_str(u); out.push(' '); },
                Block::Rule => {}
            }
        }
    }
    let mut out = String::new();
    walk(&parse(src, None), &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The files a text shows.
pub fn files(src: &str) -> Vec<Id> {
    let mut out = vec![];
    for (i, _) in src.match_indices("![") { if let Some((Target::File(id), ..)) = token(&src[i..]) && !out.contains(&id) { out.push(id); } }
    out
}
/// Web addresses inside the sentences of a text, for the cards under it. One written as `<https://…>` wants none, and those on lines of their own have their cards there.
pub fn links(src: &str) -> Vec<String> {
    fn take(ps: &[Piece], out: &mut Vec<String>) { for p in ps { if let Some(Target::Url(u)) = &p.to && !p.look.quiet && u.starts_with("http") && !out.contains(u) { out.push(u.clone()); } } }
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs { match b { Block::Para(p) | Block::Heading(_, p) | Block::Item { body: p, .. } => take(p, out), Block::Quote(b) => walk(b, out), Block::Table(rows) => for c in rows.iter().flatten() { take(c, out); }, _ => {} } }
    }
    if !src.contains("http") && !src.contains("HTTP") { return vec![]; }
    let mut out = vec![];
    walk(&parse(src, None), &mut out);
    out
}
/// The same text, with this address in `<>` wherever it stood by itself, or out of them again.
pub fn hush(src: &str, url: &str, quiet: bool) -> String {
    let mut out = String::with_capacity(src.len() + 8);
    let mut done = 0;
    for (n, l) in src.split_inclusive('\n').scan(0, |a, l| { let n = *a; *a += l.len(); Some((n, l)) }) {
        for p in inline(l, None).0 {
            if p.to != Some(Target::Url(url.into())) || p.text != url || p.look.quiet == quiet { continue; }
            let (a, b) = (n + p.at.start, n + p.at.end);
            if quiet { out.push_str(&src[done..a]); out.push('<'); out.push_str(url); out.push('>'); done = b; } else { out.push_str(&src[done..a - 1]); out.push_str(url); done = b + 1; }
        }
    }
    out.push_str(&src[done..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn show(src: &str) -> String {
        inline(src, Some("BE")).0.iter().map(|p| {
            let mut s = String::new();
            if p.look.bold { s.push('b') } if p.look.italic { s.push('i') } if p.look.strike { s.push('s') } if p.look.code { s.push('c') }
            match &p.to { Some(Target::Url(u)) => s += &format!("<{u}>"), Some(Target::Emoji(e)) => s += &format!("~{e}"), Some(Target::Page(e)) => s += &format!("^{e}"), Some(Target::Number(n)) => s += &format!("#{n}"), Some(Target::User(_)) => s += "U", Some(Target::Issue(_)) => s += "I", Some(Target::File(_)) => s += "F", None => {} }
            if s.is_empty() { p.text.clone() } else { format!("{{{s}:{}}}", p.text) }
        }).collect()
    }
    #[test]
    fn where_each_block_begins() {
        let src = "Mở đầu\nhai dòng\n\n## Vòng chơi\n- một\n- hai\n  tiếp\n\n> lời\n\n```rs\n# không phải mục\n```\ncuối\n---\n";
        let (b, at) = parse_lines(src, None);
        assert_eq!(b.len(), at.len());
        assert_eq!(at, [0, 3, 4, 5, 8, 10, 13, 14], "{b:?}");
        assert_eq!(headings(src), [(2, "Vòng chơi".to_string(), 3)]);
        // Whatever is written, every block has its line, and the lines only go down the page.
        let parts = ["a", "", "# b", "- c", "1. d", "> e", "```", "| x | y |", "| - | - |", "---", "  f", "https://a.vn", "![h](file:x)"];
        for n in 0..4000usize { let (mut k, mut l) = (n * 7919 + 13, vec![]); for _ in 0..7 { l.push(parts[k % parts.len()]); k = k / parts.len() + n; } let s = l.join("\n"); let (b, at) = parse_lines(&s, None); assert_eq!(b.len(), at.len(), "{s}"); assert!(at.is_sorted() && at.iter().all(|x| *x < 7), "{s}\n{at:?}"); }
    }
    #[test]
    fn links_on_lines_of_their_own() {
        let kind = |s: &str| parse(s, None).iter().map(|b| match b { Block::Para(_) => "p".to_string(), Block::Links(l) => l.join("+"), Block::Item { .. } => "-".into(), Block::File(..) => "f".into(), _ => "?".into() }).collect::<Vec<_>>().join(" ");
        let (a, b) = ("https://a.vn/x", "https://b.vn");
        for (src, want) in [
            (a.to_string(), a.to_string()), (format!("xem {a}"), "p".into()), (format!("xem nhé\n{a}\nhay lắm"), format!("p {a} p")), (format!("  {a}  \n{b}\n\n{b}"), format!("{a}+{b}")), (format!("{a} {b}"), "p".into()), (format!("<{a}>"), "p".into()),
            (format!("[tên]({a})"), "p".into()), (format!("- {a}"), "-".into()), (format!("**{a}**"), "p".into()), (format!("{a}\n![h](file:0123456789abcdefghijkl)\n{b}"), format!("{a} f {b}")), ("mailto:a@b.vn".into(), "p".into()), (format!("{a}\n{a}"), a.into()),
        ] { assert_eq!(kind(&src), want, "{src}"); let (x, at) = parse_lines(&src, None); assert_eq!(x.len(), at.len(), "{src}"); }
        assert_eq!(plain(&format!("một\n{a}")), format!("một {a}"));
        assert_eq!(links(&format!("{a}\n\nxem {b} và <https://c.vn> với [d](https://d.vn/1)\n- https://e.vn\n```\nhttps://f.vn\n```\n> https://g.vn")), [b, "https://d.vn/1", "https://e.vn"]);
        let s = format!("a {a}, <{a}> [x]({a})\n{a}\nế {b}");
        let q = hush(&s, a, true); assert_eq!(q, format!("a <{a}>, <{a}> [x]({a})\n<{a}>\nế {b}")); assert_eq!(hush(&q, a, false), format!("a {a}, {a} [x]({a})\n{a}\nế {b}")); assert_eq!(hush(&s, "https://z.vn", true), s);
    }
    #[test]
    fn inline_marks() {
        for (src, want) in [
            ("a **b** c", "a {b:b} c"), ("*a* _b_ ~~c~~ `d`", "{i:a} {i:b} {s:c} {c:d}"), ("**a *b* c**", "{b:a }{bi:b}{b: c}"), ("***x***", "{bi:x}"),
            ("snake_case_name và 2 * 3 * 4", "snake_case_name và 2 * 3 * 4"), ("**chưa đóng", "**chưa đóng"), (r"\*không\*", "*không*"), ("`a **b**`", "{c:a **b**}"), ("``a`b``", "{c:a`b}"),
            ("[Tài liệu](https://a.vn/x) rồi", "{<https://a.vn/x>:Tài liệu} rồi"), ("[x](javascript:alert)", "[x](javascript:alert)"), ("[**đậm**](https://a.vn/x)", "{b<https://a.vn/x>:đậm}"),
            ("xem https://a.vn/b_c_d?x=1, nhé.", "xem {<https://a.vn/b_c_d?x=1>:https://a.vn/b_c_d?x=1}, nhé."), ("(https://vi.wikipedia.org/wiki/B_(x))", "({<https://vi.wikipedia.org/wiki/B_(x)>:https://vi.wikipedia.org/wiki/B_(x)})"),
            ("<https://a.vn/x>", "{<https://a.vn/x>:https://a.vn/x}"), ("sửa BE-12, be-3 và XBE-4 BE-5a", "sửa {#12:BE-12}, {#3:be-3} và XBE-4 BE-5a"), ("đường/BE-7", "đường/BE-7"),
            ("[a [b] c](https://x.vn/1)", "{<https://x.vn/1>:a [b] c}"), ("", ""), ("ế**ế**ế", "ế{b:ế}ế"), ("a\nb", "a\nb"),
        ] { assert_eq!(show(src), want, "{src}"); }
    }
    #[test]
    fn tokens_round_trip() {
        let id = Id::new();
        let s = format!("hỏi {} về {} {}", user_token("Hà [QA]", id), issue_token("BE-1", id), file_token(r"a\b.png", id));
        let p = inline(&s, None).0;
        assert_eq!(p[1].text, "@Hà [QA]");
        assert_eq!(p[1].to, Some(Target::User(id)));
        assert_eq!(p[5].text, r"a\b.png");
        assert_eq!(files(&s), [id]);
        let e = format!("vui{}!", emoji_token("mèo_nhảy", id));
        let p = inline(&e, None).0;
        assert_eq!((p[1].text.as_str(), &p[1].to, p[2].text.as_str()), (":mèo_nhảy:", &Some(Target::Emoji(id)), "!"));
        assert_eq!(plain(&e), "vui:mèo_nhảy:!");
        assert_eq!(show("a: [x](https://a.vn) 12:[3]"), show("a: [x](https://a.vn) 12:[3]"));
        assert_eq!(show("@[x](user:BAD ID)"), "@[x](user:BAD ID)");
        assert_eq!(show("@[x](issue:0123456789012)"), "@[x](issue:0123456789012)");
    }
    #[test]
    fn whole_texts() {
        let src = "# Tiêu đề\nmột\nhai\n\n- a\n  - [x] b\n    thêm\n- [ ] c\n1. d\n\n> trích\n> **đậm**\n\n```rust\nlet a = \"# không\";\n```\n---\n| A | B |\n|---|:-:|\n| 1 | 2 |\n| 3 |\n";
        let b = parse(src, None);
        let kinds: Vec<String> = b.iter().map(|x| match x { Block::Para(_) => "p".into(), Block::Heading(n, _) => format!("h{n}"), Block::Item { depth, marker, line, .. } => format!("{depth}{marker:?}@{line}"), Block::Quote(q) => format!("q{}", q.len()), Block::Code { lang, .. } => lang.clone(), Block::Table(t) => format!("t{}x{}", t.len(), t[2].len()), Block::File(..) => "f".into(), Block::Rule => "-".into(), Block::Links(_) => "l".into() }).collect();
        assert_eq!(kinds, ["h1", "p", "0Bullet@4", "1Task(true)@5", "0Task(false)@7", "0Number(1)@8", "q1", "rust", "-", "t3x2"]);
        assert_eq!(tasks(src), (1, 2));
        assert_eq!(tasks(&toggle_task(src, 7).unwrap()), (2, 2));
        assert_eq!(toggle_task(&toggle_task(src, 5).unwrap(), 5).unwrap(), src);
        assert!(plain(src).starts_with("Tiêu đề một hai a b thêm c d trích đậm"));
        assert_eq!(toggle_task(src, 99), None);
    }
    #[test]
    fn files_stand_alone() {
        let id = Id::new();
        let b = parse(&format!("trước {} sau\n\n{}", file_token("a.png", id), file_token("b.png", id)), None);
        assert!(matches!(&b[..], [Block::Para(a), Block::File(..), Block::Para(c), Block::File(..)] if a[0].text == "trước" && c[0].text == "sau"), "{b:?}");
    }
    #[test]
    fn nothing_can_break_it() {
        // Every start and end of awkward texts, and long repeats, must come back without a panic or a long wait.
        let nasty = "**_`[a](b)![x](file:0123456789abcdefghijkl)~~<https://é.vn/(>\\*@[ế](user:\n> - [ ] 1. # |a|b|\n|--|--|\n```ế\n日本";
        for i in nasty.char_indices().map(|x| x.0) { for j in nasty.char_indices().map(|x| x.0).filter(|j| *j >= i) { let s = &nasty[i..j]; let (p, m) = inline(s, Some("BE")); parse(s, Some("BE")); plain(s); assert!(p.iter().all(|x| s.get(x.at.clone()).is_some()) && m.iter().all(|x| s.get(x.clone()).is_some())); } }
        let t = std::time::Instant::now();
        for s in ["*", "_a", "`", "[", "[a](", "**a ", "> ", "- ", "|", "~~", "<h", "\\"] { parse(&s.repeat(3000), None); }
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
