//! Single-stroke editing. Pointer movement only changes the preview. Release
//! commits one history entry, shared by the canvas, SVG and agent interface.
mod curve;

use crate::{
    editor::{Editor, Tool},
    style::*,
};
use curve::{Curve, Grip, distance};
use egui::*;
use layerink::{
    markup::Mark,
    model::{Layer, P},
};
use std::sync::Arc;

#[derive(Default)]
pub struct Nodes {
    source: Option<(u64, u64)>, // layer id and document revision
    stroke: usize,
    curve: Curve,
    selected: Option<usize>,
    drag: Option<Move>,
}

struct Move {
    before: Curve,
    preview: Layer,
    grip: Grip,
    mouse: P,
}

fn nearest_stroke(layer: &Layer, at: P) -> Option<(usize, f32)> {
    layer
        .lines
        .iter()
        .enumerate()
        .map(|(i, s)| (i, distance(s, at)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

impl Nodes {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn preview(&self) -> Option<&Layer> {
        self.drag.as_ref().map(|d| &d.preview)
    }

    fn hit(&self, at: P, zoom: f32) -> Option<Grip> {
        let point = self
            .curve
            .knots
            .iter()
            .enumerate()
            .map(|(i, k)| (Grip::Point(i), k.p.distance_sq(at)));
        let handles = self.selected.into_iter().flat_map(|i| {
            (0..2).filter_map(move |s| {
                self.curve
                    .handle(i, s)
                    .map(|(p, _)| (Grip::Handle(i, s), p.distance_sq(at)))
            })
        });
        point
            .chain(handles)
            .filter(|(_, d)| *d * zoom * zoom <= 7.5 * 7.5)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| g)
    }

    fn overlay(&self, p: &Painter, origin: P, zoom: f32) {
        let screen = |v: P| origin + v.to_vec2() * zoom;
        if let Some(i) = self.selected {
            let a = screen(self.curve.knots[i].p);
            for side in 0..2 {
                let Some((h, real)) = self.curve.handle(i, side) else {
                    continue;
                };
                let b = screen(h);
                let tint = if real {
                    ACC
                } else {
                    Color32::from_rgb(74, 102, 136)
                };
                p.line_segment([a, b], Stroke::new(3.0_f32, W));
                p.line_segment([a, b], Stroke::new(1.5_f32, tint));
                p.circle_stroke(b, 5.1, Stroke::new(2.6_f32, W));
                p.circle(
                    b,
                    4.6,
                    if real { tint } else { W },
                    Stroke::new(1.7_f32, tint),
                );
            }
        }
        for (i, k) in self.curve.knots.iter().enumerate() {
            let q = screen(k.p);
            if !p.clip_rect().expand(8.).contains(q) {
                continue;
            }
            let active = Some(i) == self.selected;
            let r = Rect::from_center_size(q, Vec2::splat(if active { 11. } else { 8. }));
            p.rect_filled(r.expand(1.), 2, W);
            p.rect(
                r,
                1,
                if active { ACC } else { W },
                Stroke::new(1.65_f32, if active { ACC } else { INK }),
                StrokeKind::Inside,
            );
        }
    }
}

impl Editor {
    pub fn start_nodes(&mut self, at: Option<P>) {
        let Some(layer) = self.h.doc.selected() else {
            self.note("请先选择彩线");
            return;
        };
        if let Err(err) = layer.editable() {
            self.note(err.to_string());
            return;
        }
        if layer.mark != Mark::Stroke || layer.lines.is_empty() {
            self.note("请选择有线条的彩线图层");
            return;
        }
        let id = layer.id;
        let stroke = at
            .and_then(|q| nearest_stroke(layer, q).map(|s| s.0))
            .unwrap_or(0);
        self.switch(Tool::Nodes);
        self.pin(id, true);
        self.nodes = Nodes {
            stroke,
            ..Default::default()
        };
        self.load_nodes(at);
    }

    fn load_nodes(&mut self, at: Option<P>) {
        let id = self.h.doc.active;
        let key = (id, self.h.rev);
        let Ok(layer) = self.h.doc.get(id) else {
            self.nodes = Nodes::default();
            return;
        };
        if layer.editable().is_err() || layer.mark != Mark::Stroke || self.picked() != Some(id) {
            self.nodes = Nodes::default();
            return;
        }
        if self.nodes.source == Some(key) && at.is_none() {
            return;
        }
        let same = self.nodes.source.is_none_or(|s| s.0 == id);
        let stroke = if same {
            self.nodes.stroke.min(layer.lines.len() - 1)
        } else {
            0
        };
        let curve = Curve::read(&layer.lines[stroke]).unwrap_or_default();
        let selected = if let Some(q) = at {
            curve
                .knots
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| a.p.distance_sq(q).total_cmp(&b.p.distance_sq(q)))
                .map(|(i, _)| i)
        } else if curve.knots.is_empty() {
            None
        } else if same && let Some(i) = self.nodes.selected {
            Some(i.min(curve.knots.len() - 1))
        } else {
            // Prefer a curved node with useful control handles on entry.
            (0..curve.knots.len()).max_by(|&a, &b| {
                let score = |i| {
                    (0..2)
                        .filter_map(|side| curve.handle(i, side))
                        .filter(|(_, real)| *real)
                        .map(|(p, _)| p.distance(curve.knots[i].p))
                        .sum::<f32>()
                };
                score(a).total_cmp(&score(b))
            })
        };
        self.nodes = Nodes {
            source: Some(key),
            stroke,
            curve,
            selected,
            drag: None,
        };
    }

    fn commit_nodes(&mut self) {
        let id = self.h.doc.active;
        let old = self.h.doc.clone();
        if self.nodes.source == Some((id, self.h.rev))
            && let Ok(l) = self.h.doc.edit(id)
            && l.editable().is_ok()
            && l.mark == Mark::Stroke
            && let Some(line) = self.nodes.curve.line()
            && let Some(slot) = Arc::make_mut(&mut l.lines).get_mut(self.nodes.stroke)
        {
            *slot = line;
            self.changed(old);
            self.nodes.source = Some((id, self.h.rev));
        } else {
            self.nodes = Nodes::default();
            self.note("路径无法更新，已保留原线条")
        }
    }

    pub fn delete_node(&mut self) {
        self.load_nodes(None);
        let Some(i) = self.nodes.selected else {
            self.note("请先选择一个节点");
            return;
        };
        if self.nodes.curve.remove(i) {
            self.nodes.selected = Some(i.min(self.nodes.curve.knots.len() - 1));
            self.commit_nodes();
        } else {
            self.note("闭合轮廓至少保留三个节点，开放线条至少保留两个节点")
        }
    }

    fn node_press(&mut self, q: P) {
        if let Some(grip) = self.nodes.hit(q, self.zoom)
            && let Ok(l) = self.h.doc.get(self.h.doc.active)
        {
            if let Grip::Point(i) = grip {
                self.nodes.selected = Some(i)
            }
            self.nodes.drag = Some(Move {
                before: self.nodes.curve.clone(),
                preview: l.clone(),
                grip,
                mouse: q,
            });
            return;
        }
        if let Some(l) = self.h.doc.selected()
            && self.picked() == Some(l.id)
            && l.editable().is_ok()
            && let Some((i, d)) = nearest_stroke(l, q)
            && d.sqrt() * self.zoom <= 6. + (l.width * self.zoom).min(2.2) * 0.5
        {
            if i != self.nodes.stroke {
                self.nodes.stroke = i;
                self.load_nodes(Some(q));
            } else {
                self.nodes.selected = None;
            }
        } else {
            self.nodes.selected = None;
        }
    }

    fn node_move(&mut self, q: P, alt: bool) {
        let bounds = self.all();
        let Some(drag) = &mut self.nodes.drag else {
            return;
        };
        self.nodes.curve.knots.clone_from(&drag.before.knots);
        if q.distance(drag.mouse) * self.zoom > 0.7 {
            self.nodes
                .curve
                .shift(drag.grip, q - drag.mouse, alt, bounds);
        }
        if self.nodes.curve != drag.before {
            let preview = &mut Arc::make_mut(&mut drag.preview.lines)[self.nodes.stroke];
            if self.nodes.curve.preview(preview) {
                return;
            }
        }
        if let Ok(layer) = self.h.doc.get(drag.preview.id) {
            drag.preview.lines = layer.lines.clone();
        }
    }

    fn node_insert(&mut self, q: P) {
        if self.nodes.hit(q, self.zoom).is_some() {
            return;
        }
        if let Some((i, t, d)) = self.nodes.curve.closest(q)
            && let Some(l) = self.h.doc.selected()
            && d.sqrt() * self.zoom <= 6. + (l.width * self.zoom).min(2.2) * 0.5
            && t > 0.0001
            && t < 0.9999
        {
            self.nodes.selected = Some(self.nodes.curve.insert(i, t));
            self.commit_nodes();
        }
    }

    pub fn node_input(&mut self, resp: &Response, origin: P, hover: bool) {
        let c = &resp.ctx;
        self.load_nodes(None);
        let zoom = self.zoom;
        let world = |q: P| ((q - origin) / zoom).to_pos2();
        let (position, pressed, down, released, alt, focused) = c.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.modifiers.alt,
                i.focused,
            )
        });
        if !focused {
            if let Some(d) = self.nodes.drag.take() {
                self.nodes.curve = d.before
            }
            return;
        }
        if pressed
            && hover
            && let Some(q) = c.input(|i| i.pointer.press_origin()).or(position)
        {
            self.node_press(world(q));
        }
        if self.nodes.dragging() {
            if let Some(q) = position {
                self.node_move(world(q), alt)
            }
            if !down && let Some(d) = self.nodes.drag.take() {
                if !released {
                    self.nodes.curve = d.before
                } else if d.before != self.nodes.curve {
                    self.commit_nodes()
                }
            }
            if !down {
                c.request_repaint();
            }
        } else if hover
            && resp.double_clicked_by(PointerButton::Primary)
            && let Some(q) = position
        {
            self.node_insert(world(q));
            c.request_repaint();
        }
        if hover && let Some(q) = position {
            c.set_cursor_icon(if self.nodes.dragging() {
                CursorIcon::Grabbing
            } else if self.nodes.hit(world(q), zoom).is_some() {
                CursorIcon::Grab
            } else {
                CursorIcon::Crosshair
            });
        }
    }
    pub fn draw_nodes(&self, p: &Painter, origin: P) {
        self.nodes.overlay(p, origin, self.zoom)
    }
}
