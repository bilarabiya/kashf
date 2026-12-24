#[derive(Clone, Copy)]
pub struct Odds(u16, u16);

pub fn fresh(many: usize) -> Vec<Odds> {
    vec![Odds(1 << 15, 1 << 15); many]
}

impl Odds {
    #[inline(always)]
    fn zero(self, range: u32) -> u32 {
        let mean = (self.0 as u32 + self.1 as u32) >> 5;
        (range >> 12) * mean.clamp(1, 4095)
    }

    #[inline(always)]
    fn learn(&mut self, bit: u32) {
        if bit == 0 {
            self.0 += (65535 - self.0) >> 4;
            self.1 += (65535 - self.1) >> 7;
        } else {
            self.0 -= self.0 >> 4;
            self.1 -= self.1 >> 7;
        }
    }
}

pub trait Coin {
    fn bit(&mut self, odds: &mut Odds, bit: u32) -> u32;
    fn even(&mut self, bits: u32, value: u32) -> u32;

    #[inline(always)]
    fn tree(&mut self, odds: &mut [Odds], bits: u32, value: u32) -> u32 {
        let mut node = 1usize;
        for n in (0..bits).rev() {
            node = node * 2 + self.bit(&mut odds[node], value >> n & 1) as usize;
        }
        node as u32 - (1 << bits)
    }

    #[inline(always)]
    fn number(&mut self, sizes: &mut [Odds], tops: &mut [Odds], value: u32) -> u32 {
        let size = self.tree(sizes, 5, 32 - value.leading_zeros());
        if size < 2 {
            return size;
        }
        let low = size - 1;
        let first = low.min(2);
        let rest = low - first;
        let top = self.tree(&mut tops[size as usize * 4..], first, value >> rest & ((1 << first) - 1));
        (1 << low) | top << rest | self.even(rest, value & ((1 << rest) - 1))
    }
}

pub struct Writer {
    low: u64,
    range: u32,
    held: u8,
    waiting: usize,
    pub out: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Writer { low: 0, range: u32::MAX, held: 0, waiting: 0, out: Vec::new() }
    }

    fn shift(&mut self) {
        if self.low < 0xff00_0000 || self.low > 0xffff_ffff {
            let carry = (self.low >> 32) as u8;
            self.out.push(self.held.wrapping_add(carry));
            for _ in 0..self.waiting {
                self.out.push(0xffu8.wrapping_add(carry));
            }
            self.waiting = 0;
            self.held = (self.low >> 24) as u8;
        } else {
            self.waiting += 1;
        }
        self.low = (self.low & 0x00ff_ffff) << 8;
    }

    pub fn done(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift();
        }
        self.out
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Coin for Writer {
    fn bit(&mut self, odds: &mut Odds, bit: u32) -> u32 {
        let zero = odds.zero(self.range);
        if bit == 0 {
            self.range = zero;
        } else {
            self.low += zero as u64;
            self.range -= zero;
        }
        odds.learn(bit);
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.shift();
        }
        bit
    }

    fn even(&mut self, bits: u32, value: u32) -> u32 {
        for n in (0..bits).rev() {
            self.range >>= 1;
            if value >> n & 1 == 1 {
                self.low += self.range as u64;
            }
            while self.range < 1 << 24 {
                self.range <<= 8;
                self.shift();
            }
        }
        value
    }
}

pub struct Source<'a> {
    code: u32,
    range: u32,
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Source<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        let mut made = Source { code: 0, range: u32::MAX, bytes, at: 0 };
        for _ in 0..5 {
            made.next();
        }
        made
    }

    #[inline(always)]
    fn next(&mut self) {
        self.code = self.code << 8 | self.bytes.get(self.at).copied().unwrap_or(0) as u32;
        self.at += 1;
    }
}

impl Coin for Source<'_> {
    #[inline(always)]
    fn bit(&mut self, odds: &mut Odds, _: u32) -> u32 {
        let zero = odds.zero(self.range);
        let bit = if self.code < zero {
            self.range = zero;
            0
        } else {
            self.code -= zero;
            self.range -= zero;
            1
        };
        odds.learn(bit);
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.next();
        }
        bit
    }

    #[inline(always)]
    fn even(&mut self, bits: u32, _: u32) -> u32 {
        let mut value = 0;
        for _ in 0..bits {
            self.range >>= 1;
            let bit = (self.code >= self.range) as u32;
            self.code -= self.range * bit;
            value = value << 1 | bit;
            while self.range < 1 << 24 {
                self.range <<= 8;
                self.next();
            }
        }
        value
    }
}

pub fn join(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut all = (parts.len() as u32).to_le_bytes().to_vec();
    parts.iter().for_each(|p| all.extend((p.len() as u32).to_le_bytes()));
    parts.iter().for_each(|p| all.extend(p));
    all
}

pub fn split(all: &[u8]) -> Vec<&[u8]> {
    let long = |n: usize| u32::from_le_bytes(all[4 * n..4 * n + 4].try_into().unwrap()) as usize;
    let count = long(0);
    let mut at = 4 + 4 * count;
    (1..=count)
        .map(|n| {
            let part = &all[at..at + long(n)];
            at += long(n);
            part
        })
        .collect()
}
