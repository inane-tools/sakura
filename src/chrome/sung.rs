//! Text that fills with colour as it is sung.
//!
//! Painted glyph by glyph over one layout, so neither the fill, the colour nor the size
//! moves a letter: nothing is laid out again when a line becomes the current one.
use engine::model::Word;
use gpui::prelude::*;
use gpui::*;
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;

/// How far through a word the singing is, 0 to 1.
pub fn word_progress(w: &Word, now: f32) -> f32 {
    ((now - w.at) / (w.end - w.at).max(0.001)).clamp(0., 1.)
}
/// How far through a line, each word counting by its length.
pub fn words_progress(words: &[Word], now: f32) -> f32 {
    let size = |w: &Word| w.text.chars().count().max(1) as f32;
    let total: f32 = words.iter().map(size).sum();
    if total > 0. { words.iter().map(|w| size(w) * word_progress(w, now)).sum::<f32>() / total } else { 0. }
}

/// Growing and shrinking around a point, set by what surrounds the text.
#[derive(Clone)]
pub struct Zoom {
    pub scale: f32,
    pub around: Rc<Cell<Point<Pixels>>>,
}

/// Text of a list that fades out where the list is cut off. GPUI has no masks, so the letters there are painted in thin
/// slices, each fainter than the last. Whatever is behind them, a video too, stays as it is.
#[derive(Clone)]
pub struct Fade {
    pub list: ScrollHandle,
    pub reach: Pixels,
}
impl Fade {
    /// How far the text fades at the top and at the bottom. Nothing fades where there is no more to scroll to.
    fn reaches(&self) -> (Pixels, Pixels) {
        let (gone, max) = (-self.list.offset().y, self.list.max_offset().y);
        let reach = self.reach.min(self.list.bounds().size.height / 3.);
        (gone.clamp(px(0.), reach), (max - gone).clamp(px(0.), reach))
    }
    /// The slices to draw something in that lies between `top` and `bottom`, and how much of each is seen. `None` if it
    /// is clear of both edges of the `view`.
    pub fn cut(&self, top: Pixels, bottom: Pixels, view: Bounds<Pixels>, dots: f32) -> Option<Vec<(Bounds<Pixels>, f32)>> {
        let (down, up) = self.reaches();
        if top >= view.top() + down && bottom <= view.bottom() - up {
            return None;
        }
        let all =
            slices(f32::from(top) * dots, f32::from(bottom) * dots, [(view.top(), down), (view.bottom(), up)].map(|(y, reach)| (f32::from(y) * dots, f32::from(reach) * dots)));
        Some(all.into_iter().map(|(a, b, k)| (Bounds::from_corners(point(view.left(), px(a / dots)), point(view.right(), px(b / dots))), k)).collect())
    }
}
/// How much of the text is left `y` from an edge.
fn seen(y: f32, reach: f32) -> f32 {
    let k = if reach > 0. { (y / reach).clamp(0., 1.) } else { 1. };
    k * k * (3. - 2. * k)
}
/// Cuts what lies between `top` and `bottom` into slices, and says how much of each is seen. `list` is where the text
/// ends and how far it fades there, at the top and at the bottom. All in the screen's pixels.
fn slices(top: f32, bottom: f32, list: [(f32, f32); 2]) -> Vec<(f32, f32, f32)> {
    let [(first, down), (last, up)] = list;
    let (from, to) = (first + down, last - up);
    let step = (down.max(up) / 40.).round().max(1.);
    let (mut y, end, mut all) = (top.max(first).floor(), bottom.min(last).ceil(), vec![]);
    while y < end {
        // The part between both fades is one slice.
        let next = if y >= from && y < to { to.floor().max(y + step) } else { y + step }.min(end);
        let middle = (y + next) / 2.;
        let k = if y >= from && y < to { 1. } else { seen(middle - first, down).min(seen(last - middle, up)) };
        all.push((y, next, k));
        y = next;
    }
    all
}

pub struct Sung {
    text: StyledText,
    /// Parts of the text by where they end, and how much of each is filled.
    parts: Vec<(usize, f32)>,
    /// How far the fill is across the whole width of the element, instead.
    across: Option<f32>,
    rest: Hsla,
    lit: Hsla,
    zoom: Option<Zoom>,
    fade: Option<Fade>,
    /// A dark edge and glow, for words over a picture.
    edged: bool,
    /// Extra space between letters, in parts of their size.
    tracking: f32,
}

impl Sung {
    pub fn new(text: impl Into<SharedString>, color: Hsla) -> Self {
        Sung { text: StyledText::new(text), parts: vec![], across: None, rest: color, lit: color, zoom: None, fade: None, edged: false, tracking: 0. }
    }
    /// Fills each word at its own time.
    pub fn words(mut self, words: &[Word], now: f32, lit: Hsla) -> Self {
        let mut end = 0;
        self.parts = words
            .iter()
            .map(|w| {
                end += w.text.len();
                (end, word_progress(w, now))
            })
            .collect();
        self.lit = lit;
        self
    }
    /// Fills the whole text as one.
    pub fn filled(mut self, k: f32, lit: Hsla) -> Self {
        self.parts = vec![(usize::MAX, k)];
        self.lit = lit;
        self
    }
    /// Fills up to a line at `k` of the element's width. Texts as wide as each other, one above the other, then fill
    /// as one, however long their letters are.
    pub fn across(mut self, k: f32, lit: Hsla) -> Self {
        self.across = Some(k);
        self.lit = lit;
        self
    }
    pub fn zoom(mut self, zoom: Zoom) -> Self {
        self.zoom = Some(zoom);
        self
    }
    pub fn fading(mut self, fade: &Fade) -> Self {
        self.fade = Some(fade.clone());
        self
    }
    pub fn edged(mut self) -> Self {
        self.edged = true;
        self
    }
    pub fn tracking(mut self, em: f32) -> Self {
        self.tracking = em;
        self
    }
}

struct Letter {
    font: FontId,
    id: GlyphId,
    emoji: bool,
    index: usize,
    row: usize,
    x: Pixels,
    wide: Pixels,
}

/// How much of each letter is filled, from how much of its part is. A part runs on over rows.
fn fill(letters: &[(usize, f32)], parts: &[(usize, f32)]) -> Vec<f32> {
    let part_of = |index: usize| parts.iter().position(|p| index < p.0);
    let mut total = vec![0f32; parts.len()];
    for (index, wide) in letters {
        if let Some(p) = part_of(*index) {
            total[p] += wide;
        }
    }
    let mut before = vec![0f32; parts.len()];
    letters
        .iter()
        .map(|(index, wide)| {
            let Some(p) = part_of(*index) else { return 0. };
            let k = ((total[p] * parts[p].1 - before[p]) / wide.max(0.01)).clamp(0., 1.);
            before[p] += wide;
            if parts[p].1 >= 1. { 1. } else { k }
        })
        .collect()
}

impl Element for Sung {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.text.request_layout(None, None, window, cx)
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.text.prepaint(None, None, bounds, &mut (), window, cx);
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, _: &mut App) {
        if !self.edged && !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        let layout = self.text.layout();
        let Some(line) = layout.line_layouts().into_iter().next() else { return };
        let (text, height) = (&line.unwrapped_layout, layout.line_height());
        let size = text.font_size;

        // Letters by row, then each row's width without the space it was broken at.
        let mut letters: Vec<Letter> = vec![];
        let (mut row, mut start, mut breaks) = (0, px(0.), line.wrap_boundaries.iter().peekable());
        for (r, run) in text.runs.iter().enumerate() {
            for (g, glyph) in run.glyphs.iter().enumerate() {
                let x = glyph.position.x;
                if let Some(last) = letters.last_mut() {
                    last.wide = x - start - last.x;
                }
                if breaks.next_if(|b| b.run_ix == r && b.glyph_ix == g).is_some() {
                    (row, start) = (row + 1, x);
                }
                letters.push(Letter { font: run.font_id, id: glyph.id, emoji: glyph.is_emoji, index: glyph.index, row, x: x - start, wide: text.width - x });
            }
        }
        let whole = layout.text();
        let space = |l: &Letter| whole[l.index.min(whole.len())..].starts_with(char::is_whitespace);
        let mut widths: SmallVec<[Pixels; 4]> = smallvec::smallvec![px(0.); row + 1];
        let mut in_row: SmallVec<[usize; 4]> = smallvec::smallvec![0; row + 1];
        let mut tight = Vec::with_capacity(letters.len());
        for l in &letters {
            tight.push(size * (self.tracking * in_row[l.row] as f32));
            in_row[l.row] += 1;
            if !space(l) {
                widths[l.row] = l.x + l.wide + tight[tight.len() - 1];
            }
        }
        let mut filled = fill(&letters.iter().map(|l| (l.index, f32::from(l.wide))).collect::<Vec<_>>(), &self.parts);

        let (scale, around) = self.zoom.as_ref().map_or((1., bounds.origin), |z| (z.scale, z.around.get()));
        // Sizes are stepped, so that growing doesn't draw every letter in endless new sizes.
        let drawn = if scale == 1. { size } else { px((f32::from(size * scale) * 2.).round() / 2.) };
        let base = (height - text.ascent - text.descent) / 2. + text.ascent;
        let centred = window.text_style().text_align == TextAlign::Center;
        let place = |x: Pixels, y: Pixels| point(around.x + (x - around.x) * scale, around.y + (y - around.y) * scale);
        let at = |i: usize| {
            let l: &Letter = &letters[i];
            let left = bounds.left() + if centred { (bounds.size.width - widths[l.row]) / 2. } else { px(0.) };
            place(left + l.x + tight[i], bounds.top() + height * l.row as f32 + base)
        };
        if let Some(k) = self.across {
            let line = bounds.left() + bounds.size.width * k;
            // A word too long for one row fills row by row.
            let part = |i: usize| if row == 0 { (line - at(i).x) / letters[i].wide.max(px(0.01)) } else { k * letters.len() as f32 - i as f32 };
            filled = (0..letters.len()).map(|i| if k >= 1. { 1. } else { part(i).clamp(0., 1.) }).collect();
        }
        let paint = |i: usize, off: Point<Pixels>, color: Hsla, window: &mut Window| {
            let l = &letters[i];
            let drawn = if l.emoji { window.paint_emoji(at(i) + off, l.font, l.id, drawn) } else { window.paint_glyph(at(i) + off, l.font, l.id, drawn, color) };
            drawn.ok();
        };
        // Where the text fades, if this one reaches that far.
        let (dots, view) = (window.scale_factor(), window.content_mask().bounds);
        let edges = self.fade.as_ref().map(Fade::reaches).filter(|(down, up)| {
            let over = height * 0.25;
            bounds.top() - over < view.top() + *down || bounds.bottom() + over > view.bottom() - *up
        });
        let edges = edges.map(|(down, up)| [(view.top(), down), (view.bottom(), up)].map(|(y, reach)| (f32::from(y) * dots, f32::from(reach) * dots)));
        let rows: Vec<_> = (0..=row)
            .map(|r| {
                // Letters may stand out of their row a little.
                let y = |lines: f32| f32::from(place(px(0.), bounds.top() + height * (r as f32 + lines)).y) * dots;
                edges.map_or(vec![], |list| slices(y(-0.25), y(1.25), list))
            })
            .collect();
        let put = |i: usize, off: Point<Pixels>, color: Hsla, window: &mut Window| {
            if edges.is_none() {
                return paint(i, off, color, window);
            }
            for (top, bottom, k) in &rows[letters[i].row] {
                let bounds = Bounds::from_corners(point(view.left(), px(top / dots)), point(view.right(), px(bottom / dots)));
                window.with_content_mask(Some(ContentMask { bounds }), |window| paint(i, off, color.opacity(*k), window));
            }
        };

        if self.edged {
            // GPUI can't blur text: rings of faint copies stand in for Cherry's two close shadows.
            let unit = f32::from(size) * scale / 34.;
            let rings = [(5.5f32, 2.5f32, 12, 0.045f32), (3., 1.8, 10, 0.07), (1.2, 1., 8, 0.14)];
            for (radius, down, count, alpha) in rings {
                for n in 0..count {
                    let a = std::f32::consts::TAU * n as f32 / count as f32;
                    let off = point(px(radius * unit * a.cos()), px((radius * a.sin() + down) * unit));
                    for (i, l) in letters.iter().enumerate() {
                        if !space(l) && !l.emoji {
                            put(i, off, black().opacity(alpha), window);
                        }
                    }
                }
            }
        }
        for (i, l) in letters.iter().enumerate() {
            if space(l) {
                continue;
            }
            let k = filled[i];
            if k <= 0. || k >= 1. || l.emoji || self.rest == self.lit {
                put(i, Point::default(), if k >= 1. { self.lit } else { self.rest }, window);
                continue;
            }
            // The letter being sung is drawn twice, cut where the fill ends.
            let edge = at(i).x + l.wide * (scale * k);
            let mask = window.content_mask().bounds;
            let cut = edge.clamp(mask.left(), mask.right());
            let left = Bounds::from_corners(mask.origin, point(cut, mask.bottom()));
            let right = Bounds::from_corners(point(cut, mask.top()), mask.bottom_right());
            for (bounds, color) in [(left, self.lit), (right, self.rest)] {
                window.with_content_mask(Some(ContentMask { bounds }), |window| put(i, Point::default(), color, window));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Word, fill, slices, word_progress, words_progress};

    fn word(text: &str, at: f32, end: f32) -> Word {
        Word { text: text.into(), at, end }
    }

    #[test]
    fn words_fill_in_their_own_time() {
        let w = word("world", 12., 13.);
        assert_eq!([11., 12.25, 13., 20.].map(|now| word_progress(&w, now)), [0., 0.25, 1., 1.]);
        let line = [word("ab", 0., 1.), word("cdef", 2., 3.)];
        assert!((words_progress(&line, 1.5) - 2. / 6.).abs() < 0.001);
        assert!((words_progress(&line, 2.5) - 4. / 6.).abs() < 0.001);
        assert_eq!(words_progress(&[], 1.), 0.);
    }

    #[test]
    fn text_fades_smoothly_towards_the_edges() {
        let list = [(100., 80.), (500., 80.)];
        let all = slices(0., 600., list);
        assert_eq!((all[0].0, all.last().unwrap().1), (100., 500.), "nothing is painted outside");
        assert!(all.windows(2).all(|w| w[0].1 == w[1].0), "no gaps, and nothing twice");
        assert!(all.windows(2).all(|w| (w[0].2 - w[1].2).abs() < 0.05), "no steps to be seen");
        assert!(all[0].2 < 0.01 && all.last().unwrap().2 < 0.01);
        // In the middle it is painted whole.
        assert_eq!(slices(200., 240., list), [(200., 240., 1.)]);
        assert_eq!(slices(600., 700., list), []);
        // At the very top there is nothing to fade.
        assert!(slices(100., 140., [(100., 0.), (500., 80.)]).iter().all(|s| s.2 == 1.));
    }

    /// It used to go one whole letter at a time.
    #[test]
    fn the_fill_moves_through_letters() {
        let letters = [(0, 10.), (1, 30.), (2, 10.), (3, 10.)];
        let of = |k: f32| fill(&letters, &[(usize::MAX, k)]);
        assert_eq!(of(0.), [0., 0., 0., 0.]);
        assert_eq!(of(0.5), [1., 20. / 30., 0., 0.]);
        assert_eq!(of(1.), [1.; 4]);
        // Small steps in time make small steps in colour.
        let sum = |k: f32| of(k).iter().zip(letters).map(|(k, l)| k * l.1).sum::<f32>();
        assert!((0..100).all(|i| (sum((i + 1) as f32 / 100.) - sum(i as f32 / 100.) - 0.6).abs() < 0.01));
        // Two words fill apart from each other.
        assert_eq!(fill(&letters, &[(2, 1.), (4, 0.25)]), [1., 1., 0.5, 0.]);
    }
}
