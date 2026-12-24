//! Small text helpers: accent-free search, natural order, and names.

/// The plain letter under a Vietnamese or Western accent.
fn base(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ạ'..='ặ' => 'a',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ỉ' | 'ị' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ơ' | 'ọ'..='ợ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ů' | 'ư' | 'ụ'..='ự' => 'u',
        'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
        'đ' => 'd',
        'ç' | 'ć' | 'č' => 'c',
        'ñ' | 'ń' => 'n',
        'ś' | 'š' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}
/// Lower-case and accent-free, so `hai dang` finds `Hải đăng`, also when the accents are separate characters.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() { out.push(c.to_ascii_lowercase()); }
        else if !('\u{300}'..='\u{36f}').contains(&c) { for l in c.to_lowercase() { if !('\u{300}'..='\u{36f}').contains(&l) { out.push(base(l)); } } }
    }
    out
}
/// Order for people: accents and case don't matter, and `M2` comes before `M10`.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (x, y) = (fold(a), fold(b));
    let (mut p, mut q) = (x.as_bytes(), y.as_bytes());
    loop {
        match (p.first(), q.first()) {
            (None, None) => return a.cmp(b),
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let n = |s: &[u8]| { let z = s.iter().take_while(|c| **c == b'0').count(); let l = s[z..].iter().take_while(|c| c.is_ascii_digit()).count(); (z, l) };
                let ((z1, l1), (z2, l2)) = (n(p), n(q));
                let o = l1.cmp(&l2).then_with(|| p[z1..z1 + l1].cmp(&q[z2..z2 + l2]));
                if o.is_ne() { return o; }
                (p, q) = (&p[z1 + l1..], &q[z2 + l2..]);
            }
            (Some(c), Some(d)) => { if c != d { return c.cmp(d); } (p, q) = (&p[1..], &q[1..]); }
        }
    }
}
/// How well `query` fits `text`; every word must appear. Higher is better, `None` is no match. Both are already folded.
pub fn score(text: &str, query: &str) -> Option<i32> {
    let mut total = 0;
    for w in query.split_whitespace() {
        let at = text.find(w)?;
        let start = at == 0 || !text[..at].ends_with(|c: char| c.is_alphanumeric());
        total += if at == 0 { 100 } else if start { 60 } else { 20 } - (at as i32).min(15);
        if text[at + w.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric()) { total += 10; }
    }
    Some(total - (text.len() as i32 / 12).min(20))
}
/// The letters in someone's round picture: Vietnamese names are called by their last word.
pub fn initials(name: &str) -> String {
    let w: Vec<&str> = name.split_whitespace().collect();
    match w[..] {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        _ => [w[w.len() - 2], w[w.len() - 1]].iter().filter_map(|x| x.chars().next()).collect::<String>().to_uppercase(),
    }
}
pub fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) { Some((i, _)) => format!("{}…", s[..i].trim_end()), None => s.into() }
}
/// A name for a git branch: `cu-12-sua-loi-dang-nhap`.
pub fn slug(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in fold(s).chars() { if c.is_ascii_alphanumeric() { out.push(c); } else if !out.ends_with('-') && !out.is_empty() { out.push('-'); } }
    out.truncate(max);
    out.trim_matches('-').into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folding() {
        assert_eq!(fold("Người Gác ĐÈN quá lười biếng"), "nguoi gac den qua luoi bieng");
        assert_eq!(fold("ắằẳẵặấầẩẫậếềểễệốồổỗộớờởỡợứừửữựỳýỷỹỵíìỉĩị"), "aaaaaaaaaaeeeeeooooooooooouuuuuyyyyyiiiii".replace("ooooooooooo", "oooooooooo"));
        assert_eq!(fold("Ha\u{309}i đa\u{306}ng"), "hai dang");
        assert_eq!(fold("ĂÂÊÔƠƯĐ"), "aaeooud");
        assert_eq!(fold("日本語 Ok"), "日本語 ok");
    }
    #[test]
    fn order() {
        let mut v = vec!["M10", "M2", "ánh", "Anh", "Bè", "m1", "z"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["Anh", "ánh", "Bè", "m1", "M2", "M10", "z"]);
        assert!(natural("a007", "a7").is_ne());
        assert!(natural("", "a").is_lt());
    }
    #[test]
    fn scoring() {
        assert!(score("sua loi dang nhap", "dang nhap").is_some());
        assert!(score("dang nhap loi", "dang") > score("sua loi dang nhap", "dang"));
        assert!(score("abc", "abd").is_none());
        assert_eq!(initials("Trần Đức Minh"), "ĐM");
        assert_eq!(initials("An"), "AN");
        assert_eq!(slug("Sửa lỗi: đăng nhập!!", 50), "sua-loi-dang-nhap");
        assert_eq!(truncate("đường dài", 5), "đường…");
    }
}
