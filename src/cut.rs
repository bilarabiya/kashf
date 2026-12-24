use crate::lines::{length, Found, Point};
use crate::net::Tensor;
use crate::picture::{resize, Gray};

pub fn along(line: &[Point], mut far: f64) -> Point {
    for p in line.windows(2) {
        let size = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1);
        if far <= size && size > 0.0 {
            let t = far / size;
            return (p[0].0 + t * (p[1].0 - p[0].0), p[0].1 + t * (p[1].1 - p[0].1));
        }
        far -= size;
    }
    line[line.len() - 1]
}

struct Track {
    points: Vec<Point>,
    steps: Vec<f64>,
    ways: Vec<Point>,
}

impl Track {
    fn new(line: &[Point]) -> Self {
        let mut points: Vec<Point> = Vec::new();
        for &p in line {
            if points.last().is_none_or(|q: &Point| (q.0 - p.0).hypot(q.1 - p.1) > 0.5) {
                points.push(p);
            }
        }
        let (mut steps, mut ways) = (vec![0.0], Vec::new());
        for p in points.windows(2) {
            let size = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1);
            steps.push(steps[steps.len() - 1] + size);
            ways.push(((p[1].0 - p[0].0) / size, (p[1].1 - p[0].1) / size));
        }
        Track { points, steps, ways }
    }

    fn local(&self, p: Point) -> Point {
        let mut best = (f64::MAX, (0.0, 0.0));
        for (k, d) in self.ways.iter().enumerate() {
            let (x, y) = (p.0 - self.points[k].0, p.1 - self.points[k].1);
            let u = x * d.0 + y * d.1;
            let v = y * d.0 - x * d.1;
            let out = (-u).max(u - (self.steps[k + 1] - self.steps[k])).max(0.0);
            let far = out * out + v * v;
            if far < best.0 {
                best = (far, (self.steps[k] + u, v));
            }
        }
        best.1
    }

    fn at(&self, u: f64, bend: f64) -> (Point, Point) {
        let last = self.ways.len() - 1;
        let k = self.steps[1..=last].partition_point(|&s| s <= u);
        let d = self.ways[k];
        let p = (self.points[k].0 + (u - self.steps[k]) * d.0, self.points[k].1 + (u - self.steps[k]) * d.1);
        let half = |k: usize| ((self.steps[k + 1] - self.steps[k]) / 2.0).min(bend);
        let mix = |a: usize, b: usize| {
            let (low, high) = (self.steps[b] - half(a), self.steps[b] + half(b));
            let t = ((u - low) / (high - low)).clamp(0.0, 1.0);
            let (x, y) = ((1.0 - t) * self.ways[a].0 + t * self.ways[b].0, (1.0 - t) * self.ways[a].1 + t * self.ways[b].1);
            let size = x.hypot(y).max(1e-9);
            (x / size, y / size)
        };
        let way = if k > 0 && u < self.steps[k] + half(k) {
            mix(k - 1, k)
        } else if k < last && u > self.steps[k + 1] - half(k) {
            mix(k, k + 1)
        } else {
            d
        };
        (p, (-way.1, way.0))
    }
}

pub struct Strip {
    pub input: Tensor,
    pub wide: f64,
    pub start: f64,
}

pub fn strip(page: &Gray, line: &Found) -> Option<Strip> {
    if line.baseline.len() < 2 || length(&line.baseline) < 5.0 || line.outline.len() < 4 {
        return None;
    }
    let track = Track::new(&line.baseline);
    if track.ways.is_empty() {
        return None;
    }
    let shape = &line.outline;
    let edge = |f: fn(f64, f64) -> f64, from: f64, y: bool| shape.iter().map(|p| if y { p.1 } else { p.0 }).fold(from, f);
    let (left, right) = (edge(f64::min, f64::MAX, false).floor().max(0.0) as usize, (edge(f64::max, 0.0, false).ceil() as usize).min(page.w - 1));
    let (top, bottom) = (edge(f64::min, f64::MAX, true).floor().max(0.0) as usize, (edge(f64::max, 0.0, true).ceil() as usize).min(page.h - 1));
    let (w, h) = (right - left + 1, bottom - top + 1);
    let mut patch = vec![0.0f32; w * h];
    for y in 0..h {
        let row = (y + top) as f64;
        let mut cuts: Vec<f64> = (0..shape.len())
            .filter_map(|n| {
                let (a, b) = (shape[n], shape[(n + 1) % shape.len()]);
                ((a.1 > row) != (b.1 > row)).then(|| a.0 + (row - a.1) / (b.1 - a.1) * (b.0 - a.0))
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.chunks_exact(2) {
            let (a, b) = ((pair[0] - 1.0).round().max(left as f64) as usize, (pair[1] + 1.0).round().min(right as f64) as usize);
            if a <= b {
                patch[y * w + a - left..=y * w + b - left].copy_from_slice(&page.data[(y + top) * page.w + a..=(y + top) * page.w + b]);
            }
        }
    }
    let local: Vec<Point> = shape.iter().map(|&p| track.local(p)).collect();
    let far = |f: fn(f64, f64) -> f64, from: f64, y: bool| local.iter().map(|p| if y { p.1 } else { p.0 }).fold(from, f);
    let (u0, u1) = (far(f64::min, f64::MAX, false).floor(), far(f64::max, f64::MIN, false).floor());
    let (v0, v1) = (far(f64::min, f64::MAX, true).floor(), far(f64::max, f64::MIN, true).floor());
    let (cols, rows) = ((u1 - u0) as usize + 1, (v1 - v0) as usize + 1);
    if cols < 3 || rows < 3 || cols > 20000 || rows > 5000 {
        return None;
    }
    let mut flat = vec![0.0f32; cols * rows];
    for c in 0..cols {
        let (p, n) = track.at(u0 + c as f64, rows as f64 / 3.0);
        for r in 0..rows {
            let v = v0 + r as f64;
            let (x, y) = (p.0 + v * n.0 - left as f64, p.1 + v * n.1 - top as f64);
            if x < 0.0 || y < 0.0 || x > (w - 1) as f64 || y > (h - 1) as f64 {
                continue;
            }
            let (a, b) = (x as usize, y as usize);
            let (fx, fy) = ((x - a as f64) as f32, (y - b as f64) as f32);
            let (a1, b1) = ((a + 1).min(w - 1), (b + 1).min(h - 1));
            let high = patch[b * w + a] * (1.0 - fx) + patch[b * w + a1] * fx;
            let low = patch[b1 * w + a] * (1.0 - fx) + patch[b1 * w + a1] * fx;
            flat[r * cols + c] = (high * (1.0 - fy) + low * fy).round();
        }
    }
    let busy = |r: usize, c: usize| flat[r * cols + c] > 0.0;
    let r0 = (0..rows).find(|&r| (0..cols).any(|c| busy(r, c)))?;
    let r1 = (0..rows).rfind(|&r| (0..cols).any(|c| busy(r, c)))?;
    let c0 = (0..cols).find(|&c| (0..rows).any(|r| busy(r, c)))?;
    let c1 = (0..cols).rfind(|&c| (0..rows).any(|r| busy(r, c)))?;
    let (cw, ch) = (c1 - c0 + 1, r1 - r0 + 1);
    let crop = Gray { w: cw, h: ch, data: (r0..=r1).flat_map(|r| flat[r * cols + c0..=r * cols + c1].iter().copied()).collect() };
    let wide = cw * 120 / ch;
    if wide < 8 {
        return None;
    }
    let ready = resize(&crop, wide, 120);
    let mut input = Tensor::new(120, wide + 32, 1);
    for r in 0..120 {
        for c in 0..wide {
            input.data[r * (wide + 32) + c + 16] = (255.0 - ready.data[r * wide + c]) / 255.0;
        }
    }
    let (low, high) = ready.data.iter().fold((f32::MAX, f32::MIN), |b, &v| (b.0.min(v), b.1.max(v)));
    (high > low).then_some(Strip { input, wide: cw as f64, start: u0 + c0 as f64 })
}
