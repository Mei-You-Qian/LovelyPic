use crate::{glyph::Raster, solver::Mode};
use image::{Rgb, RgbImage};
use ttf_parser::Face;

// A labelled, synthetic test case. The matching code never receives the text.
pub const EXAMPLE: &[&str] = &["春风又绿江南岸", "山海2026"];

pub fn example(bytes: &[u8]) -> Result<RgbImage, String> {
    render(bytes, EXAMPLE, 6, 2, 3, Mode::Center, true)
}
pub fn render(
    bytes: &[u8],
    lines: &[&str],
    block: i32,
    ox: i32,
    oy: i32,
    mode: Mode,
    light: bool,
) -> Result<RgbImage, String> {
    let f = Face::parse(bytes, 0).map_err(|_| "所选字体不可用")?;
    let count = lines.iter().map(|s| s.chars().count()).max().unwrap_or(0);
    let w = (count as i32 + 1) * 84;
    let h = (lines.len() as i32 + 1) * 84;
    let mut im = RgbImage::from_pixel(
        w as u32,
        h as u32,
        Rgb(if light { [246, 248, 252] } else { [33, 39, 59] }),
    );
    let mut ras = Raster::new();
    for (ri, s) in lines.iter().enumerate() {
        let mut bg = if ri % 2 == 0 {
            [39, 61, 123]
        } else {
            [17, 117, 111]
        };
        let mut fg = [255, 255, 255];
        if !light {
            std::mem::swap(&mut bg, &mut fg);
        }
        for (ci, ch) in s.chars().enumerate() {
            ras.draw(&f, ch)
                .ok_or_else(|| format!("当前字体缺少示例字符「{ch}」"))?;
            let x0 = (w - s.chars().count() as i32 * 84) / 2 + ci as i32 * 84 + 7;
            let y0 = 49 + ri as i32 * 84;
            let sp = |v: i32, origin: i32| {
                let k = v - (v - origin).rem_euclid(block);
                match mode {
                    Mode::Center => (k + block / 2) as f32,
                    Mode::Average => k as f32 + (block - 1) as f32 / 2.,
                    Mode::Corner => k as f32,
                }
            };
            for y in y0..y0 + 70 {
                for x in x0..x0 + 70 {
                    let alpha = ras.sample(
                        sp(x, ox) - x0 as f32 - 34.5,
                        sp(y, oy) - y0 as f32 - 34.5,
                        42.5,
                        if mode == Mode::Average {
                            block as f32
                        } else {
                            1.
                        },
                    );
                    let col = std::array::from_fn(|k| {
                        (bg[k] as f32 * (1. - alpha) + fg[k] as f32 * alpha).round() as u8
                    });
                    im.put_pixel(x as u32, y as u32, Rgb(col));
                }
            }
        }
    }
    Ok(im)
}
