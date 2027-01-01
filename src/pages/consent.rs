//! What a new user agrees to: the privacy policy, and being old enough. And the
//! way to the policy for everybody.

use nsh_base::theme;
use nsh_core::{AccessibilityState, Checked, prelude::*};

use crate::{icons, ui};

/// The website of `docs/`. Whoever runs a server of their own changes it.
const POLICY: &str = "https://duysong435.github.io/ChatAppWave/privacy.html";

/// The day of the policy, as `docs/privacy.html` has it: kept with the account,
/// to know what was agreed to.
pub(super) const VERSION: &str = "2027-01-01";

pub(crate) const AGREE: &str = "Tôi đồng ý với chính sách quyền riêng tư. Tôi từ đủ 16 tuổi; hoặc từ đủ 13 tuổi, và cha mẹ hay người giám hộ đăng ký tài khoản này cho tôi.";
pub(super) const MISSING: &str = "Đánh dấu ô đồng ý ở trên để tiếp tục.";

/// A box that is empty at first: silence is no consent.
pub(super) fn consent(agreed: Signal<bool>, error: Signal<Option<&'static str>>) -> impl IntoElement {
    view()
        .child(
            view()
                .role(AccessibilityRole::Checkbox)
                .label(tr!(AGREE))
                .accessibility_state(move || AccessibilityState {
                    checked: Some(if agreed.get() { Checked::True } else { Checked::False }),
                    ..AccessibilityState::default()
                })
                .on_press(move || {
                    agreed.update(|agreed| *agreed = !*agreed);
                    if error.get_untracked() == Some(tr!(MISSING)) {
                        error.set(None);
                    }
                })
                .flex_row()
                .gap_3()
                .py_2()
                .active(|s| s.opacity(0.6))
                .child(
                    ui::changing_icon(move || if agreed.get() { icons::CHECK_CIRCLE_FILL } else { icons::CIRCLE }, 26.0)
                        .text_color(move || if agreed.get() { theme().primary } else { theme().muted_foreground }),
                )
                .child(text(tr!(AGREE)).flex_1().text_sm().text_color(move || theme().foreground)),
        )
        .child(policy_link(error))
}

pub(super) fn policy_link(error: Signal<Option<&'static str>>) -> impl IntoElement {
    view().items_center().child(ui::text_button(tr!("Chính sách quyền riêng tư"), move || open_policy(error)))
}

pub(super) fn open_policy(error: Signal<Option<&'static str>>) {
    spawn(async move {
        if !open_url(POLICY).await {
            let _ = error.try_set(Some(tr!("Không mở được trình duyệt.")));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_agreed_to_is_the_policy_there_is() {
        let policy = include_str!("../../docs/privacy.html");
        let day = VERSION.split('-').rev().collect::<Vec<_>>().join("/");
        assert!(policy.contains(&format!("Cập nhật ngày {day}.")), "VERSION is not the day of docs/privacy.html");
    }
}
