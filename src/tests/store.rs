//! The store of stickers: packs that are fetched, shared and reported.

use std::sync::Mutex;

use nsh_core::prelude::HttpRequest;
use nsh_testing::{StubHandler, StubReply, StubRoute};
use serde_json::{Value, json};

use super::*;

/// What the server knows of packs, and does with them.
struct Store {
    packs: Vec<Value>,
    kept: Vec<String>,
    /// How many pictures are asked for in vain at first.
    offline: usize,
}

fn pack(id: &str, title: &str, author: Option<(&str, &str)>, stickers: &[(&str, &str)]) -> Value {
    let stickers = stickers.iter().map(|(id, words)| json!({ "id": id, "words": words })).collect::<Vec<_>>();
    json!({
        "id": id, "title": title, "author_id": author.map(|a| a.0), "author": author.map(|a| a.1),
        "stickers": stickers, "keepers": 1, "kept": false, "hidden": false,
    })
}

impl Store {
    fn new() -> Self {
        let food = ["🍕", "🍜"].map(|words| (if words == "🍕" { "pizza" } else { "noodles" }, words));
        Self {
            packs: vec![
                pack("p1", "Động vật", None, &[("fox", "🦊"), ("koala", "🐨")]),
                pack("p2", "Ăn uống", None, &food),
                pack("p3", "Mèo của Lan", Some(("u2", "Lan")), &[("00000000-0000-4000-8000-0000000000c1", "Sticker")]),
            ],
            kept: Vec::new(),
            offline: 0,
        }
    }

    fn list(&self, asked: &Value) -> Vec<Value> {
        let query = asked["p_query"].as_str().unwrap().to_lowercase();
        let of = |pack: &&Value| {
            let id = pack["id"].as_str().unwrap();
            match asked["p_which"].as_str().unwrap() {
                "kept" => self.kept.iter().any(|kept| kept == id),
                "mine" => pack["author_id"] == "me",
                _ => pack["title"].as_str().unwrap().to_lowercase().contains(&query),
            }
        };
        let from = usize::try_from(asked["p_offset"].as_u64().unwrap()).unwrap();
        self.packs.iter().filter(of).skip(from).take(20).cloned().collect()
    }

    /// `None`: no such function.
    fn call(&mut self, function: &str, asked: &Value) -> Option<Value> {
        let id = asked["p_id"].as_str().unwrap_or_default().to_owned();
        match function {
            "list_packs" => return Some(self.list(asked).into()),
            "pack_of" => {
                let has = |pack: &&Value| pack["stickers"].as_array().unwrap().iter().any(|s| s["id"] == asked["p_sticker"]);
                return Some(self.packs.iter().filter(has).cloned().collect::<Vec<_>>().into());
            }
            "keep_pack" => {
                self.kept.retain(|kept| *kept != id);
                if asked["p_keep"] == true {
                    self.kept.push(id);
                }
            }
            "share_pack" => {
                let stickers = asked["p_stickers"].as_array().unwrap();
                let stickers = stickers.iter().map(|s| (s.as_str().unwrap(), "Sticker")).collect::<Vec<_>>();
                self.packs.push(pack(&id, asked["p_title"].as_str().unwrap(), Some(("me", "Tôi")), &stickers));
                self.kept.push(id);
            }
            "unshare_pack" => self.packs.retain(|pack| pack["id"] != id.as_str()),
            "report_pack" => {}
            _ => return None,
        }
        Some(Value::Null)
    }
}

struct Shop {
    app: Headless,
    network: Arc<StubNetwork>,
    folder: Folder,
}

/// The app against a server with `store`; `routes` come before it.
fn shop(storage: Arc<MemoryStorage>, store: Store, routes: &[(&str, u16, &str)]) -> Shop {
    let store = Arc::new(Mutex::new(store));
    let pictures = store.clone();
    let picture: StubHandler = Arc::new(move |_: HttpRequest, reply: StubReply| {
        let offline = &mut pictures.lock().unwrap().offline;
        let status = if *offline > 0 { 503 } else { 200 };
        *offline = offline.saturating_sub(1);
        reply.send(answer(status, "picture"));
    });
    let handler: StubHandler = Arc::new(move |request: HttpRequest, reply: StubReply| {
        let function = request.url.rsplit('/').next().unwrap().to_owned();
        let asked = match &request.body {
            HttpBody::Bytes(bytes) => serde_json::from_slice(&bytes[..]).unwrap_or_default(),
            _ => Value::Null,
        };
        let said = store.lock().unwrap().call(&function, &asked);
        reply.send(said.map_or_else(|| answer(404, "{}"), |said| answer(200, &said.to_string())));
    });
    let known = [LIST, FRIENDS, ME, EMAIL, READ, LOGOUT];
    let ends = [HISTORY, LATER];
    let fixed = routes.iter().chain(&known).chain(&ends).map(|(route, status, body)| {
        let (route, response) = on_server(route, answer(*status, body));
        (route, StubRoute::Response(response))
    });
    let any = (format!("POST {SERVER}/rest/v1/rpc/*"), StubRoute::Handler(handler));
    let public = (format!("GET {SERVER}/storage/v1/object/public/stickers/*"), StubRoute::Handler(picture));
    let network = Arc::new(StubNetwork::new(fixed.chain([any, public])));
    let folder = Folder::new();
    let app = launch_against(Os::Android, storage, network.clone(), Some(&folder));
    Shop { app, network, folder }
}

const LATER: (&str, u16, &str) = ("POST /rest/v1/rpc/send_message", 503, "{}");

impl Shop {
    fn pictures(&self) -> usize {
        std::fs::read_dir(self.folder.0.join("stickers")).map_or(0, Iterator::count)
    }

    /// What the last call of `function` said.
    fn said(&self, function: &str) -> Value {
        let requests = self.network.requests();
        let request = requests.iter().rfind(|request| request.url.ends_with(&format!("/rpc/{function}")));
        match request.map(|request| &request.body) {
            Some(HttpBody::Bytes(bytes)) => serde_json::from_slice(&bytes[..]).unwrap(),
            _ => Value::Null,
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        open_lan(&mut self.app)?;
        self.app.press("role:button[Biểu cảm]")?;
        self.app.press("role:button[Kho sticker]")?;
        self.app.wait_for("text:Động vật")
    }
}

#[test]
fn a_pack_is_fetched_and_its_sticker_is_sent() -> Result<(), String> {
    let storage = signed_in();
    let mut shop = shop(storage.clone(), Store::new(), &[]);
    shop.enter()?;
    shop.app.wait_for("text:Lan · 1 sticker")?;
    shop.app.press("role:button[Tải bộ Động vật]")?;
    shop.app.wait_for("role:button[Bỏ bộ Động vật]")?;
    assert_eq!(shop.said("keep_pack"), json!({ "p_id": "p1", "p_keep": true }));
    shop.app.back()?;
    shop.app.press("role:button[Động vật]")?;
    shop.app.press("role:button[Sticker 🦊]")?;
    shop.app.wait_for("Chờ kết nối, sẽ tự gửi lại.")?;
    let unsent: Value = serde_json::from_str(&storage.entries()["chat:unsent"]).unwrap();
    assert_eq!((&unsent[0]["sticker"], &unsent[0]["body"]), (&"fox".into(), &"🦊".into()));
    assert!(shop.folder.0.join("stickers/fox").exists());
    drop(shop);

    // Both are there without the server, and the one sent last comes first.
    let mut app = launch(storage, &[LIST, FRIENDS, READ, HISTORY, LATER]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.wait_for("role:button[Gần đây, đang chọn]")?;
    app.wait_for("role:button[Sticker 🦊]")?;
    app.wait_for("role:button[Động vật]")
}

#[test]
fn a_pack_that_is_taken_away_leaves_the_panel() -> Result<(), String> {
    let mut shop = shop(signed_in(), Store::new(), &[]);
    shop.enter()?;
    let app = &mut shop.app;
    app.press("role:button[Bộ Ăn uống]")?;
    app.wait_for("label:Sticker 🍕")?;
    app.press("role:button[Tải về]")?;
    app.wait_for("role:button[Bỏ khỏi bảng sticker]")?;
    app.back()?;
    app.wait_for("role:button[Bỏ bộ Ăn uống]")?;
    app.back()?;
    app.press("role:button[Ăn uống]")?;
    app.wait_for("role:button[Sticker 🍕]")?;
    app.press("role:button[Kho sticker]")?;
    app.press("role:button[Đã tải]")?;
    app.wait_for_gone("text:Động vật", SOON)?;
    app.press("role:button[Bỏ bộ Ăn uống]")?;
    app.wait_for("Bạn chưa tải bộ nào. Bộ đã tải hiện trong bảng sticker khi nhắn tin.")?;
    app.back()?;
    app.wait_for("role:button[Sticker 🥰]")?;
    app.wait_for_gone("role:button[Ăn uống]", SOON)
}

#[test]
fn packs_are_searched_and_come_a_page_at_a_time() -> Result<(), String> {
    let mut store = Store::new();
    for n in 1..=20 {
        store.packs.push(pack(&format!("q{n}"), &format!("Số {n}"), None, &[("fox", "🦊")]));
    }
    let mut shop = shop(signed_in(), store, &[]);
    shop.enter()?;
    let app = &mut shop.app;
    assert_eq!(app.screen().count("text:Số 20")?, 0);
    app.press("role:button[Xem thêm]")?;
    app.wait_for("text:Số 20")?;
    app.wait_for_gone("role:button[Xem thêm]", SOON)?;
    app.type_text("text:Tìm bộ sticker", "mèo")?;
    app.wait_for_gone("text:Động vật", SOON)?;
    app.wait_for("text:Mèo của Lan")?;
    app.type_text("text:mèo", " xyz")?;
    app.wait_for("Không tìm thấy bộ nào.")
}

#[test]
fn a_store_that_does_not_load_offers_a_retry() -> Result<(), String> {
    let mut app = start(true, &[LIST, FRIENDS, READ, HISTORY, ("POST /rest/v1/rpc/list_packs", 503, "{}")]);
    open_lan(&mut app)?;
    app.press("role:button[Biểu cảm]")?;
    app.press("role:button[Kho sticker]")?;
    app.wait_for("role:button[Thử lại]")
}

#[test]
fn too_many_packs_at_hand_are_refused() -> Result<(), String> {
    let refused = ("POST /rest/v1/rpc/keep_pack", 400, r#"{"code":"CW025"}"#);
    let mut shop = shop(signed_in(), Store::new(), &[refused]);
    shop.enter()?;
    shop.app.press("role:button[Tải bộ Động vật]")?;
    shop.app.wait_for("Bạn có tối đa 100 bộ sticker. Bỏ bớt rồi tải lại.")?;
    shop.app.wait_for("role:button[Tải bộ Động vật]")
}

fn with_a_fox() -> String {
    history(&[
        message("m1", 1, "u2", "Khỏe không?", &in_seconds(-90), ""),
        message("m2", 2, "u2", "🦊", &in_seconds(-60), r#","sticker":"fox""#),
    ])
}

#[test]
fn the_sticker_of_a_message_is_fetched_and_leads_to_its_pack() -> Result<(), String> {
    let rows = with_a_fox();
    let mut shop = shop(signed_in(), Store::new(), &[("GET /rest/v1/messages*", 200, &rows)]);
    open_lan(&mut shop.app)?;
    shop.app.wait_for("label:Sticker")?;
    shop.app.long_press("label:Sticker")?;
    assert_eq!(shop.pictures(), 1);
    shop.app.press("role:button[Xem bộ sticker]")?;
    shop.app.wait_for("text:Động vật")?;
    shop.app.press("role:button[Tải về]")?;
    shop.app.wait_for("role:button[Bỏ khỏi bảng sticker]")
}

#[test]
fn a_sticker_that_was_not_fetched_is_an_emoji_until_the_next_visit() -> Result<(), String> {
    let rows = with_a_fox();
    let store = Store { offline: 1, ..Store::new() };
    let mut shop = shop(signed_in(), store, &[("GET /rest/v1/messages*", 200, &rows)]);
    open_lan(&mut shop.app)?;
    shop.app.wait_for("text:🦊")?;
    shop.app.back()?;
    open_lan(&mut shop.app)?;
    shop.app.wait_for("label:Sticker")?;
    shop.app.wait_for_gone("text:🦊", SOON)?;
    assert_eq!(shop.pictures(), 1);
    Ok(())
}

#[test]
fn a_pack_with_missing_pictures_is_fetched_again() -> Result<(), String> {
    let mut shop = shop(signed_in(), Store { offline: 2, ..Store::new() }, &[]);
    open_lan(&mut shop.app)?;
    shop.app.press("role:button[Biểu cảm]")?;
    shop.app.press("role:button[Kho sticker]")?;
    shop.app.type_text("text:Tìm bộ sticker", "động")?;
    shop.app.wait_for_gone("text:Ăn uống", SOON)?;
    shop.app.wait_for("role:button[Bộ Động vật]")?;
    shop.app.press("role:button[Bộ Động vật]")?;
    shop.app.press("role:button[Tải về]")?;
    shop.app.wait_for("role:button[Bỏ khỏi bảng sticker]")?;
    let folder = shop.folder.0.join("stickers");
    shop.app.wait_until("both pictures", SOON, |_| folder.join("fox").exists() && folder.join("koala").exists())?;
    shop.app.wait_for_gone("role:button[Tải lại]", SOON)
}

#[test]
fn a_sticker_whose_pack_is_gone_says_so() -> Result<(), String> {
    let rows = with_a_fox();
    let store = Store { packs: Vec::new(), ..Store::new() };
    let mut shop = shop(signed_in(), store, &[("GET /rest/v1/messages*", 200, &rows)]);
    open_lan(&mut shop.app)?;
    shop.app.wait_for("label:Sticker")?;
    shop.app.long_press("label:Sticker")?;
    shop.app.press("role:button[Xem bộ sticker]")?;
    shop.app.wait_for("Bộ sticker này không còn trong kho.")
}

const MADE: (&str, u16, &str) = (
    "POST /rest/v1/rpc/my_stickers",
    200,
    r#"["00000000-0000-4000-8000-000000000051","00000000-0000-4000-8000-000000000052"]"#,
);
const MINE: (&str, u16, &str) = ("GET /storage/v1/object/authenticated/chat-media/*", 200, "picture");
const ADDED: (&str, u16, &str) = ("POST /rest/v1/rpc/add_sticker", 204, "");
const KEPT: (&str, u16, &str) = ("POST /storage/v1/object/chat-media/me/*", 200, "{}");
const UPLOADED: (&str, u16, &str) = ("POST /storage/v1/object/stickers/*", 200, "{}");

/// Chooses both stickers of the user and a photo, and shares them.
fn share(shop: &mut Shop) -> Result<(), String> {
    shop.enter()?;
    let app = &mut shop.app;
    app.press("role:button[Đăng bộ sticker của bạn]")?;
    app.type_text("text:Tên bộ sticker", "Chó nhà mình")?;
    app.press("role:button[Sticker, chưa chọn] >> nth=0")?;
    app.press("role:button[Sticker, chưa chọn]")?;
    app.wait_for("Đã chọn 2 (3-30)")?;
    app.press("role:button[Thêm ảnh]")?;
    app.wait_for("Đã chọn 3 (3-30)")?;
    app.press("role:button[Đăng lên kho]")
}

#[test]
fn a_pack_is_shared_and_taken_out_again() -> Result<(), String> {
    let mut shop = shop(signed_in(), Store::new(), &[MADE, MINE, ADDED, KEPT, UPLOADED]);
    share(&mut shop)?;
    shop.app.wait_for("role:button[Gỡ khỏi kho]")?;
    shop.app.wait_for("text:Chó nhà mình")?;
    // The one who shared it has it at hand.
    shop.app.wait_for("role:button[Bỏ khỏi bảng sticker]")?;
    let said = shop.said("share_pack");
    assert_eq!((&said["p_title"], said["p_stickers"].as_array().unwrap().len()), (&"Chó nhà mình".into(), 3));

    choose(&mut shop.app, "Gỡ");
    shop.app.press("role:button[Gỡ khỏi kho]")?;
    shop.app.wait_for("text:Động vật")?;
    shop.app.press("role:button[Của tôi]")?;
    shop.app.wait_for("Bạn chưa đăng bộ nào.")
}

#[test]
fn sharing_too_many_packs_is_refused() -> Result<(), String> {
    let refused = ("POST /rest/v1/rpc/share_pack", 400, r#"{"code":"CW024"}"#);
    let mut shop = shop(signed_in(), Store::new(), &[refused, MADE, MINE, ADDED, KEPT, UPLOADED]);
    share(&mut shop)?;
    shop.app.wait_for("Bạn đã đăng quá nhiều bộ sticker. Gỡ bớt, hoặc thử lại vào ngày mai.")?;
    let uploads = |shop: &Shop| {
        shop.network.requests().iter().filter(|request| request.url.contains("/object/stickers/")).count()
    };
    assert_eq!(uploads(&shop), 3);
    // Another try does not upload them again.
    shop.app.press("role:button[Đăng lên kho]")?;
    shop.app.wait_for("Bạn đã đăng quá nhiều bộ sticker. Gỡ bớt, hoặc thử lại vào ngày mai.")?;
    assert_eq!(uploads(&shop), 3);
    Ok(())
}

#[test]
fn the_pack_of_somebody_else_is_reported() -> Result<(), String> {
    let mut shop = shop(signed_in(), Store::new(), &[]);
    shop.enter()?;
    shop.app.press("role:button[Bộ Mèo của Lan]")?;
    let mut asked = 0;
    shop.app.on_dialog(move |_| {
        asked += 1;
        DialogAnswer::Press(if asked == 1 { "Spam, quảng cáo" } else { "Hủy" }.to_owned())
    });
    shop.app.press("role:button[Báo cáo bộ này]")?;
    let network = shop.network.clone();
    let told = move || network.requests().iter().any(|request| request.url.ends_with("/rpc/report_pack"));
    shop.app.wait_until("the report is sent", SOON, |_| told())?;
    assert_eq!(shop.said("report_pack")["p_id"], "p3");
    Ok(())
}

#[test]
fn signing_out_forgets_the_packs() -> Result<(), String> {
    let storage = signed_in();
    let mut shop = shop(storage.clone(), Store::new(), &[]);
    shop.enter()?;
    shop.app.press("role:button[Tải bộ Động vật]")?;
    shop.app.wait_for("role:button[Bỏ bộ Động vật]")?;
    assert!(storage.entries().contains_key("stickers") && shop.pictures() > 0);
    shop.app.back()?;
    shop.app.back()?;
    shop.app.back()?;
    open_tab(&mut shop.app, ACCOUNT)?;
    choose(&mut shop.app, "Đăng xuất");
    shop.app.press("role:button[Đăng xuất]")?;
    shop.app.wait_for("role:button[Đăng nhập]")?;
    assert!(!storage.entries().contains_key("stickers"));
    assert_eq!(shop.pictures(), 0);
    Ok(())
}

#[test]
fn all_packs_are_in_one_list_that_the_strip_follows() -> Result<(), String> {
    let mut shop = shop(signed_in(), Store::new(), &[]);
    shop.enter()?;
    shop.app.press("role:button[Tải bộ Động vật]")?;
    shop.app.wait_for("role:button[Bỏ bộ Động vật]")?;
    shop.app.press("role:button[Tải bộ Ăn uống]")?;
    shop.app.wait_for("role:button[Bỏ bộ Ăn uống]")?;
    shop.app.back()?;
    let app = &mut shop.app;
    app.wait_for("role:button[Cơ bản, đang chọn]")?;
    app.wait_for("text:Cơ bản")?;
    app.press("role:button[Động vật]")?;
    // It and the one after it, each under its name; the last ones cannot come to the top.
    app.wait_for("role:button[Động vật, đang chọn]")?;
    app.wait_for("text:Động vật")?;
    app.wait_for("role:button[Sticker 🦊]")?;
    app.wait_for("text:Ăn uống")?;
    app.press("role:button[Cơ bản]")?;
    app.wait_for("role:button[Cơ bản, đang chọn]")?;
    app.wait_for("role:button[Sticker 🥰]")?;

    app.press("role:button[Ăn uống]")?;
    app.long_press("role:button[Sticker 🍕]")?;
    app.press("role:button[Xem bộ sticker]")?;
    app.wait_for("role:button[Bỏ khỏi bảng sticker]")?;
    app.wait_for("text:Ăn uống")
}

#[test]
fn a_pack_of_wave_says_who_made_its_pictures() -> Result<(), String> {
    let mut store = Store::new();
    store.packs.push(pack("00000000-0000-4000-8000-000000000017", "Hội tí hon má hồng", None, &[("fox", "🦊")]));
    let mut shop = shop(signed_in(), store, &[]);
    shop.enter()?;
    let app = &mut shop.app;
    app.press("role:button[Bộ Hội tí hon má hồng]")?;
    app.wait_for("text:react-kawaii của Elizabet, tức Miuki Miu. Giấy phép MIT. Wave đã cắt, đổi cỡ và nén lại hình.")?;
    app.wait_for("role:button[Nguồn hình]")?;
    app.press("role:button[Giấy phép]")?;
    app.wait_until("the license", SOON, |screen| screen.texts().iter().any(|text| text.contains("Permission is hereby granted")))?;
    app.back()?;
    // A user's says who shared it, and no more.
    app.press("role:button[Bộ Mèo của Lan]")?;
    app.wait_for("role:button[Báo cáo bộ này]")?;
    assert_eq!(app.screen().count("role:button[Nguồn hình]")?, 0);
    Ok(())
}
