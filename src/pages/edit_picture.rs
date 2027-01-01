//! Changing a picture: cut, turned, drawn and written on. What comes of it is sent
//! as a new message, goes back to the page that is about to send it, or is saved on
//! the device; the picture itself stays as it is.

use std::sync::Arc;

use image::RgbaImage;
use nsh_base::button;
use nsh_core::{
    TouchPhase,
    canvas::{CanvasTextAlign, CanvasTextBaseline, LineCap, LineJoin, render::RenderOptions},
    color::rgba,
    element::{ImageSrc, NavPage, TouchEvent},
    geometry::{bounds, size},
    image::ImageData,
    picker::PickedFile,
    prelude::*,
};

use super::{
    picture::{BLACK, DARK, NOT_SAVED, Notice, SAVED, WHITE, dark_page, noticed, round, said, tool},
    room,
};
use crate::{
    chat, export,
    fonts::{self, FACES},
    icons,
    media::{
        self, File,
        edit::{self, Changed, Grip, Line, Part, Pixels, Step},
    },
    nav::{self, Goes, Route},
    stickers::make,
    supabase::{
        ApiError,
        db::{Attachment, Kind},
    },
    ui,
};

/// What one draws and writes with.
const INKS: [(u32, &str); 12] = [
    (0x00ff_ffff, "Trắng"),
    (0x0000_0000, "Đen"),
    (0x00ff_3b30, "Đỏ"),
    (0x00ff_cc00, "Vàng"),
    (0x0034_c759, "Xanh lá"),
    (0x000a_84ff, "Xanh dương"),
    (0x00bf_5af2, "Tím"),
    (0x00ff_2d92, "Hồng"),
    (0x00ff_9500, "Cam"),
    (0x0000_c7be, "Ngọc"),
    (0x00a0_5a2c, "Nâu"),
    (0x008e_8e93, "Xám"),
];
/// How thick a line is, as a part of the picture's width.
const PENS: [(f32, &str); 3] = [(0.008, "Nét mảnh"), (0.018, "Nét vừa"), (0.04, "Nét đậm")];
/// How far from an edge a finger still takes it, in points.
const REACH: f32 = 28.0;
/// With a tool in hand the picture keeps off the sides of the screen: there Android
/// takes a drag for its own way back.
const ASIDE: f32 = 44.0;
const ASIDE_IDLE: f32 = 16.0;
/// The height of words, as a part of the picture's width.
const SMALLEST: f32 = 0.04;
const LARGEST: f32 = 0.24;
/// Words turned less than this, in radians, are meant to be straight.
const STRAIGHT: f32 = 0.07;
const LONGEST_WORDS: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Cut,
    Draw,
    Write,
}

/// What makes words stand out from the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Shadow,
    Outline,
    /// They are on a plate of their color.
    Plate,
    Plain,
}

impl Look {
    fn name(self) -> &'static str {
        match self {
            Self::Shadow => tr!("Bóng"),
            Self::Outline => tr!("Viền"),
            Self::Plate => tr!("Nền"),
            Self::Plain => tr!("Trơn"),
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Shadow => Self::Outline,
            Self::Outline => Self::Plate,
            Self::Plate => Self::Plain,
            Self::Plain => Self::Shadow,
        }
    }
}

/// Words that are not on the picture yet.
#[derive(Clone, Copy)]
struct Words {
    text: Signal<String>,
    size: Signal<f32>,
    /// Their middle, in parts of the picture's sides.
    middle: Signal<(f32, f32)>,
    /// How far they are turned to the right, in radians.
    turn: Signal<f32>,
    /// Which of [`FACES`].
    face: Signal<usize>,
    look: Signal<Look>,
}

#[derive(Clone, Copy)]
struct Editor {
    /// What a tool began goes on when the tool is put away.
    page: Owner,
    /// As it was sent.
    whole: Signal<Option<Pixels>>,
    /// Whether it cannot be read.
    broken: Signal<bool>,
    steps: Signal<Vec<Step>>,
    /// The picture after the first `made` steps: the lines after those are drawn
    /// over it, so that each shows at once.
    shown: Signal<Option<Pixels>>,
    made: Signal<usize>,
    tool: Signal<Option<Tool>>,
    part: Signal<Part>,
    line: Signal<Option<Line>>,
    ink: Signal<u32>,
    pen: Signal<f32>,
    words: Words,
    busy: Signal<bool>,
    /// Words are being drawn, or the result is on its way out. That does not wait
    /// for `busy`: it is made of the steps, not of what shows.
    working: Signal<bool>,
    notice: Notice,
}

impl Editor {
    fn new() -> Self {
        Self {
            page: Owner::current(),
            whole: signal(None),
            broken: signal(false),
            steps: signal(Vec::new()),
            shown: signal(None),
            made: signal(0),
            tool: signal(None),
            part: signal(Part::ALL),
            line: signal(None),
            ink: signal(INKS[2].0),
            pen: signal(PENS[1].0),
            words: Words {
                text: signal(String::new()),
                size: signal(0.09),
                middle: signal((0.5, 0.5)),
                turn: signal(0.0),
                face: signal(0),
                look: signal(Look::Shadow),
            },
            busy: signal(false),
            working: signal(false),
            notice: signal(None),
        }
    }

    fn open(self, attachment: &Attachment) {
        let File::Here(path) = untracked(|| media::file(attachment)) else {
            self.broken.set(true);
            return;
        };
        spawn(async move {
            let read = make::away(move || edit::read(&std::fs::read(path).ok()?)).await.flatten();
            let read = read.map(|picture| Pixels(Arc::new(picture)));
            if read.is_none() {
                let _ = self.broken.try_set(true);
            } else if self.whole.try_set(read.clone()) {
                self.shown.set(read);
            }
        });
    }

    /// Does the steps anew, on the picture as it was sent, until none was added
    /// or taken back meanwhile.
    fn make(self) {
        let Some(whole) = self.whole.get_untracked() else {
            return;
        };
        let work = async move {
            loop {
                let (whole, steps) = (whole.clone(), self.steps.get_untracked());
                let doing = steps.clone();
                let made = make::away(move || edit::changed(&whole.0, &doing)).await.ok_or(ApiError::Unexpected)?;
                if self.steps.with_untracked(|now| *now == steps) {
                    batch(|| {
                        self.made.set(steps.len());
                        self.shown.set(Some(Pixels(Arc::new(made))));
                    });
                    return Ok(());
                }
            }
        };
        self.page.run(|| ui::attempt(self.busy, self.notice, work));
    }

    fn add(self, step: Step) {
        self.steps.update(|steps| steps.push(step));
        self.make();
    }

    /// Takes the last step back.
    fn undo(self) {
        let made = self.made.get_untracked();
        self.steps.update(|steps| drop(steps.pop()));
        if self.busy.get_untracked() || self.steps.with_untracked(Vec::len) < made {
            self.make();
        }
    }

    fn changed(self) -> bool {
        self.steps.with(|steps| !steps.is_empty())
    }

    /// The lines that are not in the picture shown.
    fn lines(self) -> Vec<Line> {
        let made = self.made.get();
        let drawn = self.steps.with(|steps| {
            let after = steps.get(made..).unwrap_or_default().iter();
            after.filter_map(|step| if let Step::Line(line) = step { Some(line.clone()) } else { None }).collect::<Vec<_>>()
        });
        drawn.into_iter().chain(self.line.get()).collect()
    }

    fn take(self, tool: Tool) {
        if self.shown.with_untracked(Option::is_none) {
            return;
        }
        match tool {
            Tool::Cut => self.part.set(Part::ALL),
            Tool::Write => {
                self.words.text.set(String::new());
                self.words.middle.set((0.5, 0.4));
                self.words.turn.set(0.0);
                fonts::read();
            }
            Tool::Draw => {}
        }
        self.tool.set(Some(tool));
    }

    fn cut(self) {
        self.tool.set(None);
        let part = self.part.get_untracked();
        if part != Part::ALL {
            self.add(Step::Cut(part));
        }
    }

    /// Puts the words on the picture: the platform draws them, as it did on the page.
    fn write(self) {
        let words = self.words.text.get_untracked();
        let Some(sides) = self.shown.with_untracked(|shown| shown.as_ref().map(|shown| shown.0.dimensions())) else {
            return;
        };
        if words.trim().is_empty() {
            self.tool.set(None);
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let sides = (sides.0 as f32, sides.1 as f32);
        let mut options = RenderOptions::default();
        options.scale = Some(1.0);
        let drawn = self.written(Painter::new(), sides).render(size(px(sides.0), px(sides.1)), options);
        if self.working.get_untracked() {
            return;
        }
        self.working.set(true);
        self.page.run(|| {
            spawn(async move {
                let read = match drawn.await {
                    Ok(bytes) => make::away(move || image::load_from_memory(&bytes).ok()).await.flatten(),
                    Err(error) => {
                        log::warn!("writing on a picture: {error:?}");
                        None
                    }
                };
                if !self.working.try_set(false) {
                    return;
                }
                match read {
                    Some(words) => {
                        self.tool.set(None);
                        self.add(Step::Words(Pixels(Arc::new(words.into_rgba8()))));
                    }
                    None => self.notice.set(Some(tr!("Máy này không viết được chữ lên ảnh."))),
                }
            });
        });
    }

    /// The words over `painter`, as they are on a picture with these sides.
    fn written(self, painter: Painter, sides: (f32, f32)) -> Painter {
        let (size, face) = (self.words.size.get() * sides.0, &FACES[self.words.face.get()]);
        // Drawn again once the font is there.
        fonts::count();
        let font = format!("{} {size}px {}", face.weight, face.family);
        let lines = self.words.text.with(|text| wrapped(text, sides.0 * 0.92, |line| measure_text(&font, line).0));
        // What the letters of a font need differs a lot between them.
        let metrics = text_metrics(&font, "Ậg");
        let (up, tall) = (metrics.ascent.0, metrics.ascent.0 + metrics.descent.0);
        #[allow(clippy::cast_precision_loss)]
        let top = -tall * lines.len() as f32 / 2.0;
        let rows = || (0_u16..).zip(&lines).map(move |(at, line)| (line, top + f32::from(at) * tall));
        let (ink, look, middle) = (self.ink.get(), self.words.look.get(), self.words.middle.get());
        let mut painter = painter
            .save()
            .translate(middle.0 * sides.0, middle.1 * sides.1)
            .rotate(self.words.turn.get())
            .font(&font)
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Alphabetic)
            .fill_color(rgb(ink));
        match look {
            Look::Shadow => {
                painter = painter.shadow(rgba(0x0000_0088), px(size * 0.12), point(px(0.0), px(size * 0.03)));
            }
            Look::Outline => {
                painter = painter.stroke_color(rgb(against(ink))).line_width(size * 0.16).line_join(LineJoin::Round);
                // All of them first: that of one line must not cover the words of another.
                for (line, top) in rows() {
                    painter = painter.stroke_text(line, 0.0, top + up);
                }
            }
            Look::Plate => {
                for (line, top) in rows().filter(|(line, _)| !line.is_empty()) {
                    let wide = measure_text(&font, line).0 + size * 0.6;
                    let plate = bounds(point(px(-wide / 2.0), px(top)), nsh_core::geometry::size(px(wide), px(tall)));
                    painter = painter.begin_path().round_rect(plate, px(size * 0.25)).fill();
                }
                painter = painter.fill_color(rgb(against(ink)));
            }
            Look::Plain => {}
        }
        for (line, top) in rows() {
            painter = painter.fill_text(line, 0.0, top + up);
        }
        painter.restore()
    }

    /// The picture after every step, as a file.
    async fn result(self) -> Option<Changed> {
        let (whole, steps) = (self.whole.get_untracked()?, self.steps.get_untracked());
        let made = make::away(move || {
            let picture = edit::changed(&whole.0, &steps);
            edit::file(&picture).map(|(bytes, mime)| Changed { bytes, mime, sides: picture.dimensions() })
        });
        made.await.flatten()
    }
}

/// Black or white: what is seen best with this color.
fn against(ink: u32) -> u32 {
    let [_, red, green, blue] = ink.to_be_bytes().map(u32::from);
    if red * 299 + green * 587 + blue * 114 > 150_000 { BLACK } else { WHITE }
}

/// How far two fingers are from each other, and at which angle; none for fewer.
fn spread(touch: &TouchEvent) -> Option<(f32, f32)> {
    let lifted = matches!(touch.phase, TouchPhase::End | TouchPhase::Cancel);
    let mut down = touch.points.iter().filter(|finger| !lifted || !finger.changed);
    let (one, other) = (down.next()?, down.next()?);
    // The order they are told in may change.
    let (from, to) = if one.id < other.id { (one.page, other.page) } else { (other.page, one.page) };
    let (x, y) = (to.x.0 - from.x.0, to.y.0 - from.y.0);
    Some((x.hypot(y).max(1.0), y.atan2(x)))
}

/// Between a half turn to the left and one to the right.
fn turned(by: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let turn = (by + PI).rem_euclid(TAU) - PI;
    if turn.abs() < STRAIGHT { 0.0 } else { turn }
}

/// Words in lines that are no wider than `most`, broken between them where they can be.
fn wrapped(words: &str, most: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in words.trim_end().split('\n') {
        let mut line = String::new();
        for word in part.split_inclusive(' ') {
            if !line.is_empty() && width(&format!("{line}{}", word.trim_end())) > most {
                lines.push(std::mem::take(&mut line));
            }
            for letter in word.chars() {
                // A word longer than a line.
                if !line.is_empty() && letter != ' ' && width(&format!("{line}{letter}")) > most {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(letter);
            }
        }
        lines.push(line);
    }
    lines.iter().map(|line| line.trim_end().to_owned()).collect()
}

pub(crate) fn edit_picture(attachment: Attachment, goes: Goes) -> NavPage {
    let editor = Editor::new();
    editor.open(&attachment);
    if matches!(goes, Goes::Tray(_)) {
        // A copy that was made to be changed.
        let id = attachment.message_id().to_owned();
        cleanup(move || media::forget(&id));
    }
    let this = Route::EditPicture(attachment, goes);
    let leave = move || {
        if editor.tool.get_untracked().is_some() {
            editor.tool.set(None);
        } else if editor.steps.with_untracked(Vec::is_empty) {
            nav::pop();
        } else {
            spawn(async {
                if ui::confirm(tr!("Bỏ các chỉnh sửa? Ảnh gốc vẫn còn."), tr!("Bỏ")).await {
                    nav::pop();
                }
            });
        }
    };
    on_back_press(move || {
        leave();
        true
    });
    dark_page(|| false).child(
        view()
            .flex_1()
            .bg(rgb(BLACK))
            .pb_keyboard()
            .child(top(editor, this, leave))
            .child(stage(editor))
            .child(
                view()
                    .px_3()
                    .pt_2()
                    .pb_safe_area_plus(px(10.0))
                    .style_when(|| keyboard_height().0 > 0.0, |s| s.pb(px(10.0)))
                    .child(dynamic(move || match editor.tool.get() {
                        None => tools(editor).into_element(),
                        Some(Tool::Cut) => cutting(editor).into_element(),
                        Some(Tool::Draw) => drawing(editor).into_element(),
                        Some(Tool::Write) => writing(editor).into_element(),
                    })),
            )
            .child(noticed(editor.notice)),
    )
}

fn top(editor: Editor, this: Route, leave: impl Fn() + Copy + 'static) -> impl IntoElement {
    let Route::EditPicture(attachment, goes) = this.clone() else {
        return view();
    };
    let idle = move || editor.tool.get().is_none() && editor.changed();
    let label = if goes == Goes::Snap { tr!("Xong") } else { tr!("Gửi") };
    let may_send = {
        let to = match &goes {
            Goes::To(id) | Goes::Tray(id) => Some(SharedString::from(id.clone())),
            Goes::Nowhere | Goes::Snap => None,
        };
        let snap = goes == Goes::Snap;
        computed(move || snap || to.as_ref().is_some_and(|to| room::can_write(to)))
    };
    let save = move || {
        ui::attempt(editor.working, editor.notice, async move {
            let Changed { bytes, .. } = editor.result().await.ok_or(ApiError::Unexpected)?;
            let saved = export::picture(bytes).await;
            let _ = editor.notice.try_set(Some(tr!(if saved { SAVED } else { NOT_SAVED })));
            Ok(())
        });
    };
    let send = move || {
        let (this, goes, id) = (this.clone(), goes.clone(), attachment.message_id().to_owned());
        ui::attempt(editor.working, editor.notice, async move {
            let changed = editor.result().await.ok_or(ApiError::Unexpected)?;
            let Goes::To(to) = goes else {
                edit::hand_back(&id, changed);
                nav::close(&this);
                return Ok(());
            };
            let Changed { bytes, mime, .. } = changed;
            let file = PickedFile::new("anh", mime, ImageData::new(bytes));
            if !chat::send_files(&to, vec![file], Kind::Image, None, false) {
                return Err(ApiError::Missing);
            }
            // Where it shows as it is sent.
            nav::open_room(&to);
            Ok(())
        });
    };
    view()
        .pt(move || safe_area().top)
        .child(
            view()
                .h(px(60.0))
                .flex_row()
                .items_center()
                .px_1()
                .child(tool(icons::X, tr!("Đóng"), leave))
                .child(view().flex_1())
                .child(when(
                    move || editor.changed() && matches!(editor.tool.get(), None | Some(Tool::Draw)),
                    move || tool(icons::ARROW_U_UP_LEFT, tr!("Hoàn tác"), move || editor.undo()),
                ))
                .child(when(
                    move || export::AVAILABLE && idle(),
                    move || tool(icons::DOWNLOAD_SIMPLE, tr!("Lưu ảnh về máy"), save),
                ))
                .child(when(
                    move || may_send.get() && idle(),
                    move || view().px_2().child(ui::pill_button(label, true, send.clone())),
                )),
        )
}

/// The picture in the middle, with what the tool in hand does over it.
fn stage(editor: Editor) -> impl IntoElement {
    let room = signal((0.0_f32, 0.0_f32));
    #[allow(clippy::cast_precision_loss)]
    let sides = computed(move || {
        let (width, height) = room.get();
        editor.shown.with(|shown| {
            shown.as_ref().filter(|_| width > 0.0 && height > 0.0).map(|shown| {
                let (across, down) = (shown.0.width() as f32, shown.0.height() as f32);
                let scale = (width / across).min(height / down);
                ((across * scale).max(1.0), (down * scale).max(1.0))
            })
        })
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .mx(move || px(if editor.tool.get().is_some() { ASIDE } else { ASIDE_IDLE }))
        .items_center()
        .justify_center()
        .on_layout(move |to: &Bounds<Points>| room.set((to.size.width.0, to.size.height.0)))
        .child(when(
            move || sides.with(Option::is_some),
            move || {
                let sides = computed(move || sides.get().unwrap_or((1.0, 1.0)));
                view()
                    .w(move || px(sides.get().0))
                    .h(move || px(sides.get().1))
                    .child(
                        image(move || editor.shown.with(|shown| shown.as_ref().map_or_else(blank, source)))
                            .absolute()
                            .inset_0()
                            .w_full()
                            .h_full(),
                    )
                    .child(surface(editor, sides))
            },
        ))
        .child(when(
            move || editor.whole.with(Option::is_none),
            move || said(move || if editor.broken.get() { tr!("Không đọc được ảnh này.") } else { tr!("Đang mở ảnh…") }),
        ))
}

fn source(picture: &Pixels) -> ImageSrc {
    let picture = &picture.0;
    ImageSrc::rgba(picture.width(), picture.height(), picture.as_raw().clone())
}

fn blank() -> ImageSrc {
    ImageSrc::rgba(1, 1, RgbaImage::new(1, 1).into_raw())
}

/// Takes the finger: it draws, moves the words, or the edges of what is cut out.
fn surface(editor: Editor, sides: Memo<(f32, f32)>) -> impl IntoElement {
    let begun = signal((Part::ALL, None::<Grip>, (0.0_f32, 0.0_f32)));
    // Two fingers on the words, how large those were then and how far turned.
    let pinched = signal(None::<((f32, f32), f32, f32)>);
    let pinch = move |touch: &TouchEvent| {
        let Words { size, turn, .. } = editor.words;
        let fingers = spread(touch).filter(|_| editor.tool.get_untracked() == Some(Tool::Write));
        match (fingers, pinched.get_untracked()) {
            (None, before) => {
                if before.is_some() {
                    pinched.set(None);
                }
            }
            (Some(now), None) => pinched.set(Some((now, size.get_untracked(), turn.get_untracked()))),
            (Some(now), Some((from, was, turned_by))) => batch(|| {
                size.set((was * now.0 / from.0).clamp(SMALLEST, LARGEST));
                turn.set(turned(turned_by + now.1 - from.1));
            }),
        }
    };
    let place = move |touch: &ResponderEvent| {
        let (width, height) = sides.get_untracked();
        (touch.location.x.0 / width, touch.location.y.0 / height)
    };
    let end = move || {
        if let Some(line) = editor.line.get_untracked() {
            batch(|| {
                editor.line.set(None);
                editor.steps.update(|steps| steps.push(Step::Line(line)));
            });
        }
    };
    view()
        .absolute()
        .inset_0()
        .label(move || {
            SharedString::from(match editor.tool.get() {
                None => tr!("Ảnh đang sửa"),
                Some(Tool::Cut) => tr!("Khung cắt"),
                Some(Tool::Draw) => tr!("Vẽ lên ảnh"),
                Some(Tool::Write) => tr!("Chỗ của chữ"),
            })
        })
        .on_touch(pinch)
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(move |touch: &ResponderEvent| {
            let at = place(touch);
            match editor.tool.get_untracked() {
                Some(Tool::Draw) if !editor.busy.get_untracked() => editor.line.set(Some(Line {
                    points: vec![at],
                    width: editor.pen.get_untracked(),
                    ink: editor.ink.get_untracked(),
                })),
                Some(Tool::Cut) => {
                    let (part, (width, height)) = (editor.part.get_untracked(), sides.get_untracked());
                    begun.set((part, edit::grip(part, at, (REACH / width, REACH / height)), (0.0, 0.0)));
                }
                Some(Tool::Write) => begun.set((Part::ALL, None, editor.words.middle.get_untracked())),
                _ => {}
            }
        })
        .on_responder_move(move |touch: &ResponderEvent| {
            let (width, height) = sides.get_untracked();
            let by = (touch.gesture.delta.x.0 / width, touch.gesture.delta.y.0 / height);
            match editor.tool.get_untracked() {
                Some(Tool::Draw) => editor.line.update(|line| {
                    if let Some(line) = line {
                        line.points.push(place(touch));
                    }
                }),
                Some(Tool::Cut) => {
                    if let (part, Some(grip), _) = begun.get_untracked() {
                        editor.part.set(edit::dragged(part, grip, by));
                    }
                }
                Some(Tool::Write) => {
                    let (.., from) = begun.get_untracked();
                    editor.words.middle.set(((from.0 + by.0).clamp(0.0, 1.0), (from.1 + by.1).clamp(0.0, 1.0)));
                }
                None => {}
            }
        })
        .on_responder_release(move |_: &ResponderEvent| end())
        .on_responder_terminate(move |_: &ResponderEvent| end())
        .child(
            canvas(move || {
                let sides = sides.get();
                let lines = lined(editor.lines(), sides);
                match editor.tool.get() {
                    Some(Tool::Cut) => frame(lines, editor.part.get(), sides),
                    Some(Tool::Write) => editor.written(lines, sides),
                    _ => lines,
                }
            })
            .absolute()
            .inset_0()
            .overflow_hidden(),
        )
}

fn lined(lines: Vec<Line>, (width, height): (f32, f32)) -> Painter {
    let mut painter = Painter::new().line_cap(LineCap::Round).line_join(LineJoin::Round);
    for line in lines {
        let mut points = line.points.iter().map(|(x, y)| (x * width, y * height));
        let Some(first) = points.next() else {
            continue;
        };
        painter = painter
            .stroke_color(rgb(line.ink))
            .line_width(line.width * width)
            .begin_path()
            .move_to(first.0, first.1)
            // A tap is a dot.
            .line_to(first.0 + 0.01, first.1);
        for (x, y) in points {
            painter = painter.line_to(x, y);
        }
        painter = painter.stroke();
    }
    painter
}

/// What is cut away is dark, what is kept has a frame and lines at its thirds.
fn frame(painter: Painter, part: Part, (width, height): (f32, f32)) -> Painter {
    let (left, top, right, bottom) = (part.left * width, part.top * height, part.right * width, part.bottom * height);
    let area = |left: f32, top: f32, right: f32, bottom: f32| {
        bounds(point(px(left), px(top)), size(px((right - left).max(0.0)), px((bottom - top).max(0.0))))
    };
    let mut painter = painter.fill_color(rgba(0x0000_00a0));
    for dark in [
        area(0.0, 0.0, width, top),
        area(0.0, bottom, width, height),
        area(0.0, top, left, bottom),
        area(right, top, width, bottom),
    ] {
        painter = painter.begin_path().rect(dark).fill();
    }
    painter = painter.stroke_color(rgba(0xffff_ff80)).line_width(1.0);
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        let (x, y) = (left + (right - left) * third, top + (bottom - top) * third);
        painter = painter.begin_path().move_to(x, top).line_to(x, bottom).move_to(left, y).line_to(right, y).stroke();
    }
    painter = painter.stroke_color(rgb(WHITE)).line_width(2.0).stroke_rect(area(left, top, right, bottom)).line_width(5.0);
    // The corners, thicker: those are taken most.
    let long = 20.0_f32.min((right - left) / 2.0).min((bottom - top) / 2.0);
    for (x, y, across, down) in [(left, top, 1.0, 1.0), (right, top, -1.0, 1.0), (left, bottom, 1.0, -1.0), (right, bottom, -1.0, -1.0)] {
        painter = painter.begin_path().move_to(x + across * long, y).line_to(x, y).line_to(x, y + down * long).stroke();
    }
    painter
}

fn tools(editor: Editor) -> View {
    let one = |source: &'static str, label: &'static str, on_press: Box<dyn Fn()>| {
        button()
            .on_press(on_press)
            .flex_1()
            .items_center()
            .gap_1()
            .py_2()
            .active(|s| s.opacity(0.5))
            .child(ui::icon(source, 26.0).text_color(rgb(WHITE)))
            .child(said(label).text_size(px(13.0)))
    };
    view()
        .flex_row()
        .child(one(icons::CROP, tr!("Cắt"), Box::new(move || editor.take(Tool::Cut))))
        .child(one(icons::ARROW_COUNTER_CLOCKWISE, tr!("Xoay"), Box::new(move || editor.add(Step::Turn))))
        .child(one(icons::FLIP_HORIZONTAL, tr!("Lật"), Box::new(move || editor.add(Step::Mirror))))
        .child(one(icons::SCRIBBLE_LOOP, tr!("Vẽ"), Box::new(move || editor.take(Tool::Draw))))
        .child(one(icons::TEXT_T, tr!("Chữ"), Box::new(move || editor.take(Tool::Write))))
}

/// Gives a tool up, or takes what it did.
fn ends(editor: Editor, label: &'static str, done: impl Fn() + 'static, between: Option<View>) -> View {
    view()
        .flex_row()
        .items_center()
        .child(button().on_press(move || editor.tool.set(None)).p_3().active(|s| s.opacity(0.5)).child(said(tr!("Hủy"))))
        .child(view().flex_1().items_center().child(between))
        .child(ui::pill_button(label, true, done))
}

fn cutting(editor: Editor) -> View {
    view()
        .gap_2()
        .child(said(tr!("Kéo góc hoặc cạnh để chọn phần giữ lại")).text_size(px(13.0)).text_center().opacity(0.7))
        .child(ends(editor, tr!("Cắt ảnh"), move || editor.cut(), None))
}

fn inks(editor: Editor) -> impl IntoElement {
    along().child(view().flex_row().children(INKS.map(|(ink, name)| {
        let name = tr!(name);
        let chosen = computed(move || editor.ink.get() == ink);
        button()
            .on_press(move || editor.ink.set(ink))
            .accessibility_label(move || {
                Some(if chosen.get() { tr!("{name}, đang chọn", name).into() } else { SharedString::from(name) })
            })
            .size(px(44.0))
            .items_center()
            .justify_center()
            .child(
                view()
                    .size(move || px(if chosen.get() { 36.0 } else { 28.0 }))
                    .rounded(px(18.0))
                    .border(px(if ink == BLACK { 2.0 } else { 3.0 }))
                    .border_color(move || rgb(if chosen.get() || ink == BLACK { WHITE } else { ink }))
                    .bg(rgb(ink)),
            )
            .into_element()
    })))
}

/// A row that may be longer than the screen is wide.
fn along() -> Scroll {
    scroll().horizontal().flex_grow(0.0).scrollbar(false).keyboard_taps(KeyboardTaps::Handled)
}

/// The typefaces, each written in itself.
fn faces(editor: Editor) -> impl IntoElement {
    let face = editor.words.face;
    along().child(view().flex_row().gap_2().children((0..FACES.len()).map(move |at| {
        let name = FACES[at].family;
        let chosen = computed(move || face.get() == at);
        button()
            .on_press(move || face.set(at))
            .accessibility_label(move || {
                Some(if chosen.get() { tr!("Phông {name}, đang chọn", name) } else { tr!("Phông {name}", name) }.into())
            })
            .h(px(40.0))
            .px(px(14.0))
            .rounded(px(20.0))
            .justify_center()
            .bg(move || rgb(if chosen.get() { WHITE } else { DARK }))
            .active(|s| s.opacity(0.6))
            .child(
                text(name)
                    // Again, once the font is there.
                    .font_family(move || if fonts::count() > at { name } else { FACES[0].family })
                    .text_size(px(17.0))
                    .number_of_lines(1)
                    .text_color(move || rgb(if chosen.get() { BLACK } else { WHITE })),
            )
            .into_element()
    })))
}

fn drawing(editor: Editor) -> View {
    let pens = PENS.map(|(pen, name)| {
        let name = tr!(name);
        let chosen = computed(move || editor.pen.get().to_bits() == pen.to_bits());
        button()
            .on_press(move || editor.pen.set(pen))
            .accessibility_label(move || {
                Some(if chosen.get() { tr!("{name}, đang chọn", name).into() } else { SharedString::from(name) })
            })
            .size(px(44.0))
            .rounded(px(22.0))
            .items_center()
            .justify_center()
            .bg(move || rgb(if chosen.get() { DARK } else { BLACK }))
            .child(view().size(px(pen * 600.0)).rounded(px(pen * 300.0)).bg(rgb(WHITE)))
            .into_element()
    });
    view().gap_2().child(inks(editor)).child(
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .children(pens)
            .child(view().flex_1())
            .child(ui::pill_button(tr!("Xong"), true, move || editor.tool.set(None))),
    )
}

fn writing(editor: Editor) -> View {
    let sized = move |by: f32| editor.words.size.update(|size| *size = (*size * by).clamp(SMALLEST, LARGEST));
    view()
        .gap_2()
        .child(faces(editor))
        .child(inks(editor))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    ui::field(tr!("Viết chữ, rồi kéo tới chỗ muốn đặt"), editor.words.text)
                        .multiline(true)
                        .max_length(LONGEST_WORDS)
                        .auto_focus(true)
                        .flex_1(),
                )
                .child(round(icons::MINUS, tr!("Chữ nhỏ hơn"), (WHITE, DARK), move || sized(1.0 / 1.2)))
                .child(round(icons::PLUS, tr!("Chữ lớn hơn"), (WHITE, DARK), move || sized(1.2))),
        )
        .child(ends(editor, tr!("Xong"), move || editor.write(), Some(looks(editor))))
}

/// How the words look; a press takes the next way.
fn looks(editor: Editor) -> View {
    let look = editor.words.look;
    view().child(
        button()
            .on_press(move || look.update(|look| *look = look.next()))
            .accessibility_label(move || Some(tr!("Kiểu chữ: {0}", look.get().name()).into()))
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(40.0))
            .px(px(14.0))
            .rounded(px(20.0))
            .bg(rgb(DARK))
            .active(|s| s.opacity(0.6))
            .child(ui::icon(icons::TEXT_T, 18.0).text_color(rgb(WHITE)))
            .child(said(move || look.get().name())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_broken_into_lines() {
        #[allow(clippy::cast_precision_loss)]
        let lines = |words: &str| wrapped(words, 8.0, |line| line.chars().count() as f32);
        assert_eq!(lines("một hai ba bốn"), ["một hai", "ba bốn"]);
        assert_eq!(lines("một\n\nhai\n"), ["một", "", "hai"]);
        assert_eq!(lines("nghiêngngả"), ["nghiêngn", "gả"]);
    }

    #[test]
    fn an_outline_is_seen_with_each_ink() {
        let on = |name: &str| against(INKS.iter().find(|(_, of)| *of == name).unwrap().0);
        assert_eq!([on("Trắng"), on("Vàng"), on("Đen"), on("Đỏ"), on("Nâu")], [BLACK, BLACK, WHITE, WHITE, WHITE]);
    }

    #[test]
    fn words_that_are_nearly_straight_are_straight() {
        use std::f32::consts::PI;
        assert_eq!([turned(0.05), turned(-0.05), turned(0.5)], [0.0, 0.0, 0.5]);
        assert!((turned(PI + 0.5) - (0.5 - PI)).abs() < 1e-4);
    }
}
