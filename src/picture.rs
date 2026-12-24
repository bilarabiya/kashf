use rayon::prelude::*;

#[derive(Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

#[derive(Clone)]
pub struct Color {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    x.sin() / x
}

fn shares(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f64 / to as f64;
    let stretch = scale.max(1.0);
    let reach = 3.0 * stretch;
    (0..to)
        .map(|n| {
            let middle = (n as f64 + 0.5) * scale;
            let first = ((middle - reach + 0.5).max(0.0)) as usize;
            let last = ((middle + reach + 0.5) as usize).min(from);
            let raw: Vec<f64> = (first..last)
                .map(|x| {
                    let d = (x as f64 - middle + 0.5) / stretch;
                    if d.abs() < 3.0 { sinc(d) * sinc(d / 3.0) } else { 0.0 }
                })
                .collect();
            let total: f64 = raw.iter().sum();
            (first, raw.iter().map(|v| (v / total) as f32).collect())
        })
        .collect()
}

pub fn resize(x: &Gray, w: usize, h: usize) -> Gray {
    let across = shares(x.w, w);
    let mut middle = vec![0.0f32; w * x.h];
    middle.par_chunks_mut(w).zip(x.data.par_chunks(x.w)).for_each(|(out, row)| {
        for (value, (first, part)) in out.iter_mut().zip(&across) {
            let sum: f32 = part.iter().zip(&row[*first..]).map(|(a, b)| a * b).sum();
            *value = (sum + 0.5).floor().clamp(0.0, 255.0);
        }
    });
    let down = shares(x.h, h);
    let mut data = vec![0.0f32; w * h];
    data.par_chunks_mut(w).zip(&down).for_each(|(out, (first, part))| {
        for (n, share) in part.iter().enumerate() {
            for (value, source) in out.iter_mut().zip(&middle[(first + n) * w..][..w]) {
                *value += share * source;
            }
        }
        out.iter_mut().for_each(|v| *v = (*v + 0.5).floor().clamp(0.0, 255.0));
    });
    Gray { w, h, data }
}

impl Color {
    pub fn gray(&self) -> Gray {
        let data = self.data.chunks_exact(3).map(|p| ((p[0] as u32 * 19595 + p[1] as u32 * 38470 + p[2] as u32 * 7471 + 0x8000) >> 16) as f32).collect();
        Gray { w: self.w, h: self.h, data }
    }

    pub fn part(&self, which: usize) -> Gray {
        Gray { w: self.w, h: self.h, data: self.data.iter().skip(which).step_by(3).map(|&v| v as f32).collect() }
    }

    pub fn turned(&self, by: u32) -> Color {
        let (w, h) = if by % 180 == 0 { (self.w, self.h) } else { (self.h, self.w) };
        let mut data = Vec::with_capacity(self.data.len());
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = match by {
                    90 => (y, self.h - 1 - x),
                    180 => (self.w - 1 - x, self.h - 1 - y),
                    270 => (self.w - 1 - y, x),
                    _ => (x, y),
                };
                data.extend_from_slice(&self.data[(sy * self.w + sx) * 3..][..3]);
            }
        }
        Color { w, h, data }
    }
}

pub fn blur(x: &Gray, sigma: f64, reach: f64, across: bool, slope: bool, mirror: bool) -> Gray {
    let radius = (reach * sigma + 0.5) as isize;
    let raw: Vec<f64> = (-radius..=radius).map(|n| (-0.5 * (n * n) as f64 / (sigma * sigma)).exp()).collect();
    let total: f64 = raw.iter().sum();
    let kernel: Vec<f32> = raw
        .iter()
        .zip(-radius..=radius)
        .map(|(v, n)| (if slope { v / total * n as f64 / (sigma * sigma) } else { v / total }) as f32)
        .collect();
    let mut out = Gray { w: x.w, h: x.h, data: vec![0.0; x.w * x.h] };
    let r = radius as usize;
    if across {
        out.data.par_chunks_mut(x.w).zip(x.data.par_chunks(x.w)).for_each(|(line, row)| {
            let mut wide = vec![0.0f32; x.w + 2 * r];
            wide[r..r + x.w].copy_from_slice(row);
            if mirror {
                for n in 0..r {
                    wide[r - 1 - n] = row[n.min(x.w - 1)];
                    wide[r + x.w + n] = row[x.w - 1 - n.min(x.w - 1)];
                }
            }
            for (k, share) in kernel.iter().enumerate() {
                for (value, source) in line.iter_mut().zip(&wide[k..]) {
                    *value += share * source;
                }
            }
        });
    } else {
        out.data.par_chunks_mut(x.w).enumerate().for_each(|(y, line)| {
            for (k, share) in kernel.iter().enumerate() {
                let mut from = y as isize + k as isize - radius;
                if mirror {
                    if from < 0 {
                        from = -from - 1;
                    }
                    if from >= x.h as isize {
                        from = 2 * x.h as isize - 1 - from;
                    }
                }
                if from < 0 || from >= x.h as isize {
                    continue;
                }
                for (value, source) in line.iter_mut().zip(&x.data[from as usize * x.w..][..x.w]) {
                    *value += share * source;
                }
            }
        });
    }
    out
}

pub fn edges(x: &Gray) -> Gray {
    let mut out = Gray { w: x.w, h: x.h, data: vec![0.0; x.w * x.h] };
    let at = |a: isize, b: isize| x.data[a.clamp(0, x.h as isize - 1) as usize * x.w + b.clamp(0, x.w as isize - 1) as usize];
    out.data.par_chunks_mut(x.w).enumerate().for_each(|(y, line)| {
        let y = y as isize;
        for (n, value) in line.iter_mut().enumerate() {
            let n = n as isize;
            let gx = at(y - 1, n + 1) + 2.0 * at(y, n + 1) + at(y + 1, n + 1) - at(y - 1, n - 1) - 2.0 * at(y, n - 1) - at(y + 1, n - 1);
            let gy = at(y + 1, n - 1) + 2.0 * at(y + 1, n) + at(y + 1, n + 1) - at(y - 1, n - 1) - 2.0 * at(y - 1, n) - at(y - 1, n + 1);
            *value = ((gx * gx + gy * gy) / 32.0).sqrt();
        }
    });
    blur(&blur(&out, 0.5, 4.0, false, false, true), 0.5, 4.0, true, false, true)
}

pub fn clean(page: &Color, soft: f64) -> Color {
    const SIDE: usize = 32;
    let mut gray = page.gray();
    if soft > 0.0 {
        gray = blur(&blur(&gray, soft, 3.0, false, false, true), soft, 3.0, true, false, true);
    }
    let (w, h) = (gray.w.div_ceil(SIDE), gray.h.div_ceil(SIDE));
    let mut paper = Gray { w, h, data: vec![0.0; w * h] };
    paper.data.par_iter_mut().enumerate().for_each(|(n, value)| {
        let (top, left) = (n / w * SIDE, n % w * SIDE);
        let mut own: Vec<f32> = (top..(top + SIDE).min(gray.h)).flat_map(|y| gray.data[y * gray.w + left..y * gray.w + (left + SIDE).min(gray.w)].iter().copied()).collect();
        let place = own.len() * 3 / 4;
        *value = *own.select_nth_unstable_by(place, f32::total_cmp).1;
    });
    let around = |paper: &Gray, best: fn(&mut Vec<f32>) -> f32| {
        let data = (0..w * h)
            .map(|n| {
                let (y, x) = (n / w, n % w);
                let mut near: Vec<f32> = (y.saturating_sub(2)..(y + 3).min(h)).flat_map(|b| (x.saturating_sub(2)..(x + 3).min(w)).map(move |a| (a, b))).map(|(a, b)| paper.data[b * w + a]).collect();
                best(&mut near)
            })
            .collect();
        Gray { w, h, data }
    };
    let paper = around(&paper, |near| {
        near.sort_by(f32::total_cmp);
        near[near.len() * 3 / 4]
    });
    let paper = blur(&blur(&paper, 1.5, 3.0, false, false, true), 1.5, 3.0, true, false, true);
    let mut flat = vec![0.0f32; gray.w * gray.h];
    flat.par_chunks_mut(gray.w).enumerate().for_each(|(y, line)| {
        let v = ((y as f32 + 0.5) / SIDE as f32 - 0.5).clamp(0.0, h as f32 - 1.0);
        let (b, fy) = (v as usize, v.fract());
        let low = (b + 1).min(h - 1);
        for (x, value) in line.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5) / SIDE as f32 - 0.5).clamp(0.0, w as f32 - 1.0);
            let (a, fx) = (u as usize, u.fract());
            let right = (a + 1).min(w - 1);
            let mix = |row: usize| paper.data[row * w + a] * (1.0 - fx) + paper.data[row * w + right] * fx;
            *value = gray.data[y * gray.w + x] / (mix(b) * (1.0 - fy) + mix(low) * fy).max(1.0);
        }
    });
    let mut counts = [0usize; 256];
    flat.iter().for_each(|&v| counts[(v * 200.0).clamp(0.0, 255.0) as usize] += 1);
    let level = |share: f64| {
        let mut left = (share * flat.len() as f64) as usize;
        counts.iter().position(|&c| c >= left || { left -= c; false }).unwrap_or(200) as f32 / 200.0
    };
    let (dark, light) = (level(0.01).min(0.6), level(0.3).clamp(0.75, 0.97));
    let data = flat
        .iter()
        .flat_map(|&v| {
            let v = (((v - dark) / (light - dark)).clamp(0.0, 1.0) * 254.0) as u8 + 1;
            [v, v, v]
        })
        .collect();
    Color { w: page.w, h: page.h, data }
}
