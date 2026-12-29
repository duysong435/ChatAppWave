//! What is behind the messages, as the user chose it on this device: only they
//! see it. Signing out removes it, and the pictures.

use std::{collections::HashMap, fs, path::{Path, PathBuf}};

use nsh_core::{
    color::rgba,
    geometry::DevicePixels,
    picker::{PickRequest, PickedStatus},
    prelude::*,
    storage::Storage,
};

use crate::{icons, look::Look};

/// Under what [`crate::chat`] forgets when the user signs out.
const KEY: &str = "chat:wallpapers";
/// Stands for every conversation without a choice of its own.
const ALL: &str = "*";
const NONE: &str = "none";
const PICTURE: &str = "picture:";
/// The longer side of a picture.
const PICTURE_SIZE: i32 = 1920;
/// The side of the drawing that repeats.
const TILE: f32 = 280.0;

/// A drawing over two colors, each for light and dark.
#[derive(Debug, PartialEq)]
pub(crate) struct Pattern {
    key: &'static str,
    pub(crate) label: &'static str,
    /// `None`: those of the conversation's theme.
    colors: Option<[(u32, u32); 2]>,
}

pub(crate) const PATTERNS: [Pattern; 7] = [
    Pattern { key: "doodles", label: "Hình vẽ", colors: None },
    Pattern { key: "dawn", label: "Bình minh", colors: Some([(0x00ff_e3d3, 0x0034_1f22), (0x00f6_c9e0, 0x001d_1426)]) },
    Pattern { key: "mint", label: "Bạc hà", colors: Some([(0x00dc_f5e6, 0x0010_2a22), (0x00b5_e3dc, 0x000b_1a1c)]) },
    Pattern { key: "sky", label: "Bầu trời", colors: Some([(0x00dd_eeff, 0x0012_2438), (0x00b4_d4f7, 0x000c_1424)]) },
    Pattern { key: "lilac", label: "Tử đằng", colors: Some([(0x00ef_e2ff, 0x0025_1c3c), (0x00cf_c6f7, 0x0013_1026)]) },
    Pattern { key: "sand", label: "Cát vàng", colors: Some([(0x00fb_f0cf, 0x002c_2414), (0x00ee_d5a4, 0x0019_130b)]) },
    Pattern { key: "night", label: "Đêm sao", colors: Some([(0x0030_3a6b, 0x0019_2042), (0x0014_1a38, 0x0009_0c1c)]) },
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Wallpaper {
    /// The theme's plain color.
    Plain,
    Pattern(&'static Pattern),
    /// The picture at this path.
    Picture(String),
}

impl Wallpaper {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Plain => "Không có",
            Self::Pattern(pattern) => pattern.label,
            Self::Picture(_) => "Ảnh của bạn",
        }
    }

    /// As it is saved.
    fn key(&self) -> String {
        match self {
            Self::Plain => NONE.to_owned(),
            Self::Pattern(pattern) => pattern.key.to_owned(),
            Self::Picture(path) => {
                let id = Path::new(path).file_name().unwrap_or_default();
                format!("{PICTURE}{}", id.to_string_lossy())
            }
        }
    }
}

/// By conversation, or [`ALL`]: what was chosen, as it is saved.
#[derive(Clone, Default)]
struct Chosen(HashMap<String, String>);

fn state() -> Signal<Chosen> {
    global::<Chosen>()
}

fn folder() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("wallpapers"))
}

fn read(saved: &str) -> Wallpaper {
    if let Some(id) = saved.strip_prefix(PICTURE) {
        let path = folder().map(|folder| folder.join(id)).filter(|path| path.exists());
        return path.map_or(Wallpaper::Plain, |path| Wallpaper::Picture(path.to_string_lossy().into_owned()));
    }
    PATTERNS.iter().find(|pattern| pattern.key == saved).map_or(Wallpaper::Plain, Wallpaper::Pattern)
}

/// What is behind this conversation (tracked where it is read).
pub(crate) fn of(conversation: &str) -> Wallpaper {
    state().with(|chosen| chosen.0.get(conversation).or_else(|| chosen.0.get(ALL)).map(|saved| read(saved)))
        .unwrap_or(Wallpaper::Plain)
}

/// Puts it behind this conversation, whatever the others have.
pub(crate) fn choose(conversation: &str, wallpaper: &Wallpaper) {
    change(|chosen| {
        chosen.insert(conversation.to_owned(), wallpaper.key());
    });
}

/// Puts it behind every conversation.
pub(crate) fn use_for_all(wallpaper: &Wallpaper) {
    change(|chosen| {
        chosen.clear();
        chosen.insert(ALL.to_owned(), wallpaper.key());
    });
}

/// Whether every conversation has what this one has.
pub(crate) fn is_for_all(conversation: &str) -> bool {
    state().with(|chosen| {
        let all = chosen.0.get(ALL).map_or(NONE, String::as_str);
        chosen.0.get(conversation).is_none_or(|own| own == all)
            && chosen.0.iter().all(|(_, saved)| saved == all)
    })
}

/// Lets the user pick a picture; `None` if they do not. It is behind nothing
/// yet, and [`trim`] removes it if that stays so.
pub(crate) async fn pick() -> Result<Option<Wallpaper>, &'static str> {
    let mut request = PickRequest::new(false, 1);
    request.max_dimension = Some(DevicePixels(PICTURE_SIZE));
    request.quality = Some(percentage(0.85));
    let Some(file) = pick_images(request).await.into_iter().next() else {
        return Ok(None);
    };
    let bytes = file.data.bytes();
    if file.status != PickedStatus::Read || bytes.is_empty() {
        return Err("Không đọc được ảnh này.");
    }
    let path = folder().map(|folder| folder.join(uuid::Uuid::new_v4().to_string()));
    let kept = path.filter(|path| {
        path.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok()) && fs::write(path, bytes).is_ok()
    });
    match kept {
        Some(path) => Ok(Some(Wallpaper::Picture(path.to_string_lossy().into_owned()))),
        None => Err("Không lưu được ảnh này. Máy còn chỗ trống không?"),
    }
}

fn change(how: impl FnOnce(&mut HashMap<String, String>)) {
    let mut chosen = state().get_untracked();
    how(&mut chosen.0);
    let saved = serde_json::to_string(&chosen.0).is_ok_and(|text| Storage::set_item(KEY, text).is_ok());
    if !saved {
        log::error!("the wallpapers could not be saved");
    }
    state().set(chosen);
    trim();
}

/// Removes the pictures that are behind nothing any more.
pub(crate) fn trim() {
    let Some(entries) = folder().and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let used: Vec<String> = state().with_untracked(|chosen| {
        chosen.0.values().filter_map(|saved| saved.strip_prefix(PICTURE)).map(str::to_owned).collect()
    });
    for entry in entries.flatten() {
        if !used.iter().any(|id| entry.file_name() == id.as_str())
            && let Err(error) = fs::remove_file(entry.path())
        {
            log::warn!("a wallpaper was left on the device: {error}");
        }
    }
}

/// Forgets the choices for conversations the user is no longer in.
pub(crate) fn keep_conversations(ids: &[String]) {
    let gone = |id: &String| id != ALL && !ids.contains(id);
    if state().with_untracked(|chosen| chosen.0.keys().any(gone)) {
        change(|chosen| chosen.retain(|id, _| !gone(id)));
    }
}

/// Takes up the choices of an earlier run.
pub(crate) fn restore() {
    let saved = Storage::get_item(KEY).and_then(|text| serde_json::from_str(&text).ok());
    state().set(Chosen(saved.unwrap_or_default()));
    trim();
}

/// Everything goes: the user signed out.
pub(crate) fn reset() {
    state().set(Chosen::default());
    Storage::remove_item(KEY);
    trim();
}

/// Fills what it is in, which must cut off the rest. `scale`: of the drawing.
pub(crate) fn backdrop(wallpaper: Memo<Wallpaper>, look: Memo<Look>, scale: f32) -> impl IntoElement {
    let layer = || view().absolute().inset_0().overflow_hidden();
    dynamic(move || match wallpaper.get() {
        Wallpaper::Plain => layer().bg(move || look.get().page()).into_element(),
        Wallpaper::Pattern(pattern) => {
            let color = move |at: usize| {
                pattern.colors.map_or_else(|| look.get().page(), |colors| {
                    let (light, dark) = colors[at];
                    AdaptiveColor::new(rgb(light), rgb(dark))
                })
            };
            let ink = move || match (pattern.colors, pattern.key) {
                (None, _) => look.get().strong().opacity(0.13),
                (_, "night") => AdaptiveColor::from(rgb(0x00ff_ffff)).opacity(0.09),
                _ => AdaptiveColor::new(rgb(0), rgb(0x00ff_ffff)).opacity(0.07),
            };
            layer()
                .bg_linear_to_b()
                .gradient_from(move || color(0))
                .gradient_to(move || color(1))
                .child(dynamic(move || drawing(scale, ink).into_element()))
                .into_element()
        }
        Wallpaper::Picture(path) => layer()
            .bg(move || look.get().page())
            .child(image(path).absolute().inset_0().size_full().object_fit(ResizeMode::Cover))
            // Bright pictures dazzle at night.
            .child(layer().bg(move || AdaptiveColor::new(rgba(0x0000_0000), rgba(0x0000_0066))))
            .into_element(),
    })
}

/// The drawing, repeated over a window.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn drawing(scale: f32, ink: impl Fn() -> AdaptiveColor + Copy + 'static) -> View {
    let (tile, size) = (TILE * scale, window());
    let times = |side: f32| ((side / TILE).ceil() as usize).clamp(1, 12);
    let (across, down) = (times(size.width.as_f32()), times(size.height.as_f32()));
    let row = move || {
        view()
            .flex_row()
            .children((0..across).map(|_| crate::ui::icon(icons::DOODLES, tile).flex_shrink_0().text_color(ink)).collect::<Vec<_>>())
    };
    view().absolute().top_0().left_0().children((0..down).map(|_| row()).collect::<Vec<_>>())
}
