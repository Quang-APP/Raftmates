//! Days and times. Days are plain text (`2026-12-24`); a moment is milliseconds since 1970, shown in this computer's time zone.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::{
    lang::t,
    model::{Day, Ms},
};

pub const MINUTE: Ms = 60_000;
pub const HOUR: Ms = 3_600_000;
pub const DAY: Ms = 86_400_000;

pub fn now() -> Ms { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms) }

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn to_days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub fn from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}
/// Only a real day passes: `2026-02-30` does not.
pub fn parse(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) { return None; }
    let (y, m, d) = (s[..4].parse().ok()?, s[5..7].parse().ok()?, s[8..].parse().ok()?);
    if y < 1970 || !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    let n = to_days(y, m, d);
    (from_days(n) == (y, m, d)).then_some(n)
}
pub fn day(n: i64) -> Day { let (y, m, d) = from_days(n); format!("{y:04}-{m:02}-{d:02}").into() }
pub fn add(s: &str, n: i64) -> Day { parse(s).map_or_else(|| s.into(), |x| day(x + n)) }
pub fn between(a: &str, b: &str) -> i64 { parse(b).unwrap_or(0) - parse(a).unwrap_or(0) }
/// 0 is Monday.
pub fn weekday(n: i64) -> i64 { (n + 3).rem_euclid(7) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local { pub days: i64, pub hour: i64, pub min: i64 }

/// How far this computer's clock was from UTC at a moment.
fn offset(at: Ms) -> i64 {
    let secs = at.div_euclid(1000);
    // SAFETY: both calls only fill in the plain struct they are given.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        {
            let time = secs as libc::time_t;
            if libc::localtime_r(&time, &mut tm).is_null() { return 0; }
        }
        #[cfg(windows)]
        {
            let time = secs as libc::time_t;
            if libc::localtime_s(&mut tm, &time) != 0 { return 0; }
        }
        let local = to_days(tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64) * 86_400 + tm.tm_hour as i64 * 3600 + tm.tm_min as i64 * 60 + tm.tm_sec as i64;
        local - secs
    }
}
pub fn local(at: Ms) -> Local {
    let s = at.div_euclid(1000) + offset(at);
    Local { days: s.div_euclid(86_400), hour: s.rem_euclid(86_400) / 3600, min: s.rem_euclid(3600) / 60 }
}
pub fn day_of(at: Ms) -> Day { day(local(at).days) }
pub fn today() -> Day { day_of(now()) }

/// The name of this computer's time zone, for the group's nightly work.
pub fn zone_name() -> String {
    #[cfg(unix)]
    if let Ok(p) = std::fs::read_link("/etc/localtime") {
        let s = p.to_string_lossy();
        if let Some((_, z)) = s.split_once("zoneinfo/") { return z.trim_start_matches("posix/").to_string(); }
    }
    match offset(now()) / 3600 { 7 => "Asia/Ho_Chi_Minh", 8 => "Asia/Singapore", 9 => "Asia/Tokyo", 0 => "UTC", 1 | 2 => "Europe/Paris", -8 | -7 => "America/Los_Angeles", -5 | -4 => "America/New_York", _ => "Asia/Ho_Chi_Minh" }.into()
}

const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub fn weekday_name(n: i64) -> &'static str {
    let i = weekday(n) as usize;
    t(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i], ["T2", "T3", "T4", "T5", "T6", "T7", "CN"][i])
}
pub fn month_name(y: i64, m: i64) -> String { t(format!("{} {y}", MON[(m - 1) as usize]), format!("Tháng {m}, {y}")) }
/// `24/12` or `Dec 24`, with the year when it is not this one.
pub fn show(d: &str) -> String {
    let Some(n) = parse(d) else { return d.into() };
    let ((y, m, dd), this) = (from_days(n), from_days(local(now()).days).0);
    if y == this { t(format!("{} {dd}", MON[(m - 1) as usize]), format!("{dd}/{m}")) } else { t(format!("{} {dd}, {y}", MON[(m - 1) as usize]), format!("{dd}/{m}/{y}")) }
}
/// Near days by name: today, tomorrow, Friday. The rest as a date.
pub fn near(d: &str, today: &str) -> String {
    match between(today, d) {
        0 => t("Today", "Hôm nay").into(),
        1 => t("Tomorrow", "Ngày mai").into(),
        -1 => t("Yesterday", "Hôm qua").into(),
        2..=6 => {
            let i = weekday(parse(d).unwrap_or(0)) as usize;
            t(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i], ["Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật"][i]).into()
        }
        _ => show(d),
    }
}
pub fn clock(at: Ms) -> String { let l = local(at); format!("{:02}:{:02}", l.hour, l.min) }
pub fn moment(at: Ms) -> String { format!("{}, {}", clock(at), show(&day_of(at))) }
/// `5 phút`, `2 giờ`, `3 ngày`, then the date.
pub fn ago(at: Ms, now: Ms) -> String {
    let d = (now - at).max(0);
    if d < 45_000 { return t("just now", "vừa xong").into(); }
    if d < HOUR { let n = (d + 30_000) / MINUTE; return t(format!("{n} min ago"), format!("{n} phút trước")); }
    if d < DAY { let n = d / HOUR; return t(format!("{n} h ago"), format!("{n} giờ trước")); }
    if d < 7 * DAY { let n = d / DAY; return t(format!("{n} d ago"), format!("{n} ngày trước")); }
    show(&day_of(at))
}

/// Reads what people type for a date: `24/12`, `24/12/2026`, `2026-12-24`, `mai`, `thứ 6`, `fri`, `3 ngày`, `+3`, `2 tuần`.
pub fn read(s: &str, today: &str) -> Option<Day> {
    let f = crate::text::fold(s.trim());
    let base = parse(today)?;
    if let Some(n) = parse(&f) { return Some(day(n)); }
    match f.as_str() {
        "hom nay" | "nay" | "today" => return Some(day(base)),
        "mai" | "ngay mai" | "tomorrow" | "tmr" => return Some(day(base + 1)),
        "mot" | "ngay mot" | "ngay kia" => return Some(day(base + 2)),
        "tuan sau" | "next week" => return Some(day(base - weekday(base) + 7)),
        "cuoi tuan" | "weekend" => return Some(day(base + (5 - weekday(base)).rem_euclid(7))),
        "cuoi thang" | "end of month" => { let (y, m, _) = from_days(base); return Some(day(to_days(if m == 12 { y + 1 } else { y }, m % 12 + 1, 1) - 1)); }
        _ => {}
    }
    const WD: [&[&str]; 7] = [&["thu 2", "thu hai", "t2", "mon", "monday"], &["thu 3", "thu ba", "t3", "tue", "tuesday"], &["thu 4", "thu tu", "t4", "wed", "wednesday"], &["thu 5", "thu nam", "t5", "thu", "thursday"], &["thu 6", "thu sau", "t6", "fri", "friday"], &["thu 7", "thu bay", "t7", "sat", "saturday"], &["chu nhat", "cn", "sun", "sunday"]];
    if let Some(i) = WD.iter().position(|w| w.contains(&f.as_str())) { let d = (i as i64 - weekday(base)).rem_euclid(7); return Some(day(base + if d == 0 { 7 } else { d })); }
    let parts: Vec<&str> = f.split(['/', '-', '.', ' ']).filter(|x| !x.is_empty()).collect();
    if let [n, unit] = parts[..] && let Ok(n) = n.trim_start_matches('+').parse::<i64>() && (0..1000).contains(&n) {
        match unit { "ngay" | "day" | "days" | "d" => return Some(day(base + n)), "tuan" | "week" | "weeks" | "w" => return Some(day(base + 7 * n)), _ => {} }
    }
    if let Some(n) = f.strip_prefix('+').and_then(|x| x.parse::<i64>().ok()) && (0..1000).contains(&n) { return Some(day(base + n)); }
    let nums: Vec<i64> = parts.iter().map(|x| x.parse()).collect::<Result<_, _>>().ok()?;
    let (y0, _, _) = from_days(base);
    let make = |y: i64, m: i64, d: i64| parse(&format!("{y:04}-{m:02}-{d:02}"));
    match nums[..] {
        // A day and month that already passed means the next one.
        [d, m] => make(y0, m, d).filter(|&n| n >= base - 60).or_else(|| make(y0 + 1, m, d)).map(day),
        [d, m, y] => make(if y < 100 { 2000 + y } else { y }, m, d).map(day),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar() {
        for n in [-1000, 0, 59, 60, 11016, 20000, 47540] { let (y, m, d) = from_days(n); assert_eq!(to_days(y, m, d), n); }
        assert_eq!(&*add("2024-02-28", 1), "2024-02-29");
        assert_eq!(&*add("2026-12-31", 1), "2027-01-01");
        assert_eq!(between("2026-12-24", "2027-01-01"), 8);
        assert_eq!(weekday(parse("2026-12-24").unwrap()), 3); // a Thursday
        for bad in ["2026-02-30", "2026-13-01", "26-01-01", "2026/01/01", "", "2026-1-1", "２０２６-01-01"] { assert_eq!(parse(bad), None, "{bad}"); }
    }
    #[test]
    fn typed_dates() {
        let t = "2026-12-24";
        for (s, want) in [("24/12", "2026-12-24"), ("1/1", "2027-01-01"), ("5/1/27", "2027-01-05"), ("2027-03-02", "2027-03-02"), ("Mai", "2026-12-25"), ("hôm nay", "2026-12-24"), ("thứ 6", "2026-12-25"), ("Thứ năm", "2026-12-31"), ("CN", "2026-12-27"), ("3 ngày", "2026-12-27"), ("+10", "2027-01-03"), ("2 tuần", "2027-01-07"), ("tuần sau", "2026-12-28"), ("cuối tháng", "2026-12-31"), ("cuối tuần", "2026-12-26"), ("fri", "2026-12-25"), ("20/12", "2026-12-20")] {
            assert_eq!(read(s, t).as_deref(), Some(want), "{s}");
        }
        for s in ["", "31/2", "xin chào", "99", "1/2/3/4", "32/1"] { assert_eq!(read(s, t), None, "{s}"); }
    }
    #[test]
    fn local_time() {
        let l = local(now());
        assert!((l.days - now() / DAY).abs() <= 1);
        assert!(l.hour < 24 && l.min < 60);
    }
}
