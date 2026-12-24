use kashf::coder::{join, Coin, Writer};
use kashf::language::{fold, numbered, ordered};
use kashf::tables::*;
use rayon::prelude::*;
use std::collections::BTreeMap;

fn longs(path: &str) -> Vec<u32> {
    std::fs::read(path).unwrap().chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect()
}

fn main() {
    let given: Vec<String> = std::env::args().collect();
    let (raw, out) = (&given[1], &given[2]);
    let text = |name: &str| std::fs::read_to_string(format!("{raw}/{name}")).unwrap();
    let fits = |word: &str| (1..=20).contains(&word.chars().count()) && word.chars().all(|c| (1..=36).contains(&code(c)));
    let mut all: BTreeMap<Vec<u8>, Entry> = BTreeMap::new();
    let bytes = |k: Key| -> Vec<u8> { (0..size(k)).map(|n| letter(k, n)).collect() };
    let mut old: Vec<Option<Key>> = vec![Some(0), None, None, None];
    let mut seen = std::collections::HashSet::new();
    for line in text("words.txt").lines() {
        let part: Vec<&str> = line.split('\t').collect();
        let loose: String = part[0].chars().map(|c| match c { 'أ' | 'إ' | 'آ' | 'ٱ' => 'ا', 'ى' | 'ئ' => 'ي', 'ؤ' => 'و', _ => c }).collect();
        if seen.insert(loose) {
            old.push(fits(part[0]).then(|| fold(key(part[0]))));
        }
        if fits(part[0]) {
            let k = key(part[0]);
            all.insert(bytes(k), Entry { key: k, kind: 1 + (part[2] == "1") as u32, level: level(part[1].parse().unwrap()) });
        }
    }
    for word in text("stems.txt").lines().filter(|w| fits(w)) {
        let k = key(word);
        all.entry(bytes(k)).or_insert(Entry { key: k, kind: 0, level: 0 });
    }
    let mut entries: Vec<Entry> = all.into_values().collect();
    let ids = numbered(&ordered(&entries));
    let fresh: Vec<Option<u32>> = old.iter().map(|k| k.and_then(|k| ids.get(&k).copied())).collect();
    let (one, starts, seconds, times) = (longs(&format!("{raw}/one")), longs(&format!("{raw}/starts")), longs(&format!("{raw}/seconds")), longs(&format!("{raw}/times")));
    assert_eq!(one.len(), old.len());
    let mut fresh_one = vec![0u32; ids.len() + 3];
    let mut table: Vec<Vec<(u32, u32)>> = vec![Vec::new(); ids.len() + 3];
    for (n, place) in fresh.iter().enumerate() {
        let Some(place) = place else { continue };
        fresh_one[*place as usize] = one[n];
        let own = starts[n] as usize..starts[n + 1] as usize;
        table[*place as usize] = own.filter_map(|k| fresh[seconds[k] as usize].map(|s| (s, times[k]))).collect();
        table[*place as usize].sort_unstable();
    }
    let total: usize = table.iter().map(Vec::len).sum();
    let mut groups: Vec<Rows> = vec![Rows::default()];
    for row in table {
        if groups.last().unwrap().seconds.len() > total / 16 {
            groups.push(Rows::default());
        }
        let group = groups.last_mut().unwrap();
        group.sizes.push(row.len() as u32);
        row.iter().for_each(|&(s, t)| {
            group.seconds.push(s);
            group.times.push(t);
        });
    }
    let make = |work: &mut dyn FnMut(&mut Writer)| {
        let mut writer = Writer::new();
        work(&mut writer);
        writer.done()
    };
    let mut parts = vec![make(&mut |w| words(w, &mut entries)), make(&mut |w| singles(w, &mut fresh_one))];
    parts.extend(groups.into_par_iter().map(|mut g| {
        let mut writer = Writer::new();
        rows(&mut writer, &mut g);
        writer.done()
    }).collect::<Vec<_>>());
    println!("{} words {} bytes, counts {} bytes, {total} pairs {} bytes", entries.len(), parts[0].len(), parts[1].len(), parts[2..].iter().map(Vec::len).sum::<usize>());
    std::fs::write(format!("{out}/language.bin"), join(&parts)).unwrap();
    for name in ["reader", "finder"] {
        let bytes = std::fs::read(format!("{raw}/{name}.levels")).unwrap();
        let mut at = 0;
        let mut long = || {
            at += 4;
            u32::from_le_bytes(bytes[at - 4..at].try_into().unwrap())
        };
        let count = long();
        let mut parts = Vec::new();
        let mut head = Vec::new();
        for _ in 0..count {
            let (size, dims) = (long(), long());
            let shape: Vec<u32> = (0..dims).map(|_| long()).collect();
            head.push((size, shape));
        }
        for (size, shape) in head {
            let name = &bytes[at..at + size as usize];
            at += size as usize;
            let total: usize = shape.iter().product::<u32>() as usize;
            let mut writer = Writer::new();
            writer.even(8, size);
            name.iter().for_each(|&b| { writer.even(8, b as u32); });
            writer.even(8, shape.len() as u32);
            shape.iter().for_each(|&n| { writer.even(24, n); });
            let plain = if shape.len() == 1 { total } else { shape[0] as usize };
            bytes[at..at + 4 * plain].chunks_exact(4).for_each(|b| { writer.even(16, u16::from_le_bytes([b[0], b[1]]) as u32); writer.even(16, u16::from_le_bytes([b[2], b[3]]) as u32); });
            at += 4 * plain;
            if shape.len() > 1 {
                let mut levels: Vec<i8> = bytes[at..at + total].iter().map(|&b| b as i8).collect();
                numbers(&mut writer, &mut levels);
                at += total;
            }
            parts.push(writer.done());
        }
        assert_eq!(at, bytes.len());
        let made = join(&parts);
        println!("{name} {} bytes", made.len());
        std::fs::write(format!("{out}/{name}.bin"), made).unwrap();
    }
}
