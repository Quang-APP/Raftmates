//! Order keys: a text that always has room for another one before, after or between. Same keys as the npm package
//! `fractional-indexing`, which the first version of the server's data used.

const D: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
fn ix(c: u8) -> Option<usize> { D.iter().position(|d| *d == c) }

/// Length of the whole-number part, which its first letter gives.
fn int_len(head: u8) -> Option<usize> {
    match head { b'a'..=b'z' => Some((head - b'a') as usize + 2), b'A'..=b'Z' => Some((b'Z' - head) as usize + 2), _ => None }
}
fn split(k: &str) -> Option<(&str, &str)> {
    let n = int_len(*k.as_bytes().first()?)?;
    if !k.bytes().all(|c| ix(c).is_some()) || k.len() < n || k == format!("A{}", "0".repeat(26)) { return None; }
    let (i, f) = k.split_at(n);
    (!f.ends_with('0')).then_some((i, f))
}
fn midpoint(a: &str, b: Option<&str>) -> String {
    if let Some(b) = b {
        let n = b.bytes().enumerate().take_while(|(i, c)| a.as_bytes().get(*i).copied().unwrap_or(b'0') == *c).count();
        if n > 0 { return format!("{}{}", &b[..n], midpoint(a.get(n..).unwrap_or(""), Some(&b[n..]).filter(|x| !x.is_empty()))); }
    }
    let x = a.bytes().next().and_then(ix).unwrap_or(0);
    let y = b.and_then(|b| b.bytes().next()).and_then(ix).unwrap_or(62);
    if y - x > 1 { return (D[(x + y).div_ceil(2)] as char).to_string(); }
    match b { Some(b) if b.len() > 1 => b[..1].into(), _ => format!("{}{}", D[x] as char, midpoint(a.get(1..).unwrap_or(""), None)) }
}
fn step(int: &str, up: bool) -> Option<String> {
    let (head, mut digits) = (int.as_bytes()[0], int.as_bytes()[1..].to_vec());
    let (edge, wrap) = if up { (b'z', b'0') } else { (b'0', b'z') };
    for d in digits.iter_mut().rev() {
        if *d == edge { *d = wrap; } else { let i = ix(*d)?; *d = D[if up { i + 1 } else { i - 1 }]; return Some(format!("{}{}", head as char, String::from_utf8(digits).ok()?)); }
    }
    let next = match (head, up) { (b'Z', true) => return Some("a0".into()), (b'z', true) => return None, (b'a', false) => return Some("Zz".into()), (b'A', false) => return None, (h, true) => h + 1, (h, false) => h - 1 };
    if (next > b'a') == up { digits.push(wrap); } else { digits.pop(); }
    Some(format!("{}{}", next as char, String::from_utf8(digits).ok()?))
}
fn try_between(a: Option<&str>, b: Option<&str>) -> Option<String> {
    if let (Some(a), Some(b)) = (a, b) && a >= b { return None; }
    match (a, b) {
        (None, None) => Some("a0".into()),
        (None, Some(b)) => { let (i, f) = split(b)?; if i == format!("A{}", "0".repeat(26)) { return Some(format!("{i}{}", midpoint("", Some(f)))); } if i < b { Some(i.into()) } else { step(i, false) } }
        (Some(a), None) => { let (i, f) = split(a)?; Some(step(i, true).unwrap_or_else(|| format!("{i}{}", midpoint(f, None)))) }
        (Some(a), Some(b)) => {
            let ((ia, fa), (ib, fb)) = (split(a)?, split(b)?);
            if ia == ib { return Some(format!("{ia}{}", midpoint(fa, Some(fb)))); }
            match step(ia, true) { Some(i) if i.as_str() < b => Some(i), _ => Some(format!("{ia}{}", midpoint(fa, None))) }
        }
    }
}
/// A key between two others. Damaged input still gives a usable key instead of stopping the work.
pub fn between(a: Option<&str>, b: Option<&str>) -> String { try_between(a, b).or_else(|| try_between(a, None)).unwrap_or_else(|| "a0".into()) }
pub fn many(a: Option<&str>, b: Option<&str>, n: usize) -> Option<Vec<String>> {
    if n == 0 { return Some(vec![]); }
    if n == 1 { return Some(vec![try_between(a, b)?]); }
    if b.is_none() {
        let mut out = vec![try_between(a, b)?];
        while out.len() < n { out.push(try_between(out.last().map(String::as_str), None)?); }
        return Some(out);
    }
    if a.is_none() {
        let mut out = vec![try_between(a, b)?];
        while out.len() < n { out.push(try_between(None, out.last().map(String::as_str))?); }
        out.reverse();
        return Some(out);
    }
    let mid = n / 2;
    let c = try_between(a, b)?;
    let mut out = many(a, Some(&c), mid)?;
    let tail = many(Some(&c), b, n - mid - 1)?;
    out.push(c);
    out.extend(tail);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_keys() {
        for (a, b, want) in [(None, None, "a0"), (None, Some("a0"), "Zz"), (Some("a0"), None, "a1"), (Some("a0"), Some("a1"), "a0V"), (Some("a0V"), Some("a1"), "a0l"), (Some("Zz"), Some("a0"), "ZzV"), (Some("Zz"), Some("a1"), "a0"), (None, Some("Y00"), "Xzzz"), (Some("bzz"), None, "c000"), (Some("a0"), Some("a0V"), "a0G"), (Some("a0"), Some("a0G"), "a08"), (Some("b125"), Some("b129"), "b127"), (Some("a0"), Some("a1V"), "a1"), (None, Some("b999"), "b99"), (None, Some("a0V"), "a0")] {
            assert_eq!(between(a, b), want, "{a:?} {b:?}");
        }
    }
    #[test]
    fn ten_thousand_drops_stay_in_order() {
        let (mut keys, mut r) = (vec![between(None, None)], 12345u32);
        for _ in 0..10_000 {
            r = r.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            // Often the same spot, which is the hard case.
            let i = if r & 3 == 0 { keys.len() / 2 } else { (r >> 8) as usize % (keys.len() + 1) };
            let k = between(i.checked_sub(1).map(|j| keys[j].as_str()), keys.get(i).map(String::as_str));
            keys.insert(i, k);
        }
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
    }
    #[test]
    fn several_at_once_and_bad_input() {
        let v = many(Some("a0"), Some("a1"), 50).unwrap();
        assert!(v.windows(2).all(|w| w[0] < w[1]) && v[0].as_str() > "a0" && v[49].as_str() < "a1");
        for bad in ["", "?", "a", "zz zz", "a00"] { assert!(!between(Some(bad), None).is_empty()); }
        assert_eq!(between(Some("a5"), Some("a3")), "a6");
    }
}
