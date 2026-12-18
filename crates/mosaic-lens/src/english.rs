//! Filtered, alphabetically sorted plain English words (see THIRD_PARTY_NOTICES).
use std::sync::OnceLock;

pub(crate) fn words() -> &'static [(&'static str, u32)] {
    static WORDS: OnceLock<Vec<(&str, u32)>> = OnceLock::new();
    WORDS.get_or_init(|| {
        include_str!("english.txt")
            .lines()
            .filter_map(|s| {
                let (word, frequency) = s.split_once(' ')?;
                Some((word, frequency.parse().ok()?))
            })
            .collect()
    })
}

pub(crate) fn enabled(mode: &str) -> bool {
    matches!(mode, "auto" | "all" | "english" | "zh_en")
}

// Weighted word breaks for lowercase names with no separators. Carry the
// best score at each of the last 16 byte boundaries. A character may be
// skipped at zero cost, so unknown names never have to be dictionary words.
#[derive(Clone, Default)]
pub(crate) struct Joined([f32; 17]);
impl Joined {
    pub(crate) fn advance(&mut self, s: &str) -> f32 {
        let n = s.len();
        let before = self.0[(n - 1) % 17];
        let mut best = before;
        for len in 3..=n.min(16) {
            let Some(word) = s.get(n - len..) else {
                continue;
            };
            if !word.bytes().all(|c| c.is_ascii_lowercase()) {
                break;
            }
            if let Ok(i) = words().binary_search_by_key(&word, |v| v.0) {
                let value = (len as f32 - 2.) * 1.15 + (words()[i].1 as f32).ln().min(10.) * 0.07;
                best = best.max(self.0[(n - len) % 17] + value);
            }
        }
        self.0[n % 17] = best;
        best - before
    }
}

// A hashtag can join two words without a separator. Require evidence for
// both halves, so a common suffix cannot validate an arbitrary prefix.
pub(crate) fn tag_bonus(word: &str) -> f32 {
    let mut best = bonus(word);
    if (8..=28).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphabetic()) {
        for split in 4..=word.len() - 4 {
            let (a, b) = word.split_at(split);
            let (a, b) = (bonus(a), bonus(b));
            if a > 0. && b > 0. {
                best = best.max((a + b - 1.5).min(6.));
            }
        }
    }
    best
}

pub(crate) fn bonus(word: &str) -> f32 {
    if !(3..=16).contains(&word.len()) || !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return 0.;
    }
    let lower = word.to_ascii_lowercase();
    let Ok(k) = words().binary_search_by_key(&lower.as_str(), |x| x.0) else {
        return 0.;
    };
    let freq = words()[k].1 as f32;
    let mut v = (0.55 * word.len() as f32 + 0.24 * freq.ln()).min(6.);
    if word.as_bytes()[1..].iter().any(|b| b.is_ascii_uppercase()) {
        v *= 0.35
    }
    v
}
#[cfg(test)]
mod tests {
    use super::Joined;

    fn score(text: &str) -> f32 {
        let mut state = Joined::default();
        (1..=text.len())
            .map(|end| state.advance(&text[..end]))
            .sum()
    }

    #[test]
    fn score_disjoint_words_and_allow_unknown_suffixes() {
        let sum = score("green") + score("pepper");
        assert!(sum > 0.);
        assert!((score("greenpepper") - sum).abs() < 0.001);
        assert!(score("greenpepper") > score("greenpepxer"));
        assert!((score("greenpepperqzxq") - sum).abs() < 0.001);
        assert!((score("greenpeppergreenpepper") - sum * 2.).abs() < 0.001);
    }
}
