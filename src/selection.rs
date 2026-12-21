use crate::{editor::*, outline::preview_contours, style::*};
use egui::*;
use layerink::model::{Doc, Layer, Line, P};
use std::sync::{Arc, Weak};

use crate::shade::Shade;

/// Short clicks on a stroke pick it. A real drag remains a drawing gesture.
pub struct PendingPick {
    pub id: u64,
    pub start: P,
    pub tool: Tool,
    pub moves: Vec<P>,
}

#[derive(Default)]
pub struct Selection {
    pub extra: std::collections::HashSet<u64>,
    pub anchor: Option<u64>,
    pub pinned: Option<u64>,
    pub pending: Option<PendingPick>,
    pub muted_off: bool,
    cache: Option<Matte>,
    pub row: Option<Rect>,
}
struct Matte {
    id: u64,
    geometry: Weak<Vec<Line>>,
    width: f32,
    cutout: Option<(Rect, TextureHandle)>,
}

fn distance_sq(l: &Layer, q: P) -> f32 {
    if l.mark.filled() && l.bounds().contains(q) {
        if matches!(
            l.mark,
            layerink::markup::Mark::Text { .. } | layerink::markup::Mark::Number(_)
        ) {
            return 0.;
        }
        let mut inside = false;
        for line in l.lines.iter() {
            for ab in line.points.windows(2) {
                let (a, b) = (ab[0], ab[1]);
                if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x
                {
                    inside = !inside
                }
            }
        }
        if inside {
            return 0.;
        }
    }
    let mut best = f32::INFINITY;
    for stroke in l.lines.iter() {
        if let Some(v) = stroke.points.first() {
            best = best.min(v.distance_sq(q))
        }
        for s in stroke.points.windows(2) {
            let delta = s[1] - s[0];
            let t = ((q - s[0]).dot(delta) / delta.length_sq().max(1e-10)).clamp(0., 1.);
            best = best.min(q.distance_sq(s[0] + delta * t))
        }
    }
    best
}
pub fn hits(doc: &Doc, at: P, zoom: f32, solo: Option<u64>) -> Vec<u64> {
    let mut matches = Vec::new();
    for l in &doc.layers {
        if !l.visible || solo.is_some_and(|id| l.id != id) {
            continue;
        }
        let d = distance_sq(l, at) * zoom * zoom;
        if d <= (4. + (l.width * zoom).max(1.) * 0.5).powi(2) {
            matches.push((d, l.id))
        }
    }
    matches.sort_by(|a, b| a.0.total_cmp(&b.0));
    matches.into_iter().map(|(_, id)| id).collect()
}

pub fn choose(hits: &[u64], pin: Option<u64>, cycle: bool) -> Option<u64> {
    let first = *hits.first()?;
    if cycle && let Some(i) = hits.iter().position(|k| Some(*k) == pin) {
        return Some(hits[(i + 1) % hits.len()]);
    }
    Some(first)
}

impl Editor {
    pub fn pin(&mut self, id: u64, canvas: bool) {
        if self.h.doc.get(id).is_err() {
            return;
        }
        if canvas {
            self.filter.clear()
        }
        let editing = self.mode == Tool::Nodes;
        self.select(id);
        if editing {
            self.switch(Tool::Nodes);
        }
        self.selection.pinned = Some(id);
        self.show_lines = true;
        self.reveal = canvas;
        if self.mode == Tool::New {
            self.switch(Tool::Pick)
        }
    }
    pub fn unpin(&mut self) {
        if self.mode == Tool::Nodes {
            self.switch(Tool::Pick)
        }
        self.selection.pinned = None;
        self.selection.pending = None;
        self.selection.cache = None;
    }
    pub fn picked(&self) -> Option<u64> {
        self.selection.pinned.filter(|&id| {
            self.show_lines
                && id == self.h.doc.active
                && self
                    .h
                    .doc
                    .get(id)
                    .is_ok_and(|l| l.visible && !l.lines.is_empty())
        })
    }
    pub fn focused_id(&self) -> Option<u64> {
        self.picked()
            .filter(|_| self.solo.is_none() && !self.selection.muted_off)
    }
    pub fn toggle_shade(&mut self) {
        if self.picked().is_some() {
            self.selection.muted_off = self.focused_id().is_some();
            self.solo = None;
        } else if let Some(l) = self
            .h
            .doc
            .selected()
            .filter(|l| l.visible && !l.lines.is_empty())
        {
            let id = l.id;
            self.solo = None;
            self.selection.muted_off = false;
            self.pin(id, true)
        }
    }
}

// Gaps between visibly separated endpoints remain open.
pub fn build_mask(l: &Layer) -> Option<(Rect, ColorImage)> {
    let contours = preview_contours(&l.lines, l.width);
    let mut bounds = Rect::NOTHING;
    for contour in &contours {
        for &v in contour.iter() {
            bounds.extend_with(v)
        }
    }
    if !bounds.is_positive() || !bounds.is_finite() {
        return None;
    }
    let extent = bounds.width().max(bounds.height());
    let k = (1500. / extent).min(12.);
    let bounds = bounds.expand(3. / k);
    let w = (bounds.width() * k).ceil() as u32;
    let h = (bounds.height() * k).ceil() as u32;
    let mut mask = tiny_skia::Mask::new(w, h)?;
    let map = |p: P| {
        let d = p - bounds.min;
        (
            d.x * w as f32 / bounds.width(),
            d.y * h as f32 / bounds.height(),
        )
    };
    for contour in &contours {
        let mut path = tiny_skia::PathBuilder::new();
        let (x, y) = map(contour[0]);
        path.move_to(x, y);
        for v in contour.iter().skip(1) {
            let (x, y) = map(*v);
            path.line_to(x, y)
        }
        path.close();
        if let Some(p) = path.finish() {
            mask.fill_path(
                &p,
                tiny_skia::FillRule::EvenOdd,
                true,
                tiny_skia::Transform::identity(),
            )
        }
    }
    let px = mask
        .data()
        .iter()
        .map(|v| Color32::from_white_alpha(255 - *v))
        .collect();
    Some((bounds, ColorImage::new([w as usize, h as usize], px)))
}
impl Selection {
    pub fn shade(
        &mut self,
        p: &Painter,
        l: &Layer,
        origin: P,
        zoom: f32,
        shade: Shade,
        dragging: bool,
        tx: Option<&crate::transform::Transform>,
    ) {
        if shade.strength == 0 {
            return;
        }
        // Only rebuild on a geometry change, never on zoom, pan or pointer motion.
        let dirty = self.cache.as_ref().is_none_or(|m| {
            m.id != l.id
                || m.width != l.width
                || (!dragging && !Weak::ptr_eq(&m.geometry, &Arc::downgrade(&l.lines)))
        });
        if dirty {
            self.cache = Some(Matte {
                id: l.id,
                geometry: Arc::downgrade(&l.lines),
                width: l.width,
                cutout: build_mask(l).map(|(r, img)| {
                    (
                        r,
                        p.ctx()
                            .load_texture("selection", img, TextureOptions::LINEAR),
                    )
                }),
            });
        }
        let clip = p.clip_rect();
        let grey = shade.tint();
        let Some((b, tex)) = self.cache.as_ref().and_then(|m| m.cutout.as_ref()) else {
            p.rect_filled(clip, 0, grey);
            return;
        };
        // Transform the cached texture, not a fresh raster mask per mouse sample.
        let screen = clip;
        let clip = if let Some(t) = tx {
            Rect::from_points(
                &[
                    clip.left_top(),
                    clip.right_top(),
                    clip.right_bottom(),
                    clip.left_bottom(),
                ]
                .map(|v| t.unmap_screen(v, origin, zoom)),
            )
            .expand(1.)
        } else {
            clip
        };
        let core = Rect::from_min_size(origin + b.min.to_vec2() * zoom, b.size() * zoom);
        if !core.intersects(clip) {
            p.rect_filled(screen, 0, grey);
            return;
        }
        // Shared boundaries avoid thin, doubled bands at non-integer zoom.
        let outer = clip.union(core);
        let mut m = Mesh::with_texture(tex.id());
        let pad = Rect::from_min_max(Pos2::ZERO, Pos2::ZERO);
        for rect in [
            Rect::from_min_max(outer.min, pos2(outer.right(), core.top())),
            Rect::from_min_max(pos2(outer.left(), core.bottom()), outer.max),
            Rect::from_min_max(pos2(outer.left(), core.top()), core.left_bottom()),
            Rect::from_min_max(core.right_top(), pos2(outer.right(), core.bottom())),
        ] {
            if rect.is_positive() {
                m.add_rect_with_uv(rect, pad, grey)
            }
        }
        m.add_rect_with_uv(core, rect(0., 0., 1., 1.), grey);
        if let Some(t) = tx {
            for v in &mut m.vertices {
                v.pos = t.map_screen(v.pos, origin, zoom)
            }
        }
        p.add(Shape::mesh(m));
    }
}

pub fn stroke_layer(
    draw: &Painter,
    l: &Layer,
    origin: P,
    zoom: f32,
    active: bool,
    hover: bool,
    shade: Option<Shade>,
    nodes: bool,
) {
    let width = (l.width * zoom).max(1.);
    let width = if nodes {
        width.min(if active { 2.2 } else { 1.5 })
    } else {
        width
    };
    let mut col = color(l.color);
    if let Some(shade) = shade {
        col = shade.mix(col);
    }
    for line in l.lines.iter() {
        let points: Vec<_> = line
            .points
            .iter()
            .map(|q| origin + q.to_vec2() * zoom)
            .collect();
        if points.len() <= 1 {
            if let Some(q) = points.first() {
                if active || hover {
                    draw.circle_filled(*q, width * 0.5 + 1.8, INK);
                }
                draw.circle_filled(*q, width * 0.5, col);
            }
            continue;
        }
        let bb = Rect::from_points(&points).expand(width + 5.);
        if !draw.clip_rect().intersects(bb) {
            continue;
        }
        if active || hover {
            draw.add(Shape::line(
                points.clone(),
                Stroke::new(
                    width + if hover { 4.2 } else { 2.6 },
                    Color32::from_black_alpha(if hover { 155 } else { 122 }),
                ),
            ));
        }
        let w = width
            + if hover {
                1.45
            } else if active {
                0.65
            } else {
                0.
            };
        if w > 1.5 {
            draw.circle_filled(points[0], w * 0.5, col);
            draw.circle_filled(*points.last().unwrap(), w * 0.5, col);
        }
        draw.add(Shape::line(points, Stroke::new(w, col)));
    }
}

pub fn hover_tag(p: &Painter, r: Rect, mouse: P, l: &Layer, rank: usize, count: usize) {
    let mut text = l.name.chars().take(24).collect::<String>();
    if l.name.chars().count() > 24 {
        text.push('…')
    }
    if count > 1 {
        text.push_str(&format!("    {} / {}   Shift", rank + 1, count))
    }
    let g = p.layout_no_wrap(text, FontId::proportional(13.), W);
    let size = g.size() + vec2(38., 14.);
    let x = if mouse.x + size.x + 22. > r.right() {
        mouse.x - size.x - 16.
    } else {
        mouse.x + 16.
    };
    let y = if mouse.y - 18. - size.y < r.top() {
        mouse.y + 21.
    } else {
        mouse.y - 18. - size.y
    };
    let card = Rect::from_min_size(pos2(x, y), size);
    bg(
        p,
        card.translate(vec2(0., 2.)),
        Color32::from_black_alpha(34),
        9,
    );
    bg(p, card, Color32::from_rgba_unmultiplied(29, 30, 43, 242), 9);
    p.circle_filled(pos2(x + 14., card.center().y), 4.5, color(l.color));
    p.galley(pos2(x + 25., y + 7.), g, W);
}
