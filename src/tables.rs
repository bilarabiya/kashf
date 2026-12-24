use crate::coder::{fresh, Coin, Odds};
use rayon::prelude::*;

pub type Key = u128;
pub const LETTERS: &str = "ءآأؤإئابةتثجحخدذرزسشصضطظعغفقكلمنهوىي";
pub const SPACE: u8 = 37;
pub const OTHER: u8 = 38;

pub fn code(letter: char) -> u8 {
    match letter {
        'ء'..='غ' => letter as u8 - 0x20,
        'ف'..='ي' => letter as u8 - 0x40 + 26,
        ' ' => SPACE,
        _ => OTHER,
    }
}

pub fn key(word: &str) -> Key {
    word.chars().take(21).enumerate().map(|(n, c)| (code(c) as Key) << (6 * n)).sum()
}

pub fn size(key: Key) -> usize {
    (128 - key.leading_zeros() as usize).div_ceil(6)
}

pub fn letter(key: Key, n: usize) -> u8 {
    (key >> (6 * n)) as u8 & 63
}

pub fn text(key: Key) -> String {
    let letters: Vec<char> = LETTERS.chars().collect();
    (0..size(key)).map(|n| letters.get(letter(key, n) as usize - 1).copied().unwrap_or(if letter(key, n) == SPACE { ' ' } else { '?' })).collect()
}

pub fn level(count: u32) -> u32 {
    if count < 12 { count } else { ((count as f64).ln() / 1.12f64.ln()).round() as u32 - 10 }
}

pub fn count(level: u32) -> u32 {
    if level < 12 { level } else { 1.12f64.powi(level as i32 + 10).round() as u32 }
}

pub struct Entry {
    pub key: Key,
    pub kind: u32,
    pub level: u32,
}

pub fn words<C: Coin>(coin: &mut C, entries: &mut Vec<Entry>) {
    let many = coin.even(24, entries.len() as u32) as usize;
    entries.resize_with(many, || Entry { key: 0, kind: 0, level: 0 });
    let (mut shared, mut kinds, mut levels) = (fresh(32 * 32), fresh(4 * 4), fresh(3 * 256));
    let mut letters = fresh(41 * 41 * 2 * 64);
    let (mut before, mut last): (Key, u32) = (0, 0);
    for entry in entries {
        let most = size(before);
        let same = (0..most).take_while(|&n| letter(before, n) == letter(entry.key, n)).count();
        let same = coin.tree(&mut shared[most * 32..], 5, same as u32) as usize;
        let mut key = before & ((1 << (6 * same)) - 1);
        let mut n = same;
        loop {
            let near = |k: usize| if n >= k { letter(key, n - k) as usize } else { 0 };
            let place = ((near(1) * 41 + near(2)) * 2 + (n < 3) as usize) * 64;
            let next = coin.tree(&mut letters[place..], 6, letter(entry.key, n) as u32);
            if next == 0 {
                break;
            }
            key |= (next as Key) << (6 * n);
            n += 1;
        }
        entry.key = key;
        entry.kind = coin.tree(&mut kinds[last as usize * 4..], 2, entry.kind);
        last = entry.kind;
        if entry.kind > 0 {
            entry.level = coin.tree(&mut levels[(entry.kind as usize - 1) * 256..], 8, entry.level);
        }
        before = key;
    }
}

pub fn singles<C: Coin>(coin: &mut C, one: &mut Vec<u32>) {
    let many = coin.even(24, one.len() as u32) as usize;
    one.resize(many, 0);
    let mut odds = fresh(32 * 256);
    let mut near = 0u32;
    for value in one {
        let told = coin.tree(&mut odds[(near / 8) as usize * 256..], 8, level(*value));
        near = (near * 7 + told) / 8;
        *value = count(told);
    }
}

#[derive(Default)]
pub struct Rows {
    pub sizes: Vec<u32>,
    pub seconds: Vec<u32>,
    pub times: Vec<u32>,
}

pub fn rows<C: Coin>(coin: &mut C, rows: &mut Rows) {
    let many = coin.even(24, rows.sizes.len() as u32) as usize;
    rows.sizes.resize(many, 0);
    let (mut sizes, mut size_tops) = (fresh(24 * 32), fresh(33 * 4));
    let (mut gaps, mut gap_tops) = (fresh(20 * 20 * 32), fresh(20 * 33 * 4));
    let mut levels: Vec<Odds> = fresh(20 * 12 * 256);
    let bits = |v: u32| (32 - v.leading_zeros()) as usize;
    let mut at = 0;
    let mut near = 0;
    for size in &mut rows.sizes {
        *size = coin.number(&mut sizes[near * 32..], &mut size_tops, *size);
        near = bits(*size);
        let end = at + *size as usize;
        if rows.seconds.len() < end {
            rows.seconds.resize(end, 0);
            rows.times.resize(end, 0);
        }
        let (mut last, mut before, mut told) = (0u32, near.min(19), 0u32);
        for n in at..end {
            let place = bits(last);
            let gap = coin.number(&mut gaps[(before * 20 + place) * 32..], &mut gap_tops[place * 132..], rows.seconds[n].wrapping_sub(last));
            before = bits(gap);
            rows.seconds[n] = last + gap;
            last = rows.seconds[n] + 1;
            told = coin.tree(&mut levels[(bits(last) * 12 + (told as usize / 4).min(11)) * 256..], 8, level(rows.times[n]));
            rows.times[n] = count(told);
        }
        at = end;
    }
}

pub fn numbers<C: Coin>(coin: &mut C, levels: &mut [i8]) {
    let mut odds = fresh(6 * 256);
    let (mut a, mut b) = (0i32, 0i32);
    for level in levels {
        let near = match a.abs() + b.abs() {
            0..=3 => 0,
            4..=8 => 1,
            9..=16 => 2,
            17..=32 => 3,
            33..=64 => 4,
            _ => 5,
        };
        *level = coin.tree(&mut odds[near * 256..], 8, (*level as u8 ^ 0x80) as u32) as u8 as i8 ^ -128;
        (a, b) = (*level as i32, a);
    }
}

pub fn read_rows(parts: &[&[u8]]) -> Rows {
    let made: Vec<Rows> = parts
        .par_iter()
        .map(|part| {
            let mut some = Rows::default();
            rows(&mut crate::coder::Source::new(part), &mut some);
            some
        })
        .collect();
    let mut all = Rows::default();
    for part in made {
        all.sizes.extend(part.sizes);
        all.seconds.extend(part.seconds);
        all.times.extend(part.times);
    }
    all
}
