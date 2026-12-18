//! Local, bounded beam search. Only glyphs that the raster matcher actually
//! proposed may be used. A missing observation stays unknown in every path.
use crate::search::Fit;
use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Idea {
    pub text: String,
    pub fit: usize,
    pub error: f32,
    pub evidence: String,
    pub changes: usize,
    pub score: f32,
}

impl Idea {
    pub fn weaker_than(&self, first: &Self) -> bool {
        (self.score - first.score) * self.text.chars().count() as f32 > 1.
    }
}
fn lexicon() -> &'static HashMap<&'static str, f32> {
    static LEX: OnceLock<HashMap<&str, f32>> = OnceLock::new();
    LEX.get_or_init(|| {
        let mut scores: HashMap<&str, f32> = HashMap::with_capacity(180_000);
        // Each source has its own scale. Look up modern phrases as a back-off
        // only. Existing entries and single-character priors stay unchanged.
        for (data, scale) in [
            (include_str!("words.txt"), 1.0),
            (include_str!("everyday.txt"), 1.65),
        ] {
            for line in data.lines() {
                if let Some((word, freq)) = line.split_once(' ')
                    && let Ok(n) = freq.parse::<f32>()
                {
                    scores.entry(word).or_insert((scale * n).ln_1p());
                }
            }
        }
        scores
    })
}
#[derive(Default, Clone)]
struct Path {
    text: String,
    joined: crate::english::Joined,
    visual: f32,
    context: f32,
    squared: f32,
    valid: usize,
}
impl Path {
    fn score(&self) -> f32 {
        self.visual - self.context
    }
}
struct Clues<'a> {
    tokens: Vec<&'a str>,
    pattern: Vec<char>,
}
impl<'a> Clues<'a> {
    fn new(s: &'a str) -> Self {
        let s = s.trim();
        let pattern = if s.contains(['?', '？']) {
            s.chars().filter(|c| !c.is_whitespace()).collect()
        } else {
            vec![]
        };
        let tokens = if pattern.is_empty() {
            s.split(|c: char| c.is_whitespace() || "，、,。".contains(c))
                .filter(|s| !s.is_empty())
                .take(32)
                .collect()
        } else {
            vec![]
        };
        Self { tokens, pattern }
    }
}
fn prior(c: char) -> f32 {
    if c.is_ascii_alphanumeric() {
        return 0.28;
    }
    if c == '?' {
        return 0.;
    }
    let f = lexicon()
        .get(c.encode_utf8(&mut [0; 4]) as &str)
        .copied()
        .unwrap_or(0.);
    0.104 * (f - 8.).clamp(-5., 5.)
}
fn suffix(text: &str) -> (f32, &str) {
    let mut best = (0.0, "");
    for (k, (start, _)) in text.char_indices().rev().take(6).enumerate().skip(1) {
        let s = &text[start..];
        if let Some(&freq) = lexicon().get(s) {
            let v = (0.45 + 0.23 * freq + 0.63 * (k - 1) as f32).min(4.2);
            if v > best.0 {
                best = (v, s)
            }
        }
        if k == 2 {
            // Productive spoken patterns can span a word boundary, where
            // overlapping dictionary bigrams may otherwise dominate.
            let mut chars = s.chars();
            let a = chars.next().unwrap();
            let b = chars.next().unwrap();
            let c = chars.next().unwrap();
            let verb="说问看试想查听等找讲跑改发用读搜拿打写做买吃玩回记点学算帮调选猜拍测比聊谈换开关装放走弹提数洗".contains(a);
            if verb && ((b == '一' && c == '下') || (a == c && "没不".contains(b))) && best.0 < 3.85
            {
                best = (3.85, s)
            }
        }
        if k == 1 {
            let mut pair = s.chars();
            let a = pair.next().unwrap();
            let b = pair.next().unwrap();
            let structure = if "我你他她它谁您咱".contains(a) && "的们".contains(b) {
                2.7
            } else if a.is_ascii_digit()
                && "年月日号时分秒元个点次天周岁页章节期集名位层".contains(b)
            {
                1.7
            } else if ("年月".contains(a) && b.is_ascii_digit())
                || ("还都也又并却从".contains(a) && "没不在是有要".contains(b))
            {
                1.1
            } else if "没不".contains(a) && "去来能好做说到过看会要是想得".contains(b)
            {
                0.95
            } else if a.is_ascii_digit() && b.is_ascii_digit() {
                0.26
            } else {
                0.
            };
            if structure > best.0 {
                best = (structure, s)
            }
        }
    }
    best
}
fn clue_bonus(s: &str, c: char, i: usize, len: usize, clues: &Clues) -> f32 {
    if clues.pattern.len() == len {
        return if c != '?' && clues.pattern[i] == c {
            3.6
        } else {
            0.
        };
    }
    if c == '?' {
        return 0.;
    }
    let mut value = 0.0f32;
    for &t in &clues.tokens {
        if s.ends_with(t) {
            value = value.max(3.0 + (t.chars().count().min(6) as f32) * 0.65)
        } else if t.contains(c) {
            value = value.max(0.72)
        }
    }
    value
}
fn explain(text: &str, clues: &Clues, n: usize) -> String {
    let mut words = Vec::new();
    let mut hint = false;
    for (i, (j, c)) in text.char_indices().enumerate() {
        let s = &text[..j + c.len_utf8()];
        let (v, w) = suffix(s);
        if v >= 0.85
            && !w.chars().any(|c| c.is_ascii_digit())
            && !words.contains(&w)
            && words.len() < 5
        {
            words.push(w);
        }
        if clue_bonus(s, c, i, n, clues) > 0. {
            hint = true
        }
    }
    let mut why = if words.is_empty() {
        "按字形和字频".into()
    } else {
        format!("搭配  {}", words.join(" · "))
    };
    if hint {
        why.push_str("  ·  线索")
    }
    why
}

pub fn rank(fits: &[Fit], hint: &str, stop: &AtomicBool) -> Result<Vec<Idea>, String> {
    let clues = Clues::new(hint);
    let mut answers = vec![];
    let min = fits.first().ok_or("没有可用的字形结果")?.loss;
    for (idx, fit) in fits.iter().enumerate() {
        let n = fit.report.cells.len();
        if fit.loss > min + 0.055 {
            continue;
        }
        let raw = fit.report.text();
        let tags = raw.contains('#');
        let use_words = !fit.opts.filenames()
            && crate::english::enabled(&fit.opts.alphabet)
            && !fit.report.native_widths.is_empty()
            && (tags || fit.opts.rows[0].side > 3.2 * fit.opts.grid.block as f32);
        let address = use_words && raw.contains("://");
        let joined = use_words
            && n >= 10
            && raw.bytes().all(|c| c.is_ascii_alphabetic())
            && raw.bytes().filter(u8::is_ascii_lowercase).count() * 4 >= n * 3;
        let boundary = |c: char| {
            !c.is_ascii() || matches!(c, ' ' | '#') || (address && c.is_ascii_punctuation())
        };
        let mut beam = vec![Path::default()];
        for (i, cell) in fit.report.cells.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return Err("已停止匹配".into());
            }
            if cell.blank || cell.top.is_empty() {
                for path in &mut beam {
                    path.text.push('?')
                }
                continue;
            }
            let end_word = use_words
                && fit
                    .report
                    .cells
                    .get(i + 1)
                    .and_then(|c| c.top.first())
                    .is_none_or(|c| boundary(c.ch));
            let best = cell.top[0].error.powi(2);
            let scale = (0.00095 + 0.39 * best).min(0.0045);
            // Trust extremely close matches on the fully re-rendered strip.
            let scale = if fit.report.native_centers.is_empty() {
                scale
            } else {
                scale.min(0.00018 + 0.92 * best)
            };
            let mut next = Vec::with_capacity(beam.len() * cell.top.len());
            for item in &cell.top {
                let c = item.ch;
                let loss = (item.error.powi(2) - best) / scale;
                let common = if c.is_ascii_punctuation() || c == ' ' {
                    0.28
                } else {
                    prior(c)
                };
                for p in &beam {
                    let mut v = p.clone();
                    v.text.push(c);
                    v.squared += item.error.powi(2);
                    v.valid += 1;
                    v.visual += loss;
                    v.context += common + suffix(&v.text).0 + clue_bonus(&v.text, c, i, n, &clues);
                    if joined {
                        v.context += v.joined.advance(&v.text);
                    } else if end_word && c.is_ascii_alphabetic() {
                        let last = v.text.rsplit(boundary).next().unwrap_or_default();
                        v.context += if tags
                            && v.text.strip_suffix(last).is_some_and(|s| s.ends_with('#'))
                        {
                            crate::english::tag_bonus(last)
                        } else {
                            crate::english::bonus(last)
                        };
                    }
                    if address
                        && c == '/'
                        && (v.text.ends_with("https://") || v.text.ends_with("http://"))
                    {
                        v.context += 2.
                    }
                    next.push(v)
                }
            }
            next.sort_by(|a, b| a.score().total_cmp(&b.score()));
            next.truncate(64);
            beam = next;
        }
        for p in beam.into_iter().take(10) {
            // Use per-glyph costs across different proposed line lengths.
            let score = (fit.loss - min) * 64. + p.score() / n.max(1) as f32;
            let changes = p
                .text
                .chars()
                .zip(raw.chars())
                .filter(|(a, b)| a != b)
                .count();
            let error = (p.squared / p.valid.max(1) as f32).sqrt();
            let mut evidence = explain(&p.text, &clues, n);
            if joined {
                evidence = "连续英文 · 字形与词表".to_owned();
            } else if use_words
                && let Some(word) = p
                    .text
                    .split(boundary)
                    .find(|s| crate::english::bonus(s) > 0.)
            {
                evidence = format!("英文词表 {word} · {evidence}");
            }
            answers.push(Idea {
                score,
                error,
                fit: idx,
                changes,
                evidence,
                text: p.text,
            });
        }
    }
    answers.sort_by(|a, b| {
        a.score
            .total_cmp(&b.score)
            .then(a.error.total_cmp(&b.error))
            .then(a.text.cmp(&b.text))
    });
    let mut unique = std::collections::HashSet::new();
    answers.retain(|a| unique.insert(a.text.clone()));
    answers.truncate(5);
    if answers.is_empty() {
        return Err("没有可比较的整句结果".into());
    }
    Ok(answers)
}
