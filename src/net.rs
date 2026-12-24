use crate::coder::{split, Coin, Source};
use crate::fast;
use crate::tables::numbers;
use crate::tile::{work, Job, LONG};
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone)]
pub struct Tensor {
    pub h: usize,
    pub w: usize,
    pub c: usize,
    pub data: Vec<f32>,
}

impl Tensor {
    pub fn new(h: usize, w: usize, c: usize) -> Self {
        Tensor { h, w, c, data: vec![0.0; h * w * c] }
    }
}

pub struct Weights(pub HashMap<String, (Vec<usize>, Vec<f32>)>);

impl Weights {
    pub fn load(bytes: &[u8]) -> Self {
        Weights(
            split(bytes)
                .par_iter()
                .map(|part| {
                    let mut coin = Source::new(part);
                    let size = coin.even(8, 0);
                    let name = (0..size).map(|_| coin.even(8, 0) as u8 as char).collect();
                    let dims = coin.even(8, 0);
                    let shape: Vec<usize> = (0..dims).map(|_| coin.even(24, 0) as usize).collect();
                    let mut plain: Vec<f32> = (0..shape[0]).map(|_| f32::from_bits(coin.even(16, 0) | coin.even(16, 0) << 16)).collect();
                    if dims > 1 {
                        let mut levels = vec![0i8; shape.iter().product()];
                        numbers(&mut coin, &mut levels);
                        let row = levels.len() / shape[0];
                        plain = levels.chunks_exact(row).zip(&plain).flat_map(|(row, scale)| row.iter().map(move |&v| v as f32 * scale)).collect();
                    }
                    (name, (shape, plain))
                })
                .collect(),
        )
    }

    fn get(&self, name: &str) -> (&[usize], &[f32]) {
        let (shape, data) = self.0.get(name).unwrap_or_else(|| panic!("no weight {name}"));
        (shape, data)
    }
}

struct Packed {
    ins: usize,
    outs: usize,
    lanes: usize,
    data: Vec<f32>,
}

impl Packed {
    fn new(outs: usize, ins: usize, lanes: usize, value: impl Fn(usize, usize) -> f32) -> Self {
        let mut data = Vec::with_capacity(outs.next_multiple_of(lanes) * ins);
        for block in (0..outs).step_by(lanes) {
            for n in 0..ins {
                data.extend((block..block + lanes).map(|o| if o < outs { value(o, n) } else { 0.0 }));
            }
        }
        Packed { ins, outs: outs.next_multiple_of(lanes), lanes, data }
    }

    fn block(&self, n: usize) -> &[f32] {
        &self.data[n * self.lanes * self.ins..][..self.lanes * self.ins]
    }

    fn times(&self, x: &[f32], many: usize, base: &[f32], out: &mut [f32]) {
        assert!(x.len() >= many * self.ins && out.len() >= many * self.outs && base.len() >= self.outs && self.lanes == 16);
        for block in 0..self.outs / 16 {
            let kernel = self.block(block);
            for first in (0..many).step_by(6) {
                let job = Job {
                    x: x[first * self.ins..].as_ptr(),
                    runs: &[0],
                    run: self.ins,
                    step: self.ins,
                    kernel: kernel.as_ptr(),
                    from: base[block * 16..].as_ptr(),
                    from_gap: 0,
                    out: out[first * self.outs + block * 16..].as_mut_ptr(),
                    gap: self.outs,
                };
                unsafe { work(&job, (many - first).min(6)) };
            }
        }
    }
}

fn padded(bias: &[f32], lanes: usize) -> Vec<f32> {
    let mut all = bias.to_vec();
    all.resize(bias.len().next_multiple_of(lanes), 0.0);
    all
}

pub struct Conv {
    outs: usize,
    kh: usize,
    kw: usize,
    ins: usize,
    stride: usize,
    relu: bool,
    bias: Vec<f32>,
    plain: Option<Packed>,
    turned: Vec<Packed>,
}

const G: [[f32; 3]; 6] = [[0.25, 0.0, 0.0], [-1.0 / 6.0, -1.0 / 6.0, -1.0 / 6.0], [-1.0 / 6.0, 1.0 / 6.0, -1.0 / 6.0], [1.0 / 24.0, 1.0 / 12.0, 1.0 / 6.0], [1.0 / 24.0, -1.0 / 12.0, 1.0 / 6.0], [0.0, 0.0, 1.0]];
const TILES: usize = 24;

#[inline(always)]
fn into_body(from: &[f32], step: usize, to: &mut [f32], gap: usize, c: usize) {
    let v: [&[f32]; 6] = std::array::from_fn(|n| &from[n * step..][..c]);
    let mut parts = to.chunks_mut(gap);
    let mut row = || &mut parts.next().unwrap()[..c];
    let (a, b, d, e, f, g) = (row(), row(), row(), row(), row(), row());
    for n in 0..c {
        let x: [f32; 6] = std::array::from_fn(|k| v[k][n]);
        a[n] = 4.0 * x[0] - 5.0 * x[2] + x[4];
        b[n] = -4.0 * (x[1] + x[2]) + x[3] + x[4];
        d[n] = 4.0 * (x[1] - x[2]) - x[3] + x[4];
        e[n] = -2.0 * x[1] - x[2] + 2.0 * x[3] + x[4];
        f[n] = 2.0 * x[1] - x[2] - 2.0 * x[3] + x[4];
        g[n] = 4.0 * x[1] - 5.0 * x[3] + x[5];
    }
}

#[inline(always)]
fn back_body(from: &[f32], step: usize, to: &mut [f32], gap: usize, c: usize) {
    let v: [&[f32]; 6] = std::array::from_fn(|n| &from[n * step..][..c]);
    let mut parts = to.chunks_mut(gap);
    let mut row = || &mut parts.next().unwrap()[..c];
    let (a, b, d, e) = (row(), row(), row(), row());
    for n in 0..c {
        let x: [f32; 6] = std::array::from_fn(|k| v[k][n]);
        let (p, q, r, s) = (x[1] + x[2], x[1] - x[2], x[3] + x[4], x[3] - x[4]);
        a[n] = x[0] + p + r;
        b[n] = q + 2.0 * s;
        d[n] = p + 4.0 * r;
        e[n] = q + 8.0 * s + x[5];
    }
}

fast!(into, into_body, (from: &[f32], step: usize, to: &mut [f32], gap: usize, c: usize));
fast!(back, back_body, (from: &[f32], step: usize, to: &mut [f32], gap: usize, c: usize));

struct Shared(*mut f32);
unsafe impl Sync for Shared {}

impl Shared {
    fn at(&self, n: usize) -> *mut f32 {
        unsafe { self.0.add(n) }
    }
}

impl Conv {
    fn new(weights: &Weights, name: &str, stride: usize, relu: bool) -> Self {
        let (shape, kernel) = weights.get(&format!("{name}.co.weight"));
        let bias = padded(weights.get(&format!("{name}.co.bias")).1, 16);
        let (outs, ins, kh, kw) = (shape[0], shape[1], shape[2], shape[3]);
        let at = |o: usize, c: usize, y: usize, x: usize| kernel[((o * ins + c) * kh + y) * kw + x];
        let (mut plain, mut turned) = (None, Vec::new());
        if kh == 3 && kw == 3 && stride == 1 {
            turned = (0..36)
                .into_par_iter()
                .map(|n| Packed::new(outs, ins, 16, |o, c| (0..9).map(|k| G[n / 6][k / 3] * G[n % 6][k % 3] * at(o, c, k / 3, k % 3)).sum()))
                .collect();
        } else {
            plain = Some(Packed::new(outs, ins * kh * kw, 16, |o, n| at(o, n % ins, n / ins / kw, n / ins % kw)));
        }
        Conv { outs, kh, kw, ins, stride, relu, bias, plain, turned }
    }

    fn run(&self, x: &Tensor) -> Tensor {
        assert_eq!(x.c, self.ins);
        let mut y = match &self.plain {
            Some(kernel) => self.direct(x, kernel),
            None => self.winograd(x),
        };
        if self.relu {
            y.data.par_chunks_mut(1 << 16).for_each(|part| part.iter_mut().for_each(|v| *v = v.max(0.0)));
        }
        y
    }

    fn framed(&self, x: &Tensor, h: usize, w: usize) -> Vec<f32> {
        let mut wide = vec![0.0f32; h * w * x.c];
        for y in 0..x.h {
            wide[((y + self.kh / 2) * w + self.kw / 2) * x.c..][..x.w * x.c].copy_from_slice(&x.data[y * x.w * x.c..][..x.w * x.c]);
        }
        wide
    }

    fn direct(&self, x: &Tensor, kernel: &Packed) -> Tensor {
        let (fh, fw) = (x.h + self.kh / 2 * 2, x.w + self.kw / 2 * 2);
        let wide = self.framed(x, fh, fw);
        let (h, w, wrap) = ((fh - self.kh) / self.stride + 1, (fw - self.kw) / self.stride + 1, kernel.outs);
        let runs: Vec<usize> = (0..self.kh).map(|k| k * fw * x.c).collect();
        let mut y = Tensor::new(h, w, self.outs);
        y.data.par_chunks_mut(w * self.outs).enumerate().for_each(|(row, line)| {
            let mut spare = if wrap == self.outs { Vec::new() } else { vec![0.0f32; w * wrap] };
            let out = if wrap == self.outs { &mut *line } else { &mut spare[..] };
            let source = &wide[row * self.stride * fw * x.c..];
            assert!(source.len() >= self.kh * fw * x.c);
            for block in 0..wrap / 16 {
                for first in (0..w).step_by(6) {
                    let job = Job {
                        x: source[first * self.stride * x.c..].as_ptr(),
                        runs: &runs,
                        run: self.kw * x.c,
                        step: self.stride * x.c,
                        kernel: kernel.block(block).as_ptr(),
                        from: self.bias[block * 16..].as_ptr(),
                        from_gap: 0,
                        out: out[first * wrap + block * 16..].as_mut_ptr(),
                        gap: wrap,
                    };
                    unsafe { work(&job, (w - first).min(6)) };
                }
            }
            if wrap != self.outs {
                line.chunks_exact_mut(self.outs).zip(spare.chunks_exact(wrap)).for_each(|(a, b)| a.copy_from_slice(&b[..self.outs]));
            }
        });
        y
    }

    fn winograd(&self, x: &Tensor) -> Tensor {
        let (th, tw, c, outs) = (x.h.div_ceil(4), x.w.div_ceil(4), x.c, self.outs);
        assert_eq!(outs % 16, 0);
        let mut y = Tensor::new(x.h, x.w, outs);
        let target = Shared(y.data.as_mut_ptr());
        let zero = vec![0.0f32; outs];
        (0..(th * tw).div_ceil(TILES)).into_par_iter().for_each_init(
            || (vec![0.0f32; 36 * TILES * c], vec![0.0f32; 36 * TILES * outs], vec![0.0f32; 36 * c.max(outs)], vec![0.0f32; 36 * c]),
            |(ready, made, middle, near), group| {
                let first = group * TILES;
                let many = TILES.min(th * tw - first);
                for t in 0..many {
                    let (ty, tx) = ((first + t) / tw, (first + t) % tw);
                    near.fill(0.0);
                    let (left, right) = ((tx * 4).saturating_sub(1), (tx * 4 + 5).min(x.w));
                    for sy in (ty * 4).saturating_sub(1)..(ty * 4 + 5).min(x.h) {
                        let to = (sy + 1 - ty * 4) * 6 + left + 1 - tx * 4;
                        near[to * c..][..(right - left) * c].copy_from_slice(&x.data[(sy * x.w + left) * c..][..(right - left) * c]);
                    }
                    for k in 0..6 {
                        into(&near[k * c..], 6 * c, &mut middle[k * c..], 6 * c, c);
                    }
                    for k in 0..6 {
                        into(&middle[k * 6 * c..], c, &mut ready[(k * 6 * TILES + t) * c..], TILES * c, c);
                    }
                }
                for n in 0..36 {
                    self.turned[n].times(&ready[n * TILES * c..], many, &zero, &mut made[n * TILES * outs..]);
                }
                let mut small = [0.0f32; 16 * 256];
                for t in 0..many {
                    let (ty, tx) = ((first + t) / tw, (first + t) % tw);
                    for k in 0..6 {
                        back(&made[(k * 6 * TILES + t) * outs..], TILES * outs, &mut middle[k * outs..], 6 * outs, outs);
                    }
                    for k in 0..4 {
                        back(&middle[k * 6 * outs..], outs, &mut small[k * 4 * outs..], outs, outs);
                    }
                    for dy in 0..4.min(x.h - ty * 4) {
                        for dx in 0..4.min(x.w - tx * 4) {
                            let spot = unsafe { std::slice::from_raw_parts_mut(target.at(((ty * 4 + dy) * x.w + tx * 4 + dx) * outs), outs) };
                            let from = &small[(dx * 4 + dy) * outs..][..outs];
                            spot.iter_mut().zip(from).zip(&self.bias).for_each(|((a, b), d)| *a = b + d);
                        }
                    }
                }
            },
        );
        y
    }
}

fn pool(x: &Tensor) -> Tensor {
    let mut y = Tensor::new(x.h / 2, x.w / 2, x.c);
    let (row, c) = (x.w * x.c, x.c);
    for (h, line) in y.data.chunks_exact_mut((x.w / 2) * c).enumerate() {
        let (a, b) = x.data[2 * h * row..][..2 * row].split_at(row);
        for (w, spot) in line.chunks_exact_mut(c).enumerate() {
            let (a, b) = (&a[2 * w * c..][..2 * c], &b[2 * w * c..][..2 * c]);
            for n in 0..c {
                spot[n] = a[n].max(a[n + c]).max(b[n].max(b[n + c]));
            }
        }
    }
    y
}

struct Norm {
    scale: Vec<f32>,
    shift: Vec<f32>,
}

impl Norm {
    fn new(weights: &Weights, name: &str) -> Self {
        Norm { scale: weights.get(&format!("{name}.layer.weight")).1.to_vec(), shift: weights.get(&format!("{name}.layer.bias")).1.to_vec() }
    }

    fn run(&self, x: &mut Tensor) {
        let (c, row, part) = (x.c, x.w * x.c, x.c / 32);
        let (sum, square) = x
            .data
            .par_chunks(row)
            .map(|line| {
                let (mut sum, mut square) = (vec![0.0f32; c], vec![0.0f32; c]);
                for spot in line.chunks_exact(c) {
                    for n in 0..c {
                        sum[n] += spot[n];
                        square[n] += spot[n] * spot[n];
                    }
                }
                (sum.iter().map(|&v| v as f64).collect::<Vec<_>>(), square.iter().map(|&v| v as f64).collect::<Vec<_>>())
            })
            .reduce(|| (vec![0.0; c], vec![0.0; c]), |mut a, b| {
                a.0.iter_mut().zip(b.0).for_each(|(p, q)| *p += q);
                a.1.iter_mut().zip(b.1).for_each(|(p, q)| *p += q);
                a
            });
        let count = (x.h * x.w * part) as f64;
        let (mut scale, mut shift) = (self.scale.clone(), self.shift.clone());
        for group in 0..32 {
            let own = group * part..(group + 1) * part;
            let mean = sum[own.clone()].iter().sum::<f64>() / count;
            let spread = square[own.clone()].iter().sum::<f64>() / count - mean * mean;
            let by = 1.0 / (spread + 1e-5).sqrt();
            for n in own {
                scale[n] *= by as f32;
                shift[n] -= mean as f32 * scale[n];
            }
        }
        x.data.par_chunks_mut(row).for_each(|line| {
            for spot in line.chunks_exact_mut(c) {
                for n in 0..c {
                    spot[n] = spot[n] * scale[n] + shift[n];
                }
            }
        });
    }
}

#[inline(always)]
fn exp(x: f32) -> f32 {
    let x = x.clamp(-87.0, 87.0) * std::f32::consts::LOG2_E;
    let whole = (x + 127.0 + 0.5) as i32;
    let part = (x - (whole - 127) as f32) * std::f32::consts::LN_2;
    let curve = 1.0 + part * (1.0 + part * (0.5 + part * (1.0 / 6.0 + part * (1.0 / 24.0 + part * (1.0 / 120.0 + part / 720.0)))));
    curve * f32::from_bits((whole << 23) as u32)
}

#[inline(always)]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + exp(-x))
}

#[inline(always)]
fn tanh(x: f32) -> f32 {
    let small = x * (1.0 - x * x * (1.0 / 3.0 - x * x * 2.0 / 15.0));
    let e = exp(-2.0 * x);
    let large = (1.0 - e) / (1.0 + e);
    if x.abs() < 0.02 { small } else { large }
}

#[inline(always)]
fn gates_body(gate: &[f32], said: &mut [f32], cell: &mut [f32], hidden: usize) {
    let (i, rest) = gate.split_at(hidden);
    let (f, rest) = rest.split_at(hidden);
    let (g, o) = rest.split_at(hidden);
    let (o, said, cell) = (&o[..hidden], &mut said[..hidden], &mut cell[..hidden]);
    for k in 0..hidden {
        cell[k] = sigmoid(f[k]) * cell[k] + sigmoid(i[k]) * tanh(g[k]);
        said[k] = sigmoid(o[k]) * tanh(cell[k]);
    }
}

fast!(gates, gates_body, (gate: &[f32], said: &mut [f32], cell: &mut [f32], hidden: usize));

struct Pass {
    input: Packed,
    own: Packed,
    bias: Vec<f32>,
}

struct Lstm {
    hidden: usize,
    wide: usize,
    down: bool,
    ways: [Pass; 2],
}

impl Lstm {
    fn new(weights: &Weights, name: &str, down: bool) -> Self {
        let wide = weights.get(&format!("{name}.layer.weight_ih_l0")).0[1];
        let hidden = weights.get(&format!("{name}.layer.weight_hh_l0")).0[1];
        let ways = ["", "_reverse"].map(|end| {
            let part = |kind: &str| weights.get(&format!("{name}.layer.{kind}_l0{end}")).1;
            let (input, own) = (part("weight_ih"), part("weight_hh"));
            let bias: Vec<f32> = part("bias_ih").iter().zip(part("bias_hh")).map(|(a, b)| a + b).collect();
            Pass { input: Packed::new(4 * hidden, wide, 16, |o, n| input[o * wide + n]), own: Packed::new(4 * hidden, hidden, 64, |o, n| own[o * hidden + n]), bias: padded(&bias, 16) }
        });
        Lstm { hidden, wide, down, ways }
    }

    fn walk(&self, back: bool, x: &[f32], steps: usize, out: &mut [f32]) {
        let (pass, hidden) = (&self.ways[back as usize], self.hidden);
        let each = pass.input.outs;
        let mut fed = vec![0.0f32; steps * each];
        pass.input.times(x, steps, &pass.bias, &mut fed);
        let (mut said, mut cell, mut gate) = (vec![0.0f32; hidden], vec![0.0f32; hidden], vec![0.0f32; pass.own.outs]);
        for n in 0..steps {
            let t = if back { steps - 1 - n } else { n };
            gate[..each].copy_from_slice(&fed[t * each..][..each]);
            for block in 0..pass.own.outs / 64 {
                let spot = gate[block * 64..][..64].as_mut_ptr();
                let job = Job { x: said.as_ptr(), runs: &[0], run: hidden, step: 0, kernel: pass.own.block(block).as_ptr(), from: spot, from_gap: 0, out: spot, gap: 0 };
                unsafe { work(&job, LONG) };
            }
            gates(&gate, &mut said, &mut cell, hidden);
            out[t * 2 * hidden + back as usize * hidden..][..hidden].copy_from_slice(&said);
        }
    }

    fn run(&self, x: &Tensor) -> Tensor {
        assert_eq!(self.wide, x.c);
        let (runs, steps) = if self.down { (x.w, x.h) } else { (x.h, x.w) };
        let wide = 2 * self.hidden;
        let mut y = Tensor::new(runs, steps, wide);
        y.data.par_chunks_mut(steps * wide).enumerate().for_each(|(run, out)| {
            let mut own = Vec::new();
            let fed = if self.down {
                (0..steps).for_each(|t| own.extend_from_slice(&x.data[(t * x.w + run) * x.c..][..x.c]));
                &own[..]
            } else {
                &x.data[run * steps * x.c..][..steps * x.c]
            };
            self.walk(false, fed, steps, out);
            self.walk(true, fed, steps, out);
        });
        if !self.down {
            return y;
        }
        let mut z = Tensor::new(x.h, x.w, wide);
        z.data.par_chunks_mut(x.w * wide).enumerate().for_each(|(t, line)| {
            for (run, spot) in line.chunks_exact_mut(wide).enumerate() {
                spot.copy_from_slice(&y.data[(run * steps + t) * wide..][..wide]);
            }
        });
        z
    }
}

pub struct Reader {
    convs: [Conv; 4],
    walks: [Lstm; 3],
    last: Packed,
    bias: Vec<f32>,
    pub codes: usize,
}

impl Reader {
    pub fn new(w: &Weights) -> Self {
        let (shape, kernel) = w.get("O_18.lin.weight");
        Reader {
            convs: ["C_0", "C_3", "C_6", "C_9"].map(|name| Conv::new(w, name, 1, true)),
            walks: ["L_12", "L_14", "L_16"].map(|name| Lstm::new(w, name, false)),
            last: Packed::new(shape[0], shape[1], 16, |o, n| kernel[o * shape[1] + n]),
            bias: padded(w.get("O_18.lin.bias").1, 16),
            codes: shape[0],
        }
    }

    pub fn read(&self, line: &Tensor) -> Tensor {
        let mut x = self.convs[0].run(line);
        for conv in &self.convs[1..] {
            x = conv.run(&pool(&x));
        }
        let mut flat = Tensor::new(1, x.w, x.h * x.c);
        for w in 0..x.w {
            for h in 0..x.h {
                flat.data[(w * x.h + h) * x.c..][..x.c].copy_from_slice(&x.data[(h * x.w + w) * x.c..][..x.c]);
            }
        }
        for walk in &self.walks {
            flat = walk.run(&flat);
        }
        let mut wide = vec![0.0f32; flat.w * self.last.outs];
        self.last.times(&flat.data, flat.w, &self.bias, &mut wide);
        let mut y = Tensor::new(1, flat.w, self.codes);
        y.data.chunks_exact_mut(self.codes).zip(wide.chunks_exact(self.last.outs)).for_each(|(a, b)| a.copy_from_slice(&b[..self.codes]));
        y
    }
}

pub struct Finder {
    convs: Vec<(Conv, Norm)>,
    first: [Lstm; 2],
    middle: (Conv, Norm),
    second: [Lstm; 2],
    last: Conv,
}

impl Finder {
    pub fn new(w: &Weights) -> Self {
        Finder {
            convs: [("C_0", "Gn_1", 2), ("C_2", "Gn_3", 2), ("C_4", "Gn_5", 1), ("C_6", "Gn_7", 1), ("C_8", "Gn_9", 1)].into_iter().map(|(name, after, stride)| (Conv::new(w, name, stride, true), Norm::new(w, after))).collect(),
            first: [Lstm::new(w, "L_10", false), Lstm::new(w, "L_11", true)],
            middle: (Conv::new(w, "C_12", 1, true), Norm::new(w, "Gn_13")),
            second: [Lstm::new(w, "L_14", true), Lstm::new(w, "L_15", false)],
            last: Conv::new(w, "l_16", 1, false),
        }
    }

    pub fn find(&self, page: &Tensor) -> Tensor {
        let mut x = self.convs[0].0.run(page);
        self.convs[0].1.run(&mut x);
        for (conv, norm) in &self.convs[1..] {
            x = conv.run(&x);
            norm.run(&mut x);
        }
        for walk in &self.first {
            x = walk.run(&x);
        }
        x = self.middle.0.run(&x);
        self.middle.1.run(&mut x);
        for walk in &self.second {
            x = walk.run(&x);
        }
        self.last.run(&x)
    }
}
