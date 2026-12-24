use crate::lines::Point;
use crate::repair::{Change, Line};
use crate::tables::text;

#[derive(Clone)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub doubt: bool,
}

pub struct Row {
    pub words: Vec<Word>,
    pub baseline: Vec<Point>,
    pub height: f64,
}

pub fn mirror(c: char) -> char {
    const PAIRS: [char; 14] = ['(', ')', '[', ']', '{', '}', '«', '»', '﴾', '﴿', '‹', '›', '<', '>'];
    PAIRS.iter().position(|&p| p == c).map_or(c, |n| PAIRS[n ^ 1])
}

pub fn numbers(text: &[char]) -> Vec<(usize, usize)> {
    let digit = |n: usize| text.get(n).is_some_and(|c| matches!(c, '0'..='9' | '٠'..='٩'));
    let latin = |n: usize| text.get(n).is_some_and(|c| c.is_ascii_alphabetic());
    let (mut found, mut n) = (Vec::new(), 0);
    while n < text.len() {
        let from = n;
        if digit(n) {
            while digit(n) || (text.get(n).is_some_and(|c| ".,/:٫٬".contains(*c)) && digit(n + 1)) {
                n += 1;
            }
            found.push((from, n));
        } else if latin(n) {
            let mut end = n;
            while text.get(end).is_some_and(|c| c.is_ascii_alphanumeric() || " .,'&-".contains(*c)) {
                end += 1;
            }
            n = (from..end).rev().find(|&k| text[k].is_ascii_alphanumeric()).unwrap() + 1;
            found.push((from, n));
        } else {
            n += 1;
        }
    }
    found
}

pub fn flipped(text: &mut [char]) {
    for (from, to) in numbers(text) {
        text[from..to].reverse();
    }
}

struct Piece {
    letter: char,
    left: f64,
    right: f64,
    doubt: bool,
}

pub fn gather(line: &Line, changes: &[&Change]) -> Vec<Word> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = 0;
    let plain = |from: usize, to: usize| line.signs[from..to].iter().map(|s| Piece { letter: mirror(s.letter), left: s.left, right: s.right, doubt: false });
    for change in changes {
        pieces.extend(plain(at, change.from));
        let own = &line.signs[change.from..change.to];
        let (low, high) = own.iter().fold((f64::MAX, f64::MIN), |b, s| (b.0.min(s.left), b.1.max(s.right)));
        let said: Vec<char> = if change.changed { change.words.iter().map(|&w| text(w)).collect::<Vec<_>>().join(" ").chars().collect() } else { own.iter().map(|s| s.letter).collect() };
        let step = (high - low) / said.len() as f64;
        pieces.extend(said.iter().enumerate().map(|(n, &letter)| Piece { letter, left: high - (n + 1) as f64 * step, right: high - n as f64 * step, doubt: change.doubt }));
        at = change.to;
    }
    pieces.extend(plain(at, line.signs.len()));
    let words = pieces
        .split(|p| p.letter.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| Word {
            text: part.iter().map(|p| p.letter).collect(),
            start: part.iter().map(|p| p.left).fold(f64::MAX, f64::min),
            end: part.iter().map(|p| p.right).fold(f64::MIN, f64::max),
            doubt: part.iter().any(|p| p.doubt),
        })
        .collect();
    turn(words)
}

fn turn(words: Vec<Word>) -> Vec<Word> {
    let whole: Vec<char> = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ").chars().collect();
    let mut turned = whole.clone();
    flipped(&mut turned);
    if turned == whole {
        return words;
    }
    let spaces = |to: usize| whole[..to].iter().filter(|&&c| c == ' ').count();
    let mut order: Vec<usize> = (0..words.len()).collect();
    for (from, to) in numbers(&whole) {
        order[spaces(from)..=spaces(to)].reverse();
    }
    let parts: Vec<String> = turned.split(|&c| c == ' ').map(|p| p.iter().collect()).collect();
    order.iter().zip(parts).map(|(&n, text)| Word { text, ..words[n].clone() }).collect()
}
