//! Makes a sticker of a picture: cut to a shape, with a white edge, on a
//! transparent square.

use image::{
    ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
    imageops,
};

/// The side of a sticker, in pixels.
pub(crate) const SIZE: u32 = 448;
/// The side of what shows while one is made.
pub(crate) const PREVIEW: u32 = 400;
/// How much closer a part of the picture can be taken.
pub(crate) const MAX_ZOOM: f32 = 4.0;
/// The white edge, as a part of the side.
const EDGE: f32 = 0.035;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Square,
    Circle,
    Heart,
    /// All of the picture, with what is transparent in it.
    Whole,
}

/// What becomes of a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cut {
    pub(crate) shape: Shape,
    /// 1: as much of the picture as there is room for.
    pub(crate) zoom: f32,
    /// The middle of the sticker in the picture, each from 0 to 1.
    pub(crate) middle: (f32, f32),
    pub(crate) edge: bool,
}

impl Default for Cut {
    fn default() -> Self {
        Self { shape: Shape::Square, zoom: 1.0, middle: (0.5, 0.5), edge: true }
    }
}

impl Cut {
    /// The sides of what is taken, as parts of the picture's.
    fn taken(&self, (width, height): (u32, u32)) -> (f32, f32) {
        let (width, height) = (width as f32, height as f32);
        let side = width.min(height) / self.zoom.clamp(1.0, MAX_ZOOM);
        (side / width, side / height)
    }

    /// Closer or further, and moved by a part of the sticker's side; what is
    /// taken stays within the picture.
    pub(crate) fn moved(self, of: (u32, u32), zoom: f32, by: (f32, f32)) -> Self {
        let cut = Self { zoom: zoom.clamp(1.0, MAX_ZOOM), ..self };
        let taken = cut.taken(of);
        let within = |middle: f32, by: f32, taken: f32| {
            let half = (taken / 2.0).min(0.5);
            (middle - by * taken).clamp(half, 1.0 - half)
        };
        let middle = (within(self.middle.0, by.0, taken.0), within(self.middle.1, by.1, taken.1));
        Self { middle, ..cut }
    }
}

/// The picture in `bytes`, no larger than `most` on a side.
pub(crate) fn read(bytes: &[u8], most: u32) -> Option<RgbaImage> {
    let picture = image::load_from_memory(bytes).ok()?.into_rgba8();
    (picture.width() > 0 && picture.height() > 0).then(|| smaller(&picture, most))
}

pub(crate) fn smaller(picture: &RgbaImage, most: u32) -> RgbaImage {
    let part = most as f32 / picture.width().max(picture.height()) as f32;
    if part >= 1.0 {
        return picture.clone();
    }
    let scaled = |length: u32| ((length as f32 * part).round() as u32).max(1);
    imageops::thumbnail(picture, scaled(picture.width()), scaled(picture.height()))
}

/// Does what takes long on another thread; `None` when it broke.
pub(crate) async fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, answer) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.try_send(work());
    });
    answer.recv().await.ok()
}

/// The sticker, `size` pixels a side.
pub(crate) fn cut(picture: &RgbaImage, cut: &Cut, size: u32) -> RgbaImage {
    if cut.shape == Shape::Whole {
        return whole(picture, cut.edge, size);
    }
    let side = size as f32;
    let (taken_x, taken_y) = cut.taken(picture.dimensions());
    // Pixels of the picture for one of the sticker.
    let step = taken_x * picture.width() as f32 / side;
    // Made smaller first: taking one pixel of many leaves jagged lines.
    let smaller = (step > 1.0).then(|| {
        let scaled = |length: u32| ((length as f32 / step).round() as u32).max(1);
        imageops::resize(picture, scaled(picture.width()), scaled(picture.height()), imageops::FilterType::Triangle)
    });
    let from = smaller.as_ref().unwrap_or(picture);
    let edge = if cut.edge { side * EDGE } else { 0.0 };
    RgbaImage::from_fn(size, size, |x, y| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let out = outside(cut.shape, x, y, side);
        let shown = (0.5 - out).clamp(0.0, 1.0);
        if shown <= 0.0 {
            return Rgba([0; 4]);
        }
        let at = (cut.middle.0 + (x / side - 0.5) * taken_x, cut.middle.1 + (y / side - 0.5) * taken_y);
        let mut color = pixel(from, at);
        if cut.edge {
            let inner = (0.5 - out - edge).clamp(0.0, 1.0);
            color = over_white(color, inner);
        }
        color.0[3] = (f32::from(color.0[3]) * shown).round() as u8;
        color
    })
}

/// How far outside of a shape a point is, in pixels; less than 0 inside.
fn outside(shape: Shape, x: f32, y: f32, side: f32) -> f32 {
    let half = side / 2.0;
    // Room for the smooth edge.
    let reach = half - 1.0;
    let (x, y) = ((x - half).abs(), y - half);
    match shape {
        Shape::Circle => x.hypot(y) - reach,
        Shape::Square | Shape::Whole => {
            let round = side * 0.2;
            let (x, y) = (x - reach + round, y.abs() - reach + round);
            x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round
        }
        Shape::Heart => {
            // Two half circles over a square on its corner, whose tip is at 0, 0.
            let round = std::f32::consts::SQRT_2 / 4.0;
            let unit = reach / (0.25 + round);
            let (x, y) = (x / unit, (0.75 + round) / 2.0 - y / unit);
            let out = if x + y > 1.0 {
                (x - 0.25).hypot(y - 0.75) - round
            } else {
                let along = 0.5 * (x + y).max(0.0);
                x.hypot(y - 1.0).min((x - along).hypot(y - along)) * (x - y).signum()
            };
            out * unit
        }
    }
}

/// The color at a point of the picture, each from 0 to 1, between its pixels.
fn pixel(picture: &RgbaImage, (x, y): (f32, f32)) -> Rgba<u8> {
    imageops::sample_bilinear(picture, x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)).unwrap_or(Rgba([0; 4]))
}

/// `color` as far as it is `shown`, on white.
fn over_white(color: Rgba<u8>, shown: f32) -> Rgba<u8> {
    let part = f32::from(color.0[3]) / 255.0 * shown;
    let mixed = |channel: u8| (f32::from(channel) * part + 255.0 * (1.0 - part)).round() as u8;
    Rgba([mixed(color.0[0]), mixed(color.0[1]), mixed(color.0[2]), 255])
}

/// The picture without the empty room around it, and its edge along what shows.
fn whole(picture: &RgbaImage, edged: bool, size: u32) -> RgbaImage {
    let edge = if edged { size as f32 * EDGE } else { 0.0 };
    let shown = bounds(picture);
    let picture = imageops::crop_imm(picture, shown.0, shown.1, shown.2, shown.3).to_image();
    let room = size as f32 - 2.0 * edge.ceil() - 2.0;
    let scale = room / picture.width().max(picture.height()) as f32;
    let scaled = |length: u32| ((length as f32 * scale).round() as u32).clamp(1, size);
    let picture =
        imageops::resize(&picture, scaled(picture.width()), scaled(picture.height()), imageops::FilterType::Triangle);
    let mut sticker = RgbaImage::new(size, size);
    let at = |length: u32| i64::from((size - length) / 2);
    imageops::replace(&mut sticker, &picture, at(picture.width()), at(picture.height()));
    if edged {
        let far = distances(&sticker);
        for (pixel, far) in sticker.pixels_mut().zip(far) {
            let shown = (edge + 0.5 - far).clamp(0.0, 1.0);
            if shown > 0.0 {
                *pixel = over_white(*pixel, 1.0);
                pixel.0[3] = (shown * 255.0).round() as u8;
            }
        }
    }
    sticker
}

/// Where a pixel is seen: left, top, width, height. All of it when none is.
fn bounds(picture: &RgbaImage) -> (u32, u32, u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, _) in picture.enumerate_pixels().filter(|(.., pixel)| pixel.0[3] > 16) {
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x), bottom.max(y));
    }
    if left > right { (0, 0, picture.width(), picture.height()) } else { (left, top, right - left + 1, bottom - top + 1) }
}

/// How far each pixel is from one that is seen: about, in two passes.
fn distances(picture: &RgbaImage) -> Vec<f32> {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let mut far: Vec<f32> = picture.pixels().map(|p| if p.0[3] < 128 { 1e6 } else { 0.0 }).collect();
    let diagonal = std::f32::consts::SQRT_2;
    let mut pass = |order: &mut dyn Iterator<Item = usize>, sign: isize| {
        for index in order {
            let (x, y) = ((index % width) as isize, (index / width) as isize);
            for (dx, dy, step) in [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, diagonal), (1, -1, diagonal)] {
                let (x, y) = (x + dx * sign, y + dy * sign);
                if (0..width as isize).contains(&x) && (0..height as isize).contains(&y) {
                    far[index] = far[index].min(far[y as usize * width + x as usize] + step);
                }
            }
        }
    };
    pass(&mut (0..width * height), 1);
    pass(&mut (0..width * height).rev(), -1);
    far
}

pub(crate) fn png(sticker: &RgbaImage) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, FilterType::Adaptive)
        .write_image(sticker.as_raw(), sticker.width(), sticker.height(), ExtendedColorType::Rgba8)
        .ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);
    const WHITE: Rgba<u8> = Rgba([255; 4]);
    const SIDE: u32 = 100;

    fn at(sticker: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
        sticker.get_pixel(x, y).0
    }

    #[test]
    fn a_shape_is_cut_out_with_a_white_edge() {
        let picture = RgbaImage::from_pixel(300, 200, RED);
        for shape in [Shape::Square, Shape::Circle, Shape::Heart] {
            let edged = cut(&picture, &Cut { shape, ..Cut::default() }, SIDE);
            assert_eq!(at(&edged, 50, 50), RED.0, "{shape:?}");
            assert_eq!(at(&edged, 0, 0)[3], 0, "{shape:?}");
            // Sharp from the left at its widest: clear, white, then the picture.
            let row = if shape == Shape::Heart { 30 } else { 50 };
            assert_eq!(at(&edged, 3, row), WHITE.0, "{shape:?}");
            let plain = cut(&picture, &Cut { shape, edge: false, ..Cut::default() }, SIDE);
            assert_eq!(at(&plain, 3, row), RED.0, "{shape:?}");
        }
        // The tip of the heart is down, between its halves nothing shows.
        let heart = cut(&picture, &Cut { shape: Shape::Heart, edge: false, ..Cut::default() }, SIDE);
        assert_eq!((at(&heart, 50, 90)[3], at(&heart, 50, 8)[3], at(&heart, 5, 90)[3]), (255, 0, 0));
    }

    #[test]
    fn a_part_is_taken_and_stays_in_the_picture() {
        // Red on the left half, transparent on the right.
        let picture = RgbaImage::from_fn(200, 100, |x, _| if x < 100 { RED } else { Rgba([0; 4]) });
        let of = picture.dimensions();
        let start = Cut { shape: Shape::Square, edge: false, ..Cut::default() };
        let left = start.moved(of, 1.0, (5.0, 5.0));
        assert_eq!(left.middle, (0.25, 0.5));
        assert_eq!(at(&cut(&picture, &left, SIDE), 90, 50), RED.0);
        let right = start.moved(of, 1.0, (-5.0, 0.0));
        assert_eq!(at(&cut(&picture, &right, SIDE), 10, 50)[3], 0);
        let near = start.moved(of, 9.0, (5.0, 5.0));
        assert_eq!((near.zoom, near.middle), (4.0, (0.0625, 0.125)));
        // Away again: no emptiness shows at the side.
        assert_eq!(near.moved(of, 1.0, (0.0, 0.0)).middle, (0.25, 0.5));
    }

    #[test]
    fn a_whole_picture_has_its_edge_along_what_shows() {
        let mut picture = RgbaImage::new(400, 400);
        imageops::replace(&mut picture, &RgbaImage::from_pixel(100, 50, RED), 20, 20);
        let sticker = whole(&picture, true, SIDE);
        assert_eq!(at(&sticker, 50, 50), RED.0);
        assert_eq!(at(&sticker, 2, 50), WHITE.0);
        assert_eq!((at(&sticker, 50, 10)[3], at(&sticker, 0, 0)[3]), (0, 0));
        // Nothing to see is no reason to fail.
        assert_eq!(whole(&RgbaImage::new(3, 900), false, SIDE).dimensions(), (SIDE, SIDE));
    }

    #[test]
    fn what_is_made_can_be_read() {
        let sticker = cut(&RgbaImage::from_pixel(2, 2, RED), &Cut::default(), SIDE);
        assert_eq!(read(&png(&sticker).unwrap(), SIDE), Some(sticker));
        assert_eq!(read(b"picture", SIDE), None);
    }
}
