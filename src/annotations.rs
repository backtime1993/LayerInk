use crate::{caption::*, editor::*, selection::stroke_layer, style::*};
use egui::*;
use layerink::{markup::*, model::*, project::Art};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Box,
    Oval,
    Line,
    Poly,
    Arrow,
    Pencil,
    Marker,
    Mosaic,
    Blur,
    Text,
    Number,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "矩形",
            Self::Oval => "椭圆",
            Self::Line => "直线",
            Self::Poly => "折线",
            Self::Arrow => "箭头",
            Self::Pencil => "铅笔",
            Self::Marker => "马克笔",
            Self::Mosaic => "马赛克",
            Self::Blur => "模糊",
            Self::Text => "文字",
            Self::Number => "序号",
        }
    }
    pub fn effect(self) -> bool {
        matches!(self, Self::Mosaic | Self::Blur)
    }
}
pub struct Draft {
    pub kind: Kind,
    points: Vec<P>,
    end: P,
    last_click: std::time::Instant,
}
pub struct Annotations {
    pub ink: u32,
    pub highlight: u32,
    pub width: f32,
    pub marker: f32,
    pub brush: f32,
    pub font: f32,
    pub badge: f32,
    pub bold: bool,
    pub fill: bool,
    pub arrow: usize,
    pub region: bool,
    pub strength: u8,
    pub text: Option<Caption>,
    pub next: u32,
    // A mark ID is stable across undo/redo, unlike the document revision.
    pub numbers: std::collections::VecDeque<(u64, u32)>,
    pub draft: Option<Draft>,
    pub cache: Cache,
}
impl Default for Annotations {
    fn default() -> Self {
        Self {
            ink: 0xff364b,
            highlight: 0xffe001,
            width: 4.,
            marker: 22.,
            brush: 36.,
            font: 36.,
            badge: 48.,
            bold: false,
            fill: false,
            arrow: 0,
            region: true,
            strength: 14,
            text: None,
            next: 1,
            numbers: Default::default(),
            draft: None,
            cache: Cache::default(),
        }
    }
}
pub fn ellipse(center: P, r: Vec2) -> Line {
    let n = ((r.max_elem().abs().sqrt() * 9.).ceil() as usize).clamp(48, 512);
    let mut pts: Vec<_> = (0..n)
        .map(|i| center + Vec2::angled(std::f32::consts::TAU * i as f32 / n as f32) * r)
        .collect();
    pts.push(pts[0]);
    Line::new(pts)
}
fn arrow(a: P, b: P, w: f32, style: usize) -> Vec<Line> {
    let d = (b - a).normalized();
    let distance = a.distance(b);
    let size = (w * 5.0).min(distance * if style == 1 { 0.42 } else { 0.72 });
    let head = d * size;
    let side = head.rot90() * 0.48;
    let shaft = d.rot90() * (w * 0.5).min(size * 0.22);
    if style == 2 {
        return vec![
            Line::new(vec![a, b]),
            Line::new(vec![b - head + side, b, b - head - side]),
        ];
    }
    let mut pts = vec![b, b - head + side, b - head + shaft];
    if style == 1 {
        pts.extend([
            a + head + shaft,
            a + head + side,
            a,
            a + head - side,
            a + head - shaft,
        ])
    } else {
        pts.extend([a + shaft, a - shaft])
    }
    pts.extend([b - head - shaft, b - head - side, b]);
    vec![Line::new(pts)]
}
fn constrained(a: P, b: P, box_shape: bool) -> P {
    let v = b - a;
    if box_shape {
        let r = v.abs().max_elem();
        return a + vec2(v.x.signum() * r, v.y.signum() * r);
    }
    let step = std::f32::consts::FRAC_PI_4;
    a + Vec2::angled((v.angle() / step).round() * step) * v.length()
}
impl Annotations {
    pub fn size(&mut self, k: Kind) -> &mut f32 {
        match k {
            Kind::Marker => &mut self.marker,
            Kind::Mosaic | Kind::Blur => &mut self.brush,
            Kind::Text => &mut self.font,
            Kind::Number => &mut self.badge,
            _ => &mut self.width,
        }
    }
    pub fn color(&self, k: Kind) -> u32 {
        if k == Kind::Marker {
            self.highlight
        } else {
            self.ink
        }
    }
    pub fn free(&self, k: Kind) -> bool {
        matches!(k, Kind::Pencil | Kind::Marker) || (k.effect() && !self.region)
    }
    pub fn update(&mut self, pt: P, shift: bool, zoom: f32) {
        let Some(ref d) = self.draft else { return };
        let free = self.free(d.kind);
        let d = self.draft.as_mut().unwrap();
        let last = *d.points.last().unwrap();
        d.end = if shift && !free {
            constrained(
                last,
                pt,
                matches!(d.kind, Kind::Box | Kind::Oval) || d.kind.effect(),
            )
        } else {
            pt
        };
        if free && pt.distance(last) * zoom > 0.55 {
            d.points.push(pt)
        }
    }
    fn layer(&self, preview: bool) -> Option<Layer> {
        let d = self.draft.as_ref()?;
        let k = d.kind;
        let a = d.points[0];
        let b = d.end;
        let r = Rect::from_two_pos(a, b);
        let w = if k.effect() {
            if self.region { 1. } else { self.brush }
        } else if k == Kind::Marker {
            self.marker
        } else {
            self.width
        };
        let mut l = Layer::new(0, "标注", k.name(), self.color(k), w);
        if k.effect() {
            l.mark = Mark::Filter {
                blur: k == Kind::Blur,
                block: self.strength,
                area: self.region,
            }
        } else if k == Kind::Marker {
            l.mark = Mark::Marker
        } else if (self.fill && matches!(k, Kind::Box | Kind::Oval))
            || (k == Kind::Arrow && self.arrow != 2)
        {
            l.mark = Mark::Solid
        }
        let lines = if self.free(k) || k == Kind::Poly {
            let mut pts = d.points.clone();
            if k == Kind::Poly {
                if preview && pts.last() != Some(&b) {
                    pts.push(b)
                }
                if pts.len() < 2 {
                    return None;
                }
            }
            vec![Line::new(pts)]
        } else {
            if a.distance(b) < 0.1 {
                return None;
            }
            match k {
                Kind::Line => vec![Line::new(vec![a, b])],
                Kind::Arrow => arrow(a, b, w, self.arrow),
                _ if !r.is_positive() => return None,
                Kind::Oval => vec![ellipse(r.center(), r.size() * 0.5)],
                _ => vec![Line::new(vec![
                    r.min,
                    r.right_top(),
                    r.max,
                    r.left_bottom(),
                    r.min,
                ])],
            }
        };
        l.lines = Arc::new(lines);
        Some(l)
    }
}
impl Editor {
    pub fn annotation_done(&mut self, id: u64, before: Doc) {
        self.unpin();
        self.filter.clear();
        self.select(id);
        self.show_lines = true;
        self.changed(before)
    }
    fn insert_mark(&mut self, mut l: Layer) {
        let old = self.h.doc.clone();
        let id = self.h.doc.add("标注", &l.name, l.color, l.width);
        l.id = id;
        if !matches!(l.mark, Mark::Number(_)) {
            let prefix = format!("{} ", l.name);
            let index = old
                .layers
                .iter()
                .filter(|a| a.group == "标注")
                .filter_map(|a| a.name.strip_prefix(&prefix)?.parse::<u32>().ok())
                .max()
                .unwrap_or(0) as u64
                + 1;
            l.name = format!("{prefix}{index}")
        }
        *self.h.doc.edit(id).unwrap() = l;
        self.annotation_done(id, old)
    }
    pub fn start_mark(&mut self, k: Kind, pt: P, shift: bool) {
        self.show_lines = true;
        self.unpin();
        match k {
            Kind::Text => {
                let id = self
                    .h
                    .doc
                    .layers
                    .iter()
                    .find(|l| {
                        l.visible
                            && self.solo.is_none_or(|i| i == l.id)
                            && matches!(l.mark, Mark::Text { .. })
                            && l.bounds().contains(pt)
                    })
                    .map(|l| l.id);
                self.begin_text(pt, id)
            }
            Kind::Number => {
                let n = self.ann.next;
                match number(pt, n, self.ann.badge) {
                    Ok(lines) => {
                        let mut layer =
                            Layer::new(0, "标注", &format!("序号 {n}"), self.ann.ink, 1.);
                        layer.mark = Mark::Number(n);
                        layer.lines = Arc::new(lines);
                        self.insert_mark(layer);
                        self.ann.numbers.push_back((self.h.mark, n));
                        if self.ann.numbers.len() > 128 {
                            self.ann.numbers.pop_front();
                        }
                        self.ann.next = (n + 1).min(9999)
                    }
                    Err(err) => self.note(err.to_string()),
                }
            }
            Kind::Poly if self.ann.draft.is_some() => {
                self.ann.update(pt, shift, self.zoom);
                let d = self.ann.draft.as_mut().unwrap();
                // A double-click must also be near the last vertex. Rapid
                // clicks far apart are independent vertices, even within 400 ms.
                let distance = d.end.distance(*d.points.last().unwrap()) * self.zoom;
                if d.points.len() > 1 && distance <= 5. && d.last_click.elapsed().as_millis() <= 400
                {
                    self.finish_mark()
                } else {
                    if distance > 2. {
                        d.points.push(d.end)
                    }
                    d.last_click = std::time::Instant::now();
                }
            }
            _ => {
                self.ann.draft = Some(Draft {
                    kind: k,
                    points: vec![pt],
                    end: pt,
                    last_click: std::time::Instant::now(),
                })
            }
        }
    }
    pub fn finish_mark(&mut self) {
        if let Some(l) = self.ann.layer(false) {
            self.insert_mark(l)
        }
        self.ann.draft = None;
    }
    pub fn draft_keys(&mut self, c: &Context) {
        if c.input(|i| i.key_pressed(Key::Escape)) {
            self.ann.draft = None;
            return;
        }
        if self.mode == Tool::Mark(Kind::Poly) {
            if c.input(|i| i.key_pressed(Key::Enter)) {
                self.finish_mark()
            } else if c.input(|i| {
                i.key_pressed(Key::Backspace) || i.modifiers.command && i.key_pressed(Key::Z)
            }) {
                if let Some(d) = &mut self.ann.draft {
                    d.points.pop();
                    if d.points.is_empty() {
                        self.ann.draft = None
                    }
                }
            }
        }
    }
    pub fn draw_draft(&mut self, p: &Painter, origin: P, zoom: f32) {
        if let Some(l) = self.ann.layer(true) {
            if l.mark.filter() {
                for line in l.lines.iter() {
                    let pts: Vec<_> = line
                        .points
                        .iter()
                        .map(|v| origin + v.to_vec2() * zoom)
                        .collect();
                    if l.mark.filled() {
                        let b = Rect::from_points(&pts);
                        bg(p, b, ACC.gamma_multiply(0.18), 0);
                        p.rect_stroke(b, 0, Stroke::new(1.5_f32, ACC), StrokeKind::Inside);
                    } else {
                        p.add(Shape::line(
                            pts,
                            Stroke::new(l.width * zoom, ACC.gamma_multiply(0.38)),
                        ));
                    }
                }
            } else {
                self.ann
                    .cache
                    .draw(p, &self.art, &l, origin, zoom, false, false, None, false)
            }
        }
        if let Some(d) = &self.ann.draft
            && d.kind == Kind::Poly
        {
            for pt in &d.points {
                p.circle(
                    origin + pt.to_vec2() * zoom,
                    3.5,
                    W,
                    Stroke::new(1.5_f32, ACC),
                );
            }
        }
    }
}

struct Cached {
    lines: Weak<Vec<Line>>,
    width: f32,
    color: u32,
    tex: TextureHandle,
    area: Rect,
    scale: f32,
}
#[derive(Default)]
pub struct Cache {
    images: HashMap<u64, Cached>,
    source: Source,
}
impl Cache {
    pub fn prune(&mut self, doc: &Doc) {
        self.images
            .retain(|id, v| *id == 0 || v.lines.strong_count() > 0 && doc.index(*id).is_some());
    }
    pub fn draw(
        &mut self,
        p: &Painter,
        art: &Art,
        l: &Layer,
        origin: P,
        zoom: f32,
        active: bool,
        hover: bool,
        muted: Option<crate::shade::Shade>,
        nodes: bool,
    ) {
        if l.mark == Mark::Stroke {
            return stroke_layer(p, l, origin, zoom, active, hover, muted, nodes);
        }
        let b = l.bounds().expand(l.width + 1.);
        let screen = |q: P| origin + q.to_vec2() * zoom;
        if !p
            .clip_rect()
            .intersects(Rect::from_min_max(screen(b.min), screen(b.max)))
        {
            return;
        }
        let scale = if l.mark.filter() {
            1.
        } else {
            (zoom * p.ctx().pixels_per_point())
                .log2()
                .ceil()
                .exp2()
                .clamp(0.125, 4.)
                .min(3072. / b.size().max_elem().max(1.))
        };
        if !self.images.get(&l.id).is_some_and(|v| {
            v.lines.as_ptr() == Arc::as_ptr(&l.lines)
                && v.width == l.width
                && v.color == l.color
                && v.scale == scale
        }) {
            let Ok(Some(patch)) = patch(l, art, &mut self.source, scale) else {
                return;
            };
            let pix = patch.pixels;
            let mut img = ColorImage::from_rgba_premultiplied(
                [pix.width() as _, pix.height() as _],
                pix.data(),
            );
            let max = p.ctx().input(|i| i.max_texture_side);
            if img.width() > max || img.height() > max {
                let size = egui::vec2(img.width() as _, img.height() as _);
                let to = size * (max as f32 / size.max_elem());
                if let Some(raw) = image::RgbaImage::from_raw(pix.width(), pix.height(), pix.take())
                {
                    let scaled = image::imageops::resize(
                        &raw,
                        (to.x as u32).max(1),
                        (to.y as u32).max(1),
                        image::imageops::FilterType::Nearest,
                    );
                    img = ColorImage::from_rgba_premultiplied(
                        [scaled.width() as _, scaled.height() as _],
                        scaled.as_raw(),
                    )
                }
            }
            let tex = p
                .ctx()
                .load_texture("annotation", img, TextureOptions::LINEAR);
            self.images.insert(
                l.id,
                Cached {
                    lines: Arc::downgrade(&l.lines),
                    width: l.width,
                    color: l.color,
                    tex,
                    area: patch.bounds,
                    scale,
                },
            );
        }
        let v = &self.images[&l.id];
        let r = Rect::from_min_max(screen(v.area.min), screen(v.area.max));
        p.image(
            v.tex.id(),
            r,
            rect(0., 0., 1., 1.),
            muted.map_or(W, |s| W.gamma_multiply(1. - s.strength as f32 / 100.)),
        );
        if hover {
            p.rect_stroke(
                r.expand(2.),
                2,
                Stroke::new(1.3_f32, ACC),
                StrokeKind::Outside,
            );
        }
    }
}
