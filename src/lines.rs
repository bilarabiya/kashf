use crate::net::{Finder, Tensor};
use crate::picture::{blur, edges, resize, Color, Gray};
use rayon::prelude::*;
use std::collections::VecDeque;

pub type Point = (f64, f64);
const AROUND: [(isize, isize); 8] = [(-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1)];

pub struct Found {
    pub baseline: Vec<Point>,
    pub outline: Vec<Point>,
}

struct Mask {
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Mask {
    fn at(&self, y: isize, x: isize) -> bool {
        y >= 0 && x >= 0 && (y as usize) < self.h && (x as usize) < self.w && self.on[y as usize * self.w + x as usize]
    }

    fn groups(&self) -> (Vec<u32>, Vec<Vec<usize>>) {
        let (mut label, mut all) = (vec![0u32; self.on.len()], Vec::new());
        for start in 0..self.on.len() {
            if !self.on[start] || label[start] != 0 {
                continue;
            }
            let id = all.len() as u32 + 1;
            let mut list = vec![start];
            label[start] = id;
            let mut n = 0;
            while n < list.len() {
                let (y, x) = ((list[n] / self.w) as isize, (list[n] % self.w) as isize);
                for (dy, dx) in AROUND {
                    if self.at(y + dy, x + dx) {
                        let next = (y + dy) as usize * self.w + (x + dx) as usize;
                        if label[next] == 0 {
                            label[next] = id;
                            list.push(next);
                        }
                    }
                }
                n += 1;
            }
            all.push(list);
        }
        (label, all)
    }

    fn thin(&mut self) {
        let mut live: Vec<usize> = (0..self.on.len()).filter(|&n| self.on[n]).collect();
        loop {
            let mut changed = false;
            for turn in 0..2 {
                let gone: Vec<usize> = live
                    .par_iter()
                    .copied()
                    .filter(|&n| {
                        let (y, x) = ((n / self.w) as isize, (n % self.w) as isize);
                        let p: [bool; 8] = std::array::from_fn(|k| self.at(y + AROUND[k].0, x + AROUND[k].1));
                        let count = p.iter().filter(|&&v| v).count();
                        let turns = (0..8).filter(|&k| !p[k] && p[(k + 1) % 8]).count();
                        let edge = if turn == 0 { !(p[0] && p[2] && p[4]) && !(p[2] && p[4] && p[6]) } else { !(p[0] && p[2] && p[6]) && !(p[0] && p[4] && p[6]) };
                        (2..=6).contains(&count) && turns == 1 && edge
                    })
                    .collect();
                changed |= !gone.is_empty();
                for n in gone {
                    self.on[n] = false;
                }
                live.retain(|&n| self.on[n]);
            }
            if !changed {
                return;
            }
        }
    }
}

fn ridge(x: &Gray) -> Gray {
    let mut best = vec![0.0f32; x.data.len()];
    let turned = Gray { w: x.w, h: x.h, data: x.data.iter().map(|v| -v).collect() };
    let made: Vec<Vec<f32>> = [1.0f64, 3.0, 5.0, 7.0, 9.0]
        .par_iter()
        .map(|&sigma| {
            let sd = sigma / 2f64.sqrt();
            let g = |t: &Gray, down: bool, over: bool| blur(&blur(t, sd, 5.0, false, down, false), sd, 5.0, true, over, false);
            let (gr, gc) = (g(&turned, true, false), g(&turned, false, true));
            let (rr, rc, cc) = (g(&gr, true, false), g(&gr, false, true), g(&gc, false, true));
            let by = (sigma * sigma) as f32;
            rr.data.iter().zip(&rc.data).zip(&cc.data).map(|((a, b), c)| by * ((a + c) / 2.0 + (b * b + ((a - c) / 2.0).powi(2)).sqrt()).max(0.0)).collect()
        })
        .collect();
    for one in made {
        best.iter_mut().zip(one).for_each(|(a, b)| *a = a.max(b));
    }
    Gray { w: x.w, h: x.h, data: best }
}

pub fn simplify(line: &[Point], most: f64) -> Vec<Point> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (p, q) = (line[a], line[b]);
        let (mut far, mut at) = (most, 0);
        for (n, &r) in line.iter().enumerate().take(b).skip(a + 1) {
            let d = beside(r, p, q);
            if d > far {
                (far, at) = (d, n);
            }
        }
        if at > 0 {
            keep[at] = true;
            stack.extend([(a, at), (at, b)]);
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn beside(r: Point, p: Point, q: Point) -> f64 {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let size = dx * dx + dy * dy;
    let t = if size > 0.0 { (((r.0 - p.0) * dx + (r.1 - p.1) * dy) / size).clamp(0.0, 1.0) } else { 0.0 };
    (r.0 - p.0 - t * dx).hypot(r.1 - p.1 - t * dy)
}

pub fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).sum()
}

fn walk(from: &[usize], label: &[u32], id: u32, skeleton: &Mask, steps: &mut [u32], came: &mut [usize]) -> Vec<usize> {
    let mut queue: VecDeque<usize> = from.iter().copied().collect();
    let mut seen: Vec<usize> = from.to_vec();
    for &n in from {
        steps[n] = 1;
        came[n] = n;
    }
    while let Some(n) = queue.pop_front() {
        let (y, x) = ((n / skeleton.w) as isize, (n % skeleton.w) as isize);
        for k in [0, 2, 4, 6, 1, 3, 5, 7] {
            let (dy, dx) = AROUND[k];
            if skeleton.at(y + dy, x + dx) {
                let next = (y + dy) as usize * skeleton.w + (x + dx) as usize;
                if label[next] == id && steps[next] == 0 {
                    steps[next] = steps[n] + 1;
                    came[next] = n;
                    seen.push(next);
                    queue.push_back(next);
                }
            }
        }
    }
    seen
}

fn trace(came: &[usize], mut at: usize) -> Vec<usize> {
    let mut path = vec![at];
    while came[at] != at {
        at = came[at];
        path.push(at);
    }
    path
}

fn paths(skeleton: &Mask) -> Vec<Vec<usize>> {
    let (label, groups) = skeleton.groups();
    let (mut steps, mut came) = (vec![0u32; label.len()], vec![0usize; label.len()]);
    let mut all = Vec::new();
    for (id, group) in groups.iter().enumerate() {
        let id = id as u32 + 1;
        let ends: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&n| {
                let (y, x) = ((n / skeleton.w) as isize, (n % skeleton.w) as isize);
                AROUND.iter().filter(|(dy, dx)| skeleton.at(y + dy, x + dx)).count() == 1
            })
            .collect();
        if ends.len() < 2 {
            continue;
        }
        let far = |steps: &[u32]| *ends.iter().max_by_key(|&&n| steps[n]).unwrap();
        let clear = |seen: Vec<usize>, steps: &mut [u32]| seen.iter().for_each(|&n| steps[n] = 0);
        let seen = walk(&ends[..1], &label, id, skeleton, &mut steps, &mut came);
        let first = far(&steps);
        clear(seen, &mut steps);
        let seen = walk(&[first], &label, id, skeleton, &mut steps, &mut came);
        let main = trace(&came, far(&steps));
        clear(seen, &mut steps);
        let mut taken = main.clone();
        all.push(main);
        for _ in 0..ends.len().min(12) - 1 {
            let seen = walk(&taken, &label, id, skeleton, &mut steps, &mut came);
            let next = far(&steps);
            let size = steps[next];
            let branch = trace(&came, next);
            clear(seen, &mut steps);
            if size < 40 {
                break;
            }
            taken.extend(&branch);
            all.push(branch);
        }
    }
    all
}

fn contour(group: &[usize], w: usize) -> Vec<Point> {
    let (mut top, mut left, mut bottom, mut right) = (usize::MAX, usize::MAX, 0, 0);
    for &n in group {
        let (y, x) = (n / w, n % w);
        (top, left, bottom, right) = (top.min(y), left.min(x), bottom.max(y), right.max(x));
    }
    let (wide, tall) = (right - left + 3, bottom - top + 3);
    let mut small = Mask { w: wide, h: tall, on: vec![false; wide * tall] };
    for &n in group {
        small.on[(n / w - top + 1) * wide + n % w - left + 1] = true;
    }
    let start = small.on.iter().position(|&v| v).unwrap();
    let start = ((start / wide) as isize, (start % wide) as isize);
    let (mut now, mut from) = (start, 6usize);
    let mut edge = Vec::new();
    for _ in 0..8 * group.len() + 8 {
        edge.push(((now.1 as usize + left) as f64 - 1.0, (now.0 as usize + top) as f64 - 1.0));
        let Some(k) = (1..=8).map(|k| (from + k) % 8).find(|&k| small.at(now.0 + AROUND[k].0, now.1 + AROUND[k].1)) else { break };
        now = (now.0 + AROUND[k].0, now.1 + AROUND[k].1);
        from = (k + if k % 2 == 1 { 5 } else { 6 }) % 8;
        if now == start {
            break;
        }
    }
    edge
}

pub fn inside(p: Point, shape: &[Point]) -> bool {
    let mut odd = false;
    for n in 0..shape.len() {
        let (a, b) = (shape[n], shape[(n + 1) % shape.len()]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

fn spread(x: &Gray, size: isize) -> Gray {
    let pass = |x: &Gray, across: bool| {
        let mut out = x.clone();
        out.data.par_chunks_mut(x.w).enumerate().for_each(|(y, line)| {
            for (n, value) in line.iter_mut().enumerate() {
                for d in -size / 2..size - size / 2 {
                    let (a, b) = if across { (y as isize, n as isize + d) } else { (y as isize + d, n as isize) };
                    if a >= 0 && b >= 0 && (a as usize) < x.h && (b as usize) < x.w {
                        *value = value.max(x.data[a as usize * x.w + b as usize]);
                    }
                }
            }
        });
        out
    };
    pass(&pass(x, true), false)
}

fn meet(p: Point, d: Point, a: Point, b: Point) -> Option<f64> {
    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
    let turn = d.0 * ey - d.1 * ex;
    if turn.abs() < 1e-9 {
        return None;
    }
    let (fx, fy) = (a.0 - p.0, a.1 - p.1);
    let t = (fx * ey - fy * ex) / turn;
    let s = (fx * d.1 - fy * d.0) / turn;
    (t >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&s)).then_some(t)
}

fn exit(p: Point, d: Point, w: f64, h: f64) -> f64 {
    let one = |p: f64, d: f64, end: f64| if d > 1e-9 { (end - p) / d } else if d < -1e-9 { -p / d } else { f64::MAX };
    one(p.0, d.0, w).min(one(p.1, d.1, h)).max(0.0)
}

fn between(us: &[f64], vs: &[f64], u: f64) -> f64 {
    if u <= us[0] {
        return vs[0];
    }
    let n = us.partition_point(|&x| x < u).min(us.len() - 1);
    let (a, b) = (us[n - 1], us[n]);
    if b - a < 1e-9 { vs[n] } else { vs[n - 1] + (vs[n] - vs[n - 1]) * ((u - a) / (b - a)).clamp(0.0, 1.0) }
}

struct Frame {
    from: Point,
    along: Point,
}

impl Frame {
    fn place(&self, u: f64, v: f64) -> Point {
        (self.from.0 + u * self.along.0 - v * self.along.1, self.from.1 + u * self.along.1 + v * self.along.0)
    }

    fn local(&self, p: Point) -> Point {
        let (x, y) = (p.0 - self.from.0, p.1 - self.from.1);
        (x * self.along.0 + y * self.along.1, y * self.along.0 - x * self.along.1)
    }
}

fn seam(ink: &Gray, frame: &Frame, columns: &[f64], low: &[f64], high: &[f64], base: &[f64]) -> Vec<f64> {
    let start = low.iter().copied().fold(f64::MAX, f64::min).floor() - 2.0;
    let rows = (high.iter().copied().fold(f64::MIN, f64::max).ceil() + 2.0 - start) as usize + 1;
    let (mut cost, mut total, mut count) = (vec![f32::MAX; rows * columns.len()], 0.0f64, 0usize);
    for (n, &u) in columns.iter().enumerate() {
        for r in 0..rows {
            let v = start + r as f64;
            if v < low[n] - 2.0 || v > high[n] + 2.0 {
                continue;
            }
            let p = frame.place(u, v);
            let (x, y) = (p.0.round(), p.1.round());
            if x < 0.0 || y < 0.0 || x >= ink.w as f64 || y >= ink.h as f64 {
                continue;
            }
            let value = ink.data[y as usize * ink.w + x as usize];
            cost[n * rows + r] = value;
            total += value as f64;
            count += 1;
        }
    }
    let pull = (total / count.max(1) as f64 / 150.0) as f32;
    for n in 0..columns.len() {
        for r in 0..rows {
            let value = &mut cost[n * rows + r];
            *value = if *value == f32::MAX { 99999.0 } else { *value + pull * (start + r as f64 - base[n]).abs() as f32 };
        }
    }
    let mut back = vec![0i8; cost.len()];
    for n in 1..columns.len() {
        let (before, now) = cost.split_at_mut(n * rows);
        let before = &before[(n - 1) * rows..];
        for r in 0..rows {
            let mut best = (f32::MAX, 0i8);
            for d in -1i8..=1 {
                let q = r as isize + d as isize;
                if q >= 0 && (q as usize) < rows && before[q as usize] < best.0 {
                    best = (before[q as usize], d);
                }
            }
            now[r] += best.0;
            back[n * rows + r] = best.1;
        }
    }
    let last = columns.len() - 1;
    let mut r = (0..rows).min_by(|&a, &b| cost[last * rows + a].total_cmp(&cost[last * rows + b])).unwrap();
    let mut path = vec![0.0; columns.len()];
    for n in (0..=last).rev() {
        path[n] = start + r as f64;
        r = (r as isize + back[n * rows + r] as isize) as usize;
    }
    let mean = path.iter().sum::<f64>() / path.len() as f64;
    let sd = (path.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / path.len() as f64).sqrt();
    path.iter().map(|v| v.clamp(mean - sd, mean + sd)).collect()
}

fn outline(line: &[Point], others: &[Vec<Point>], ink: &Gray) -> Vec<Point> {
    let (mut dx, mut dy) = (0.0, 0.0);
    for p in line.windows(2) {
        let (x, y) = (p[1].0 - p[0].0, p[1].1 - p[0].1);
        let size = x.hypot(y);
        dx += x * size;
        dy += y * size;
    }
    let size = dx.hypot(dy);
    let along = (dx / size, dy / size);
    let frame = Frame { from: line[0], along };
    let whole = length(line);
    let mut points = vec![line[0]];
    let (mut done, mut next) = (0.0, 10.0);
    for p in line.windows(2) {
        let size = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1);
        while next < done + size && next < whole - 1.0 {
            let t = (next - done) / size;
            points.push((p[0].0 + t * (p[1].0 - p[0].0), p[0].1 + t * (p[1].1 - p[0].1)));
            next += 10.0;
        }
        done += size;
    }
    points.push(line[line.len() - 1]);
    let (w, h) = (ink.w as f64 - 1.0, ink.h as f64 - 1.0);
    let (up, down) = ((along.1, -along.0), (-along.1, along.0));
    let mut above: Vec<f64> = points.iter().map(|&p| exit(p, up, w, h)).collect();
    let mut below: Vec<f64> = points.iter().map(|&p| exit(p, down, w, h)).collect();
    for other in others {
        let hits = |d: Point| -> Vec<Option<f64>> { points.iter().map(|&p| other.windows(2).filter_map(|s| meet(p, d, s[0], s[1])).reduce(f64::min)).collect() };
        let high = hits(up);
        let (side, found) = if high.iter().any(Option::is_some) { (&mut above, high) } else { (&mut below, hits(down)) };
        for (depth, hit) in side.iter_mut().zip(found) {
            if let Some(t) = hit {
                *depth = depth.min((t - 1.0).max(0.0));
            }
        }
    }
    let local: Vec<Point> = points.iter().map(|&p| frame.local(p)).collect();
    let us: Vec<f64> = local.iter().map(|p| p.0).collect();
    let vs: Vec<f64> = local.iter().map(|p| p.1).collect();
    let tops: Vec<f64> = vs.iter().zip(&above).map(|(v, d)| v - d).collect();
    let ends: Vec<f64> = vs.iter().zip(&below).map(|(v, d)| v + d).collect();
    let lifted: Vec<f64> = vs.iter().zip(&above).map(|(v, d)| v - (d - 2.0).min(8.0).max(0.0)).collect();
    let reach = us[us.len() - 1];
    let count = ((reach * (600.0 / reach).min(1.0)).round() as usize).max(2);
    let columns: Vec<f64> = (0..=count).map(|n| reach * n as f64 / count as f64).collect();
    let spread = |edge: &[f64]| -> Vec<f64> { columns.iter().map(|&u| between(&us, edge, u)).collect() };
    let (top, end, base, raised) = (spread(&tops), spread(&ends), spread(&vs), spread(&lifted));
    let high = seam(ink, &frame, &columns, &top, &raised, &raised);
    let low = seam(ink, &frame, &columns, &base, &end, &base);
    let edge = |path: Vec<f64>, shift: f64| -> Vec<Point> {
        let line: Vec<Point> = columns.iter().copied().zip(path).collect();
        simplify(&line, 5.0).iter().map(|&(u, v)| (u, v + shift)).collect()
    };
    let mut shape = vec![frame.place(us[0], vs[0])];
    for (u, v) in edge(high, -4.0) {
        shape.push(frame.place(u, v.max(between(&us, &tops, u))));
    }
    shape.push(frame.place(reach, vs[vs.len() - 1]));
    for &(u, v) in edge(low, 4.0).iter().rev() {
        shape.push(frame.place(u, v.min(between(&us, &ends, u))));
    }
    shape.iter().map(|p| (p.0.clamp(0.0, w), p.1.clamp(0.0, h))).collect()
}

type Box4 = (f64, f64, f64, f64);

fn bounds(line: &[Point]) -> Box4 {
    line.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)))
}

fn sorted(boxes: &[Box4]) -> Vec<usize> {
    let n = boxes.len();
    let mut before = vec![false; n * n];
    for (i, u) in boxes.iter().enumerate() {
        for (j, v) in boxes.iter().enumerate() {
            if u.0 < v.2 && u.2 > v.0 {
                before[i * n + j] = u.1 < v.1;
            } else if i != j && v.2 <= u.0 {
                before[i * n + j] = !boxes.iter().any(|w| w != u && w != v && w.3 >= u.1.min(v.1) && w.1 <= u.3.max(v.3) && w.0 < u.2.min(v.2) && w.2 > u.0.max(v.0));
            }
        }
    }
    fn visit(k: usize, n: usize, before: &[bool], seen: &mut [bool], out: &mut Vec<usize>) {
        if seen[k] {
            return;
        }
        seen[k] = true;
        for i in 0..n {
            if before[i * n + k] {
                visit(i, n, before, seen, out);
            }
        }
        out.push(k);
    }
    let (mut seen, mut out) = (vec![false; n], Vec::new());
    for k in 0..n {
        visit(k, n, &before, &mut seen, &mut out);
    }
    out
}

fn ordered(lines: Vec<Found>, regions: &[Vec<Point>]) -> Vec<Found> {
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); regions.len()];
    let (mut boxes, mut what) = (Vec::new(), Vec::new());
    for (n, line) in lines.iter().enumerate() {
        let half = length(&line.baseline) / 2.0;
        let middle = crate::cut::along(&line.baseline, half);
        match regions.iter().position(|r| inside(middle, r)) {
            Some(r) => held[r].push(n),
            None => {
                boxes.push(bounds(&line.baseline));
                what.push(vec![n]);
            }
        }
    }
    for (region, inner) in regions.iter().zip(held) {
        if !inner.is_empty() {
            let own: Vec<Box4> = inner.iter().map(|&n| bounds(&lines[n].baseline)).collect();
            boxes.push(bounds(region));
            what.push(sorted(&own).into_iter().map(|k| inner[k]).collect());
        }
    }
    let mut left: Vec<Option<Found>> = lines.into_iter().map(Some).collect();
    sorted(&boxes).into_iter().flat_map(|k| what[k].clone()).filter_map(|n| left[n].take()).collect()
}

pub fn lines(page: &Color, finder: &Finder) -> Vec<Found> {
    let (w, h) = ((page.w as f64 * 1800.0 / page.h as f64) as usize, 1800usize);
    if w < 32 {
        return Vec::new();
    }
    let parts: Vec<Gray> = (0..3).into_par_iter().map(|n| resize(&page.part(n), w, h)).collect();
    let most = parts.iter().flat_map(|p| p.data.iter().copied()).fold(0.0, f32::max);
    let input = Tensor { h, w, c: 3, data: (0..w * h).flat_map(|n| [0, 1, 2].map(|k: usize| (most - parts[k].data[n]) / 255.0)).collect() };
    let flat = Color { w, h, data: (0..w * h).flat_map(|n| [parts[0].data[n] as u8, parts[1].data[n] as u8, parts[2].data[n] as u8]).collect() }.gray();
    let small = finder.find(&input);
    let map = |c: usize| {
        let mut out = Gray { w, h, data: vec![0.0; w * h] };
        out.data.par_chunks_mut(w).enumerate().for_each(|(y, line)| {
            let row = &small.data[y * small.h / h * small.w * 4..][..small.w * 4];
            for (x, value) in line.iter_mut().enumerate() {
                *value = 1.0 / (1.0 + (-row[x * small.w / w * 4 + c]).exp());
            }
        });
        out
    };
    let (start, stop) = (spread(&map(0), 20), spread(&map(1), 20));
    let blobs = Mask { w, h, on: ridge(&map(2)).data.iter().map(|&v| v > 0.17).collect() };
    let mut skeleton = Mask { w, h, on: blobs.on.clone() };
    skeleton.thin();
    let mut found: Vec<Vec<Point>> = Vec::new();
    for path in paths(&skeleton) {
        let raw: Vec<Point> = path.iter().map(|&n| ((n % w) as f64, (n / w) as f64)).collect();
        let mut line = simplify(&raw, 3.0);
        if line.len() < 2 {
            continue;
        }
        for _ in 0..2 {
            let (a, b) = (line[0], line[1]);
            let size = (a.0 - b.0).hypot(a.1 - b.1).max(1e-9);
            let d = ((a.0 - b.0) / size, (a.1 - b.1) / size);
            let mut t = 0.0;
            while t < 10.0 * size && blobs.at((a.1 + (t + 1.0) * d.1).round() as isize, (a.0 + (t + 1.0) * d.0).round() as isize) {
                t += 1.0;
            }
            line[0] = ((a.0 + t * d.0).round(), (a.1 + t * d.1).round());
            line.reverse();
        }
        let sign = |p: Point| {
            let n = p.1.clamp(0.0, h as f64 - 1.0) as usize * w + p.0.clamp(0.0, w as f64 - 1.0) as usize;
            start.data[n] - stop.data[n]
        };
        let (a, b) = (sign(line[0]), sign(line[line.len() - 1]));
        if (a < -0.2 && b > 0.2) || (!(a > 0.2 && b < -0.2) && line[0].0 > line[line.len() - 1].0) {
            line.reverse();
        }
        if length(&line) >= 5.0 {
            found.push(line);
        }
    }
    let mask = Mask { w: small.w, h: small.h, on: small.data.iter().skip(3).step_by(4).map(|&v| v > 0.0).collect() };
    let (ax, ay) = (w as f64 / small.w as f64, h as f64 / small.h as f64);
    let regions: Vec<Vec<Point>> = mask
        .groups()
        .1
        .iter()
        .filter(|g| g.len() > 6)
        .map(|g| {
            let mut edge = contour(g, small.w);
            edge.push(edge[0]);
            simplify(&edge, 2.5).iter().map(|p| (p.0 * ax + 1.5, p.1 * ay + 1.5)).collect()
        })
        .filter(|r: &Vec<Point>| r.len() > 3)
        .collect();
    let ink = edges(&flat);
    let (sx, sy) = (page.w as f64 / w as f64, page.h as f64 / h as f64);
    let scale = |line: &[Point]| -> Vec<Point> { line.iter().map(|p| (p.0 * sx, p.1 * sy)).collect() };
    let made: Vec<Found> = (0..found.len())
        .into_par_iter()
        .map(|n| {
            let others: Vec<Vec<Point>> = found.iter().enumerate().filter(|(k, _)| *k != n).map(|(_, l)| l.clone()).collect();
            Found { baseline: scale(&found[n]), outline: scale(&outline(&found[n], &others, &ink)) }
        })
        .collect();
    let regions: Vec<Vec<Point>> = regions.iter().map(|r| scale(r)).collect();
    ordered(made, &regions)
}
