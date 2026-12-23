//! Closed, normalized contours for vector animation. Correspondence is computed
//! when creating a morph. Sampling an intermediate outline does not allocate.
use crate::{Bounds, PathBuilder, Pixels, point, px};
use std::sync::Arc;

type Vertex = [f32; 2];

fn lerp([a, b]: Vertex, [c, d]: Vertex, t: f32) -> Vertex {
    [a + t * (c - a), b + t * (d - b)]
}
fn distance([a, b]: Vertex, [c, d]: Vertex) -> f32 {
    (a - c).hypot(b - d)
}

/// A clockwise contour in local coordinates, conventionally in the unit square.
#[derive(Clone, Debug)]
pub struct Contour(Arc<[Vertex]>);

impl Contour {
    /// Remove zero-length edges and normalize winding. Reject non-finite
    /// coordinates, degenerate paths and fewer than three distinct vertices.
    pub fn new(vertices: impl IntoIterator<Item = Vertex>) -> Option<Self> {
        let mut v: Vec<_> = vertices.into_iter().collect();
        v.dedup();
        if v.first() == v.last() {
            v.pop();
        }
        if v.len() < 3 || v.iter().flatten().any(|f| !f.is_finite()) {
            return None;
        }
        let area: f32 = v
            .iter()
            .zip(v.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        if !area.is_finite() || area.abs() < f32::EPSILON {
            return None;
        }
        if area < 0. {
            v[1..].reverse();
        }
        Some(Self(v.into()))
    }

    /// Replace each corner by a quadratic arc. The fraction is relative to the
    /// shorter incident edge, capped at half its length to avoid crossings.
    pub fn rounded(&self, fraction: f32) -> Self {
        if !fraction.is_finite() || fraction <= 0. {
            return self.clone();
        }
        let v = &self.0;
        let mut out = Vec::with_capacity(7 * v.len());
        for (i, &center) in v.iter().enumerate() {
            let (prev, next) = (v[(i + v.len() - 1) % v.len()], v[(i + 1) % v.len()]);
            let (a, b) = (distance(center, prev), distance(center, next));
            let radius = a.min(b) * fraction.min(0.5);
            let l = lerp(center, prev, radius / a);
            let r = lerp(center, next, radius / b);
            for j in 0..=6 {
                let t = j as f32 / 6.;
                out.push(lerp(lerp(l, center, t), lerp(center, r, t), t));
            }
        }
        Self::new(out).unwrap_or_else(|| self.clone())
    }

    /// Flatten a normalized cubic outline for repeated interpolation. Each
    /// segment contains two control points followed by the end point.
    pub fn from_cubics(
        start: [f32; 2],
        segments: impl IntoIterator<Item = [[f32; 2]; 3]>,
    ) -> Option<Self> {
        use lyon_path::{geom::CubicBezierSegment, math::point};
        let xy = |[x, y]: [f32; 2]| point(x, y);
        let mut points = vec![start];
        let mut from = xy(start);
        for [ctrl1, ctrl2, to] in segments {
            if [start, ctrl1, ctrl2, to]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite())
            {
                return None;
            }
            let curve = CubicBezierSegment {
                from,
                ctrl1: xy(ctrl1),
                ctrl2: xy(ctrl2),
                to: xy(to),
            };
            points.extend(curve.flattened(1. / 2048.).map(|p| [p.x, p.y]));
            from = curve.to;
        }
        Self::new(points)
    }

    /// Borrow the contour vertices without the closing duplicate.
    pub fn vertices(&self) -> &[[f32; 2]] {
        &self.0
    }

    fn samples(&self, n: usize) -> Vec<Vertex> {
        let v = &self.0;
        let mut lengths = vec![0.];
        for (a, b) in v.iter().zip(v.iter().cycle().skip(1)) {
            lengths.push(lengths.last().unwrap() + distance(*a, *b));
        }
        let mut i = 0;
        (0..n)
            .map(|sample| {
                let d = lengths[v.len()] * (sample as f32 / n as f32);
                while i + 1 < v.len() && d >= lengths[i + 1] {
                    i += 1;
                }
                lerp(
                    v[i],
                    v[(i + 1) % v.len()],
                    ((d - lengths[i]) / (lengths[i + 1] - lengths[i]).max(f32::EPSILON))
                        .clamp(0., 1.),
                )
            })
            .collect()
    }

    /// Match contours by arc length and least squared travel, independent of
    /// their vertex counts and the original starting corner.
    pub fn morph_to(&self, other: &Self) -> ContourMorph {
        let n = self.0.len().max(other.0.len()).clamp(96, 256);
        let a = self.samples(n);
        let mut b = other.samples(n);
        let mut best = (0, f32::INFINITY);
        for offset in 0..n {
            let mut cost = 0.;
            for (i, p) in a.iter().enumerate() {
                let q = b[(i + offset) % n];
                cost += (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
                if cost >= best.1 {
                    break;
                }
            }
            if cost < best.1 {
                best = (offset, cost);
            }
        }
        b.rotate_left(best.0);
        ContourMorph {
            from: a.into(),
            to: b.into(),
        }
    }

    /// Append this closed shape to a fill or stroke path.
    pub fn append(&self, path: &mut PathBuilder, bounds: Bounds<Pixels>, angle: f32) {
        append(path, bounds, angle, self.0.iter().copied());
    }
}

/// A reusable, matched pair of outlines.
#[derive(Clone, Debug)]
pub struct ContourMorph {
    from: Arc<[Vertex]>,
    to: Arc<[Vertex]>,
}
impl ContourMorph {
    /// Intermediate vertices, including overshoot for spring-driven transitions.
    pub fn at(&self, progress: f32) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.from
            .iter()
            .zip(self.to.iter())
            .map(move |(&a, &b)| lerp(a, b, progress))
    }
    /// Append the interpolated shape, rotated in radians around its center.
    pub fn append(
        &self,
        path: &mut PathBuilder,
        bounds: Bounds<Pixels>,
        progress: f32,
        angle: f32,
    ) {
        append(path, bounds, angle, self.at(progress));
    }
}
fn append(path: &mut PathBuilder, b: Bounds<Pixels>, angle: f32, v: impl Iterator<Item = Vertex>) {
    let (sin, cos) = angle.sin_cos();
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    for (i, [x, y]) in v.enumerate() {
        let (x, y) = ((x - 0.5) * w, (y - 0.5) * h);
        let p = b.center() + point(px(x * cos - y * sin), px(x * sin + y * cos));
        if i == 0 {
            path.move_to(p)
        } else {
            path.line_to(p)
        }
    }
    path.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_and_rotated_vertices_do_not_collapse() {
        let a = Contour::new([[0., 0.], [1., 0.], [1., 1.], [0., 1.]]).unwrap();
        let b = Contour::new([[1., 1.], [1., 0.], [0., 0.], [0., 1.], [1., 1.]]).unwrap();
        let m = a.morph_to(&b);
        assert!(m.at(0.).zip(m.at(1.)).all(|(p, q)| distance(p, q) < 0.0001));
        assert!(Contour::new([[0., 0.], [0., 0.], [0., 1.]]).is_none());
        assert!(Contour::new([[0., 0.], [1., 1.], [f32::NAN, 1.]]).is_none());
        let triangle = Contour::new([[0., 0.], [1., 0.], [0., 1.]]).unwrap();
        assert!(
            a.morph_to(&triangle.rounded(0.3))
                .at(0.5)
                .flatten()
                .all(f32::is_finite)
        );
    }
}
