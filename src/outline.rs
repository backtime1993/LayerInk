//! Close a nearly finished hand-drawn contour only at pen-up.
use egui::Rect;
use layerink::model::{Line, P};
use std::borrow::Cow;

// Screen space keeps the gesture predictable. Cap the gap in image pixels too,
// so zooming out never produces a long segment in the saved drawing.
pub fn join_radius(zoom: f32) -> f32 {
    (8. / zoom).min(16.)
}

fn encloses_area(points: &[P], gap: f32) -> bool {
    if points.len() < 3 {
        return false;
    }
    let bounds = Rect::from_points(points);
    let span = bounds.width().max(bounds.height());
    if span <= 0. || gap > span * 0.12 {
        return false;
    }
    // Reject taps and retraced marks. Work relative to the starting point so
    // a tiny detail on a large image retains its precision.
    let origin = points[0];
    let area2: f32 = points
        .windows(2)
        .map(|pair| {
            let a = pair[0] - origin;
            let b = pair[1] - origin;
            a.x * b.y - a.y * b.x
        })
        .sum();
    area2.abs() > span * span * 0.005
}

// Previously saved hand strokes whose round caps already touch can show their
// interior without editing the underlying path. Never depend on view zoom here.
fn filled_contour(line: &Line, width: f32) -> bool {
    let p = &line.points;
    if p.len() < 4 {
        return false;
    }
    let gap = p[0].distance(*p.last().unwrap());
    gap == 0. || (gap <= width.min(8.) && encloses_area(p, gap))
}

pub fn preview_contours(lines: &[Line], width: f32) -> Vec<Cow<'_, [P]>> {
    let mut contours = Vec::new();
    let mut open = Vec::new();
    for line in lines {
        if filled_contour(line, width) {
            contours.push(Cow::Borrowed(line.points.as_slice()));
        } else if lines.len() > 1 && line.points.len() > 1 {
            // Old multi-stroke drawings may have contacting end caps but no Z.
            // Build a temporary contour, without smoothing or editing any stroke.
            open.push(Line::new(line.points.clone()));
            if open.len() > 1
                && let Some(outline) = closing_outline(&open, width.min(8.))
            {
                outline.remove_sources(&mut open);
                contours.push(Cow::Owned(outline.points))
            }
        }
    }
    contours
}

pub fn smooth(p: &mut [P]) {
    if p.len() > 2 {
        let mut prev = p[0];
        for i in 1..p.len() - 1 {
            let current = p[i];
            p[i] = current.lerp(prev.lerp(p[i + 1], 0.5), 0.4);
            prev = current;
        }
    }
}

pub struct Outline {
    pub target: P,
    parts: Vec<(usize, bool)>,
    points: Vec<P>,
}

impl Outline {
    pub fn commit(mut self, lines: &mut Vec<Line>) {
        // Only replace strokes that participated in this loop. Other paths
        // (including their original Bézier data) stay exactly as drawn.
        let n = lines.last().unwrap().points.len();
        smooth(&mut self.points[..n]);
        self.points.dedup();
        self.remove_sources(lines);
        lines.push(Line::new(self.points))
    }
    fn remove_sources(&self, lines: &mut Vec<Line>) {
        lines.pop();
        if !self.parts.is_empty() {
            let mut i = 0;
            lines.retain(|_| {
                let keep = !self.parts.iter().any(|&(j, _)| j == i);
                i += 1;
                keep
            })
        }
    }
}

// Walk backwards from the new stroke's start along open ends in THIS layer.
// Until the pen reaches the opposite tip, none of the strokes are changed.
pub fn closing_outline(lines: &[Line], radius: f32) -> Option<Outline> {
    let (ink, existing) = lines.split_last()?;
    if ink.points.len() < 2 {
        return None;
    }
    let mut tip = ink.points[0];
    let end = *ink.points.last()?;
    let mut parts: Vec<(usize, bool)> = Vec::new();
    let mut largest_gap = 0f32;
    let mut used = Vec::new();
    loop {
        let gap = tip.distance(end);
        if gap <= radius && (!parts.is_empty() || ink.points.len() >= 4) {
            let mut points = ink.points.clone();
            for &(i, reverse) in parts.iter().rev() {
                let path = &existing[i].points;
                if reverse {
                    points.extend(path.iter().rev().copied())
                } else {
                    points.extend_from_slice(path)
                }
            }
            if encloses_area(&points, largest_gap.max(gap)) {
                if points.last() != points.first() {
                    points.push(points[0])
                }
                return Some(Outline {
                    target: tip,
                    parts,
                    points,
                });
            }
        }
        if used.is_empty() {
            used.resize(existing.len(), false)
        }
        let mut next = None;
        let mut best = radius;
        for (i, line) in existing.iter().enumerate().rev() {
            let p = &line.points;
            if p.len() < 2 || p.first() == p.last() || used[i] {
                continue;
            }
            let first = p[0];
            let last = *p.last()?;
            for (near, far, reverse) in [(first, last, true), (last, first, false)] {
                let d = tip.distance(near);
                if d <= best && (next.is_none() || d < best) {
                    best = d;
                    next = Some((i, far, reverse));
                }
            }
        }
        let (i, far, reverse) = next?;
        largest_gap = largest_gap.max(best);
        used[i] = true;
        parts.push((i, reverse));
        tip = far;
    }
}
