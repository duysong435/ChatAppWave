//! What Android lets the app do only with the user's leave. The system shows its
//! question twice at most. After that Wave shows its own each time: it says step by
//! step how to allow it in the system's settings, and opens them.

#[cfg(all(target_os = "android", not(test)))]
#[path = "permit/android.rs"]
mod platform;
#[cfg(any(not(target_os = "android"), test))]
#[path = "permit/none.rs"]
mod platform;

use nsh_base::alert_dialog;
use nsh_core::{mobile::open_app_settings, prelude::*};

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Need {
    Pictures,
    Camera,
    Microphone,
    CameraAndMicrophone,
    Contacts,
    Place,
    Notifications,
}

impl Need {
    fn question(self) -> &'static str {
        match self {
            Self::Pictures => tr!("Cho phép Wave xem ảnh và video?"),
            Self::Camera => tr!("Cho phép Wave dùng camera?"),
            Self::Microphone => tr!("Cho phép Wave dùng micro?"),
            Self::CameraAndMicrophone => tr!("Cho phép Wave dùng camera và micro?"),
            Self::Contacts => tr!("Cho phép Wave đọc danh bạ?"),
            Self::Place => tr!("Cho phép Wave dùng vị trí?"),
            Self::Notifications => tr!("Cho phép Wave gửi thông báo?"),
        }
    }

    /// What to press in the system's settings, by the names they have there.
    fn steps(self) -> String {
        let name = match self {
            Self::Pictures => tr!("“Ảnh và video” (máy cũ: “Bộ nhớ” hoặc “Tệp”)"),
            Self::Camera | Self::CameraAndMicrophone => tr!("“Máy ảnh”"),
            Self::Microphone => tr!("“Micrô”"),
            Self::Contacts => tr!("“Danh bạ”"),
            Self::Place => tr!("“Vị trí”"),
            Self::Notifications => {
                return tr!("1. Bấm “Mở cài đặt”.\n2. Chọn “Thông báo”.\n3. Bật thông báo, rồi quay lại Wave.").to_owned();
            }
        };
        let also = if self == Self::CameraAndMicrophone { tr!(" Làm như vậy với “Micrô”.") } else { "" };
        tr!("1. Bấm “Mở cài đặt”.\n2. Chọn “Quyền” (hoặc “Quyền ứng dụng”).\n3. Chọn {name}, rồi “Cho phép”.{also}\n4. Quay lại Wave.", name, also)
    }
}

#[derive(Clone, Default)]
struct Asked {
    /// Of what was asked last, whether the system shows its question.
    by_system: Option<(Need, bool)>,
    /// Wave's own question shows.
    explaining: bool,
}

fn state() -> Signal<Asked> {
    global::<Asked>()
}

/// To be called right before the system is asked, also by a web view.
pub(crate) fn asking(need: Need) {
    state().update(|asked| asked.by_system = Some((need, platform::shows(need))));
}

/// The user has not allowed what [`asking`] was called for. If the system asked them,
/// they have just said no; otherwise they saw nothing yet, and Wave asks.
pub(crate) fn refused(need: Need) {
    // It is wrong about one the user closed without an answer: that can be asked again.
    if state().with_untracked(|asked| asked.by_system) == Some((need, false)) && !platform::shows(need) {
        explain(need);
    }
}

/// Wave's own question, which leads to the system's settings. One at a time.
pub(crate) fn explain(need: Need) {
    if state().with_untracked(|asked| asked.explaining) {
        return;
    }
    state().update(|asked| asked.explaining = true);
    // What asked may be gone before the answer, as a call that ended for it.
    Owner::detached().run(|| {
        spawn(async move {
            let answer = alert_dialog()
                .title(need.question())
                .description(need.steps())
                .cancel("cancel", tr!("Để sau"))
                .action("open", tr!("Mở cài đặt"))
                .show()
                .await;
            state().update(|asked| asked.explaining = false);
            if answer.is_ok_and(|answer| answer.action.as_deref() == Some("open"))
                && !matches!(open_app_settings().await, Ok(true))
            {
                log::warn!("the system's settings did not open");
            }
        });
    });
}
