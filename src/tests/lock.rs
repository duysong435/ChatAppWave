//! The app's lock.

use nsh_core::platform::Lifecycle;

use super::*;

fn enter(app: &mut Headless, pin: &str) -> Result<(), String> {
    pin.chars().try_for_each(|digit| app.press(&format!("role:button[{digit}]")))
}

/// Turns the lock on in the settings, with the PIN 246810.
fn turn_on(app: &mut Headless) -> Result<(), String> {
    open_tab(app, ACCOUNT)?;
    app.press("role:button[Khóa ứng dụng]")?;
    app.press("role:switch[Khóa bằng mã PIN]")?;
    app.wait_for("text:Nhập mã PIN mới")?;
    enter(app, "246810")?;
    app.wait_for("text:Nhập lại mã PIN mới")?;
    enter(app, "246810")?;
    app.wait_for("text:Đổi mã PIN")
}

fn become_(app: &mut Headless, lifecycle: Lifecycle) -> Result<(), String> {
    app.set_environment("lifecycle", |environment| environment.lifecycle = lifecycle)
}

const LOCKED: &str = "text:Nhập mã PIN";

#[test]
fn a_locked_app_opens_with_the_pin() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    turn_on(&mut app)?;
    assert!(!storage.entries()["lock"].contains("246810"));
    drop(app);
    // The next run starts locked.
    let mut app = launch(storage, &[LIST, FRIENDS]);
    app.wait_for(LOCKED)?;
    // Nor does a screen reader get to the pages below.
    assert!(!app.shows("Tạo nhóm"));
    enter(&mut app, "111111")?;
    app.wait_for("Mã PIN không đúng.")?;
    // Back does not open it.
    let _ = app.back();
    app.wait_for(LOCKED)?;
    enter(&mut app, "24681")?;
    app.press("role:button[Xóa]")?;
    enter(&mut app, "10")?;
    app.wait_for_gone(LOCKED, SOON)?;
    app.wait_for("Tạo nhóm")
}

#[test]
fn the_app_locks_when_it_is_left() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS]);
    turn_on(&mut app)?;
    // A minute is allowed.
    become_(&mut app, Lifecycle::Background)?;
    become_(&mut app, Lifecycle::Active)?;
    app.wait_for("text:Đổi mã PIN")?;
    assert!(!app.shows(LOCKED));
    app.press("role:button[Ngay]")?;
    // Something over the app is not leaving it.
    become_(&mut app, Lifecycle::Inactive)?;
    become_(&mut app, Lifecycle::Active)?;
    assert!(!app.shows(LOCKED));
    become_(&mut app, Lifecycle::Background)?;
    app.wait_for(LOCKED)?;
    become_(&mut app, Lifecycle::Active)?;
    enter(&mut app, "246810")?;
    app.wait_for_gone(LOCKED, SOON)?;
    app.wait_for("text:Đổi mã PIN")
}

#[test]
fn guessing_has_to_wait_also_after_a_restart() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    turn_on(&mut app)?;
    drop(app);
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    for _ in 0..4 {
        app.wait_for(LOCKED)?;
        enter(&mut app, "000000")?;
        app.wait_for("Mã PIN không đúng.")?;
        app.wait_for("label:Đã nhập 0 trên 6 số")?;
    }
    enter(&mut app, "000000")?;
    app.wait_for("Sai quá nhiều lần. Thử lại sau 30 giây.")?;
    drop(app);
    // The right one is not taken now either.
    let mut app = launch(storage, &[LIST, FRIENDS]);
    enter(&mut app, "246810")?;
    app.wait_for("*Sai quá nhiều lần*").or_else(|_| {
        let texts = app.screen().texts().join("|");
        if texts.contains("Sai quá nhiều lần") { Ok(()) } else { Err(texts) }
    })?;
    app.wait_for(LOCKED)
}

#[test]
fn a_forgotten_pin_costs_the_session() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    turn_on(&mut app)?;
    drop(app);
    let mut app = launch(storage.clone(), &[LIST, FRIENDS, ("POST /auth/v1/logout*", 204, "")]);
    choose(&mut app, "Đăng xuất");
    app.press("role:button[Quên mã PIN?]")?;
    app.wait_for("Đăng nhập")?;
    assert!(!storage.entries().contains_key("lock") && !storage.entries().contains_key("session"));
    assert!(!app.shows(LOCKED));
    Ok(())
}

#[test]
fn the_lock_is_taken_away_with_its_pin() -> Result<(), String> {
    let storage = signed_in();
    let mut app = launch(storage.clone(), &[LIST, FRIENDS]);
    turn_on(&mut app)?;
    app.press("role:switch[Khóa bằng mã PIN]")?;
    app.wait_for("text:Nhập mã PIN hiện tại")?;
    enter(&mut app, "123456")?;
    app.wait_for("Mã PIN không đúng.")?;
    assert!(storage.entries().contains_key("lock"));
    enter(&mut app, "246810")?;
    app.wait_for_gone("text:Nhập mã PIN hiện tại", SOON)?;
    assert!(!storage.entries().contains_key("lock"));
    Ok(())
}
