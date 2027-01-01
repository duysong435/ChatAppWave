//! Who saw a moment of the user's.

use nsh_base::theme;
use nsh_core::{element::NavPage, prelude::*};

use crate::{moments, supabase::moments::Viewer, ui};

pub(crate) fn viewers(id: String) -> NavPage {
    let (busy, error) = (signal(false), signal(None::<&'static str>));
    let found = signal(None::<Vec<Viewer>>);
    ui::attempt(busy, error, async move {
        let who = moments::viewers(&id).await?;
        let _ = found.try_set(Some(who));
        Ok(())
    });
    ui::titled_page(tr!("Ai đã xem")).child(ui::scroll_body(view().child(ui::error_line(error)).child(dynamic(move || {
        match found.get() {
            None => ui::hint(if busy.get() { tr!("Đang tải…") } else { "" }).into_element(),
            Some(who) if who.is_empty() => ui::hint(tr!("Chưa ai xem.")).into_element(),
            Some(who) => view().children(who.into_iter().map(row).collect::<Vec<_>>()).into_element(),
        }
    }))))
}

fn row(viewer: Viewer) -> impl IntoElement {
    let Viewer { user_id, display_name, seen_at } = viewer;
    let name = crate::people::nickname(&user_id).unwrap_or(display_name);
    let face = name.clone();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .py_1()
        .child(ui::small_avatar(move || face.clone(), move || Some(user_id.clone()), 40.0))
        .child(
            view()
                .flex_1()
                .child(text(name).number_of_lines(1).text_size(px(16.0)).text_color(move || theme().foreground))
                .child(ui::hint(ui::moment(&seen_at))),
        )
}
