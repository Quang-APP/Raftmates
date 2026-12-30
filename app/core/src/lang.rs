//! The two languages of the interface, side by side in the code so neither falls behind.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang { En, Vi }

static NOW: AtomicU8 = AtomicU8::new(1);

pub fn lang() -> Lang { if NOW.load(Relaxed) == 0 { Lang::En } else { Lang::Vi } }
pub fn set_lang(l: Lang) { NOW.store(l as u8, Relaxed); }
/// The text for the language in use.
pub fn t<T>(en: T, vi: T) -> T { if lang() == Lang::En { en } else { vi } }
/// `3 issues`, `3 issue`: Vietnamese has one form for every number.
pub fn plural(n: usize, one: &str, many: &str, vi: &str) -> String {
    if lang() == Lang::En { format!("{n} {}", if n == 1 { one } else { many }) } else { format!("{n} {vi}") }
}
/// 1.234 in Vietnamese, 1,234 in English.
pub fn number(n: i64) -> String {
    let (s, sep) = (n.unsigned_abs().to_string(), t(',', '.'));
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push(sep); }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}
pub fn size(bytes: i64) -> String {
    let b = bytes as f64;
    let (v, unit) = if b < 1000.0 { return format!("{bytes} B"); } else if b < 1e6 { (b / 1e3, "KB") } else if b < 1e9 { (b / 1e6, "MB") } else { (b / 1e9, "GB") };
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    let s = s.strip_suffix(".0").map(str::to_string).unwrap_or(s);
    format!("{} {unit}", if lang() == Lang::Vi { s.replace('.', ",") } else { s })
}
/// What the server's error codes mean, in words that say what to do.
pub fn error(code: &str, message: &str) -> String {
    match code {
        "network" => t("No connection to the server", "Không kết nối được với máy chủ").into(),
        "quota" => t("The group's free daily limit is used up. It resets at 7:00 in Vietnam.", "Nhóm đã dùng hết lượt miễn phí hôm nay. Sẽ có lại lúc 7:00 sáng.").into(),
        "emoji_taken" => t("This name is taken", "Tên này có rồi").into(),
        "server" => t("Something went wrong on the server. Try again.", "Máy chủ gặp lỗi. Thử lại nhé.").into(),
        "outbox_paused" => t("Sync is paused. Retry the pending changes before submitting this form.", "Đồng bộ đang tạm dừng. Thử gửi lại các thay đổi đang chờ trước khi gửi mẫu này.").into(),
        "file_changed" => t("This file changed since upload began. Remove it and add it again.", "File đã thay đổi từ lúc bắt đầu gửi. Bỏ file rồi thêm lại.").into(),
        "outbox_queued" => t("Your change is saved in the outbox. Retry sync instead of submitting it again.", "Thay đổi đã được giữ trong hàng đợi. Thử đồng bộ lại thay vì gửi mẫu lần nữa.").into(),
        "signed_out" => t("You've been signed out. Sign in again.", "Bạn đã bị đăng xuất. Đăng nhập lại nhé.").into(),
        "wrong_login" => t("Wrong username or password", "Sai tên đăng nhập hoặc mật khẩu").into(),
        "wrong_password" => t("The current password is not right", "Mật khẩu hiện tại không đúng").into(),
        "slow_down" => t("Too many tries. Wait 15 minutes and try again.", "Thử quá nhiều lần. Đợi 15 phút rồi thử lại.").into(),
        "bad_link" => t("This link has expired or was already used. Ask for a new one.", "Link này đã hết hạn hoặc đã được dùng. Xin một link mới nhé.").into(),
        "bad_key" => t("This link is not right or was already used", "Link này không đúng hoặc đã được dùng").into(),
        "weak_password" => t("This password is too easy to guess. Use at least 10 characters, for example three words.", "Mật khẩu này dễ đoán quá. Dùng ít nhất 10 ký tự, ví dụ ba từ ghép lại.").into(),
        "bad_handle" => t("Use 2 to 24 letters, digits, dots or dashes for the username", "Tên đăng nhập dài 2 đến 24 ký tự: chữ không dấu, số, dấu chấm hoặc gạch").into(),
        "handle_taken" => t("Someone already uses this username", "Đã có người dùng tên đăng nhập này").into(),
        "bad_name" => t("Enter a name", "Nhập tên").into(),
        "bad_key_prefix" => t("The issue code is 1 to 6 letters or digits and starts with a letter", "Mã issue dài 1 đến 6 chữ hoặc số, bắt đầu bằng chữ").into(),
        "ready" => t("This group is already set up. Sign in instead.", "Nhóm này đã được tạo rồi. Đăng nhập nhé.").into(),
        "forbidden" => t("You don't have permission to do that", "Bạn không có quyền làm việc này").into(),
        "gone" => t("Someone deleted this", "Mục này đã bị xóa").into(),
        "exists" => t("This already exists", "Mục này đã có rồi").into(),
        "trashed" => t("This is in the trash", "Mục này đang trong thùng rác").into(),
        "overlap" => t("These dates overlap with another cycle", "Khoảng ngày này trùng với một cycle khác").into(),
        "dates" => t("Check the dates: the end is before the start, or too far away", "Xem lại ngày: ngày kết thúc trước ngày bắt đầu, hoặc quá xa").into(),
        "not_in" => t("You are no longer in this space", "Bạn không còn ở trong không gian này nữa").into(),
        "already" => t("You are in this group already", "Bạn đã ở trong nhóm này rồi").into(),
        "locked" => t("Type the password you had before it was reset", "Nhập mật khẩu bạn dùng trước khi được đặt lại").into(),
        "wrong_name" => t("That is not the name of the space", "Tên không khớp với tên không gian").into(),
        "too_many" => t("There are too many spaces already. Delete one that is no longer needed.", "Đã có quá nhiều không gian. Hãy xóa bớt một cái không dùng nữa.").into(),
        "last_owner" => t("Make someone else an owner first", "Cần có một chủ nhóm khác trước đã").into(),
        "name_taken" => t("There is already a label with this name", "Đã có nhãn tên này").into(),
        "last" => t("Keep at least one status of this kind", "Cần giữ ít nhất một trạng thái loại này").into(),
        "unknown_op" => t("The group's server is still on an older version. Update it, then try again.", "Máy chủ của nhóm còn là bản cũ. Cập nhật máy chủ rồi thử lại nhé.").into(),
        "loop" => t("Something can't be put into itself", "Không thể đặt một mục vào bên trong chính nó").into(),
        "too_large" => t("This file is too large (60 MB at most)", "File quá lớn (tối đa 60 MB)").into(),
        "storage_full" => t("The group's free storage is full. An admin can free space in Settings.", "Kho miễn phí của nhóm đã đầy. Quản trị viên có thể dọn trong Cài đặt.").into(),
        "bad_file" => t("This picture can't be used", "Không dùng được ảnh này").into(),
        "bad_backup" => t("This is not a usable backup file", "File này không phải bản sao lưu dùng được").into(),
        "invalid" | "bad_request" => t("The server did not understand this change", "Máy chủ không hiểu thay đổi này").into(),
        _ if message.is_empty() => t("Something went wrong", "Có lỗi xảy ra").into(),
        _ => message.into(),
    }
}
