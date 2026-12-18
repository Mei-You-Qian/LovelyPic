//! Rasterize outlines once per candidate. The summed-area table permits
//! subpixel samples of the same outline at many positions and scales.
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use ttf_parser::{Face, OutlineBuilder};

const EM: f32 = 96.;
const W: usize = 132;
const STRIDE: usize = W + 1;
const MID: f32 = W as f32 / 2.;
pub const BASELINE: f32 = 0.36;

struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y)
    }
    fn close(&mut self) {
        self.0.close()
    }
}
pub struct Raster {
    pix: Pixmap,
    sat: Vec<f32>,
}
impl Raster {
    pub fn new() -> Self {
        Self {
            pix: Pixmap::new(W as u32, W as u32).unwrap(),
            sat: vec![0.; STRIDE * STRIDE],
        }
    }
    pub fn draw(&mut self, f: &Face<'_>, ch: char) -> Option<()> {
        let gid = f.glyph_index(ch)?;
        if gid.0 == 0 {
            return None;
        }
        let advance = f.glyph_hor_advance(gid)? as f32;
        let s = EM / f.units_per_em() as f32;
        let mut shape = Outline(PathBuilder::new());
        f.outline_glyph(gid, &mut shape)?;
        let path = shape.0.finish()?;
        self.pix.data_mut().fill(0);
        let tf = Transform::from_row(s, 0., 0., -s, MID - advance * s * 0.5, MID + BASELINE * EM);
        self.pix
            .fill_path(&path, &Paint::default(), FillRule::Winding, tf, None);
        for (y, row) in self
            .pix
            .data()
            .as_chunks::<{ W * 4 }>()
            .0
            .iter()
            .enumerate()
        {
            let mut run = 0u32;
            for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
                run += px[3] as u32;
                let k = y * STRIDE + x + 1;
                self.sat[k + STRIDE] = self.sat[k] + run as f32;
            }
        }
        Some(())
    }
    #[inline(always)]
    fn at(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0., W as f32 - 0.0001);
        let y = y.clamp(0., W as f32 - 0.0001);
        let i = x as usize;
        let j = y as usize;
        let a = x - i as f32;
        let b = y - j as f32;
        let p = j * STRIDE + i;
        let s = &self.sat;
        let top = s[p] + a * (s[p + 1] - s[p]);
        let bottom = s[p + STRIDE] + a * (s[p + STRIDE + 1] - s[p + STRIDE]);
        top + (bottom - top) * b
    }
    #[inline(always)]
    pub fn sample(&self, x: f32, y: f32, size: f32, width: f32) -> f32 {
        let scale = EM / size;
        let (x, y) = (MID + x * scale, MID + y * scale);
        let w = width * scale;
        let (l, r, t, b) = (x - 0.5 * w, x + 0.5 * w, y - 0.5 * w, y + 0.5 * w);
        ((self.at(l, t) - self.at(l, b) + self.at(r, b) - self.at(r, t)) / (255. * w * w))
            .clamp(0., 1.)
    }
}
