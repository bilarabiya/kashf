use crate::cut::{strip, Strip};
use crate::language::Language;
use crate::lines::{lines, Point};
use crate::net;
use crate::picture::{clean, Color};
use crate::repair::{repair, Line, Sign};
use crate::words::{gather, Row};
use rayon::prelude::*;

pub struct Reader {
    finder: net::Finder,
    reader: net::Reader,
    language: Language,
    names: Vec<String>,
    codes: Vec<char>,
}

struct Raw {
    line: Line,
    baseline: Vec<Point>,
    outline: Vec<Point>,
}

impl Reader {
    pub fn new() -> Self {
        let names: Vec<String> = include_str!("../data/letters.txt").split('\n').map(String::from).collect();
        let codes = names.iter().map(|name| if name.chars().count() == 1 { name.chars().next().unwrap() } else { '?' }).collect();
        let ((finder, reader), language) = rayon::join(
            || {
                rayon::join(
                    || net::Finder::new(&net::Weights::load(include_bytes!("../data/finder.bin"))),
                    || net::Reader::new(&net::Weights::load(include_bytes!("../data/reader.bin"))),
                )
            },
            || Language::new(include_bytes!("../data/language.bin")),
        );
        Reader { finder, reader, language, names, codes }
    }

    fn odds(&self, strip: &Strip) -> net::Tensor {
        let mut odds = self.reader.read(&strip.input);
        for row in odds.data.chunks_exact_mut(odds.c) {
            let most = row.iter().copied().fold(f32::MIN, f32::max);
            row.iter_mut().for_each(|v| *v = (*v - most).exp());
            let total: f32 = row.iter().sum();
            row.iter_mut().for_each(|v| *v /= total);
        }
        odds
    }

    fn raw(&self, page: &Color) -> Vec<Raw> {
        let gray = page.gray();
        lines(page, &self.finder)
            .into_par_iter()
            .filter_map(|line| {
                let strip = strip(&gray, &line)?;
                let odds = self.odds(&strip);
                let stretch = strip.input.w as f64 / odds.w as f64;
                let scale = strip.wide / (strip.input.w - 32) as f64;
                let place = |t: usize| ((t as f64 * stretch - 16.0) * scale).clamp(0.0, strip.wide - 1.0) + strip.start;
                let (mut signs, mut before): (Vec<Sign>, usize) = (Vec::new(), 0);
                for (t, row) in odds.data.chunks_exact(odds.c).enumerate() {
                    let code = (0..row.len()).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
                    let sure = row[code] as f64;
                    match signs.last_mut() {
                        Some(last) if code != 0 && code == before => (last.last, last.sure, last.right) = (t, last.sure.max(sure), place(t)),
                        _ if code != 0 => signs.push(Sign { letter: self.codes[code], first: t, last: t, sure, left: place(t), right: place(t) }),
                        _ => {}
                    }
                    before = code;
                }
                (!signs.is_empty()).then(|| Raw { line: Line::new(&self.names, signs, &odds.data), baseline: line.baseline, outline: line.outline })
            })
            .collect()
    }

    pub fn page(&self, picture: &Color) -> (Vec<Row>, u32) {
        let mut best = self.upright(picture);
        let mut view = None;
        for soft in [0.0, 1.2] {
            if trouble(&best) <= 0.15 {
                break;
            }
            let ready = clean(picture, soft);
            let tried = self.upright(&ready);
            if sure(&tried) > sure(&best) {
                (best, view) = (tried, Some(ready));
            }
        }
        let (picture, mut turn) = (view.as_ref().unwrap_or(picture), 0);
        if trouble(&best) > 0.4 {
            for by in [180, 90, 270] {
                let tried = self.upright(&picture.turned(by));
                if sure(&tried) > sure(&best) * 3 / 2 + 2 {
                    (best, turn) = (tried, by);
                }
                if turn > 0 && trouble(&best) < 0.25 {
                    break;
                }
            }
        }
        (best, turn)
    }

    fn upright(&self, picture: &Color) -> Vec<Row> {
        let mut rows = self.raw(picture);
        let (wide, middle) = (picture.w as f64, picture.w as f64 / 2.0);
        if wide > 1.15 * picture.h as f64 && rows.len() > 6 {
            let ends: Vec<Point> = rows.iter().map(|r| r.baseline.iter().fold((f64::MAX, f64::MIN), |b, p| (b.0.min(p.0), b.1.max(p.0)))).collect();
            let across = ends.iter().filter(|e| e.0 < middle - 0.06 * wide && e.1 > middle + 0.06 * wide).count() as f64;
            let share = ends.iter().filter(|e| e.0 + e.1 < 2.0 * middle).count() as f64 / rows.len() as f64;
            if across < 0.1 * rows.len() as f64 && 0.15 < share && share < 0.85 {
                let (left, right): (Vec<_>, Vec<_>) = rows.into_iter().zip(ends).partition(|(_, e)| e.0 + e.1 < 2.0 * middle);
                rows = right.into_iter().chain(left).map(|(row, _)| row).collect();
            }
        }
        let (lines, shapes): (Vec<Line>, Vec<(Vec<Point>, Vec<Point>)>) = rows.into_iter().map(|r| (r.line, (r.baseline, r.outline))).unzip();
        let changes = repair(&lines, &self.language);
        lines
            .iter()
            .zip(shapes)
            .enumerate()
            .map(|(n, (line, (baseline, outline)))| {
                let own: Vec<_> = changes.iter().filter(|c| c.line == n).collect();
                Row { words: gather(line, &own), height: height(&baseline, &outline), baseline }
            })
            .collect()
    }
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

fn sure(rows: &[Row]) -> usize {
    rows.iter().flat_map(|r| &r.words).filter(|w| !w.doubt && w.text.chars().filter(|c| ('\u{621}'..='\u{64a}').contains(c)).count() > 1).count()
}

fn trouble(rows: &[Row]) -> f64 {
    let words: Vec<_> = rows.iter().flat_map(|r| &r.words).collect();
    if words.len() < 15 {
        return if words.is_empty() { 0.0 } else { 0.5 };
    }
    words.iter().filter(|w| w.doubt || w.text.chars().count() < 2).count() as f64 / words.len() as f64
}

fn height(baseline: &[Point], outline: &[Point]) -> f64 {
    let mut line = baseline.to_vec();
    line.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |x: f64| {
        let n = line.partition_point(|p| p.0 < x);
        if n == 0 || n == line.len() {
            return line[n.min(line.len() - 1)].1;
        }
        let (a, b) = (line[n - 1], line[n]);
        a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
    };
    let mut above: Vec<f64> = outline.iter().map(|p| at(p.0) - p.1).filter(|&d| d > 0.0).collect();
    above.sort_by(f64::total_cmp);
    match above.len() {
        0 => 20.0,
        n if n % 2 == 1 => above[n / 2],
        n => (above[n / 2 - 1] + above[n / 2]) / 2.0,
    }
}
