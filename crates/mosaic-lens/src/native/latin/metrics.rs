//! Design-space advances. A high resolution memory font avoids GDI's
//! per-character rounding of pixel advances at the final small point size.
use super::*;
pub(super) const SUB: i32 = 16;

pub(super) fn design_widths(bank: &Bank, style: Style) -> Option<Vec<i32>> {
    let name: Vec<_> = format!("{}\0", style.family).encode_utf16().collect();
    let mut widths = vec![style.em * SUB; bank.chars.len()];
    // SAFETY: only the local memory DC and the selected local font are used.
    // Extents are returned into a stack-allocated SIZE for one UTF-16 unit.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let font = CreateFontW(
            -2048,
            0,
            0,
            0,
            style.weight,
            0,
            0,
            0,
            if style.family == YAHEI { 134 } else { 1 },
            0,
            0,
            5,
            0,
            name.as_ptr(),
        );
        if font.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, font);
        for (i, &c) in bank
            .chars
            .iter()
            .enumerate()
            .take_while(|(_, c)| c.is_ascii())
        {
            let mut size = std::mem::zeroed::<windows_sys::Win32::Foundation::SIZE>();
            if GetTextExtentPoint32W(dc, &(c as u16), 1, &mut size) != 0 {
                widths[i] =
                    ((size.cx * style.em * SUB + 1024) / 2048).clamp(SUB, (style.em + 4) * SUB);
            } else {
                widths[i] = bank.advances[i] * SUB
            }
        }
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
    }
    Some(widths)
}

impl Matcher<'_> {
    pub(super) fn unit(&self) -> i32 {
        if self.design.is_some() { SUB } else { 1 }
    }
    pub(super) fn width(&self, id: usize) -> i32 {
        self.design.map_or(self.bank.advances[id], |a| a[id])
    }
    pub(super) fn glyph(&self, id: usize, phase: i32) -> Glyph {
        let unit = self.unit();
        if unit == 1 {
            return self.raster(id, phase);
        }
        let b = self.strip.band.step;
        let advance = self.width(id);
        let n = ((phase + advance + b * unit - 1) / (b * unit)) as usize;
        let mut g = self.raster(id, phase / unit);
        g.advance = advance;
        g.columns.resize(n, EMPTY);
        let weight = (phase % unit) as f32 / unit as f32;
        if weight > 0. {
            let next = self.raster(id, phase / unit + 1);
            for (j, v) in g.columns.iter_mut().enumerate() {
                let alt = next.columns.get(j).unwrap_or(&EMPTY);
                for k in 0..self.strip.h {
                    v[k] += weight * (alt[k] - v[k])
                }
            }
        }
        g
    }
}

// Remove a likely one-pixel underline from block averages. It must be
// continuous across many columns and have the expected coverage floor.
pub(super) fn underline(cols: &mut [Column], h: usize, b: i32) -> bool {
    if h < 4 || b < 3 || cols.len() < 20 {
        return false;
    }
    let floor = 1. / b as f32;
    let mut start = 0;
    let mut found = false;
    for end in 0..=cols.len() {
        if end < cols.len() && cols[end][h - 1] > floor * 0.67 {
            continue;
        }
        if end - start >= 18 {
            let mut values: Vec<_> = cols[start..end].iter().map(|c| c[h - 1]).collect();
            values.sort_unstable_by(f32::total_cmp);
            let low = values[values.len() / 12];
            if (0.76 * floor..=1.23 * floor).contains(&low) && values.len() * 3 >= cols.len() {
                let amount = low.max(floor * 0.92).min(floor * 0.99);
                for c in &mut cols[start..end] {
                    c[h - 1] = (c[h - 1] - amount).max(0.)
                }
                found = true
            }
        }
        start = end + 1
    }
    found
}
