//! Saving a conversation as a file.

use super::*;

#[test]
fn a_conversation_is_saved_as_text() -> Result<(), String> {
    let folder = Folder::new();
    let rows = history(&[
        message("m4", 4, "u2", "", "2026-12-28T10:03:00+00:00", r#","deleted_at":"2026-12-28T10:04:00+00:00""#),
        message("m3", 3, "u2", "", "2026-12-28T10:02:00+00:00", r#","attachment":{"kind":"file","path":"g/m3","name":"cv.pdf","size":8,"mime":"application/pdf"}"#),
        message("m2", 2, "me", "Hai\ndòng", "2026-12-28T10:01:00+00:00", r#","edited_at":"2026-12-28T10:04:00+00:00""#),
        message("m1", 1, "u2", "Khỏe không?", "2026-12-28T10:00:00+00:00", ""),
    ]);
    let mut app = launch_with(signed_in(), &[LIST, FRIENDS, READ, ("GET /rest/v1/messages*", 200, &rows)], Some(&folder));
    open_lan(&mut app)?;
    app.press("role:button[Chi tiết]")?;
    // It asks first, then says where the file is.
    let mut answers = ["Lưu", "Đóng"].into_iter();
    app.on_dialog(move |dialog| {
        let answer = answers.next().unwrap();
        // Android cuts a title after two lines: the warning is under it.
        if answer == "Lưu" {
            assert!(dialog.title.as_deref().is_some_and(|title| title.ends_with("Tải xuống?")));
            assert!(dialog.message.as_deref().is_some_and(|under| under.contains("không được mã hóa")));
        }
        DialogAnswer::Press(answer.to_owned())
    });
    app.press("role:button[Xuất cuộc trò chuyện]")?;
    let saved = || std::fs::read_dir(&folder.0).unwrap().flatten().find(|file| file.path().extension().is_some_and(|of| of == "txt"));
    app.wait_until("the file is there", SOON, |_| saved().is_some())?;
    let text = std::fs::read_to_string(saved().unwrap().path()).unwrap();
    let said: Vec<&str> = text.lines().skip(3).map(|line| line.split_once("] ").map_or(line, |(_, said)| said)).collect();
    assert_eq!(said, ["Lan: Khỏe không?", "Bạn: Hai", "dòng (đã sửa)", "Lan: [File: cv.pdf]", "Lan: (tin đã thu hồi)"]);
    Ok(())
}
