//! Test another segmentation if it has both a dictionary entry and close
//! pixel evidence. Always keep the unconstrained, case-sensitive solution.
use super::*;

impl Matcher<'_> {
    pub(super) fn resegment(&self, raw: &Solution, stop: &AtomicBool) -> Option<Solution> {
        let s = self.strip;
        let b = s.band.step * self.unit();
        let token = |c: char| {
            if s.underlined {
                c.is_ascii_alphabetic()
            } else {
                c.is_ascii()
            }
        };
        let mut ids = [usize::MAX; 128];
        for (id, &c) in self.bank.chars.iter().enumerate() {
            if c.is_ascii() {
                ids[c as usize] = id
            }
        }
        if (b'a'..=b'z').any(|c| ids[c as usize] == usize::MAX) {
            return None;
        }
        let mut letters = raw.letters.clone();
        let mut delta = 0.;
        let mut changed = false;
        let mut i = letters.len();
        while i > 0 {
            let end = i;
            if !token(self.bank.chars[letters[i - 1].1]) {
                i -= 1;
                continue;
            }
            while i > 0 && token(self.bank.chars[letters[i - 1].1]) {
                i -= 1
            }
            let run = &letters[i..end];
            if !(3..=18).contains(&run.len())
                || run
                    .iter()
                    .any(|&(_, id)| !self.bank.chars[id].is_ascii_alphabetic())
            {
                continue;
            }
            let left = run[0].0;
            let &(last, id) = run.last()?;
            let right = last + self.width(id);
            let first = left.max(0) / b;
            let last = (right + b - 1).div_euclid(b).min(s.cols.len() as i32);
            if last - first < 4 {
                continue;
            }
            let mut target = s.cols[first as usize..last as usize].to_vec();
            let apply = |pred: &mut [Column], x: i32, id: usize| {
                let g = self.glyph(id, x.rem_euclid(b));
                for (j, col) in g.columns.iter().enumerate() {
                    if let Some(p) = pred.get_mut((x.div_euclid(b) - first + j as i32) as usize) {
                        for v in 0..s.h {
                            p[v] -= col[v]
                        }
                    }
                }
            };
            for &(x, id) in letters[..i].iter().chain(&letters[end..]) {
                apply(&mut target, x, id)
            }
            let loss = |letters: &[(i32, usize)]| {
                let mut pred = target.clone();
                for &(x, id) in letters {
                    apply(&mut pred, x, id)
                }
                pred.iter()
                    .flat_map(|v| v[..s.h].iter())
                    .map(|d| d * d)
                    .sum::<f32>()
            };
            let orig = loss(run);
            let n = (target.len() * s.h) as f32;
            if orig < (if s.underlined { 0.00008 } else { 0.00032 }) * n {
                continue;
            }
            let mut best = (orig + 0.00125 * n, vec![]);
            let scheme = s.underlined
                && letters
                    .get(end..end + 3)
                    .is_some_and(|p| p.iter().map(|v| self.bank.chars[v.1]).eq("://".chars()));
            let mut trial = Vec::with_capacity(16);
            for (index, &(word, _)) in crate::english::words().iter().enumerate() {
                if index % 512 == 0 && stop.load(Ordering::Relaxed) {
                    return None;
                }
                if word.len().abs_diff(run.len()) > 3
                    || (scheme && !matches!(word, "http" | "https" | "ftp"))
                {
                    continue;
                }
                let mut x = 0;
                trial.clear();
                for ch in word.bytes() {
                    let id = ids[ch as usize];
                    trial.push((x, id));
                    x += self.width(id);
                }
                let origin = if i == 0 || scheme { right - x } else { left };
                if (origin - left).abs() > b / 2
                    || (i == 0 && origin.abs() >= b)
                    || ((origin + x - right).abs() > if s.underlined { self.unit() } else { 0 }
                        && (end != letters.len() || (origin + x - right).abs() > b / 2))
                {
                    continue;
                }
                for (x, _) in &mut trial {
                    *x += origin
                }
                let sq = loss(&trial);
                if sq < best.0 && sq < 0.0032 * n {
                    best = (sq, trial.clone())
                }
            }
            if !best.1.is_empty() && best.1 != run && letters.len() + best.1.len() <= 64 + run.len()
            {
                delta += best.0 - orig;
                letters.splice(i..end, best.1);
                changed = true;
            }
        }
        changed.then(|| Solution {
            letters,
            score: (raw.score.powi(2) + delta / s.norm()).max(0.).sqrt(),
        })
    }
}
