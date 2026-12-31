//! Changing a picture: what the user did, step by step, so that the last one can
//! be taken back. Every step is on the picture as those before it left it, and
//! its places are parts of that one's sides, from 0 to 1.

use std::{io::Cursor, sync::Arc};

use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Pixel, Rgba, RgbaImage,
    codecs::jpeg::JpegEncoder, imageops,
};

use nsh_core::prelude::global;

use crate::stickers::make;

/// The longer side of a picture that is changed, in pixels.
const LONGEST: u32 = 2048;
const QUALITY: u8 = 90;
/// From here on a pixel hides what is behind it: laying colors over each other
/// rounds a little off.
const SOLID: u8 = 250;
/// The least of a side that is left when a part is cut out.
const LEAST: f32 = 0.08;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// A quarter to the left.
    Turn,
    /// Left and right change places.
    Mirror,
    Cut(Part),
    Line(Line),
    /// Words, on a transparent picture as large as this one.
    Words(Pixels),
}

/// A picture; the same one is equal, without a look at its pixels.
#[derive(Clone, Debug)]
pub(crate) struct Pixels(pub(crate) Arc<RgbaImage>);

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Part {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl Part {
    pub(crate) const ALL: Self = Self { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 };
}

/// What of a [`Part`] the finger took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    /// All of it.
    Middle,
    /// Edges: before 0 the left or the top one, after 0 the right or the bottom
    /// one, 0 neither.
    Edges(i8, i8),
}

/// What a finger at `at` takes, reaching `reach` to each side.
pub(crate) fn grip(part: Part, at: (f32, f32), reach: (f32, f32)) -> Option<Grip> {
    let side = |at: f32, start: f32, end: f32, reach: f32| {
        let (to_start, to_end) = ((at - start).abs(), (at - end).abs());
        match to_start.min(to_end) <= reach {
            true if to_start < to_end => -1,
            true => 1,
            false => 0,
        }
    };
    let within = |at: f32, start: f32, end: f32, reach: f32| (start - reach..=end + reach).contains(&at);
    if !within(at.0, part.left, part.right, reach.0) || !within(at.1, part.top, part.bottom, reach.1) {
        return None;
    }
    Some(match (side(at.0, part.left, part.right, reach.0), side(at.1, part.top, part.bottom, reach.1)) {
        (0, 0) => Grip::Middle,
        (across, down) => Grip::Edges(across, down),
    })
}

/// The part once what was taken moved `by`; it stays within the picture.
pub(crate) fn dragged(part: Part, grip: Grip, by: (f32, f32)) -> Part {
    let pull = |start: f32, end: f32, side: i8, by: f32| match side {
        0 => (start, end),
        ..0 => ((start + by).clamp(0.0, end - LEAST), end),
        _ => (start, (end + by).clamp(start + LEAST, 1.0)),
    };
    let ((left, right), (top, bottom)) = match grip {
        Grip::Middle => {
            let (x, y) = (by.0.clamp(-part.left, 1.0 - part.right), by.1.clamp(-part.top, 1.0 - part.bottom));
            ((part.left + x, part.right + x), (part.top + y, part.bottom + y))
        }
        Grip::Edges(across, down) => {
            (pull(part.left, part.right, across, by.0), pull(part.top, part.bottom, down, by.1))
        }
    };
    Part { left, top, right, bottom }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub(crate) points: Vec<(f32, f32)>,
    /// As a part of the picture's width.
    pub(crate) width: f32,
    /// 0xRRGGBB.
    pub(crate) ink: u32,
}

/// The picture in `bytes`, upright.
pub(crate) fn read(bytes: &[u8]) -> Option<RgbaImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    let picture = picture.into_rgba8();
    (picture.width() > 0 && picture.height() > 0).then(|| make::smaller(&picture, LONGEST))
}

/// `picture` after these steps.
pub(crate) fn changed(picture: &RgbaImage, steps: &[Step]) -> RgbaImage {
    steps.iter().fold(picture.clone(), |mut picture, step| match step {
        Step::Turn => imageops::rotate270(&picture),
        Step::Mirror => imageops::flip_horizontal(&picture),
        Step::Cut(part) => cut(&picture, *part),
        Step::Line(line) => {
            draw(&mut picture, line);
            picture
        }
        Step::Words(words) => {
            let (width, height) = picture.dimensions();
            if words.0.dimensions() == (width, height) {
                imageops::overlay(&mut picture, &*words.0, 0, 0);
            } else {
                let words = imageops::resize(&*words.0, width, height, imageops::FilterType::Triangle);
                imageops::overlay(&mut picture, &words, 0, 0);
            }
            picture
        }
    })
}

fn cut(picture: &RgbaImage, part: Part) -> RgbaImage {
    let span = |start: f32, end: f32, side: u32| {
        let at = |part: f32| (part * side as f32).round() as u32;
        let start = at(start).min(side - 1);
        (start, at(end).clamp(start + 1, side) - start)
    };
    let (left, width) = span(part.left, part.right, picture.width());
    let (top, height) = span(part.top, part.bottom, picture.height());
    imageops::crop_imm(picture, left, top, width, height).to_image()
}

/// Draws a line with round ends, smooth at its edges.
fn draw(picture: &mut RgbaImage, line: &Line) {
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let points: Vec<_> = line.points.iter().map(|(x, y)| (x * width, y * height)).collect();
    let half = (line.width * width / 2.0).max(0.5);
    let reach = half + 1.0;
    let span = |values: &mut dyn Iterator<Item = f32>, side: f32| {
        let (low, high) = values.fold((f32::MAX, f32::MIN), |(low, high), at| (low.min(at), high.max(at)));
        ((low - reach).clamp(0.0, side) as u32, (high + reach).ceil().clamp(0.0, side) as u32)
    };
    let (left, right) = span(&mut points.iter().map(|at| at.0), width);
    let (top, bottom) = span(&mut points.iter().map(|at| at.1), height);
    if left >= right || top >= bottom {
        return;
    }
    // How much of each pixel the line covers, all of its pieces together: where
    // two of them meet it is not drawn twice.
    let across = right - left;
    let mut covered = vec![0.0_f32; (across * (bottom - top)) as usize];
    let ends = points.iter().skip(1).chain(points.last());
    for (&from, &to) in points.iter().zip(ends) {
        let (x0, x1) = span(&mut [from.0, to.0].into_iter(), width);
        let (y0, y1) = span(&mut [from.1, to.1].into_iter(), height);
        for y in y0..y1 {
            for x in x0..x1 {
                let far = distance((x as f32 + 0.5, y as f32 + 0.5), from, to);
                let at = &mut covered[((y - top) * across + (x - left)) as usize];
                *at = at.max((half + 0.5 - far).clamp(0.0, 1.0));
            }
        }
    }
    let [_, red, green, blue] = line.ink.to_be_bytes();
    for (at, covered) in (0_u32..).zip(covered).filter(|(_, covered)| *covered > 0.0) {
        let ink = Rgba([red, green, blue, (covered * 255.0).round() as u8]);
        picture.get_pixel_mut(left + at % across, top + at / across).blend(&ink);
    }
}

/// From a point to the nearest one between two others.
fn distance(at: (f32, f32), from: (f32, f32), to: (f32, f32)) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 { ((at.0 - from.0) * dx + (at.1 - from.1) * dy) / length } else { 0.0 };
    let along = along.clamp(0.0, 1.0);
    (at.0 - from.0 - along * dx).hypot(at.1 - from.1 - along * dy)
}

/// The picture as a file, and its type: a JPEG, or a PNG if one sees through it.
pub(crate) fn file(picture: &RgbaImage) -> Option<(Vec<u8>, &'static str)> {
    if picture.pixels().any(|pixel| pixel.0[3] < SOLID) {
        return Some((make::png(picture)?, "image/png"));
    }
    let solid: Vec<u8> = picture.pixels().flat_map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]).collect();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, QUALITY)
        .write_image(&solid, picture.width(), picture.height(), ExtendedColorType::Rgb8)
        .ok()?;
    Some((bytes, "image/jpeg"))
}

/// A changed picture, for the page that had it changed.
#[derive(Clone)]
pub(crate) struct Changed {
    pub(crate) bytes: Vec<u8>,
    pub(crate) mime: &'static str,
    /// In pixels.
    pub(crate) sides: (u32, u32),
}

/// With the id of the picture it was.
#[derive(Clone, Default)]
struct Waiting(Option<(String, Changed)>);

pub(crate) fn hand_back(id: &str, changed: Changed) {
    global::<Waiting>().set(Waiting(Some((id.to_owned(), changed))));
}

/// What became of the picture with this id, once (tracked).
pub(crate) fn take_back(id: &str) -> Option<Changed> {
    let (of, changed) = global::<Waiting>().get().0?;
    (of == id).then(|| {
        reset();
        changed
    })
}

pub(super) fn reset() {
    global::<Waiting>().set(Waiting::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const WHITE: Rgba<u8> = Rgba([255; 4]);

    /// White, with one red pixel at the top left.
    fn marked() -> RgbaImage {
        let mut picture = RgbaImage::from_pixel(40, 20, WHITE);
        picture.put_pixel(0, 0, RED);
        picture
    }

    #[test]
    fn a_picture_is_turned_and_mirrored() {
        let turned = changed(&marked(), &[Step::Turn]);
        assert_eq!((turned.dimensions(), turned.get_pixel(0, 39)), ((20, 40), &RED));
        let around = changed(&marked(), &[Step::Turn, Step::Turn, Step::Turn, Step::Turn]);
        assert_eq!(around, marked());
        assert_eq!(changed(&marked(), &[Step::Mirror]).get_pixel(39, 0), &RED);
    }

    #[test]
    fn a_part_is_cut_out() {
        let half = Part { right: 0.5, ..Part::ALL };
        let left = changed(&marked(), &[Step::Cut(half)]);
        assert_eq!((left.dimensions(), left.get_pixel(0, 0)), ((20, 20), &RED));
        // On what the first one left.
        assert_eq!(changed(&marked(), &[Step::Cut(half), Step::Cut(half)]).dimensions(), (10, 20));
    }

    #[test]
    fn a_line_is_as_wide_as_asked() {
        let line = Line { points: vec![(0.25, 0.5), (0.75, 0.5)], width: 0.1, ink: 0x00ff_0000 };
        let drawn = changed(&RgbaImage::from_pixel(40, 20, WHITE), &[Step::Line(line)]);
        for (x, y, of) in [(20, 10, RED), (20, 9, RED), (20, 13, WHITE), (2, 10, WHITE), (37, 10, WHITE)] {
            assert_eq!(drawn.get_pixel(x, y), &of, "{x}, {y}");
        }
        // A tap leaves a dot, and one off the picture nothing.
        let dot = |at| Step::Line(Line { points: vec![at], width: 0.1, ink: 0x00ff_0000 });
        assert_eq!(changed(&marked(), &[dot((0.5, 0.5))]).get_pixel(20, 10), &RED);
        assert_eq!(changed(&marked(), &[dot((5.0, 5.0))]), marked());
    }

    #[test]
    fn words_cover_the_picture() {
        let mut words = RgbaImage::new(40, 20);
        words.put_pixel(5, 5, RED);
        let changed = changed(&marked(), &[Step::Words(Pixels(Arc::new(words)))]);
        assert_eq!((changed.get_pixel(5, 5), changed.get_pixel(6, 6)), (&RED, &WHITE));
    }

    #[test]
    fn a_part_is_dragged_by_its_edges_or_whole() {
        let part = Part { left: 0.2, top: 0.2, right: 0.6, bottom: 0.6 };
        let reach = (0.05, 0.05);
        assert_eq!(grip(part, (0.21, 0.19), reach), Some(Grip::Edges(-1, -1)));
        assert_eq!(grip(part, (0.6, 0.4), reach), Some(Grip::Edges(1, 0)));
        assert_eq!(grip(part, (0.4, 0.4), reach), Some(Grip::Middle));
        assert_eq!(grip(part, (0.9, 0.4), reach), None);
        let near = |part: Part, to: [f32; 4]| {
            let is = [part.left, part.top, part.right, part.bottom];
            assert!(is.iter().zip(to).all(|(is, to)| (is - to).abs() < 1e-4), "{is:?} {to:?}");
        };
        near(dragged(part, Grip::Edges(1, 0), (0.9, 0.9)), [0.2, 0.2, 1.0, 0.6]);
        near(dragged(part, Grip::Edges(-1, 1), (0.9, -0.9)), [0.6 - LEAST, 0.2, 0.6, 0.2 + LEAST]);
        near(dragged(part, Grip::Middle, (0.9, -0.9)), [0.6, 0.0, 1.0, 0.4]);
    }

    #[test]
    fn a_picture_one_sees_through_stays_so() {
        assert_eq!(file(&marked()).unwrap().1, "image/jpeg");
        // Smooth edges on a solid picture leave it solid.
        let words = RgbaImage::from_fn(40, 20, |x, y| Rgba([9, 9, 9, (x * 6 + y) as u8]));
        let words = Step::Words(Pixels(Arc::new(words)));
        assert_eq!(file(&changed(&marked(), &[words.clone(), words])).unwrap().1, "image/jpeg");
        let (bytes, mime) = file(&RgbaImage::new(4, 4)).unwrap();
        assert_eq!((mime, read(&bytes)), ("image/png", Some(RgbaImage::new(4, 4))));
        assert_eq!(read(b"no picture"), None);
    }
}
