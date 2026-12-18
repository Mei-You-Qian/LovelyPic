//! Native GPUI canvas and reversible image coordinates. The matcher only ever
//! sees the original image, even when the preview must be scaled down.
use crate::layout::{Grid, Row};
use gpui_kit::*;
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Default, Clone, Copy)]
pub struct Mapping {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub mx: f32,
    pub my: f32,
}
impl Mapping {
    pub fn local(self, p: Point<Pixels>) -> (f32, f32) {
        (
            (f32::from(p.x) - self.x) / self.z,
            (f32::from(p.y) - self.y) / self.z,
        )
    }
    fn rect(self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        rect(
            self.x + x * self.z,
            self.y + y * self.z,
            w * self.z,
            h * self.z,
        )
    }
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}
#[derive(Default, Clone, Copy)]
pub enum Fit {
    Full,
    #[default]
    Tiles,
    Custom(f32, f32, f32),
}
#[derive(Clone, Copy)]
pub struct Drag {
    pub start: Point<Pixels>,
    pub end: Point<Pixels>,
    pub pan: bool,
    pub append: bool,
    pub map: Mapping,
}
#[derive(Default, Clone)]
pub struct View {
    pub map: Rc<Cell<Mapping>>,
    pub fit: Fit,
    pub drag: Option<Drag>,
    pub grid: bool,
}
impl View {
    pub fn zoom(&mut self, factor: f32, anchor: Option<Point<Pixels>>) {
        let m = self.map.get();
        if m.z <= 0. {
            return;
        }
        let p = anchor.unwrap_or(point(px(m.mx), px(m.my)));
        let (a, b) = m.local(p);
        let z = (m.z * factor).clamp(0.02, 28.);
        self.fit = Fit::Custom(
            a + (m.mx - f32::from(p.x)) / z,
            b + (m.my - f32::from(p.y)) / z,
            z,
        )
    }
    pub fn motion(&mut self, p: Point<Pixels>) {
        let Some(d) = &mut self.drag else { return };
        d.end = p;
        if d.pan {
            let m = d.map;
            self.fit = Fit::Custom(
                (m.mx - m.x + f32::from(d.start.x - p.x)) / m.z,
                (m.my - m.y + f32::from(d.start.y - p.y)) / m.z,
                m.z,
            )
        }
    }
    fn map_for(&self, b: Bounds<Pixels>, w: f32, h: f32, rows: &[Row]) -> Mapping {
        let (vw, vh) = (f32::from(b.size.width), f32::from(b.size.height));
        let (mx, my) = (
            f32::from(b.origin.x) + vw * 0.5,
            f32::from(b.origin.y) + vh * 0.5,
        );
        let fit = |w: f32, h: f32| ((vw - 50.) / w).min((vh - 46.) / h).clamp(0.02, 14.);
        let (cx, cy, z) = match self.fit {
            Fit::Tiles if !rows.is_empty() => {
                let (mut l, mut r, mut t, mut bot) = (w, 0f32, h, 0f32);
                for row in rows {
                    l = l.min(row.x - row.pitch * 0.5);
                    r = r.max(row.cx(row.count - 1) + row.pitch * 0.5);
                    t = t.min(row.y - row.side * 0.5);
                    bot = bot.max(row.y + row.side * 0.5);
                }
                (
                    (l + r + 1.) / 2.,
                    (t + bot + 1.) / 2.,
                    fit((r - l) * 1.16, (bot - t) * 1.48),
                )
            }
            Fit::Custom(x, y, z) => (x.clamp(0., w), y.clamp(0., h), z),
            _ => (w / 2., h / 2., fit(w, h)),
        };
        Mapping {
            x: mx - z * cx,
            y: my - cy * z,
            z,
            mx,
            my,
        }
    }
    pub fn surface(
        &self,
        image: Arc<RenderImage>,
        size_px: (u32, u32),
        rows: Vec<Row>,
        grids: Vec<Grid>,
        active: usize,
        selection: Option<(usize, Vec<f32>, Vec<f32>)>,
    ) -> impl IntoElement {
        let view = self.clone();
        let (current, centers, widths) =
            selection.map_or((None, Vec::new(), Vec::new()), |(i, c, w)| (Some(i), c, w));
        canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let (w, h) = (size_px.0 as f32, size_px.1 as f32);
                let m = view.map_for(b, w, h, &rows);
                view.map.set(m);
                window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
                    let bounds = m.rect(0., 0., w, h);
                    let _ = window.paint_image(b, bounds, px(0.).into(), image, 0, false);
                    let mut label = 0;
                    for (ri, r) in rows.iter().enumerate() {
                        let grid = grids[ri];
                        let cell_width = r.pitch.min(r.side);
                        let col = if ri == active { 0x16b999ff } else { 0x377ff3cc };
                        let left =
                            r.x + 0.5 - widths.get(label).copied().unwrap_or(cell_width) * 0.5;
                        let top = r.y + 0.5 - r.side * 0.5;
                        let right = r.cx(r.count - 1)
                            + 0.5
                            + widths
                                .get(label + r.count - 1)
                                .copied()
                                .unwrap_or(cell_width)
                                * 0.5;
                        let bot = top + r.side;
                        if view.grid && grid.block as f32 * m.z > 3. {
                            let step = grid.block.max(1) as i32;
                            let first = |p: f32, offset: u32| {
                                let v = p.ceil() as i32;
                                v + (offset as i32 - v).rem_euclid(step)
                            };
                            let xmin = left.max((f32::from(b.left()) - m.x) / m.z);
                            let xmax = right.min((f32::from(b.right()) - m.x) / m.z);
                            let ymin = top.max((f32::from(b.top()) - m.y) / m.z);
                            let ymax = bot.min((f32::from(b.bottom()) - m.y) / m.z);
                            for x in
                                (first(xmin, grid.ox)..xmax.ceil() as i32).step_by(step as usize)
                            {
                                window.paint_quad(fill(
                                    m.rect(x as f32, top, 0.9 / m.z, r.side),
                                    rgba(0x88ffe893),
                                ));
                            }
                            for y in
                                (first(ymin, grid.oy)..ymax.ceil() as i32).step_by(step as usize)
                            {
                                window.paint_quad(fill(
                                    m.rect(left, y as f32, right - left, 0.9 / m.z),
                                    rgba(0x88ffe893),
                                ));
                            }
                        }
                        for k in 0..r.count {
                            let focus = current == Some(label);
                            let cell_x = centers.get(label).copied().unwrap_or_else(|| r.cx(k));
                            let cell_width = widths.get(label).copied().unwrap_or(cell_width);
                            let cell =
                                m.rect(cell_x + 0.5 - cell_width * 0.5, top, cell_width, r.side);
                            window.paint_quad(quad(
                                cell,
                                px(2.),
                                transparent_black(),
                                px(if focus { 2.8 } else { 1.25 }),
                                rgba(if focus { 0xffad22ff } else { col }),
                                Default::default(),
                            ));
                            label += 1;
                        }
                    }
                    if let Some(d) = view.drag.filter(|d| !d.pan) {
                        let a = d.start;
                        let c = d.end;
                        let r = Bounds::new(
                            point(a.x.min(c.x), a.y.min(c.y)),
                            size((a.x - c.x).abs(), (a.y - c.y).abs()),
                        );
                        window.paint_quad(quad(
                            r,
                            px(1.),
                            rgba(0x21c9a431),
                            px(1.7),
                            rgb(0x03a983),
                            Default::default(),
                        ));
                    }
                });
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fit, View, point, px, rect};
    #[test]
    fn zoom_preserves_cursor() {
        let mut v = View {
            fit: Fit::Full,
            ..Default::default()
        };
        let b = rect(103., 55., 650., 400.);
        let a = point(px(340.), px(218.));
        let m = v.map_for(b, 720., 480., &[]);
        v.map.set(m);
        v.zoom(1.7, Some(a));
        let after = v.map_for(b, 720., 480., &[]).local(a);
        let before = m.local(a);
        assert!((after.0 - before.0).abs() + (after.1 - before.1).abs() < 0.001);
    }
}
