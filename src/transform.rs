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
}

pub struct Transform {
    pub preview: Layer,
    center: P,
    half: Vec2,
    pub pose: Pose,
    drawn: Pose,
    grip: Option<Grip>,
    was_pinned: bool,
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
    pub fn input(&mut self, ctx: &Context, origin: P, zoom: f32, hover: bool) {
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
                            self.grip = Some(Grip {
                                kind,
                                mouse,
                                pose: self.pose,
                                half: self.bounds(zoom),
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
                        if let Some(grip) = self.grip {
                            self.dragged(grip, world(pos), shift, alt);
                            if matches!(e, Event::PointerButton { .. }) {
                                self.grip = None
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !down {
            self.grip = None
        }
        if let Some(handle) = self
            .grip
            .map(|g| g.kind)
            .or_else(|| at.filter(|_| hover).and_then(|m| self.hit(world(m), zoom)))
        {
            ctx.set_cursor_icon(match handle {
                Handle::Move => CursorIcon::Move,
                Handle::Turn => {
                    if down {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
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
        p.circle(turn, 7., ACC, Stroke::new(2.0_f32, W));
        p.circle(center, 3.5, W, Stroke::new(1.6_f32, ACC));
    }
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
            })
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
        for (i, key) in ["宽", "高", "旋转"].iter().enumerate() {
            let x = 125. + i as f32 * 116.;
            let angle = i == 2;
            label(&p, x, y, key, 13., SUB);
            let b = rect(x + if angle { 36. } else { 22. }, y - 14., 82., 28.);
            let d = DragValue::new(&mut values[i])
                .speed(0.3)
                .max_decimals(1)
                .suffix(if angle { "°" } else { "%" })
                .range(if angle {
                    -3600.0_f32..=3600.0_f32
                } else {
                    1.0_f32..=10000.0_f32
                });
            if ui
                .put(b, d)
                .on_hover_text("拖动微调，单击输入数值")
                .changed()
            {
                if angle {
                    t.pose.angle = values[i].to_radians()
                } else {
                    t.pose.scale[i] = values[i] * 0.01
                }
            }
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
                    t.pose = Pose::default()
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
