use crate::{annotations::Kind, editor::*, outline::*, selection::*, style::*};
use egui::*;
use layerink::model::*;
use std::sync::Arc;
impl Editor {
    pub fn begin_line(&mut self, mode: Tool, pos: P) {
        let before = self.h.doc.clone();
        let id = if mode == Tool::New || (mode == Tool::Pen && before.layers.is_empty()) {
            let g = before.selected().map_or("自定义", |l| l.group.as_str());
            let color = if before.selected().is_some_and(|l| l.color == self.ink) {
                PAL[(PAL.iter().position(|&v| v == self.ink).unwrap_or(2) + 3) % 9]
            } else {
                self.ink
            };
            let id = self
                .h
                .doc
                .add(g, &format!("新部件 {}", before.next), color, self.pen);
            self.filter.clear();
            self.select(id);
            id
        } else {
            before.active
        };
        let Ok(l) = self.h.doc.edit(id) else {
            self.note("请先选中图层或用 N 新建分件");
            return;
        };
        if let Err(e) = l.editable() {
            self.note(e.to_string());
            return;
        }
        if l.mark.filled() || mode == Tool::Pen && l.mark != layerink::markup::Mark::Stroke {
            self.note("请使用选择工具移动标注，按 Delete 整层删除");
            return;
        }
        self.show_lines = true;
        let changed = if mode == Tool::Erase {
            l.erase(pos, self.rubber * 0.5)
        } else {
            Arc::make_mut(&mut l.lines).push(Line::new(vec![pos]));
            true
        };
        self.drag = Some(Drag {
            before,
            last: pos,
            changed,
            mode,
            id,
        });
    }
    pub fn continue_line(&mut self, pos: P) {
        let Some(g) = &mut self.drag else { return };
        if g.last.distance(pos) * self.zoom < 0.38 {
            return;
        }
        if let Ok(l) = self.h.doc.edit(g.id) {
            if g.mode == Tool::Erase {
                g.changed |= l.sweep(g.last, pos, self.rubber * 0.5)
            } else if let Some(s) = Arc::make_mut(&mut l.lines).last_mut() {
                s.points.push(pos)
            }
            g.last = pos;
        }
    }
    pub fn end_line(&mut self, cancel: bool) {
        let Some(g) = self.drag.take() else { return };
        if cancel {
            self.h.doc = g.before;
            return;
        }
        if !g.changed {
            return;
        }
        if g.mode != Tool::Erase
            && let Ok(l) = self.h.doc.edit(g.id)
        {
            let lines = Arc::make_mut(&mut l.lines);
            if let Some(outline) = closing_outline(lines, join_radius(self.zoom)) {
                outline.commit(lines);
                // Keep N or B active so the next gesture is still a drawing gesture.
                self.filter.clear();
                self.select(g.id);
                self.selection.pinned = Some(g.id);
            } else if let Some(ink) = lines.last_mut() {
                smooth(&mut ink.points)
            }
        }
        self.changed(g.before)
    }
    pub fn canvas(&mut self, ui: &mut Ui, r: Rect) {
        let resp = ui.interact(r, Id::new("drawing"), Sense::click_and_drag());
        let c = ui.ctx().clone();
        let p = ui.painter().with_clip_rect(r);
        bg(&p, r, Color32::from_rgb(228, 229, 237), 0);
        if let Some(b) = self.fit.take() {
            self.zoom = ((r.width() - 32.) / b.width())
                .min((r.height() - 32.) / b.height())
                .clamp(0.01, 60.);
            self.pivot = b.center()
        }
        let (at, delta, down, open, pan, scroll, alt, shift, escape, scale) = c.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.delta(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.key_down(Key::Space) || i.pointer.middle_down() || i.pointer.secondary_down(),
                i.raw_scroll_delta.y,
                i.modifiers.alt,
                i.modifiers.shift,
                i.key_pressed(Key::Escape),
                i.zoom_delta(),
            )
        });
        let hover = resp.hovered() && !self.dialog() && !Popup::is_any_open(&c);
        let mid = r.center();
        let transforming = self.transform.is_some();
        let poly = self.mode == Tool::Mark(Kind::Poly);
        let marking = self.ann.draft.is_some() && !poly;
        let can_pan =
            !self.nodes.dragging() && self.transform.as_ref().is_none_or(|tx| !tx.dragging());
        if hover
            && !marking
            && can_pan
            && self.selection.pending.is_none()
            && self.drag.is_none()
            && let Some(mouse) = at
        {
            let s = self.zoom;
            self.zoom = (s * (scroll * 0.0036).exp() * scale).clamp(0.01, 60.);
            self.pivot += (mouse - mid) * (1. / s - 1. / self.zoom);
        }
        if !self.dialog()
            && !marking
            && can_pan
            && self.selection.pending.is_none()
            && self.drag.is_none()
            && (resp.dragged() || hover)
            && (pan || (!transforming && self.mode == Tool::Pan && down))
        {
            self.pivot -= delta / self.zoom;
        }
        let zoom = self.zoom;
        let origin = mid - self.pivot.to_vec2() * zoom;
        let area = Rect::from_min_size(origin, self.all().size() * zoom);
        let to_world = |v: P| ((v - origin) / zoom).to_pos2();
        let bounds = self.all();
        if let Some(tx) = &mut self.transform {
            if tx.input(&c, origin, zoom, hover && !pan) {
                self.finish_transform(true);
                c.request_repaint();
            } else if let Ok(l) = self.h.doc.get(tx.preview.id) {
                tx.refresh(l)
            }
        }
        let selectable = |q: P| !transforming && hover && area.contains(q) && r.contains(q) && !pan;
        let nodes = self.mode == Tool::Nodes && !transforming;
        if nodes {
            if !self.dialog() && !Popup::is_any_open(&c) {
                self.node_input(&resp, origin, hover && !pan);
            }
        } else if open
            || self.ann.draft.is_some()
            || self.drag.is_some()
            || self.selection.pending.is_some()
        {
            for event in c.input(|i| i.events.clone()) {
                match event {
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: true,
                        pos,
                        modifiers,
                        ..
                    } if selectable(pos) && !escape && self.drag.is_none() => {
                        let pt = to_world(pos);
                        let pick = self.mode == Tool::Pick || alt || modifiers.alt;
                        if !pick && let Tool::Mark(k) = self.mode {
                            self.start_mark(k, pt, shift || modifiers.shift);
                            c.request_repaint();
                            continue;
                        }
                        let target = if self.show_lines && (pick || self.mode != Tool::Pan) {
                            choose(
                                &hits(&self.h.doc, pt, zoom, self.solo),
                                self.selection.pinned,
                                shift || modifiers.shift,
                            )
                        } else {
                            None
                        };
                        if pick {
                            if let Some(id) = target {
                                self.pin(id, true)
                            } else {
                                self.unpin()
                            }
                            c.request_repaint();
                        } else if self.mode != Tool::Pan {
                            // A tap on the current eraser target remains an eraser dab.
                            if let Some(id) = target
                                .filter(|&id| self.mode != Tool::Erase || id != self.h.doc.active)
                            {
                                self.selection.pending = Some(PendingPick {
                                    id,
                                    start: pt,
                                    tool: self.mode,
                                    moves: vec![],
                                });
                            } else {
                                self.begin_line(self.mode, pt)
                            }
                        }
                    }
                    Event::PointerMoved(m)
                    | Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: false,
                        pos: m,
                        ..
                    } => {
                        let released = matches!(event, Event::PointerButton { .. });
                        let mut pos = bounds.clamp(to_world(m));
                        if self.ann.draft.is_some() {
                            if !poly || selectable(m) {
                                self.ann.update(pos, shift, zoom)
                            }
                            if released && !poly {
                                self.finish_mark()
                            }
                            c.request_repaint();
                            continue;
                        }
                        if let Some(pending) = &mut self.selection.pending {
                            if pos.distance(pending.start) * zoom > 3. {
                                let pending = self.selection.pending.take().unwrap();
                                self.begin_line(pending.tool, pending.start);
                                for q in pending.moves {
                                    self.continue_line(q)
                                }
                            } else if released {
                                let pending = self.selection.pending.take().unwrap();
                                if !escape {
                                    self.pin(pending.id, true);
                                    c.request_repaint()
                                }
                            } else {
                                pending.moves.push(pos)
                            }
                        }
                        if let Some(g) = &self.drag {
                            if shift && g.mode != Tool::Erase {
                                let last = g.last;
                                if (pos.x - last.x).abs() > (pos.y - last.y).abs() {
                                    pos.y = last.y
                                } else {
                                    pos.x = last.x
                                }
                            }
                            self.continue_line(pos);
                            if released {
                                self.end_line(escape)
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if escape {
            self.ann.draft = None
        }
        if !down && self.ann.draft.is_some() && !poly {
            self.finish_mark()
        }
        if !down || escape {
            self.selection.pending = None;
            self.end_line(escape)
        }
        let mut candidates = Vec::new();
        if let Some(mouse) = at.filter(|&q| selectable(q))
            && self.show_lines
            && self.drag.is_none()
            && !nodes
            && (self.mode == Tool::Pick || alt)
        {
            candidates = hits(&self.h.doc, to_world(mouse), zoom, self.solo);
        }
        let hovered = choose(&candidates, self.selection.pinned, shift && !down);
        if resp.double_clicked()
            && !shift
            && let Some(id) = hovered
            && self.picked() == Some(id)
        {
            if self
                .h
                .doc
                .get(id)
                .is_ok_and(|l| matches!(l.mark, layerink::markup::Mark::Text { .. }))
            {
                self.begin_text(P::ZERO, Some(id))
            } else if self.mode == Tool::Pick
                && self
                    .h
                    .doc
                    .get(id)
                    .is_ok_and(|l| l.mark == layerink::markup::Mark::Stroke)
            {
                self.start_nodes(at.map(to_world))
            } else {
                self.focus(id)
            }
            c.request_repaint();
        }
        let draw = p.with_clip_rect(r.intersect(area));
        if area.intersects(r) {
            bg(&draw, area, W, 0);
            if self.h.doc.bg {
                if let Some(t) = &self.img {
                    draw.image(t.id(), area, rect(0., 0., 1., 1.), W);
                }
            } else {
                let clip = draw.clip_rect();
                let n = 15.;
                for y in 0..(clip.height() / n).ceil() as i32 {
                    for x in 0..(clip.width() / n).ceil() as i32 {
                        if (x + y) % 2 == 1 {
                            bg(
                                &draw,
                                rect(clip.left() + x as f32 * n, clip.top() + y as f32 * n, n, n),
                                HOVER,
                                0,
                            )
                        }
                    }
                }
            }
            self.ann.cache.prune(&self.h.doc);
            if self.show_lines {
                let focus = self.focused_id();
                let pin = self.picked();
                let selected = |id| {
                    self.transform
                        .as_ref()
                        .map(|tx| &tx.preview)
                        .filter(|l| l.id == id)
                        .or_else(|| self.nodes.preview().filter(|l| l.id == id))
                        .or_else(|| self.h.doc.get(id).ok())
                };
                if let Some(id) = focus
                    && let Ok(l) = self.h.doc.get(id)
                {
                    self.selection.shade(
                        &draw,
                        l,
                        origin,
                        zoom,
                        self.shade,
                        self.drag.is_some() || self.nodes.dragging(),
                        self.transform.as_ref(),
                    )
                }
                for l in self.h.doc.layers.iter().rev() {
                    if !l.visible
                        || self.solo.is_some_and(|id| id != l.id)
                        || Some(l.id) == pin
                        || Some(l.id) == hovered
                    {
                        continue;
                    }
                    self.ann.cache.draw(
                        &draw,
                        &self.art,
                        l,
                        origin,
                        zoom,
                        l.id == self.h.doc.active && pin.is_none(),
                        false,
                        focus.map(|_| self.shade),
                        nodes,
                    )
                }
                if let Some(id) = hovered.filter(|id| Some(*id) != pin)
                    && let Ok(l) = self.h.doc.get(id)
                {
                    self.ann.cache.draw(
                        &draw,
                        &self.art,
                        l,
                        origin,
                        zoom,
                        false,
                        true,
                        focus.map(|_| self.shade),
                        nodes,
                    )
                }
                if let Some(id) = pin
                    && let Some(l) = selected(id)
                {
                    self.ann.cache.draw(
                        &draw,
                        &self.art,
                        l,
                        origin,
                        zoom,
                        true,
                        hovered == pin,
                        None,
                        nodes,
                    )
                }
            }
        }
        if self.ann.draft.is_some() {
            self.draw_draft(&draw, origin, zoom)
        }
        if let Some(g) = &self.drag
            && g.mode != Tool::Erase
            && let Ok(l) = self.h.doc.get(g.id)
            && let Some(outline) = closing_outline(&l.lines, join_radius(zoom))
        {
            let tip = origin + outline.target.to_vec2() * zoom;
            let pos = origin + g.last.to_vec2() * zoom;
            let rad = (l.width * zoom * 0.5 + 4.).max(9.);
            p.line_segment([tip, pos], Stroke::new(1.8_f32, W));
            p.circle_stroke(tip, rad, Stroke::new(4.0_f32, W));
            p.circle_stroke(tip, rad, Stroke::new(2.1_f32, ACC));
            let x = (tip.x + rad + 12.).min(r.right() - 83.);
            let y = if tip.y < r.top() + 48. {
                tip.y + 19.
            } else {
                tip.y - 44.
            };
            let card = rect(x, y, 78., 26.);
            bg(&p, card, ACC, 8);
            center(&p, card, "松手闭合", 13., W);
        }
        if let Some(tx) = &self.transform {
            tx.overlay(&p, origin, zoom);
            if pan && hover {
                c.set_cursor_icon(CursorIcon::Grabbing)
            }
            return;
        }
        if self.mode == Tool::Nodes {
            if self.show_lines && self.picked().is_some() {
                self.draw_nodes(&p, origin);
            }
            if hover && pan {
                c.set_cursor_icon(CursorIcon::Grabbing);
            }
            return;
        }
        if hover && let Some(mouse) = at {
            if pan || self.mode == Tool::Pan {
                c.set_cursor_icon(if down || pan {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                })
            } else if alt || self.mode == Tool::Pick {
                if let Some(id) = hovered
                    && let Ok(l) = self.h.doc.get(id)
                {
                    c.set_cursor_icon(CursorIcon::PointingHand);
                    let rank = candidates.iter().position(|k| *k == id).unwrap_or(0);
                    hover_tag(&p, r, mouse, l, rank, candidates.len())
                }
            } else if area.contains(mouse) {
                c.set_cursor_icon(CursorIcon::Crosshair);
                if let Tool::Mark(k) = self.mode {
                    if k == Kind::Text {
                        c.set_cursor_icon(CursorIcon::Text)
                    }
                    if self.ann.free(k) || k == Kind::Number {
                        let size = *self.ann.size(k);
                        p.circle_stroke(
                            mouse,
                            size * zoom * 0.5 + 1.,
                            Stroke::new(1.5_f32, Color32::from_black_alpha(150)),
                        );
                        p.circle_stroke(
                            mouse,
                            size * zoom * 0.5,
                            Stroke::new(
                                1.3_f32,
                                if k.effect() {
                                    W
                                } else {
                                    color(self.ann.color(k))
                                },
                            ),
                        );
                    }
                    return;
                }
                let rad = if self.mode == Tool::Erase {
                    self.rubber
                } else {
                    self.pen
                } * self.zoom
                    * 0.5;
                p.circle_stroke(
                    mouse,
                    rad.max(3.) + 1.,
                    Stroke::new(1.1_f32, Color32::from_black_alpha(200)),
                );
                p.circle_stroke(
                    mouse,
                    rad.max(3.),
                    Stroke::new(
                        1.2_f32,
                        if self.mode == Tool::Erase {
                            W
                        } else {
                            color(self.ink)
                        },
                    ),
                );
            }
        }
    }
}
