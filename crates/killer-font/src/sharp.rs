//! The client's bitmap fonts for an enlarged interface. Not part of the original client: at a scale above 1 the
//! letters of the atlas are drawn again from the typeface it was made with, at the size they have on the screen,
//! with the shadow or outline it has around them, thinner than enlarged. Every word takes the width it has in the
//! atlas's cells, but inside it the letters have the shapes and the distances of the typeface: the atlas's are rounded
//! to whole texels. The strip of digits, which only resembles the typeface, is drawn with it as well.
use crate::Bitmap;
use crate::outline::{Drawing, Letters};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

const TEXTURE_PREFIX: &str = "sharpfont:";
/// The letters whose size tells the typeface's size, and how far from it they may be on average, in texels.
const FIT_LETTERS: &str = "ABCDEFGHKLMNOPRSTUVXYZabcdeghkmnopqsuvxyz";
const FIT_DIGITS: &str = "0123456789";
const FIT_TOLERANCE: f32 = 0.75;
/// How much wider or taller a letter of the atlas may be than the typeface's, in texels (hinting takes up to about
/// one and a half): the atlas draws other signs for some codes, such as the won for the backslash.
const LETTER_TOLERANCE: f32 = 2.0;
/// From this on a texel is part of the letter rather than of its shadow or outline.
const INK: u8 = 128;
const FAINT_INK: u8 = 80;
/// How far from a letter its shadow or outline goes, in texels.
const REACH: i32 = 2;
/// How much of the interface's scale that distance grows with: enlarged in full, the outline is a grey patch.
const REACH_SCALE: f32 = 2.0 / 3.0;
/// How much narrower or wider than in the `.gly` file a word may be, in texels, before its letters are moved apart or
/// together: a narrower one widens the spaces beside it, a wider one takes from them.
const NARROWER: f32 = 0.8;
const WIDER: f32 = 0.3;
/// Each letter is drawn with the pen at this many places between two pixels.
pub const PHASES: usize = 4;
/// Empty texels around a letter in the new atlas.
const GAP: u32 = 1;
const ATLAS_WIDTH: u32 = 1024;

/// A bitmap font's atlas and its glyph rectangles (x, y, width, height).
pub struct Source {
    pub atlas: String,
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
    pub cells: Vec<(char, [i32; 4])>,
    /// Whether it is a strip of digits. The shapes of its few other signs do not tell whether they are the right ones.
    pub digits: bool,
}

/// A letter drawn for one scale, in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    /// Its rectangle in the bitmap font's atlas, in texels.
    pub cell: [i32; 4],
    /// The drawing's top from the cell's, and its left side from the pen.
    pub top: f32,
    pub left: f32,
    /// How far the letter moves the pen.
    pub advance: f32,
    /// The rectangles in the new atlas of the letter, and of its surroundings.
    pub shapes: [[u32; 4]; PHASES],
    pub backs: [[u32; 4]; PHASES],
}

pub struct SharpFont {
    /// Texture of everything drawn, white with its coverage as alpha.
    pub texture: String,
    pub back_color: [f32; 3],
    /// How far the surroundings reach past the letter.
    pub margin: u32,
    scale: f32,
    /// Where the pen starts, from the first cell's left side.
    shift: f32,
    letters: Vec<Letter>,
    by_origin: HashMap<(i32, i32), usize>,
    size: (u32, u32),
    rgba: Vec<u8>,
}

impl SharpFont {
    /// The letter whose cell holds a rectangle of the atlas (all of the cell, or the part a clip left of it).
    pub fn letter(&self, [x, y, w, h]: [i32; 4]) -> Option<&Letter> {
        let holds = |letter: &&Letter| {
            let [cx, cy, cw, ch] = letter.cell;
            x >= cx && y >= cy && x + w <= cx + cw && y + h <= cy + ch
        };
        let exact = self.by_origin.get(&(x, y)).and_then(|&index| self.letters.get(index)).filter(holds);
        exact.or_else(|| self.letters.iter().find(holds))
    }

    /// The left side of each letter's drawing and the phase to draw it in, for a word whose first cell is at `start`.
    pub fn place(&self, start: f32, word: &[&Letter]) -> Vec<(f32, usize)> {
        let excess: f32 = word.iter().map(|letter| letter.cell[2] as f32 * self.scale - letter.advance).sum();
        let slack = excess.clamp(-WIDER * self.scale, NARROWER * self.scale);
        let spacing = (excess - slack) / word.len().max(1) as f32;
        let mut pen = start + self.shift + (slack + spacing) / 2.0;
        let mut places = Vec::with_capacity(word.len());
        for letter in word {
            let step = (pen * PHASES as f32 + 0.5).floor();
            places.push(((step / PHASES as f32).floor() + letter.left, step.rem_euclid(PHASES as f32) as usize));
            pen += letter.advance + spacing;
        }
        places
    }
}

struct Installed {
    source: Source,
    file: Arc<Vec<u8>>,
    fit: Fit,
    surroundings: Surroundings,
    /// The font of the scale in use, in hundredths.
    drawn: Option<(u32, Arc<SharpFont>)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Fit {
    size: u32,
    /// How far right of their place in the typeface the atlas's letters are, in texels.
    shift: f32,
    /// The row of a cell below the one its letters stand on.
    baseline: i32,
}

/// What the atlas has around its letters.
#[derive(Debug, Clone, PartialEq)]
struct Surroundings {
    color: [u8; 3],
    /// The alpha at a distance in texels from any part of a letter, over the alpha there is everywhere in a cell.
    around: Vec<([i32; 2], f32)>,
}

fn registry() -> &'static Mutex<HashMap<String, Installed>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Installed>>> = OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

/// Offers a TrueType file for a bitmap font. Returns the size found for it, or `None` when the atlas is of another
/// typeface.
pub fn install(mut source: Source, file: Arc<Vec<u8>>) -> Option<u32> {
    source.cells.sort_unstable();
    let fit = fit(&source, &file)?;
    let surroundings = source.surroundings();
    let key = source.atlas.to_lowercase();
    registry().lock().ok()?.insert(key, Installed { source, file, fit, surroundings, drawn: None });
    Some(fit.size)
}

/// The letters of an installed bitmap font for this many screen pixels per interface unit; `None` up to 1.
pub fn font(atlas: &str, scale: f32) -> Option<Arc<SharpFont>> {
    let hundredths = (scale * 100.0).round();
    if !(101.0..=1000.0).contains(&hundredths) {
        return None;
    }
    let mut fonts = registry().lock().ok()?;
    let installed = match fonts.get_mut(atlas) {
        Some(installed) => installed,
        None => fonts.get_mut(&atlas.to_lowercase())?,
    };
    let hundredths = hundredths as u32;
    if let Some((known, font)) = &installed.drawn
        && *known == hundredths
    {
        return Some(font.clone());
    }
    let font = Arc::new(draw(installed, hundredths));
    installed.drawn = Some((hundredths, font.clone()));
    Some(font)
}

pub(crate) fn rgba_for_texture(name: &str) -> Option<(u32, u32, Vec<u8>)> {
    let (hundredths, atlas) = name.strip_prefix(TEXTURE_PREFIX)?.split_once(':')?;
    let font = font(atlas, hundredths.parse::<u32>().ok()? as f32 / 100.0)?;
    Some((font.size.0, font.size.1, font.rgba.clone()))
}

impl Source {
    fn fit_letters(&self) -> &'static str {
        if self.digits { FIT_DIGITS } else { FIT_LETTERS }
    }

    fn texel(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        if x >= self.size.0 || y >= self.size.1 {
            return None;
        }
        self.rgba.get(((y * self.size.0 + x) * 4) as usize..)?.first_chunk().copied()
    }

    /// How strongly a texel belongs to a letter: its brightness, when it is seen at all.
    fn ink(&self, x: i32, y: i32) -> u8 {
        self.texel(x, y).filter(|texel| texel[3] >= INK).map_or(0, |[r, g, b, _]| r.max(g).max(b))
    }

    /// The bounds (left, top, right, bottom) of a cell's letter, from the cell's corner.
    fn ink_bounds(&self, [x, y, w, h]: [i32; 4]) -> Option<[i32; 4]> {
        let inked = (0..h).flat_map(|row| (0..w).map(move |column| (column, row))).filter(|(column, row)| self.ink(x + column, y + row) >= INK);
        inked.fold(None, |bounds: Option<[i32; 4]>, (column, row)| {
            let [left, top, right, bottom] = bounds.unwrap_or([column, row, column, row]);
            Some([left.min(column), top.min(row), right.max(column + 1), bottom.max(row + 1)])
        })
    }

    fn surroundings(&self) -> Surroundings {
        let mut color = ([0; 3], 0);
        let mut fill = u8::MAX;
        let mut least: BTreeMap<[i32; 2], u8> = BTreeMap::new();
        for [x, y, w, h] in self.cells.iter().filter(|(c, _)| self.fit_letters().contains(*c)).map(|(_, cell)| *cell) {
            for (column, row) in (0..h).flat_map(|row| (0..w).map(move |column| (column, row))) {
                let Some([r, g, b, alpha]) = self.texel(x + column, y + row) else { continue };
                if self.ink(x + column, y + row) >= FAINT_INK {
                    continue;
                }
                fill = fill.min(alpha);
                if alpha > color.1 {
                    color = ([r, g, b], alpha);
                }
                for (dx, dy) in (-REACH..=REACH).flat_map(|dy| (-REACH..=REACH).map(move |dx| (dx, dy))) {
                    let inside = (0..w).contains(&(column - dx)) && (0..h).contains(&(row - dy));
                    if inside && self.ink(x + column - dx, y + row - dy) >= INK {
                        least.entry([dx, dy]).and_modify(|least| *least = alpha.min(*least)).or_insert(alpha);
                    }
                }
            }
        }
        let fill = f32::from(fill) / 255.0;
        let over_fill = |alpha: u8| (f32::from(alpha) / 255.0 - fill) / (1.0 - fill);
        let around = least.into_iter().map(|(at, alpha)| (at, over_fill(alpha))).filter(|(_, alpha)| *alpha > 0.0).collect();
        Surroundings { color: color.0, around }
    }
}

/// The whole size of the typeface closest to the atlas's letters, and their place in it.
fn fit(source: &Source, file: &[u8]) -> Option<Fit> {
    let letters: Vec<(char, [f32; 4])> = source
        .cells
        .iter()
        .filter(|(c, _)| source.fit_letters().contains(*c))
        .filter_map(|(c, cell)| Some((*c, source.ink_bounds(*cell)?.map(|v| v as f32))))
        .collect();
    if letters.len() < source.fit_letters().len() / 2 {
        return None;
    }
    let mean = |values: Vec<f32>| values.iter().sum::<f32>() / letters.len() as f32;
    // The mean error of a size, and the mean shift of its letters.
    let compare = |size: u32| {
        let typeface = Letters::new(file, size as f32)?;
        let bounds: Option<Vec<[f32; 4]>> = letters.iter().map(|(c, _)| typeface.outline(*c)?.bounds()).collect();
        let pairs = bounds?.into_iter().zip(letters.iter().map(|(_, ink)| *ink));
        let (errors, shifts): (Vec<f32>, Vec<f32>) = pairs.map(|([x0, y0, x1, y1], [left, top, right, bottom])| {
            let error = (x1 - x0 - (right - left)).abs() + (y1 - y0 - (bottom - top)).abs();
            (error / 2.0, (left + right - x0 - x1) / 2.0)
        }).unzip();
        Some((size, mean(errors), mean(shifts)))
    };
    let (size, error, shift) = (6..=40).filter_map(compare).min_by(|a, b| a.1.total_cmp(&b.1))?;
    let (_, cell) = source.cells.iter().find(|(c, _)| *c == 'H')?;
    let [.., baseline] = source.ink_bounds(*cell)?;
    (error <= FIT_TOLERANCE).then_some(Fit { size, shift, baseline })
}

fn draw(installed: &Installed, hundredths: u32) -> SharpFont {
    let Installed { source, file, fit, surroundings, .. } = installed;
    let scale = hundredths as f32 / 100.0;
    let size = fit.size as f32;
    let reach = scale * REACH_SCALE;
    let margin = (REACH as f32 * reach).ceil() as u32;
    let mut sheet = Sheet::default();
    let mut letters = Vec::new();
    if let (Some(original), Some(enlarged)) = (Letters::new(file, size), Letters::hinted(file, size * scale)) {
        for &(c, cell) in &source.cells {
            let Some([left, top, right, bottom]) = source.ink_bounds(cell) else { continue };
            let Some([x0, y0, x1, y1]) = original.outline(c).and_then(|outline| outline.bounds()) else { continue };
            let difference = (x1 - x0 - (right - left) as f32).abs().max((y1 - y0 - (bottom - top) as f32).abs());
            if !source.digits && difference > LETTER_TOLERANCE {
                continue;
            }
            let (Some(outline), Some(advance)) = (enlarged.outline(c), enlarged.advance(c)) else { continue };
            let drawn: Option<Vec<Drawing>> = (0..PHASES).map(|phase| outline.draw(phase as f32 / PHASES as f32)).collect();
            let Some(drawn) = drawn else { continue };
            let Drawing { left, top, .. } = drawn[0];
            letters.push(Letter {
                cell,
                top: (fit.baseline as f32 * scale).round() + top as f32,
                left: left as f32,
                advance,
                backs: std::array::from_fn(|phase| sheet.add(surround(&drawn[phase].bitmap, surroundings, reach, margin))),
                shapes: std::array::from_fn(|phase| sheet.add(drawn[phase].bitmap.clone())),
            });
        }
    }
    let (size, rgba) = sheet.image();
    SharpFont {
        texture: format!("{TEXTURE_PREFIX}{hundredths}:{}", source.atlas.to_lowercase()),
        back_color: surroundings.color.map(|v| f32::from(v) / 255.0),
        margin,
        scale,
        shift: fit.shift * scale,
        by_origin: letters.iter().enumerate().map(|(index, letter)| ((letter.cell[0], letter.cell[1]), index)).collect(),
        letters,
        size,
        rgba,
    }
}

/// What is around a letter with `reach` pixels for a texel, on a bitmap that goes `margin` pixels past it on every
/// side.
fn surround(letter: &Bitmap, surroundings: &Surroundings, reach: f32, margin: u32) -> Bitmap {
    let texel = |x: i32, y: i32| {
        let inside = (0..letter.width as i32).contains(&x) && (0..letter.height as i32).contains(&y);
        if inside { f32::from(letter.alpha[(y as u32 * letter.width + x as u32) as usize]) } else { 0.0 }
    };
    let coverage = |x: f32, y: f32| {
        let (column, row) = (x.floor(), y.floor());
        let (right, down) = (x - column, y - row);
        let across = |y: i32| texel(column as i32, y) * (1.0 - right) + texel(column as i32 + 1, y) * right;
        across(row as i32) * (1.0 - down) + across(row as i32 + 1) * down
    };
    let (width, height) = (letter.width + 2 * margin, letter.height + 2 * margin);
    let pixels = (0..height).flat_map(|row| (0..width).map(move |column| (column, row)));
    let alpha = pixels.map(|(column, row)| {
        let (x, y) = (column as f32 - margin as f32, row as f32 - margin as f32);
        let around = surroundings.around.iter();
        let most = around.map(|([dx, dy], alpha)| alpha * coverage(x - *dx as f32 * reach, y - *dy as f32 * reach)).fold(0.0, f32::max);
        (most + 0.5) as u8
    });
    Bitmap { width, height, alpha: alpha.collect() }
}

/// Bitmaps put side by side in rows.
#[derive(Default)]
struct Sheet {
    bitmaps: Vec<([u32; 4], Vec<u8>)>,
    x: u32,
    y: u32,
    row: u32,
}

impl Sheet {
    fn add(&mut self, bitmap: Bitmap) -> [u32; 4] {
        if self.x + bitmap.width + 2 * GAP > ATLAS_WIDTH {
            (self.x, self.y, self.row) = (0, self.y + self.row + GAP, 0);
        }
        let rect = [self.x + GAP, self.y + GAP, bitmap.width, bitmap.height];
        self.x += bitmap.width + GAP;
        self.row = self.row.max(bitmap.height);
        self.bitmaps.push((rect, bitmap.alpha));
        rect
    }

    fn image(&self) -> ((u32, u32), Vec<u8>) {
        let size = (ATLAS_WIDTH, self.y + self.row + 2 * GAP);
        let mut rgba = [255, 255, 255, 0].repeat((size.0 * size.1) as usize);
        for ([x, y, w, _], alpha) in &self.bitmaps {
            for (index, value) in (0u32..).zip(alpha) {
                rgba[(((y + index / w) * size.0 + x + index % w) * 4 + 3) as usize] = *value;
            }
        }
        (size, rgba)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell of 4x4 texels: a white letter of one column with its shadow at the right, as in the small font.
    fn source() -> Source {
        let (clear, white, shadow) = ([49, 49, 49, 0], [255, 251, 255, 255], [49, 49, 49, 119]);
        let row = [clear, white, shadow, clear];
        let rgba = [[clear; 4], row, row, [clear; 4]].into_iter().flatten().flatten().collect();
        Source { atlas: "Test.Font".into(), size: (4, 4), rgba, cells: vec![('L', [0, 0, 4, 4])], digits: false }
    }

    fn letter(cell: [i32; 4], advance: f32) -> Letter {
        Letter { cell, top: 0.0, left: 1.0, advance, shapes: [[0; 4]; PHASES], backs: [[0; 4]; PHASES] }
    }

    fn sharp_font(letters: Vec<Letter>) -> SharpFont {
        SharpFont {
            texture: String::new(),
            back_color: [0.0; 3],
            margin: 0,
            scale: 2.0,
            shift: -1.0,
            by_origin: letters.iter().enumerate().map(|(index, letter)| ((letter.cell[0], letter.cell[1]), index)).collect(),
            letters,
            size: (0, 0),
            rgba: Vec::new(),
        }
    }

    #[test]
    fn a_letter_is_told_from_its_shadow() {
        let source = source();
        assert_eq!(source.ink_bounds([0, 0, 4, 4]), Some([1, 1, 2, 3]));
        assert_eq!(source.ink_bounds([2, 0, 2, 4]), None);
        assert_eq!(source.ink_bounds([-1, 0, 4, 4]), Some([2, 1, 3, 3]));
    }

    #[test]
    fn the_surroundings_are_what_every_part_of_a_letter_has_around_it() {
        let mut source = source();
        let shadow = Surroundings { color: [49; 3], around: vec![([1, 0], 119.0 / 255.0)] };
        assert_eq!(source.surroundings(), shadow);
        source.rgba.chunks_exact_mut(4).filter(|texel| texel[3] == 0).for_each(|texel| texel[3] = 51);
        let Surroundings { around, .. } = source.surroundings();
        assert_eq!((around.len(), around[0].0), (1, [1, 0]));
        assert!((0.2 + 0.8 * around[0].1 - 119.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn the_surroundings_of_a_strip_of_digits_are_those_of_its_digits() {
        let mut source = Source { digits: true, ..source() };
        assert!(source.surroundings().around.is_empty());
        source.cells[0].0 = '1';
        assert_eq!(source.surroundings().around.len(), 1);
    }

    #[test]
    fn a_letter_is_surrounded_at_its_distance() {
        let surroundings = Surroundings { color: [0; 3], around: vec![([1, 0], 0.5)] };
        let dot = Bitmap { width: 1, height: 1, alpha: vec![200] };
        let middle = |reach| surround(&dot, &surroundings, reach, 2).alpha[10..15].to_vec();
        assert_eq!(middle(2.0), [0, 0, 0, 0, 100]);
        assert_eq!(middle(1.5), [0, 0, 0, 50, 50]);
    }

    #[test]
    fn a_word_keeps_its_place_and_its_letters_their_distances() {
        let font = sharp_font(Vec::new());
        let (narrow, wide) = (letter([0, 0, 4, 13], 7.0), letter([0, 0, 4, 13], 9.0));
        // The cells are as wide as the letters together.
        assert_eq!(font.place(10.0, &[&narrow, &wide, &narrow, &wide]), [(10.0, 0), (17.0, 0), (26.0, 0), (33.0, 0)]);
        // One pixel more is shared by both sides of the word.
        assert_eq!(font.place(10.0, &[&narrow]), [(10.0, 2)]);
        // Of 4 pixels more 1.6 are, and the rest is spread over the letters.
        assert_eq!(font.place(10.0, &[&narrow; 4]), [(11.0, 0), (18.0, 3), (26.0, 1), (34.0, 0)]);
        // Of 4 pixels too many 0.6 are taken from the spaces beside the word, and the rest is spread as well.
        let wide = letter([0, 0, 4, 13], 10.0);
        assert_eq!(font.place(10.0, &[&wide, &wide]), [(8.0, 3), (17.0, 1)]);
        assert!(font.place(10.0, &[]).is_empty());
    }

    #[test]
    fn a_letter_left_of_the_screen_is_placed_like_the_others() {
        let font = sharp_font(Vec::new());
        assert_eq!(font.place(-10.25, &[&letter([0, 0, 4, 13], 8.0)]), [(-11.0, 3)]);
    }

    #[test]
    fn a_clipped_rectangle_finds_the_cell_it_is_a_part_of() {
        let font = sharp_font(vec![letter([-1, 0, 6, 13], 6.0), letter([5, 0, 7, 13], 7.0)]);
        let cell = |rect| font.letter(rect).map(|letter| letter.cell[0]);
        assert_eq!(cell([-1, 0, 6, 13]), Some(-1));
        assert_eq!(cell([5, 0, 3, 13]), Some(5));
        assert_eq!(cell([7, 4, 5, 9]), Some(5));
        assert_eq!(cell([4, 0, 4, 13]), None);
        assert_eq!(cell([20, 0, 4, 13]), None);
    }

    #[test]
    fn bitmaps_on_the_sheet_have_a_gap_around_them() {
        let mut sheet = Sheet::default();
        let bitmap = |width, height| Bitmap { width, height, alpha: vec![9; (width * height) as usize] };
        assert_eq!(sheet.add(bitmap(1000, 3)), [1, 1, 1000, 3]);
        assert_eq!(sheet.add(bitmap(22, 5)), [1, 5, 22, 5]);
        assert_eq!(sheet.add(bitmap(2, 2)), [24, 5, 2, 2]);
        let (size, rgba) = sheet.image();
        assert_eq!((size, rgba.len()), ((1024, 11), 1024 * 11 * 4));
        assert_eq!(rgba.chunks_exact(4).filter(|texel| texel[3] == 9).count(), 3000 + 110 + 4);
        assert_eq!(rgba[(6 * 1024 + 25) * 4..][..8], [255, 255, 255, 9, 255, 255, 255, 0]);
    }

    #[test]
    fn only_an_installed_font_above_the_original_scale_is_drawn() {
        assert!(font("Nobody.Installed", 1.5).is_none());
        assert!(font("Nobody.Installed", 1.0).is_none());
        assert!(rgba_for_texture("sharpfont:150:nobody.installed").is_none());
        assert!(rgba_for_texture("truefont:0:0041").is_none());
    }
}
