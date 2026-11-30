//! Letters drawn from the outlines of a TrueType file. The hints of the file put their tops, arches and feet on whole
//! pixels, but do not move anything sideways: the widths and the distances stay those of the typeface.
use crate::Bitmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target};
use skrifa::{FontRef, MetadataProvider};

const CURVE_LINES: usize = 8;
/// The lines in which a row of pixels is measured.
const ROW_LINES: usize = 16;
/// Light text on a dark ground: a pixel covered in part is otherwise darker than that part of it would be, and the
/// strokes that lie between pixels look thinner than the others.
const GAMMA: f32 = 1.4;

/// A letter's lines, from the pen on the line it is written on, with y up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    lines: Vec<[[f32; 2]; 2]>,
    first: [f32; 2],
    last: [f32; 2],
}

/// A letter drawn on whole pixels; `left` and `top` are its corner from the pen, with y down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    pub left: i32,
    pub top: i32,
    pub bitmap: Bitmap,
}

pub struct Letters<'a> {
    font: FontRef<'a>,
    size: f32,
    hints: Option<(HintingInstance, f32)>,
}

impl<'a> Letters<'a> {
    /// The letters of a typeface at a size in pixels, without hints.
    pub fn new(file: &'a [u8], size: f32) -> Option<Letters<'a>> {
        Some(Letters { font: FontRef::new(file).ok()?, size, hints: None })
    }

    /// The same with hints, which exist for whole sizes only: the nearest one gives the heights.
    pub fn hinted(file: &'a [u8], size: f32) -> Option<Letters<'a>> {
        let letters = Letters::new(file, size)?;
        let mode = Target::Smooth { mode: SmoothMode::Normal, symmetric_rendering: false, preserve_linear_metrics: true };
        let options = HintingOptions { engine: Engine::Interpreter, target: mode };
        let whole = size.round().max(1.0);
        let hints = HintingInstance::new(&letters.font.outline_glyphs(), Size::new(whole), LocationRef::default(), options);
        Some(Letters { hints: hints.ok().map(|hints| (hints, size / whole)), ..letters })
    }

    /// How far a letter moves the pen.
    pub fn advance(&self, c: char) -> Option<f32> {
        let glyph = self.font.charmap().map(c)?;
        self.font.glyph_metrics(Size::new(self.size), LocationRef::default()).advance_width(glyph)
    }

    pub fn outline(&self, c: char) -> Option<Outline> {
        let glyph = self.font.outline_glyphs().get(self.font.charmap().map(c)?)?;
        let mut outline = Outline::default();
        match &self.hints {
            Some((hints, stretch)) => {
                glyph.draw(DrawSettings::hinted(hints, false), &mut outline).ok()?;
                outline.lines.iter_mut().flatten().for_each(|point| point[0] *= stretch);
            }
            None => {
                glyph.draw(DrawSettings::unhinted(Size::new(self.size), LocationRef::default()), &mut outline).ok()?;
            }
        }
        Some(outline)
    }
}

impl Outline {
    /// The left, bottom, right and top sides.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        self.lines.iter().flatten().fold(None, |bounds: Option<[f32; 4]>, &[x, y]| {
            let [left, bottom, right, top] = bounds.unwrap_or([x, y, x, y]);
            Some([left.min(x), bottom.min(y), right.max(x), top.max(y)])
        })
    }

    /// The letter with the pen `offset` pixels, less than one, right of a whole one.
    pub fn draw(&self, offset: f32) -> Option<Drawing> {
        let [x0, y0, x1, y1] = self.bounds()?;
        let (left, top) = (x0.floor() as i32, -y1.ceil() as i32);
        let (width, height) = ((x1.ceil() as i32 + 1 - left) as usize, (-y0.floor() as i32 - top) as usize);
        let mut covered = vec![0.0; width * height];
        for line in 0..height * ROW_LINES {
            let y = -(top as f32 + (line as f32 + 0.5) / ROW_LINES as f32);
            let mut crossings: Vec<(f32, i32)> = self.lines.iter().filter_map(|line| crossing(line, y)).collect();
            crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                if winding != 0 {
                    let [from, to] = [pair[0].0, pair[1].0].map(|x| x + offset - left as f32);
                    let row = line / ROW_LINES * width;
                    for column in from as usize..(to.ceil() as usize).min(width) {
                        covered[row + column] += (to.min(column as f32 + 1.0) - from.max(column as f32)) / ROW_LINES as f32;
                    }
                }
            }
        }
        let alpha = covered.into_iter().map(|part: f32| (part.clamp(0.0, 1.0).powf(1.0 / GAMMA) * 255.0).round() as u8);
        Some(Drawing { left, top, bitmap: Bitmap { width: width as u32, height: height as u32, alpha: alpha.collect() } })
    }

    fn line(&mut self, to: [f32; 2]) {
        self.lines.push([self.last, to]);
        self.last = to;
    }

    fn curve(&mut self, point: impl Fn(f32) -> [f32; 2]) {
        for step in 1..=CURVE_LINES {
            self.line(point(step as f32 / CURVE_LINES as f32));
        }
    }
}

/// Where a line meets the height `y`, and whether it goes up or down there.
fn crossing(&[[x0, y0], [x1, y1]]: &[[f32; 2]; 2], y: f32) -> Option<(f32, i32)> {
    ((y0 <= y) != (y1 <= y)).then(|| (x0 + (y - y0) / (y1 - y0) * (x1 - x0), if y1 > y0 { 1 } else { -1 }))
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        (self.first, self.last) = ([x, y], [x, y]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line([x, y]);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let start = self.last;
        self.curve(|t| {
            let at = |a: f32, b: f32, c: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
            [at(start[0], cx, x), at(start[1], cy, y)]
        });
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let start = self.last;
        self.curve(|t| {
            let s = 1.0 - t;
            let at = |a: f32, b: f32, c: f32, d: f32| s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d;
            [at(start[0], ax, bx, x), at(start[1], ay, by, y)]
        });
    }

    fn close(&mut self) {
        self.line(self.first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(outline: &mut Outline, [x0, y0, x1, y1]: [f32; 4]) {
        outline.move_to(x0, y0);
        outline.line_to(x1, y0);
        outline.line_to(x1, y1);
        outline.line_to(x0, y1);
        outline.close();
    }

    fn part(covered: f32) -> u8 {
        (covered.powf(1.0 / GAMMA) * 255.0).round() as u8
    }

    #[test]
    fn a_stroke_between_pixels_is_shared_by_them() {
        let mut stem = Outline::default();
        rectangle(&mut stem, [1.0, 0.0, 2.5, 2.0]);
        let drawn = stem.draw(0.0).unwrap();
        assert_eq!((drawn.left, drawn.top, drawn.bitmap.width, drawn.bitmap.height), (1, -2, 3, 2));
        assert_eq!(drawn.bitmap.alpha, [255, part(0.5), 0, 255, part(0.5), 0]);
        let moved = stem.draw(0.75).unwrap();
        assert_eq!((moved.left, moved.top), (1, -2));
        assert_eq!(moved.bitmap.alpha[..3], [part(0.25), 255, part(0.25)]);
    }

    #[test]
    fn a_counter_is_empty_and_parts_that_overlap_are_not() {
        let mut ring = Outline::default();
        rectangle(&mut ring, [0.0, -1.0, 3.0, 2.0]);
        rectangle(&mut ring, [2.0, 0.0, 1.0, 1.0]);
        let drawn = ring.draw(0.0).unwrap();
        assert_eq!((drawn.top, drawn.bitmap.height), (-2, 3));
        assert_eq!(drawn.bitmap.alpha, [255, 255, 255, 0, 255, 0, 255, 0, 255, 255, 255, 0]);
        let mut cross = Outline::default();
        rectangle(&mut cross, [0.0, 0.0, 2.0, 1.0]);
        rectangle(&mut cross, [1.0, 0.0, 3.0, 1.0]);
        assert_eq!(cross.draw(0.0).unwrap().bitmap.alpha, [255, 255, 255, 0]);
    }

    #[test]
    fn curves_reach_their_ends() {
        let mut bow = Outline::default();
        bow.move_to(0.0, 0.0);
        bow.quad_to(2.0, 4.0, 4.0, 0.0);
        bow.curve_to(3.0, -1.0, 1.0, -1.0, 0.0, 0.0);
        bow.close();
        let [left, bottom, right, top] = bow.bounds().unwrap();
        assert_eq!((left, right, top), (0.0, 4.0, 2.0));
        assert!((bottom + 0.75).abs() < 1e-6);
        assert_eq!(Outline::default().bounds(), None);
        assert_eq!(Outline::default().draw(0.0), None);
    }

    #[test]
    fn a_file_that_is_no_typeface_has_no_letters() {
        assert!(Letters::new(b"not a font", 11.0).is_none());
        assert!(Letters::hinted(b"not a font", 11.0).is_none());
    }
}
