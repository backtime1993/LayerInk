use crate::{editor::*, style::*};
use egui::*;
use layerink::model::{Layer, Line, P, parse_d};
use std::sync::Arc;

fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(c * v.x - s * v.y, s * v.x + c * v.y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub offset: Vec2,
    pub scale: Vec2,
    pub angle: f32,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            scale: Vec2::splat(1.),
            angle: 0.,
        }
    }
}
impl Pose {
    fn point(self, origin: P, p: P) -> P {
        origin + self.offset + rotate((p - origin) * self.scale, self.angle)
    }
}

// Rebuild absolute SVG controls once on commit. The original curve is never
// repeatedly resampled while dragging or after cancelling.
fn map_curve(data: &str, f: impl Fn(P) -> P) -> Option<String> {
    use svgtypes::SimplePathSegment::*;
    let pair = |x: f64, y: f64| {
        let p = f(pos2(x as f32, y as f32));
        format!("{} {}", p.x, p.y)
    };
    let mut out = String::new();
    for seg in svgtypes::SimplifyingPathParser::from(data) {
        let command = match seg.ok()? {
            MoveTo { x, y } => format!("M{}", pair(x, y)),
            LineTo { x, y } => format!("L{}", pair(x, y)),
            CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => format!("C{} {} {}", pair(x1, y1), pair(x2, y2), pair(x, y)),
            Quadratic { x1, y1, x, y } => format!("Q{} {}", pair(x1, y1), pair(x, y)),
            ClosePath => "Z".to_owned(),
        };
        out.push_str(&command)
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum Handle {
    Move,
    Turn,
    Scale(Vec2),
}
#[derive(Clone, Copy)]
struct Grip {
    kind: Handle,
    mouse: P,
    pose: Pose,
    half: Vec2,
    moved: bool,
}

pub struct Transform {
    pub preview: Layer,
    center: P,
    half: Vec2,
    pub pose: Pose,
    drawn: Pose,
    grip: Option<Grip>,
    was_pinned: bool,
    undo: Vec<Pose>,
    redo: Vec<Pose>,
    numeric_start: Option<Pose>,
    last_tap: Option<(f64, P)>,
    turn_cursor: Option<P>,
}
const HANDLES: [(f32, f32); 8] = [
    (-1., -1.),
    (1., -1.),
    (1., 1.),
    (-1., 1.),
    (0., -1.),
    (1., 0.),
    (0., 1.),
    (-1., 0.),
];

impl Transform {
    pub fn map_screen(&self, p: P, origin: P, zoom: f32) -> P {
        let mid = origin + self.center.to_vec2() * zoom;
        mid + self.pose.offset * zoom + rotate((p - mid) * self.pose.scale, self.pose.angle)
    }
    pub fn unmap_screen(&self, p: P, origin: P, zoom: f32) -> P {
        let mid = origin + self.center.to_vec2() * zoom;
        mid + rotate(p - mid - self.pose.offset * zoom, -self.pose.angle) / self.pose.scale
    }
    // Only keep the small pose snapshots until the whole transform is committed.
    fn record(&mut self, before: Pose) {
        if self.pose != before {
            if self.undo.len() >= 128 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
            self.last_tap = None;
        }
    }
    fn release(&mut self) {
        if let Some(g) = self.grip.take() {
            self.record(g.pose)
        }
    }
    fn finish_numeric(&mut self) {
        if let Some(start) = self.numeric_start.take() {
            self.record(start)
        }
    }
    pub fn step(&mut self, redo: bool) {
        self.release();
        self.finish_numeric();
        self.last_tap = None;
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(pose) = from.pop() {
            to.push(self.pose);
            self.pose = pose
        }
    }
    pub fn dragging(&self) -> bool {
        self.grip.is_some()
    }
    fn bounds(&self, zoom: f32) -> Vec2 {
        (self.half * self.pose.scale).max(Vec2::splat(18. / zoom))
    }
    fn hit(&self, mouse: P, zoom: f32) -> Option<Handle> {
        let local = rotate(mouse - (self.center + self.pose.offset), -self.pose.angle) * zoom;
        let h = self.bounds(zoom) * zoom;
        if (local - vec2(0., -h.y - 29.)).length() <= 11. {
            return Some(Handle::Turn);
        }
        for (x, y) in HANDLES {
            let sign = vec2(x, y);
            if (local - sign * h).length() <= 8.5 {
                return Some(Handle::Scale(sign));
            }
        }
        if local.x.abs() <= h.x + 3. && local.y.abs() <= h.y + 3. {
            Some(Handle::Move)
        } else if (local.abs() - h).length() <= 32. {
            Some(Handle::Turn)
        } else {
            None
        }
    }
    fn dragged(&mut self, g: Grip, pos: P, shift: bool, alt: bool) {
        let mut next = g.pose;
        let delta = pos - g.mouse;
        match g.kind {
            Handle::Move => {
                next.offset += if !shift {
                    delta
                } else if delta.x.abs() > delta.y.abs() {
                    vec2(delta.x, 0.)
                } else {
                    vec2(0., delta.y)
                }
            }
            Handle::Turn => {
                let center = self.center + g.pose.offset;
                let a = g.mouse - center;
                let b = pos - center;
                if b.length_sq() < 1e-8 {
                    return;
                }
                next.angle += (a.x * b.y - a.y * b.x).atan2(a.dot(b));
                if shift {
                    let step = std::f32::consts::PI / 12.;
                    next.angle = (next.angle / step).round() * step
                }
            }
            Handle::Scale(sign) => {
                let local = rotate(delta, -g.pose.angle);
                let span = g.half * if alt { 1. } else { 2. };
                let ratio = if !shift && sign.x != 0. && sign.y != 0. {
                    Vec2::splat(1. + local.dot(span * sign) / span.length_sq())
                } else {
                    Vec2::splat(1.) + local * sign / span
                };
                next.scale = (g.pose.scale * ratio).clamp(Vec2::splat(0.01), Vec2::splat(100.));
                if !alt {
                    next.offset +=
                        rotate(self.half * sign * (next.scale - g.pose.scale), g.pose.angle)
                }
            }
        }
        self.pose = next
    }
    pub fn input(&mut self, ctx: &Context, origin: P, zoom: f32, hover: bool) -> bool {
        self.turn_cursor = None;
        let mut confirm = false;
        let world = |p: P| ((p - origin) / zoom).to_pos2();
        let (at, pressed, down, shift, alt) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers.shift,
                i.modifiers.alt,
            )
        });
        if pressed || self.grip.is_some() {
            for e in ctx.input(|i| i.events.clone()) {
                match e {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } if hover => {
                        let mouse = world(pos);
                        if let Some(kind) = self.hit(mouse, zoom) {
                            self.finish_numeric();
                            self.grip = Some(Grip {
                                kind,
                                mouse,
                                pose: self.pose,
                                half: self.bounds(zoom),
                                moved: false,
                            })
                        }
                    }
                    Event::PointerMoved(pos)
                    | Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    } => {
                        if let Some(grip) = &mut self.grip {
                            // Keep hand jitter during clicks from moving a layer or adding an undo step.
                            grip.moved |= world(pos).distance(grip.mouse) * zoom > 2.;
                            let grip = *grip;
                            if grip.moved {
                                self.dragged(grip, world(pos), shift, alt);
                            }
                            if matches!(e, Event::PointerButton { .. }) {
                                if matches!(grip.kind, Handle::Move | Handle::Scale(_))
                                    && !grip.moved
                                {
                                    let now = ctx.input(|i| i.time);
                                    confirm = self.last_tap.is_some_and(|(time, last)| {
                                        now - time <= 0.4 && last.distance(pos) <= 6.
                                    });
                                    self.last_tap = Some((now, pos))
                                } else {
                                    self.last_tap = None
                                }
                                self.release()
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !down {
            self.release()
        }
        if let Some(handle) = self
            .grip
            .map(|g| g.kind)
            .or_else(|| at.filter(|_| hover).and_then(|m| self.hit(world(m), zoom)))
        {
            ctx.set_cursor_icon(match handle {
                Handle::Move => CursorIcon::Move,
                Handle::Turn => {
                    self.turn_cursor = at.filter(|&q| ctx.screen_rect().contains(q));
                    if self.turn_cursor.is_some() {
                        CursorIcon::None
                    } else {
                        CursorIcon::Default
                    }
                }
                Handle::Scale(s) => {
                    let v = rotate(s, self.pose.angle);
                    if v.x.abs() < v.y.abs() * 0.4 {
                        CursorIcon::ResizeVertical
                    } else if v.y.abs() < v.x.abs() * 0.4 {
                        CursorIcon::ResizeHorizontal
                    } else if v.x * v.y > 0. {
                        CursorIcon::ResizeNwSe
                    } else {
                        CursorIcon::ResizeNeSw
                    }
                }
            })
        }
        confirm
    }
    pub fn refresh(&mut self, original: &Layer) {
        if self.drawn == self.pose {
            return;
        }
        self.drawn = self.pose;
        self.preview.lines = Arc::new(
            original
                .lines
                .iter()
                .map(|l| {
                    Line::new(
                        l.points
                            .iter()
                            .map(|&p| self.pose.point(self.center, p))
                            .collect(),
                    )
                })
                .collect(),
        );
    }
    fn applied(&self, layer: &Layer) -> Option<Vec<Line>> {
        let f = |p| self.pose.point(self.center, p);
        let mut output = vec![];
        for line in layer.lines.iter() {
            let result = if let Some(raw) = &line.raw {
                let data = map_curve(raw, f)?;
                parse_d(&data, 1., P::ZERO).ok()?.pop()?
            } else {
                Line::new(line.points.iter().copied().map(f).collect())
            };
            if result
                .points
                .iter()
                .any(|p| !p.is_finite() || p.x.abs() >= 1e7 || p.y.abs() >= 1e7)
            {
                return None;
            }
            output.push(result)
        }
        Some(output)
    }
    pub fn overlay(&self, p: &Painter, origin: P, zoom: f32) {
        let center = origin + (self.center.to_vec2() + self.pose.offset) * zoom;
        let half = self.bounds(zoom) * zoom;
        let handle = |v: Vec2| center + rotate(v, self.pose.angle);
        let points = HANDLES.map(|(x, y)| handle(vec2(x, y) * half));
        let turn = handle(vec2(0., -half.y - 29.));
        for stroke in [
            Stroke::new(3.0_f32, Color32::from_white_alpha(200)),
            Stroke::new(1.4_f32, ACC),
        ] {
            p.add(Shape::closed_line(points[..4].to_vec(), stroke));
            p.line_segment([points[4], turn], stroke);
        }
        for at in points {
            p.rect(
                Rect::from_center_size(at, Vec2::splat(9.)),
                2,
                W,
                Stroke::new(1.6_f32, ACC),
                StrokeKind::Inside,
            );
        }
        p.circle(turn, 10., ACC, Stroke::new(1.8_f32, W));
        turn_arrow(p, turn, 5.3, 1.45, W);
        p.circle(center, 3.5, W, Stroke::new(1.6_f32, ACC));
        if let Some(pos) = self.turn_cursor {
            let cursor = p
                .ctx()
                .layer_painter(LayerId::new(Order::Tooltip, Id::new("rotate-pointer")));
            turn_arrow(&cursor, pos, 9., 4.6, W);
            turn_arrow(&cursor, pos, 9., 2.15, Color32::from_gray(26));
        }
    }
}
// Clockwise in screen coordinates. Use a contrasting halo on both light and dark artwork.
fn turn_arrow(p: &Painter, center: P, r: f32, width: f32, col: Color32) {
    let arc: Vec<_> = (0..=32)
        .map(|i| center + Vec2::angled(1.65 + i as f32 * (4.75 / 32.)) * r)
        .collect();
    let tip = arc[32];
    let stroke = Stroke::new(width, col);
    p.add(Shape::line(arc, stroke));
    p.add(Shape::line(
        vec![
            tip + vec2(-0.51, -0.47) * r,
            tip + vec2(0., 0.11) * r,
            tip + vec2(0.49, -0.46) * r,
        ],
        stroke,
    ));
}
impl Editor {
    pub fn start_transform(&mut self) {
        if self.transform.is_some()
            || self.ann.draft.is_some()
            || self.ann.text.is_some()
            || self.drag.is_some()
            || self.width_start.is_some()
            || self.selection.pending.is_some()
        {
            return;
        }
        let Some(layer) = self.h.doc.selected() else {
            self.note("请先选择彩线图层");
            return;
        };
        if let Err(err) = layer.editable() {
            self.note(err.to_string());
            return;
        }
        let b = layer.bounds();
        if !b.is_finite() {
            self.note("当前层没有彩线");
            return;
        }
        let id = layer.id;
        self.transform = Some(Transform {
            preview: layer.clone(),
            center: b.center(),
            half: b.size() * 0.5,
            pose: Pose::default(),
            drawn: Pose::default(),
            grip: None,
            was_pinned: self.picked() == Some(id),
            undo: vec![],
            redo: vec![],
            numeric_start: None,
            last_tap: None,
            turn_cursor: None,
        });
        self.pin(id, true)
    }
    pub fn finish_transform(&mut self, apply: bool) {
        let Some(tx) = self.transform.take() else {
            return;
        };
        if !apply || tx.pose == Pose::default() {
            if !tx.was_pinned {
                self.unpin()
            }
            return;
        }
        let id = tx.preview.id;
        let Some(layer) = self
            .h
            .doc
            .selected()
            .filter(|l| l.id == id && l.editable().is_ok())
        else {
            return;
        };
        let Some(lines) = tx.applied(layer) else {
            self.transform = Some(tx);
            self.note("变换超出范围，请减小尺寸或取消");
            return;
        };
        let old = self.h.doc.clone();
        let target = self.h.doc.edit(id).unwrap();
        target.mark.map(|p| tx.pose.point(tx.center, p));
        target.lines = Arc::new(lines);
        self.changed(old);
    }
    pub fn transform_keys(&mut self, c: &Context) {
        if c.wants_keyboard_input() {
            return;
        }
        if let Some(redo) = c.input(|i| {
            if !i.modifiers.command && !i.modifiers.ctrl {
                None
            } else if i.key_pressed(Key::Z) {
                Some(i.modifiers.shift)
            } else if i.key_pressed(Key::Y) {
                Some(true)
            } else {
                None
            }
        }) {
            if let Some(t) = &mut self.transform {
                t.step(redo)
            }
            c.request_repaint();
            return;
        }
        if c.input(|i| i.key_pressed(Key::Escape)) {
            self.finish_transform(false);
            return;
        }
        if c.input(|i| i.key_pressed(Key::Enter)) {
            self.finish_transform(true);
            return;
        }
        if c.input(|i| i.key_pressed(Key::G)) {
            self.toggle_shade()
        }
        if let Some(t) = &mut self.transform
            && !t.dragging()
        {
            let before = t.pose;
            c.input(|i| {
                let step = if i.modifiers.shift { 10. } else { 1. };
                for (key, dir) in [
                    (Key::ArrowLeft, Vec2::LEFT),
                    (Key::ArrowRight, Vec2::RIGHT),
                    (Key::ArrowUp, Vec2::UP),
                    (Key::ArrowDown, Vec2::DOWN),
                ] {
                    t.pose.offset += dir * (i.num_presses(key) as f32) * step
                }
            });
            t.record(before)
        }
    }
    pub fn transform_bar(&mut self, ui: &mut Ui, r: Rect) {
        let Some(t) = &mut self.transform else { return };
        let p = ui.painter().clone();
        let y = r.center().y;
        bg(&p, r, W, 0);
        bg(&p, rect(0., r.bottom() - 1., r.width(), 1.), LINE, 0);
        self.icons.draw(&p, "transform", pos2(26., y), 20., ACC);
        label(&p, 45., y, "自由变换", 14., INK);
        let mut values = [
            t.pose.scale.x * 100.,
            t.pose.scale.y * 100.,
            t.pose.angle.to_degrees(),
        ];
        let mut editing = false;
        for (i, key) in ["宽", "高", "旋转"].iter().enumerate() {
            let x = 125. + i as f32 * 116.;
            let angle = i == 2;
            label(&p, x, y, key, 13., SUB);
            let b = rect(x + if angle { 36. } else { 22. }, y - 14., 82., 28.);
            let d = DragValue::new(&mut values[i])
                .update_while_editing(false)
                .speed(0.3)
                .max_decimals(1)
                .suffix(if angle { "°" } else { "%" })
                .range(if angle {
                    -3600.0_f32..=3600.0_f32
                } else {
                    1.0_f32..=10000.0_f32
                });
            let response = ui.put(b, d).on_hover_text("拖动微调，单击输入数值");
            editing |= response.dragged() || response.has_focus();
            if response.changed() {
                t.numeric_start.get_or_insert(t.pose);
                if angle {
                    t.pose.angle = values[i].to_radians()
                } else {
                    t.pose.scale[i] = values[i] * 0.01
                }
            }
        }
        if !editing {
            t.finish_numeric()
        }
        let x = r.right() - 191.;
        if x > 738. {
            label(&p, 502., y, "拖角等比缩放   ·   Shift 旋转吸附", 12., SUB);
        }
        let mut end = None;
        for (i, title) in ["重置", "取消", "确定"].iter().enumerate() {
            let b = rect(x + i as f32 * 60., y - 15., 54., 30.);
            let response = ui
                .interact(b, ui.id().with(("transform-action", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            bg(
                &p,
                b,
                if i == 2 {
                    ACC
                } else if response.hovered() {
                    TINT
                } else {
                    HOVER
                },
                8,
            );
            center(&p, b, title, 13., if i == 2 { W } else { INK });
            if response.clicked() {
                if i == 0 {
                    let before = t.pose;
                    t.pose = Pose::default();
                    t.record(before)
                } else {
                    end = Some(i == 2)
                }
            }
        }
        if let Some(apply) = end {
            self.finish_transform(apply)
        }
    }
}
