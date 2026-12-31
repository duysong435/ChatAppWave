//! Changing a picture: cut, turned, drawn and written on. What comes of it is sent
//! as a new message or saved on the device; the picture itself stays as it is.

use std::sync::Arc;

use image::RgbaImage;
use nsh_base::button;
use nsh_core::{
    canvas::{CanvasTextAlign, CanvasTextBaseline, LineCap, LineJoin, render::RenderOptions},
    color::rgba,
    element::{ImageSrc, NavPage},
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
    chat, export, icons,
    media::{
        self, File,
        edit::{self, Grip, Line, Part, Pixels, Step},
    },
    nav,
    stickers::make,
    supabase::{
        ApiError,
        db::{Attachment, Kind},
    },
    ui,
};

/// What one draws and writes with.
const INKS: [(u32, &str); 7] = [
    (0x00ff_ffff, "Trắng"),
    (0x0000_0000, "Đen"),
    (0x00ff_3b30, "Đỏ"),
    (0x00ff_cc00, "Vàng"),
    (0x0034_c759, "Xanh lá"),
    (0x000a_84ff, "Xanh dương"),
    (0x00bf_5af2, "Tím"),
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
const LINE_HEIGHT: f32 = 1.25;
const LONGEST_WORDS: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Cut,
    Draw,
    Write,
}

/// Words that are not on the picture yet.
#[derive(Clone, Copy)]
struct Words {
    text: Signal<String>,
    size: Signal<f32>,
    /// Their middle, in parts of the picture's sides.
    middle: Signal<(f32, f32)>,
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
            words: Words { text: signal(String::new()), size: signal(0.09), middle: signal((0.5, 0.5)) },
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
                    None => self.notice.set(Some("Máy này không viết được chữ lên ảnh.")),
                }
            });
        });
    }

    /// The words over `painter`, as they are on a picture with these sides.
    fn written(self, painter: Painter, sides: (f32, f32)) -> Painter {
        let height = self.words.size.get() * sides.0;
        let font = format!("700 {height}px Be Vietnam Pro");
        let lines = self.words.text.with(|text| wrapped(text, sides.0 * 0.92, |line| measure_text(&font, line).0));
        let middle = self.words.middle.get();
        #[allow(clippy::cast_precision_loss)]
        let first = middle.1 * sides.1 - (lines.len() as f32 - 1.0) / 2.0 * height * LINE_HEIGHT;
        let mut painter = painter
            .font(&font)
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_color(rgb(self.ink.get()))
            // Read on what has the color of the words as well.
            .shadow(rgba(0x0000_0088), px(height * 0.12), point(px(0.0), px(height * 0.03)));
        for (at, line) in (0_u16..).zip(&lines) {
            painter = painter.fill_text(line, middle.0 * sides.0, first + f32::from(at) * height * LINE_HEIGHT);
        }
        painter
    }

    /// The picture after every step, as a file.
    async fn result(self) -> Option<(Vec<u8>, &'static str)> {
        let (whole, steps) = (self.whole.get_untracked()?, self.steps.get_untracked());
        make::away(move || edit::file(&edit::changed(&whole.0, &steps))).await.flatten()
    }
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

/// `to`: the conversation it can be sent to.
pub(crate) fn edit_picture(attachment: Attachment, to: Option<String>) -> NavPage {
    let editor = Editor::new();
    editor.open(&attachment);
    let leave = move || {
        if editor.tool.get_untracked().is_some() {
            editor.tool.set(None);
        } else if editor.steps.with_untracked(Vec::is_empty) {
            nav::pop();
        } else {
            spawn(async {
                if ui::confirm("Bỏ các chỉnh sửa? Ảnh gốc vẫn còn trong cuộc trò chuyện hoặc bài đăng.", "Bỏ").await {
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
            .child(top(editor, to, leave))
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

fn top(editor: Editor, to: Option<String>, leave: impl Fn() + Copy + 'static) -> impl IntoElement {
    let idle = move || editor.tool.get().is_none() && editor.changed();
    let to = to.map(SharedString::from);
    let may_send = {
        let to = to.clone();
        computed(move || to.as_ref().is_some_and(|to| room::can_write(to)))
    };
    let save = move || {
        ui::attempt(editor.working, editor.notice, async move {
            let (bytes, _) = editor.result().await.ok_or(ApiError::Unexpected)?;
            let saved = export::picture(bytes).await;
            let _ = editor.notice.try_set(Some(if saved { SAVED } else { NOT_SAVED }));
            Ok(())
        });
    };
    let send = move || {
        let Some(to) = to.clone() else {
            return;
        };
        ui::attempt(editor.working, editor.notice, async move {
            let (bytes, mime) = editor.result().await.ok_or(ApiError::Unexpected)?;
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
                .child(tool(icons::X, "Đóng", leave))
                .child(view().flex_1())
                .child(when(
                    move || editor.changed() && matches!(editor.tool.get(), None | Some(Tool::Draw)),
                    move || tool(icons::ARROW_U_UP_LEFT, "Hoàn tác", move || editor.undo()),
                ))
                .child(when(
                    move || export::AVAILABLE && idle(),
                    move || tool(icons::DOWNLOAD_SIMPLE, "Lưu ảnh về máy", save),
                ))
                .child(when(
                    move || may_send.get() && idle(),
                    move || view().px_2().child(ui::pill_button("Gửi", true, send.clone())),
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
            move || said(move || if editor.broken.get() { "Không đọc được ảnh này." } else { "Đang mở ảnh…" }),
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
                None => "Ảnh đang sửa",
                Some(Tool::Cut) => "Khung cắt",
                Some(Tool::Draw) => "Vẽ lên ảnh",
                Some(Tool::Write) => "Chỗ của chữ",
            })
        })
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
        .child(one(icons::CROP, "Cắt", Box::new(move || editor.take(Tool::Cut))))
        .child(one(icons::ARROW_COUNTER_CLOCKWISE, "Xoay", Box::new(move || editor.add(Step::Turn))))
        .child(one(icons::FLIP_HORIZONTAL, "Lật", Box::new(move || editor.add(Step::Mirror))))
        .child(one(icons::SCRIBBLE_LOOP, "Vẽ", Box::new(move || editor.take(Tool::Draw))))
        .child(one(icons::TEXT_T, "Chữ", Box::new(move || editor.take(Tool::Write))))
}

/// Gives a tool up, or takes what it did.
fn ends(editor: Editor, label: &'static str, done: impl Fn() + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .child(button().on_press(move || editor.tool.set(None)).p_3().active(|s| s.opacity(0.5)).child(said("Hủy")))
        .child(view().flex_1())
        .child(ui::pill_button(label, true, done))
}

fn cutting(editor: Editor) -> View {
    view()
        .gap_2()
        .child(said("Kéo góc hoặc cạnh để chọn phần giữ lại").text_size(px(13.0)).text_center().opacity(0.7))
        .child(ends(editor, "Cắt ảnh", move || editor.cut()))
}

fn inks(editor: Editor) -> View {
    view().flex_row().justify_between().children(INKS.map(|(ink, name)| {
        let chosen = computed(move || editor.ink.get() == ink);
        button()
            .on_press(move || editor.ink.set(ink))
            .accessibility_label(move || {
                Some(if chosen.get() { format!("{name}, đang chọn").into() } else { SharedString::from(name) })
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
    }))
}

fn drawing(editor: Editor) -> View {
    let pens = PENS.map(|(pen, name)| {
        let chosen = computed(move || editor.pen.get().to_bits() == pen.to_bits());
        button()
            .on_press(move || editor.pen.set(pen))
            .accessibility_label(move || {
                Some(if chosen.get() { format!("{name}, đang chọn").into() } else { SharedString::from(name) })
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
            .child(ui::pill_button("Xong", true, move || editor.tool.set(None))),
    )
}

fn writing(editor: Editor) -> View {
    let sized = move |by: f32| editor.words.size.update(|size| *size = (*size * by).clamp(SMALLEST, LARGEST));
    view()
        .gap_2()
        .child(inks(editor))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    ui::field("Viết chữ, rồi kéo tới chỗ muốn đặt", editor.words.text)
                        .multiline(true)
                        .max_length(LONGEST_WORDS)
                        .auto_focus(true)
                        .flex_1(),
                )
                .child(round(icons::MINUS, "Chữ nhỏ hơn", (WHITE, DARK), move || sized(1.0 / 1.2)))
                .child(round(icons::PLUS, "Chữ lớn hơn", (WHITE, DARK), move || sized(1.2))),
        )
        .child(ends(editor, "Xong", move || editor.write()))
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
}
