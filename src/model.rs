use anyhow::{Context, Result, bail, ensure};
use egui::{Pos2, pos2};
use std::fmt::Write as _;
use std::sync::Arc;
pub type P = Pos2;
pub const PAL: [u32; 10] = [
    0xff355d, 0xff8731, 0xffea12, 0xb3fc29, 0x00ee91, 0x13f3ff, 0x289dff, 0x9870ff, 0xff44c7,
    0xffffff,
];
pub fn hex(c: u32) -> String {
    format!("#{:06x}", c & 0xffffff)
}
pub fn parse_color(c: &str) -> Result<u32> {
    let c = c.trim_start_matches('#');
    ensure!(c.len() == 6 || c.len() == 3, "颜色用 #RRGGBB");
    Ok(u32::from_str_radix(
        &if c.len() == 3 {
            c.chars().flat_map(|v| [v, v]).collect()
        } else {
            c.to_string()
        },
        16,
    )?)
}
#[derive(Clone, Debug)]
pub struct Line {
    pub points: Vec<P>,
    pub raw: Option<String>,
}
impl Line {
    pub const POINT_LIMIT: usize = 1_500_000;

    pub fn new(points: Vec<P>) -> Self {
        Self { points, raw: None }
    }
    /// Append a cubic with the same subdivision as imported SVG paths.
    pub fn push_cubic(&mut self, b: P, c: P, d: P) {
        if let Some(&a) = self.points.last() {
            self.raw = None;
            cubic(&mut self.points, a, b, c, d, 0);
        }
    }
    pub fn path(&self) -> String {
        if let Some(raw) = &self.raw {
            return raw.clone();
        }
        let mut s = String::new();
        for (i, p) in self.points.iter().enumerate() {
            if i > 1 && i + 1 == self.points.len() && *p == self.points[0] {
                s.push('Z');
                break;
            }
            let _ = write!(
                &mut s,
                "{}{:.3} {:.3}",
                if i == 0 { "M" } else { "L" },
                p.x,
                p.y
            );
        }
        if self.points.len() == 1 {
            s.push_str("l0.002 0")
        }
        s
    }
}
fn cubic(p: &mut Vec<P>, a: P, b: P, c: P, d: P, depth: u8) {
    if depth >= 12
        || ((b - a) * 3.0 - (d - a))
            .length_sq()
            .max(((c - d) * 3.0 + (d - a)).length_sq())
            <= 0.36
    {
        p.push(d);
        return;
    }
    let ab = a.lerp(b, 0.5);
    let bc = b.lerp(c, 0.5);
    let cd = c.lerp(d, 0.5);
    let l = ab.lerp(bc, 0.5);
    let r = bc.lerp(cd, 0.5);
    let m = l.lerp(r, 0.5);
    cubic(p, a, ab, l, m, depth + 1);
    cubic(p, m, r, cd, d, depth + 1);
}
pub fn parse_d(d: &str, scale: f32, off: P) -> Result<Vec<Line>> {
    use svgtypes::SimplePathSegment::*;
    let pt = |x: f64, y: f64| pos2(x as f32 * scale + off.x, y as f32 * scale + off.y);
    let mut out = vec![];
    let mut pts: Vec<P> = vec![];
    for seg in svgtypes::SimplifyingPathParser::from(d) {
        let a = pts.last().copied().unwrap_or(P::ZERO);
        match seg? {
            MoveTo { x, y } => {
                if !pts.is_empty() {
                    out.push(Line::new(std::mem::take(&mut pts)))
                }
                pts.push(pt(x, y))
            }
            LineTo { x, y } => pts.push(pt(x, y)),
            CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => cubic(&mut pts, a, pt(x1, y1), pt(x2, y2), pt(x, y), 0),
            Quadratic { x1, y1, x, y } => {
                let c = pt(x1, y1);
                let z = pt(x, y);
                cubic(&mut pts, a, a.lerp(c, 2. / 3.), z.lerp(c, 2. / 3.), z, 0)
            }
            ClosePath => {
                if let Some(&p) = pts.first() {
                    if p != a {
                        pts.push(p)
                    }
                }
            }
        }
        ensure!(
            pts.len() < Line::POINT_LIMIT && out.len() < 20000,
            "路径过长"
        );
    }
    if !pts.is_empty() {
        out.push(Line::new(pts))
    }
    ensure!(
        !out.is_empty()
            && out.iter().all(|s| s
                .points
                .iter()
                .all(|p| p.is_finite() && p.x.abs() < 1e7 && p.y.abs() < 1e7)),
        "无效路径"
    );
    if out.len() == 1 && scale == 1. && off == P::ZERO {
        out[0].raw = Some(d.to_owned())
    }
    Ok(out)
}
#[derive(Clone, Debug)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub group: String,
    pub visible: bool,
    pub locked: bool,
    pub color: u32,
    pub width: f32,
    pub mark: crate::markup::Mark,
    pub lines: Arc<Vec<Line>>,
}
impl Layer {
    pub fn new(id: u64, group: &str, name: &str, color: u32, width: f32) -> Self {
        Self {
            id,
            group: group.into(),
            name: name.into(),
            visible: true,
            locked: false,
            color,
            width,
            mark: Default::default(),
            lines: Arc::default(),
        }
    }
    pub fn bounds(&self) -> egui::Rect {
        let mut b = egui::Rect::NOTHING;
        for s in self.lines.iter() {
            for p in &s.points {
                b.extend_with(*p)
            }
        }
        b
    }
    pub fn editable(&self) -> Result<()> {
        ensure!(!self.locked, "图层已锁定");
        ensure!(self.visible, "请先打开图层眼睛");
        Ok(())
    }
    pub fn hit(&self, c: P, r: f32) -> bool {
        let rr = r * r;
        self.lines.iter().any(|s| {
            s.points.first().is_some_and(|p| p.distance_sq(c) <= rr)
                || s.points.windows(2).any(|v| {
                    let d = v[1] - v[0];
                    let t = ((c - v[0]).dot(d) / d.length_sq().max(1e-12)).clamp(0., 1.);
                    (v[0] + d * t).distance_sq(c) <= rr
                })
        })
    }
    pub fn erase(&mut self, c: P, r: f32) -> bool {
        let r = r + self.width * 0.5;
        if !self.hit(c, r) {
            return false;
        }
        let mut out = vec![];
        for s in self.lines.iter() {
            let mut chunk = Vec::new();
            let mut touched = false;
            if s.points.len() == 1 {
                if s.points[0].distance(c) > r {
                    out.push(s.clone())
                }
                continue;
            }
            for pair in s.points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let d = b - a;
                let f = a - c;
                let u = d.length_sq();
                if u < 1e-12 {
                    continue;
                }
                let v = f.dot(d);
                let det = v * v - u * (f.length_sq() - r * r);
                let mut cut = false;
                if det > 0. {
                    let start = ((-v - det.sqrt()) / u).max(0.);
                    let end = ((-v + det.sqrt()) / u).min(1.);
                    if start < end {
                        cut = true;
                        touched = true;
                        if start > 0. {
                            if chunk.is_empty() {
                                chunk.push(a)
                            }
                            chunk.push(a + d * start)
                        }
                        if chunk.len() >= 2 {
                            out.push(Line::new(std::mem::take(&mut chunk)))
                        } else {
                            chunk.clear()
                        }
                        if end < 1. {
                            chunk.extend([a + d * end, b])
                        }
                    }
                }
                if !cut {
                    if chunk.is_empty() {
                        chunk.push(a)
                    }
                    chunk.push(b)
                }
            }
            if !touched {
                out.push(s.clone())
            } else if chunk.len() >= 2 {
                out.push(Line::new(chunk))
            }
        }
        self.lines = Arc::new(out);
        true
    }
    pub fn sweep(&mut self, a: P, b: P, r: f32) -> bool {
        let n = (a.distance(b) / (r * 0.55).max(0.4))
            .ceil()
            .clamp(1., 2048.) as usize;
        let mut ok = false;
        for i in 1..=n {
            ok |= self.erase(a.lerp(b, i as f32 / n as f32), r)
        }
        ok
    }
}
#[derive(Clone, Debug)]
pub struct Doc {
    pub layers: Vec<Layer>,
    pub bg: bool,
    pub active: u64,
    pub next: u64,
}
impl Default for Doc {
    fn default() -> Self {
        Self {
            layers: vec![],
            bg: true,
            active: 0,
            next: 1,
        }
    }
}
impl Doc {
    pub fn index(&self, id: u64) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }
    pub fn get(&self, id: u64) -> Result<&Layer> {
        self.index(id)
            .map(|i| &self.layers[i])
            .context("找不到图层")
    }
    pub fn edit(&mut self, id: u64) -> Result<&mut Layer> {
        let i = self.index(id).context("找不到图层")?;
        Ok(&mut self.layers[i])
    }
    pub fn selected(&self) -> Option<&Layer> {
        self.get(self.active).ok()
    }
    pub fn add(&mut self, g: &str, n: &str, c: u32, w: f32) -> u64 {
        let id = self.next;
        self.next += 1;
        let i = self
            .index(self.active)
            .filter(|&i| self.layers[i].group == g)
            .or_else(|| self.layers.iter().position(|l| l.group == g))
            .unwrap_or(0);
        self.layers.insert(i, Layer::new(id, g, n, c, w));
        self.active = id;
        id
    }
    pub fn remove(&mut self, id: u64) -> Result<()> {
        let i = self.index(id).context("图层已删除")?;
        if self.layers[i].locked {
            bail!("图层已锁定")
        }
        self.layers.remove(i);
        if self.active == id {
            self.active = self
                .layers
                .get(i)
                .or_else(|| self.layers.last())
                .map_or(0, |l| l.id)
        }
        Ok(())
    }
    pub fn template(w: u32) -> Self {
        let mut s = Self::default();
        for row in include_str!("../部件模板.txt").lines() {
            let mut names = row.split_whitespace();
            let Some(group) = names.next() else { continue };
            for name in names {
                let id = s.next;
                s.next += 1;
                let width = (w as f32 / 1300.).clamp(1.5, 10.);
                s.layers.push(Layer::new(
                    id,
                    group,
                    name,
                    PAL[(id as usize * 3) % 9],
                    width,
                ))
            }
        }
        s.active = 1;
        s
    }
}
pub struct History {
    pub doc: Doc,
    pub rev: u64,
    pub mark: u64,
    pub saved: u64,
    undo: Vec<(Doc, u64)>,
    redo: Vec<(Doc, u64)>,
}
impl History {
    pub fn new(doc: Doc) -> Self {
        Self {
            doc,
            rev: 1,
            mark: 1,
            saved: 1,
            undo: vec![],
            redo: vec![],
        }
    }
    pub fn dirty(&self) -> bool {
        self.mark != self.saved
    }
    pub fn record(&mut self, old: Doc) {
        self.undo.push((old, self.mark));
        if self.undo.len() > 128 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.rev += 1;
        self.mark = self.rev;
    }
    pub fn step(&mut self, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((mut doc, m)) = from.pop() {
            doc.next = doc.next.max(self.doc.next);
            to.push((std::mem::replace(&mut self.doc, doc), self.mark));
            self.mark = m;
            self.rev += 1;
            true
        } else {
            false
        }
    }
}
