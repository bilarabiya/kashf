use crate::coder::{split, Source};
use crate::tables::{code, key, letter, read_rows, singles, size, words, Entry, Key};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u128(b as u128));
    }
    fn write_u128(&mut self, v: u128) {
        let mixed = (v as u64 ^ (v >> 64) as u64 ^ self.0).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ mixed >> 32;
    }
}

pub type Map<V> = HashMap<Key, V, BuildHasherDefault<Quick>>;
pub type Set = HashSet<Key, BuildHasherDefault<Quick>>;

const FRONT: [(char, f64); 5] = [('و', 0.03), ('ف', 0.004), ('ب', 0.006), ('ل', 0.005), ('ك', 0.001)];
const OPENINGS: [&str; 17] = ["", "و", "ف", "ب", "ل", "ك", "لل", "ولل", "فلل", "وب", "ول", "وك", "فب", "فل", "س", "وس", "فس"];
const ENDINGS: [&str; 10] = ["ها", "هم", "هما", "هن", "ه", "كم", "ك", "نا", "ني", "ي"];
pub const START: Key = 0;

pub fn fold_letter(c: u8) -> u8 {
    match c {
        2 | 3 | 5 => 7,
        4 => 34,
        6 | 35 => 36,
        _ => c,
    }
}

pub fn fold(word: Key) -> Key {
    (0..size(word)).map(|n| (fold_letter(letter(word, n)) as Key) << (6 * n)).sum()
}

fn starts(word: Key, part: Key) -> bool {
    word & ((1 << (6 * size(part))) - 1) == part
}

pub fn glue(a: Key, b: Key) -> Key {
    a | b << (6 * size(a))
}

pub struct Language {
    ids: Map<u32>,
    forms: Map<Vec<(Key, u32)>>,
    good: Set,
    one: Vec<u32>,
    total: f64,
    places: Vec<u32>,
    seconds: Vec<u32>,
    times: Vec<u32>,
    known: Set,
    stems: Set,
    openings: Vec<(Key, usize, bool)>,
    endings: Vec<Key>,
    al: Key,
    ll: Key,
}

pub fn ordered(entries: &[Entry]) -> Vec<&Entry> {
    let mut all: Vec<&Entry> = entries.iter().filter(|e| e.kind > 0).collect();
    all.sort_by_key(|e| (std::cmp::Reverse(e.level), e.key));
    all
}

pub fn numbered(entries: &[&Entry]) -> Map<u32> {
    let mut ids = Map::default();
    ids.insert(START, 0);
    for entry in entries {
        let next = ids.len() as u32 + 3;
        ids.entry(fold(entry.key)).or_insert(next);
    }
    ids
}

impl Language {
    pub fn new(data: &[u8]) -> Self {
        let parts = split(data);
        let ((entries, one), rows) = rayon::join(
            || {
                let (mut entries, mut one) = (Vec::new(), Vec::new());
                words(&mut Source::new(parts[0]), &mut entries);
                singles(&mut Source::new(parts[1]), &mut one);
                (entries, one)
            },
            || read_rows(&parts[2..]),
        );
        let list = ordered(&entries);
        let ids = numbered(&list);
        let mut forms: Map<Vec<(Key, u32)>> = Map::default();
        list.iter().for_each(|e| forms.entry(fold(e.key)).or_default().push((e.key, crate::tables::count(e.level))));
        let good: Set = entries.iter().filter(|e| e.kind != 1).map(|e| e.key).collect();
        let wa = key("و");
        let mut known: Set = ids.iter().filter(|(&k, &n)| n > 3 && one[n as usize] >= 5 && size(k) > 1).map(|(&k, _)| k).collect();
        known.insert(wa);
        let stems: Set = known.iter().flat_map(|&k| (0..size(k)).map(move |n| k >> (6 * n))).collect();
        let mut places = vec![0u32];
        rows.sizes.iter().for_each(|s| places.push(places[places.len() - 1] + s));
        let lam = code('ل');
        Language {
            total: one.iter().map(|&v| v as f64).sum(),
            openings: OPENINGS.iter().map(|o| (key(o), size(key(o)), o.ends_with('ل') && !o.is_empty())).collect(),
            endings: ENDINGS.iter().map(|e| key(e)).collect(),
            al: key("ال"),
            ll: (lam as Key) | (lam as Key) << 6,
            ids,
            forms,
            good,
            one,
            places,
            seconds: rows.seconds,
            times: rows.times,
            known,
            stems,
        }
    }

    pub fn accepts(&self, word: Key) -> bool {
        if self.good.contains(&word) {
            return true;
        }
        for &(start, long, lam) in &self.openings {
            if !starts(word, start) || size(word) < long + 3 {
                continue;
            }
            let rest = word >> (6 * long);
            let own = self.good.contains(&rest);
            if own && !(lam && starts(rest, self.al)) {
                return true;
            }
            if long > 1 && start >> (6 * (long - 2)) == self.ll && self.good.contains(&glue(self.al, rest)) {
                return true;
            }
            for &end in &self.endings {
                let Some(left) = size(rest).checked_sub(size(end)) else { continue };
                if left < 3 || rest >> (6 * left) != end {
                    continue;
                }
                let stem = rest & ((1 << (6 * left)) - 1);
                if starts(stem, self.al) {
                    continue;
                }
                if self.good.contains(&stem) || letter(stem, left - 1) == code('ت') && self.good.contains(&(stem - ((code('ت') - code('ة')) as Key) * (1 << (6 * (left - 1))))) {
                    return true;
                }
            }
        }
        false
    }

    fn front(word: Key) -> Option<f64> {
        FRONT.iter().find(|(c, _)| code(*c) == letter(word, 0)).map(|(_, share)| *share)
    }

    pub fn known(&self, word: Key) -> bool {
        self.known.contains(&word)
    }

    pub fn whole(&self, word: Key) -> bool {
        self.known.contains(&word) || size(word) > 3 && Self::front(word).is_some() && self.known.contains(&(word >> 6))
    }

    pub fn grows(&self, end: Key) -> bool {
        self.stems.contains(&end) || size(end) > 3 && Self::front(end).is_some() && self.known.contains(&(end >> 6))
    }

    pub fn alone(&self, word: Key) -> f64 {
        let share = |part: Key, scale: f64| match self.ids.get(&part) {
            Some(&n) if n > 3 => scale * self.one[n as usize] as f64 / self.total,
            _ => 0.0,
        };
        let (mut found, long, first) = (share(word, 1.0), size(word), letter(word, 0));
        if let (true, Some(scale)) = (long > 3, Self::front(word)) {
            found = found.max(share(word >> 6, scale));
        }
        let joins = first == code('و') || first == code('ف');
        if long > 4 && starts(word, self.ll) {
            found = found.max(share(glue(self.al, word >> 12), 0.03));
        } else if long > 4 && joins && starts(word >> 6, self.ll) {
            found = found.max(share(glue(self.al, word >> 18), 0.001));
        }
        if long > 5 && starts(word >> 6, self.al) && (joins || first == code('ب') || first == code('ك')) {
            found = found.max(share(word >> 6, 0.03));
        }
        found
    }

    pub fn after(&self, a: Key, b: Key, floor: f64) -> f64 {
        let lone = self.alone(b).max(floor);
        let first = match self.ids.get(&a) {
            Some(&n) if self.one[n as usize] > 0 => n as usize,
            _ => return lone.ln(),
        };
        let mut both = 0;
        if let Some(second) = self.ids.get(&b) {
            let own = self.places[first] as usize..self.places[first + 1] as usize;
            if let Ok(n) = self.seconds[own.clone()].binary_search(second) {
                both = self.times[own.start + n];
            }
        }
        ((both as f64 + 50.0 * lone) / (self.one[first] as f64 + 50.0)).ln()
    }

    pub fn spellings(&self, word: Key) -> Vec<(Key, u32)> {
        let mut found = self.forms.get(&word).cloned().unwrap_or_default();
        if found.is_empty() && size(word) > 3 && Self::front(word).is_some() {
            found = self.forms.get(&(word >> 6)).map(|all| all.iter().map(|&(form, times)| (form << 6 | word & 63, times)).collect()).unwrap_or_default();
        }
        if found.is_empty() {
            found.push((word, 1));
        }
        found.sort_by_key(|form| std::cmp::Reverse(form.1));
        found.truncate(6);
        found
    }
}
