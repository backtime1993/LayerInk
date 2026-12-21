//! Editable anchors for one stroke. Only a commit replaces the source geometry.
use egui::*;
use layerink::model::{Line, P, parse_d};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Knot {
    pub p: P,
    // None on both ends of a segment denotes a straight line.
    handles: [Option<P>; 2],
}
impl Knot {
    fn new(p: P) -> Self {
        Self {
            p,
            handles: [None; 2],
        }
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Curve {
    pub knots: Vec<Knot>,
    pub closed: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Grip {
    Point(usize),
    Handle(usize, usize),
}

fn segment_distance(p: P, a: P, b: P) -> (f32, f32) {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-12)).clamp(0., 1.);
    (p.distance_sq(a + d * t), t)
}

pub(super) fn distance(line: &Line, p: P) -> f32 {
    line.points
        .windows(2)
        .map(|a| segment_distance(p, a[0], a[1]).0)
        .fold(f32::INFINITY, f32::min)
}

impl Curve {
    pub fn read(line: &Line) -> Option<Self> {
        use svgtypes::SimplePathSegment::*;
        let mut knots: Vec<Knot> = vec![];
        let mut closed = false;
        if let Some(raw) = &line.raw {
            let pt = |x: f64, y: f64| pos2(x as f32, y as f32);
            for part in svgtypes::SimplifyingPathParser::from(raw.as_str()) {
                if closed {
                    return None;
                }
                match part.ok()? {
                    MoveTo { x, y } if knots.is_empty() => knots.push(Knot::new(pt(x, y))),
                    MoveTo { .. } => return None,
                    LineTo { x, y } => knots.push(Knot::new(pt(x, y))),
                    CurveTo {
                        x1,
                        y1,
                        x2,
                        y2,
                        x,
                        y,
                    } => {
                        knots.last_mut()?.handles[1] = Some(pt(x1, y1));
                        knots.push(Knot {
                            p: pt(x, y),
                            handles: [Some(pt(x2, y2)), None],
                        })
                    }
                    Quadratic { x1, y1, x, y } => {
                        // Elevate exactly, so adjacent handles can move independently.
                        let start = knots.last_mut()?;
                        let control = pt(x1, y1);
                        let p = pt(x, y);
                        start.handles[1] = Some(start.p.lerp(control, 2. / 3.));
                        knots.push(Knot {
                            p,
                            handles: [Some(p.lerp(control, 2. / 3.)), None],
                        })
                    }
                    ClosePath => closed = true,
                }
            }
        } else {
            knots.extend(line.points.iter().copied().map(Knot::new));
            closed = knots.len() > 2 && line.points.first() == line.points.last();
        }
        if closed && knots.len() > 1 && knots.last()?.p == knots[0].p {
            let end = knots.pop()?;
            knots[0].handles[0] = end.handles[0];
        }
        if knots.len() < 2 {
            return None;
        }
        Some(Self { knots, closed })
    }
    fn edges(&self) -> usize {
        self.knots.len().saturating_sub(usize::from(!self.closed))
    }
    fn next(&self, i: usize) -> usize {
        (i + 1) % self.knots.len()
    }
    fn controls(&self, i: usize) -> [P; 4] {
        let a = self.knots[i];
        let b = self.knots[self.next(i)];
        [
            a.p,
            a.handles[1].unwrap_or_else(|| a.p.lerp(b.p, 1. / 3.)),
            b.handles[0].unwrap_or_else(|| b.p.lerp(a.p, 1. / 3.)),
            b.p,
        ]
    }
    fn straight(&self, i: usize) -> bool {
        self.knots[i].handles[1].is_none() && self.knots[self.next(i)].handles[0].is_none()
    }
    pub fn handle(&self, i: usize, side: usize) -> Option<(P, bool)> {
        let n = self.knots.len();
        let k = self.knots[i];
        if let Some(h) = k.handles[side] {
            return Some((h, true));
        }
        if !self.closed && ((side == 0 && i == 0) || (side == 1 && i + 1 == n)) {
            return None;
        }
        let j = if side == 0 {
            (i + n - 1) % n
        } else {
            self.next(i)
        };
        Some((k.p.lerp(self.knots[j].p, 1. / 3.), false))
    }
    /// A drag only needs tessellated points. Serialize the editable SVG on commit.
    pub fn preview(&self, line: &mut Line) -> bool {
        line.raw = None;
        line.points.clear();
        line.points.push(self.knots[0].p);
        for i in 0..self.edges() {
            let next = self.next(i);
            if self.straight(i) {
                let p = self.knots[next].p;
                if next != 0 || line.points.last() != Some(&p) {
                    line.points.push(p);
                }
            } else {
                let [_, b, c, d] = self.controls(i);
                line.push_cubic(b, c, d);
            }
            if line.points.len() >= Line::POINT_LIMIT {
                return false;
            }
        }
        true
    }
    pub fn line(&self) -> Option<Line> {
        let p = self.knots.first()?.p;
        let mut d = format!("M{} {}", p.x, p.y);
        for i in 0..self.edges() {
            let [_, a, b, q] = self.controls(i);
            if self.straight(i) {
                if self.next(i) != 0 {
                    write!(d, "L{} {}", q.x, q.y).ok()?
                }
            } else {
                write!(d, "C{} {} {} {} {} {}", a.x, a.y, b.x, b.y, q.x, q.y).ok()?;
            }
        }
        if self.closed {
            d.push('Z')
        }
        parse_d(&d, 1., P::ZERO).ok()?.pop()
    }
    pub fn shift(&mut self, grip: Grip, by: Vec2, independent: bool, bounds: Rect) {
        match grip {
            Grip::Point(i) => {
                let k = &mut self.knots[i];
                let target = bounds.clamp(k.p + by);
                for h in k.handles.iter_mut().flatten() {
                    *h += target - k.p;
                }
                k.p = target;
            }
            Grip::Handle(i, side) => {
                let Some((handle, _)) = self.handle(i, side) else {
                    return;
                };
                let k = &mut self.knots[i];
                let h = handle + by;
                k.handles[side] = Some(h);
                if !independent
                    && let Some(other) = k.handles[1 - side]
                    && h.distance_sq(k.p) > 1e-8
                    && handle.distance_sq(k.p) > 1e-8
                {
                    // Rotate the paired tangent by the same angle. Preserve existing corners.
                    let a = (handle - k.p).normalized();
                    let b = (h - k.p).normalized();
                    let v = other - k.p;
                    k.handles[1 - side] =
                        Some(k.p + v * a.dot(b) + vec2(-v.y, v.x) * (a.x * b.y - a.y * b.x));
                }
            }
        }
    }
    // Find the closest point on the actual curve, not a sampled rendering vertex.
    pub fn closest(&self, p: P) -> Option<(usize, f32, f32)> {
        let mut best = None;
        let mut distance = f32::INFINITY;
        for i in 0..self.edges() {
            let controls = self.controls(i);
            if Rect::from_points(&controls).distance_sq_to_pos(p) > distance {
                continue;
            }
            let [a, _, _, b] = controls;
            let (d, t) = if self.straight(i) {
                segment_distance(p, a, b)
            } else {
                let eval = |t: f32| split(controls, t).0[3].distance_sq(p);
                let sample = (0..=32)
                    .map(|k| k as f32 / 32.)
                    .min_by(|&a, &b| eval(a).total_cmp(&eval(b)))?;
                let (mut lo, mut hi) = ((sample - 1. / 32.).max(0.), (sample + 1. / 32.).min(1.));
                for _ in 0..20 {
                    let step = (hi - lo) / 3.;
                    if eval(lo + step) < eval(hi - step) {
                        hi -= step
                    } else {
                        lo += step
                    }
                }
                let t = (lo + hi) * 0.5;
                (eval(t), t)
            };
            if d < distance {
                distance = d;
                best = Some((i, t, d))
            }
        }
        best
    }
    pub fn insert(&mut self, i: usize, t: f32) -> usize {
        let j = self.next(i);
        let (l, r) = split(self.controls(i), t);
        let mut k = Knot::new(l[3]);
        if !self.straight(i) {
            self.knots[i].handles[1] = Some(l[1]);
            k.handles = [Some(l[2]), Some(r[1])];
            self.knots[j].handles[0] = Some(r[2]);
        }
        self.knots.insert(i + 1, k);
        i + 1
    }
    pub fn remove(&mut self, i: usize) -> bool {
        if self.knots.len() <= if self.closed { 3 } else { 2 } || i >= self.knots.len() {
            return false;
        }
        self.knots.remove(i);
        if !self.closed {
            self.knots[0].handles[0] = None;
            self.knots.last_mut().unwrap().handles[1] = None;
        }
        true
    }
}

// De Casteljau subdivision preserves both the curve and its tangents.
fn split([a, b, c, d]: [P; 4], t: f32) -> ([P; 4], [P; 4]) {
    let ab = a.lerp(b, t);
    let bc = b.lerp(c, t);
    let cd = c.lerp(d, t);
    let l = ab.lerp(bc, t);
    let r = bc.lerp(cd, t);
    let p = l.lerp(r, t);
    ([a, ab, l, p], [p, r, cd, d])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> Curve {
        Curve::read(&parse_d(s, 1., P::ZERO).unwrap()[0]).unwrap()
    }
    #[test]
    fn live_preview_matches_committed_points() {
        let mut preview = parse_d("M1 1L2 2", 1., P::ZERO).unwrap().remove(0);
        for s in [
            "M1 1L5 4L8 4Z",
            "M5 4Q30 3 70 50C90 60 44 80 20 50",
            "M0 20C20 30 50 40 50 50C50 70 10 50 0 20Z",
        ] {
            let mut curve = path(s);
            for grip in [Grip::Point(0), Grip::Handle(0, 1)] {
                curve.shift(grip, vec2(1.25, -2.5), false, Rect::EVERYTHING);
                assert!(curve.preview(&mut preview));
                assert!(preview.raw.is_none());
                assert_eq!(preview.points, curve.line().unwrap().points);
            }
        }
    }
    #[test]
    fn shape_survives_subdivision_and_svg_reload() {
        for s in ["M5 4Q30 3 70 50", "M5 4C30 26 3 81 70 50Z", "M5 4L70 50"] {
            let mut curve = path(s);
            let old = curve.controls(0);
            let mid = split(old, 0.39).0[3];
            let (seg, t, d) = curve.closest(mid).unwrap();
            assert!(d < 1e-5);
            curve.insert(seg, t);
            let reloaded = Curve::read(&curve.line().unwrap()).unwrap();
            for i in 0..=100 {
                let u = i as f32 / 100.;
                let (j, v) = if u < t {
                    (0, u / t)
                } else {
                    (1, (u - t) / (1. - t))
                };
                let q = split(reloaded.controls(j), v).0[3];
                assert!(q.distance(split(old, u).0[3]) < 0.0002);
            }
        }
    }
    #[test]
    fn closing_segment_and_independent_tangent() {
        let mut c = path("M0 20C20 30 50 40 50 50C50 70 10 50 0 20Z");
        assert!(c.closed);
        assert_eq!(c.knots.len(), 2);
        let mut free = c.clone();
        let drag = Grip::Handle(1, 0);
        free.shift(drag, vec2(10., 10.), true, Rect::EVERYTHING);
        assert_eq!(free.handle(1, 1).unwrap().0, pos2(50., 70.));
        c.shift(drag, vec2(10., 10.), false, Rect::EVERYTHING);
        assert_eq!(c.handle(1, 1).unwrap().0, pos2(30., 50.));
        c.insert(1, 0.5);
        assert_eq!(Curve::read(&c.line().unwrap()).unwrap().knots.len(), 3);
        assert!(!c.remove(0));
    }
    #[test]
    fn hand_drawn_and_straight_segments_can_be_bent() {
        let line = Line::new(vec![
            pos2(0., 10.),
            pos2(60., 10.),
            pos2(65., 50.),
            pos2(0., 10.),
        ]);
        let mut c = Curve::read(&line).unwrap();
        assert!(c.closed && c.knots.len() == 3);
        c.shift(Grip::Handle(0, 1), vec2(0., -10.), true, Rect::EVERYTHING);
        assert!(c.line().unwrap().path().contains('C'));
        c.insert(2, 0.5);
        c.remove(0);
        assert!(c.line().unwrap().path().ends_with('Z'));
    }
}
