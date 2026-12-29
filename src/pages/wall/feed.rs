//! The posts of the user and their friends, together.

use nsh_core::prelude::*;

use super::{Place, list, prompt};
use crate::{
    pages::account::me,
    people,
    posts::{self, Of},
    ui,
};

pub(crate) fn feed() -> impl IntoElement {
    let error = signal(None::<&'static str>);
    let loading = signal(false);
    let load = move || {
        ui::attempt(loading, error, async {
            // Whose names and faces the posts are under.
            if untracked(|| me::name().is_empty()) {
                me::refresh().await?;
            }
            if !untracked(people::loaded) {
                people::refresh().await?;
            }
            posts::refresh(&Of::Friends).await
        });
    };
    load();
    let empty = || "Chưa có bài đăng nào. Đăng bài đầu tiên, hoặc kết bạn để thấy bài của họ.";
    let page = ui::grouped_tab(view().child(prompt()).child(list(Of::Friends, Place::Feed, loading, error, empty)));
    ui::pulled(page, loading, load)
}
