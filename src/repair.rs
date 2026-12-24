use crate::language::{fold, fold_letter, glue, Language, Map, START};
use crate::tables::{code, letter, size, Key, OTHER, SPACE};
use rayon::prelude::*;

const WEIGHT: f64 = 0.35;
const SOUND: f64 = 1.0;
const BREAK: &str = ".،؛:؟!()«»[]";
const NEVER: f64 = -1e9;

#[derive(Clone, Copy)]
pub struct Sign {
    pub letter: char,
    pub first: usize,
    pub last: usize,
    pub sure: f64,
    pub left: f64,
    pub right: f64,
}

pub struct Token {
    word: Key,
    first: usize,
    last: usize,
    stop: bool,
    sure: f64,
    gap: bool,
    from: usize,
    to: usize,
}

type Paths = [Option<Vec<f32>>; 38];

pub struct Line {
    pub signs: Vec<Sign>,
    pub tokens: Vec<Token>,
    blank: Vec<f32>,
    loose: Paths,
    exact: Paths,
}

pub struct Change {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub words: Vec<Key>,
    pub changed: bool,
    pub doubt: bool,
}

fn mark(c: char) -> bool {
    matches!(c, '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}')
}

fn arabic(c: char) -> bool {
    matches!(c, '\u{621}'..='\u{652}' | '\u{670}')
}

fn alone(name: &str) -> Option<char> {
    let mut all = name.chars();
    all.next().filter(|_| all.next().is_none())
}

impl Line {
    pub fn new(names: &[String], mut signs: Vec<Sign>, odds: &[f32]) -> Self {
        let codes = names.len();
        let steps = odds.len() / codes;
        signs.reverse();
        let mut blank: Vec<f32> = (0..steps).map(|t| odds[t * codes]).collect();
        let (mut loose, mut exact): (Paths, Paths) = (std::array::from_fn(|_| None), std::array::from_fn(|_| None));
        let pour = |to: &mut Option<Vec<f32>>, n: usize| {
            let to = to.get_or_insert_with(|| vec![1e-9; steps]);
            to.iter_mut().enumerate().for_each(|(t, v)| *v += odds[t * codes + n]);
        };
        for (n, name) in names.iter().enumerate().skip(1) {
            let Some(c) = alone(name) else { continue };
            if mark(c) {
                blank.iter_mut().enumerate().for_each(|(t, v)| *v += odds[t * codes + n]);
            }
            let place = code(c);
            if place != OTHER {
                pour(&mut loose[fold_letter(place) as usize], n);
                pour(&mut exact[place as usize], n);
            }
        }
        exact[SPACE as usize].get_or_insert_with(|| vec![1e-9; steps]);
        blank.iter_mut().for_each(|v| *v = v.min(1.0) + 1e-9);
        let mut made = Line { signs, tokens: Vec::new(), blank, loose, exact };
        made.cut();
        made
    }

    fn cut(&mut self) {
        let (signs, long) = (&self.signs, self.signs.len());
        let mut from = 0;
        while from < long {
            if !arabic(signs[from].letter) {
                from += 1;
                continue;
            }
            let to = (from..long).find(|&n| !arabic(signs[n].letter)).unwrap_or(long);
            let word = signs[from..to].iter().filter(|s| !mark(s.letter)).take(20).enumerate().map(|(n, s)| (code(s.letter) as Key) << (6 * n)).sum();
            if word != 0 {
                let first = if to < long { signs[to].last + 1 } else { 0 };
                let last = if from > 0 { signs[from - 1].first } else { self.blank.len() };
                self.tokens.push(Token {
                    word,
                    first: first.min(signs[to - 1].first),
                    last: last.max(signs[from].last + 1),
                    stop: signs[to..].iter().find(|s| !s.letter.is_whitespace()).is_some_and(|s| BREAK.contains(s.letter)),
                    sure: signs[from..to].iter().map(|s| s.sure).fold(f64::MAX, f64::min),
                    gap: to < long && signs[to].letter == ' ',
                    from,
                    to,
                });
            }
            from = to;
        }
    }

    fn fit(&self, word: Key, first: usize, last: usize, paths: &Paths) -> f64 {
        let long = size(word);
        let mut rows: Vec<(&[f32], bool)> = vec![(&self.blank, false)];
        for n in 0..long {
            let place = letter(word, long - 1 - n);
            let Some(Some(path)) = paths.get(place as usize) else { return -99.0 };
            rows.push((path, n > 0 && letter(word, long - n) != place));
            rows.push((&self.blank, false));
        }
        let many = rows.len();
        let mut now = vec![0.0f64; many];
        (now[0], now[1]) = (rows[0].0[first] as f64, rows[1].0[first] as f64);
        let mut total = 0.0;
        for t in first + 1..last {
            let mut most = 0.0f64;
            for n in (0..many).rev() {
                let mut came = now[n];
                if n > 0 {
                    came += now[n - 1];
                }
                if rows[n].1 {
                    came += now[n - 2];
                }
                now[n] = came * rows[n].0[t] as f64;
                most = most.max(now[n]);
            }
            if most <= 0.0 {
                return NEVER;
            }
            if most < 1e-60 {
                total += most.ln();
                now.iter_mut().for_each(|v| *v /= most);
            }
        }
        let end = now[many - 1] + now[many - 2];
        if end > 0.0 { total + end.ln() } else { NEVER }
    }

    fn search(&self, first: usize, last: usize, language: &Language, few: usize) -> Vec<Key> {
        const WIDTH: usize = 24;
        let mut beams: Vec<(Key, f64, f64)> = vec![(START, 1.0, 0.0)];
        let mut places: Map<usize> = Map::default();
        for t in first..last {
            let blank = self.blank[t] as f64;
            let likely: Vec<(u8, f64)> = (1..38u8).filter_map(|c| self.loose[c as usize].as_ref().map(|p| (c, p[t] as f64))).filter(|(_, v)| *v > 2e-4).collect();
            let mut fresh: Vec<(Key, f64, f64)> = Vec::with_capacity(128);
            places.clear();
            let mut spot = |said: Key, fresh: &mut Vec<(Key, f64, f64)>| {
                *places.entry(said).or_insert_with(|| {
                    fresh.push((said, 0.0, 0.0));
                    fresh.len() - 1
                })
            };
            for &(said, quiet, loud) in &beams {
                let n = spot(said, &mut fresh);
                fresh[n].1 += (quiet + loud) * blank;
                let split = (0..size(said)).find(|&n| letter(said, n) == SPACE);
                let word = split.map_or(said, |n| said & ((1 << (6 * n)) - 1));
                for &(c, chance) in &likely {
                    let mut came = (quiet + loud) * chance;
                    if said != 0 && letter(said, 0) == c {
                        let n = spot(said, &mut fresh);
                        fresh[n].2 += loud * chance;
                        came = quiet * chance;
                    }
                    if came <= 0.0 || size(said) >= 20 {
                        continue;
                    }
                    if c == SPACE {
                        if split.is_some() || word == 0 || !language.whole(word) {
                            continue;
                        }
                    } else if !language.grows(word << 6 | c as Key) {
                        continue;
                    }
                    let n = spot(said << 6 | c as Key, &mut fresh);
                    fresh[n].2 += came;
                }
            }
            fresh.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
            fresh.truncate(WIDTH);
            let scale: f64 = fresh.iter().map(|b| b.1 + b.2).sum();
            if scale > 0.0 {
                fresh.iter_mut().for_each(|b| (b.1, b.2) = (b.1 / scale, b.2 / scale));
            }
            beams = fresh;
        }
        beams.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
        beams.iter().map(|b| b.0).filter(|&said| said != 0 && parts(said).iter().all(|&p| language.whole(p))).take(few).collect()
    }
}

fn parts(said: Key) -> Vec<Key> {
    let long = size(said);
    match (0..long).find(|&n| letter(said, n) == SPACE) {
        Some(n) => vec![said & ((1 << (6 * n)) - 1), said >> (6 * (n + 1))],
        None => vec![said],
    }
}

fn joined(words: &[Key]) -> Key {
    words.iter().skip(1).fold(words[0], |all, &w| glue(glue(all, SPACE as Key), w))
}

struct Arc {
    said: Vec<Key>,
    fit: f64,
    step: usize,
    floor: f64,
}

struct Place {
    row: Vec<Arc>,
    good: bool,
}

fn arcs(lines: &[Line], flat: &[(usize, &Token)], language: &Language) -> Vec<Place> {
    (0..flat.len())
        .into_par_iter()
        .map(|place| {
            let (n, token) = flat[place];
            let line = &lines[n];
            let (first, last, seen) = (token.first, token.last, fold(token.word));
            let good = language.accepts(token.word);
            let base = line.fit(seen, first, last, &line.loose);
            let mut row = vec![Arc { said: vec![seen], fit: 0.0, step: 1, floor: if good { 1e-8 } else { 1e-10 } }];
            if token.sure < 0.999 && size(seen) > 1 {
                for other in line.search(first, last, language, 10) {
                    if other != seen {
                        row.push(Arc { said: parts(other), fit: line.fit(other, first, last, &line.loose) - base, step: 1, floor: 1e-9 });
                    }
                }
            }
            if let (true, Some(&(m, next))) = (token.gap && line.loose[SPACE as usize].is_some(), flat.get(place + 1)) {
                let following = fold(next.word);
                let both = glue(seen, following);
                let lonely = size(seen).min(size(following)) == 1 && seen != code('و') as Key;
                if m == n && !lonely && size(seen) + size(following) < 20 && language.known(both) {
                    let (near, end) = (first.min(next.first), last.max(next.last));
                    let apart = line.fit(joined(&[seen, following]), near, end, &line.loose);
                    row.push(Arc { said: vec![both], fit: line.fit(both, near, end, &line.loose) - apart, step: 2, floor: 1e-9 });
                }
            }
            Place { row, good }
        })
        .collect()
}

fn value(arc: &Arc, good: bool, language: &Language, before: Key, following: Option<Key>) -> f64 {
    let changed = arc.fit != 0.0 || arc.step != 1 || arc.said.len() != 1;
    let (mut total, mut last) = (0.0, before);
    for &word in &arc.said {
        total += language.after(last, word, arc.floor);
        last = word;
    }
    if let Some(word) = following {
        total += language.after(last, word, 1e-9);
    }
    arc.fit - if changed && good { SOUND } else { 0.0 } + WEIGHT * total
}

fn best(found: &[Place], flat: &[(usize, &Token)], language: &Language) -> Vec<(usize, Key, usize)> {
    if found.is_empty() {
        return Vec::new();
    }
    type End = (Key, f64, (usize, Key, usize));
    let mut ends: Vec<Vec<End>> = (0..=found.len()).map(|_| Vec::new()).collect();
    ends[0].push((START, 0.0, (0, 0, 0)));
    for (place, Place { row, good }) in found.iter().enumerate() {
        let mut ranked = ends[place].clone();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.truncate(12);
        for (number, arc) in row.iter().enumerate() {
            let key = if flat[place + arc.step - 1].1.stop { START } else { arc.said[arc.said.len() - 1] };
            for &(before, score, _) in &ranked {
                let total = score + value(arc, *good, language, before, None);
                let to = &mut ends[place + arc.step];
                match to.iter_mut().find(|end| end.0 == key) {
                    Some(end) if total > end.1 => *end = (key, total, (place, before, number)),
                    Some(_) => {}
                    None => to.push((key, total, (place, before, number))),
                }
            }
        }
    }
    let mut place = found.len();
    let mut key = ends[place].iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    let mut path = Vec::new();
    while place > 0 {
        let step = ends[place].iter().find(|end| end.0 == key).unwrap().2;
        path.push(step);
        (place, key) = (step.0, step.1);
    }
    path.reverse();
    path
}

fn dress(line: &Line, said: &[Key], first: usize, last: usize, language: &Language) -> Vec<Key> {
    let mut options: Vec<(Vec<Key>, f64)> = vec![(Vec::new(), 0.0)];
    for &word in said {
        let forms = language.spellings(word);
        options = options.iter().flat_map(|(done, score)| forms.iter().map(move |&(form, times)| ([&done[..], &[form]].concat(), score + (times as f64).ln()))).collect();
    }
    let mut top = (f64::MIN, 0);
    for (n, (words, score)) in options.iter().enumerate() {
        let total = line.fit(joined(words), first, last, &line.exact) + 0.3 * score;
        if total > top.0 {
            top = (total, n);
        }
    }
    options.swap_remove(top.1).0
}

const DOUBT: [f64; 9] = [-0.0771, 0.2371, -2.0919, -0.5546, -0.1602, -0.6415, 0.7315, -0.0789, -0.2804];
const SHIFT: f64 = -2.3713;

fn doubtful(clues: [f64; 7]) -> bool {
    let more = [clues[3] * clues[1], clues[0] * clues[0] / 8.0];
    let total: f64 = clues.iter().chain(&more).zip(DOUBT).map(|(a, b)| a * b).sum();
    total + SHIFT > (0.15f64 / 0.85).ln()
}

pub fn repair(lines: &[Line], language: &Language) -> Vec<Change> {
    let flat: Vec<(usize, &Token)> = lines.iter().enumerate().flat_map(|(n, line)| line.tokens.iter().map(move |t| (n, t))).collect();
    let found = arcs(lines, &flat, language);
    let path = best(&found, &flat, language);
    path.par_iter()
        .enumerate()
        .map(|(at, &(place, before, number))| {
            let Place { row, good } = &found[place];
            let (arc, (n, token)) = (&row[number], flat[place]);
            let (line, ending) = (&lines[n], flat[place + arc.step - 1].1);
            let following = if ending.stop || at + 1 == path.len() { START } else { found[path[at + 1].0].row[path[at + 1].2].said[0] };
            let (first, last, sure) = (token.first.min(ending.first), token.last.max(ending.last), token.sure.min(ending.sure));
            let words = if number > 0 { dress(line, &arc.said, first, last, language) } else { vec![token.word] };
            let mine = value(arc, *good, language, before, Some(following));
            let others = row.iter().enumerate().filter(|(k, o)| *k != number && o.step == arc.step).map(|(_, o)| value(o, *good, language, before, Some(following))).fold(-99.0, f64::max);
            let long: usize = arc.said.iter().map(|&w| size(w)).sum();
            let doubt = doubtful([
                (mine - others).min(8.0),
                (1.0001 - sure.min(1.0)).ln(),
                (line.fit(joined(&arc.said), first, last, &line.loose) / long as f64).max(-6.0),
                words.iter().all(|&w| language.accepts(w)) as u8 as f64,
                (arc.said.iter().map(|&w| (language.alone(w) + 1e-10).ln()).sum::<f64>() / arc.said.len() as f64).max(-20.0),
                (number > 0) as u8 as f64,
                (long < 3) as u8 as f64,
            ]);
            Change { line: n, from: token.from, to: ending.to, words, changed: number > 0, doubt }
        })
        .collect()
}
