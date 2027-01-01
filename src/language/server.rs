//! Texts the database writes, in Vietnamese: what happened in a group, calls, and
//! what a message without words is called in the list. They are put into English
//! where they show, so those from before show in it as well, and each person has
//! their own language. A text that is not known stays as it is.

use super::is_english;

/// What follows a name: "Lan đã rời nhóm".
const EVENTS: &[(&str, &str)] = &[
    ("đã rời nhóm", "left the group"),
    ("đã đổi mô tả nhóm", "changed the group description"),
    ("đã gỡ ảnh nhóm", "removed the group photo"),
    ("đã đổi ảnh nhóm", "changed the group photo"),
    ("đã cho mọi người nhắn tin", "let everyone send messages"),
    ("đã đặt chỉ trưởng nhóm và phó nhóm được nhắn tin", "let only the owner and admins send messages"),
    ("đã ghim một tin nhắn", "pinned a message"),
    ("đã bỏ ghim tin nhắn", "unpinned a message"),
    ("đã đặt tin nhắn tự xóa sau 1 giờ", "set messages to disappear after 1 hour"),
    ("đã đặt tin nhắn tự xóa sau 1 ngày", "set messages to disappear after 1 day"),
    ("đã đặt tin nhắn tự xóa sau 7 ngày", "set messages to disappear after 7 days"),
    ("đã đặt tin nhắn tự xóa sau 30 ngày", "set messages to disappear after 30 days"),
    ("đã tắt tin nhắn tự xóa", "turned off disappearing messages"),
    ("đã đổi chủ đề thành Đại dương", "changed the theme to Ocean"),
    ("đã đổi chủ đề thành Oải hương", "changed the theme to Lavender"),
    ("đã đổi chủ đề thành Hoa hồng", "changed the theme to Rose"),
    ("đã đổi chủ đề thành Hoàng hôn", "changed the theme to Sunset"),
    ("đã đổi chủ đề thành Rừng xanh", "changed the theme to Forest"),
    ("đã đổi chủ đề thành Cà phê", "changed the theme to Coffee"),
    ("đã đổi chủ đề thành Than chì", "changed the theme to Charcoal"),
    ("đã bỏ chủ đề", "removed the theme"),
    ("đã vào nhóm bằng link mời", "joined with an invite link"),
    ("đã tắt chế độ chậm", "turned off slow mode"),
    ("đã bật chế độ chậm: 1 phút một tin", "turned on slow mode: one message a minute"),
    ("đã bật chế độ chậm: 1 giờ một tin", "turned on slow mode: one message an hour"),
];

/// What they have before and after a name or a number. Names may hold any words, so
/// the longer beginnings come first.
type Around = (&'static str, &'static str);
const AROUND: &[(Around, Around)] = &[
    (("đã đổi tên nhóm thành “", "”"), ("renamed the group to “", "”")),
    (("đã chuyển quyền trưởng nhóm cho ", ""), ("made ", " the owner")),
    (("đã bỏ quyền phó nhóm của ", ""), ("removed ", " as admin")),
    (("đã bật chế độ chậm: ", " giây một tin"), ("turned on slow mode: one message every ", " seconds")),
    (("đã bật chế độ chậm: ", " phút một tin"), ("turned on slow mode: one message every ", " minutes")),
    (("đã chọn ", " làm phó nhóm"), ("made ", " an admin")),
    (("đã duyệt ", " vào nhóm"), ("let ", " into the group")),
    (("đã xóa ", " khỏi nhóm"), ("removed ", " from the group")),
    (("đã thêm ", ""), ("added ", "")),
];

/// Whole lines.
const LINES: &[(&str, &str)] = &[
    ("📷 Ảnh", "📷 Photo"),
    ("🎤 Tin thoại", "🎤 Voice message"),
    ("🎬 Video tròn", "🎬 Round video"),
];

/// The longer ones first: what follows them is how the call went.
const CALLS: &[(&str, &str)] = &[
    ("🎥 Cuộc gọi video nhóm", "🎥 Group video call"),
    ("📞 Cuộc gọi thoại nhóm", "📞 Group voice call"),
    ("🎥 Cuộc gọi video", "🎥 Video call"),
    ("📞 Cuộc gọi thoại", "📞 Voice call"),
];

fn find(table: &[(&str, &'static str)], text: &str) -> Option<&'static str> {
    table.iter().find(|(vietnamese, _)| *vietnamese == text).map(|(_, english)| *english)
}

/// What somebody did in a group, without their name.
pub(crate) fn event(body: &str) -> String {
    if !is_english() {
        return body.to_owned();
    }
    if let Some(english) = find(EVENTS, body) {
        return english.to_owned();
    }
    let filled = AROUND.iter().find_map(|((before, after), (english, rest))| {
        let inner = body.strip_prefix(before)?.strip_suffix(after)?;
        Some(format!("{english}{inner}{rest}"))
    });
    filled.unwrap_or_else(|| line(body))
}

/// A message in one line, if its words are not its writer's.
pub(crate) fn line(body: &str) -> String {
    if !is_english() {
        return body.to_owned();
    }
    find(LINES, body).map_or_else(|| call(body), str::to_owned)
}

/// What a call left in the chat.
pub(crate) fn call(body: &str) -> String {
    let told = || {
        let (after, english) = CALLS.iter().find_map(|(call, english)| Some((body.strip_prefix(call)?, english)))?;
        let after = match after {
            "" => "",
            " nhỡ" => ", missed",
            " bị từ chối" => ", declined",
            // How long it was: " · 2:05".
            after if after.starts_with(" · ") && !after.contains('\n') => after,
            _ => return None,
        };
        Some(format!("{english}{after}"))
    };
    is_english().then(told).flatten().unwrap_or_else(|| body.to_owned())
}

/// What the server calls a chat that has no name of its own.
pub(crate) fn title(title: &mut String) {
    for (vietnamese, english) in [("Tin nhắn đã lưu", "Saved messages"), ("Tài khoản đã xóa", "Deleted account")] {
        let (from, to) = if is_english() { (vietnamese, english) } else { (english, vietnamese) };
        if title == from {
            to.clone_into(title);
        }
    }
}
