//! Videos made smaller before they are sent.

use super::*;

/// Lan is sent a video of so many bytes; answers what the app keeps of it.
fn share(first: &[u8], bytes: usize, says: &str) -> Result<Vec<u8>, String> {
    let folder = Folder::new();
    let clip = folder.0.join("phim.mov");
    let mut video = first.to_vec();
    video.resize(bytes, 0);
    std::fs::write(&clip, video).unwrap();
    let routes = [LIST, FRIENDS, READ, HISTORY, ("POST /storage/v1/object/chat-media/*", 503, "{}")];
    let mut app = launch_with(signed_in(), &routes, Some(&folder));
    app.wait_for("Lan")?;
    app.open_with_url(&format!("file:///{}", clip.to_string_lossy().replace('\\', "/").trim_start_matches('/')))?;
    app.wait_for("text:phim.mov")?;
    app.press("role:button[Lan]")?;
    app.press("role:button[Gửi đến 1 nơi]")?;
    app.wait_for("text:0:12")?;
    app.wait_for(says)?;
    let mut kept = std::fs::read_dir(folder.0.join("media")).unwrap().flatten().filter(|file| file.path().is_file());
    let file = kept.next().ok_or("nothing is kept")?;
    assert!(kept.next().is_none(), "nothing is left halfway");
    Ok(std::fs::read(file.path()).unwrap())
}

const WAITS: &str = "text:Chờ kết nối, sẽ tự gửi lại.";

#[test]
fn a_video_is_made_smaller_before_it_is_sent() -> Result<(), String> {
    assert_eq!(share(b"", 30 << 20, WAITS)?, b"small");
    Ok(())
}

#[test]
fn a_video_that_is_small_enough_is_sent_as_it_is() -> Result<(), String> {
    assert_eq!(share(b"", 3 << 20, WAITS)?.len(), 3 << 20);
    Ok(())
}

#[test]
fn a_video_that_stays_as_it_was_is_sent_if_the_server_takes_it() -> Result<(), String> {
    assert_eq!(share(b"long", 10 << 20, WAITS)?.len(), 10 << 20);
    Ok(())
}

#[test]
fn a_video_that_stays_too_large_is_not_sent() -> Result<(), String> {
    share(b"long", 30 << 20, "text:Video dài quá, nén rồi vẫn hơn 25 MB.").map(drop)
}
