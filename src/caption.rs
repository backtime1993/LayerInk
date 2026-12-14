//! Editable captions store both the source text and vector outlines. Keep the
//! transform as a local basis so typing after Ctrl+T preserves the placement.
use crate::{annotations::*, editor::*, style::*};
use anyhow::{Context as _, Result, ensure};
use egui::*;
use layerink::{markup::Mark, model::*};
use std::{fmt::Write as _, sync::OnceLock};

#[derive(Default)]
struct Outline(String);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let _ = write!(self.0, "M{x} {y}");
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let _ = write!(self.0, "L{x} {y}");
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let _ = write!(self.0, "Q{x1} {y1} {x} {y}");
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let _ = write!(self.0, "C{x1} {y1} {x2} {y2} {x} {y}");
    }
    fn close(&mut self) {
        self.0.push('Z')
    }
}
fn font(bold: bool) -> Result<ttf_parser::Face<'static>> {
    static FONTS: [OnceLock<Vec<u8>>; 2] = [OnceLock::new(), OnceLock::new()];
    let bytes = FONTS[bold as usize].get_or_init(|| {
        let dir =
            std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
        [
            if bold { "msyhbd.ttc" } else { "msyh.ttc" },
            "msyh.ttc",
            "simhei.ttf",
            "segoeui.ttf",
        ]
        .iter()
        .find_map(|s| std::fs::read(dir.join(s)).ok())
        .unwrap_or_default()
    });
    ttf_parser::Face::parse(bytes, 0)
        .ok()
        .context("找不到可用的系统字体")
}
fn glyphs(body: &str, size: f32, bold: bool) -> Result<Vec<Line>> {
    let face = font(bold)?;
    let factor = size / face.units_per_em() as f32;
    let mut cursor = pos2(0., size);
    let mut lines = vec![];
    for ch in body.chars() {
        if ch == '\n' {
            cursor.x = 0.;
            cursor.y += size * 1.36;
            continue;
        }
        if ch == '\t' {
            cursor.x += size * 2.;
            continue;
        }
        let id = face
            .glyph_index(ch)
            .with_context(|| format!("当前字体不支持「{ch}」"))?;
        let mut d = Outline::default();
        if face.outline_glyph(id, &mut d).is_some() && !d.0.is_empty() {
            for mut line in parse_d(&d.0, factor, P::ZERO)? {
                line.raw = None;
                for q in &mut line.points {
                    *q = cursor + vec2(q.x, -q.y)
                }
                lines.push(line)
            }
        }
        cursor.x += face.glyph_hor_advance(id).unwrap_or(face.units_per_em()) as f32 * factor
    }
    ensure!(!lines.is_empty() && lines.len() < 20000, "请输入有效文字");
    Ok(lines)
}

pub fn number(at: P, n: u32, size: f32) -> Result<Vec<Line>> {
    let mut lines = glyphs(&n.to_string(), size, true)?;
    let b = lines
        .iter()
        .flat_map(|s| s.points.iter())
        .fold(Rect::NOTHING, |mut b, &q| {
            b.extend_with(q);
            b
        });
    let scale = (size * 0.69 / b.width()).min(size * 0.56 / b.height());
    for line in &mut lines {
        for q in &mut line.points {
            *q = at + (*q - b.center()) * scale
        }
    }
    for r in [0.5, 0.424] {
        lines.push(ellipse(at, Vec2::splat(size * r)))
    }
    Ok(lines)
}

pub struct Caption {
    id: Option<u64>,
    body: String,
    size: f32,
    bold: bool,
    rgb: [u8; 3],
    basis: [[f32; 2]; 3],
    first: bool,
    warning: String,
}
impl Caption {
    fn lines(&self) -> Result<Vec<Line>> {
        let mut lines = glyphs(&self.body, self.size, self.bold)?;
        let [o, x, y] = self.basis.map(P::from);
        for s in &mut lines {
            for q in &mut s.points {
                *q = o + (x - o) * (q.x / 100.) + (y - o) * (q.y / 100.);
                ensure!(
                    q.is_finite() && q.x.abs() < 1e7 && q.y.abs() < 1e7,
                    "文字超出范围"
                )
            }
        }
        Ok(lines)
    }
}
impl Editor {
    pub fn begin_text(&mut self, at: P, id: Option<u64>) {
        let mut draft = Caption {
            id,
            body: String::new(),
            size: self.ann.font,
            bold: self.ann.bold,
            rgb: color(self.ann.ink).to_array()[..3].try_into().unwrap(),
            basis: [
                at.into(),
                (at + vec2(100., 0.)).into(),
                (at + vec2(0., 100.)).into(),
            ],
            first: true,
            warning: String::new(),
        };
        if let Some(id) = id {
            let Ok(l) = self.h.doc.get(id) else { return };
            if let Err(err) = l.editable() {
                self.note(err.to_string());
                return;
            }
            let Mark::Text {
                body,
                size,
                bold,
                basis,
            } = &l.mark
            else {
                return;
            };
            draft.body = body.clone();
            draft.size = *size;
            draft.bold = *bold;
            draft.basis = *basis;
            draft.rgb = color(l.color).to_array()[..3].try_into().unwrap();
        }
        self.ann.text = Some(draft);
    }
    pub fn apply_text(&mut self) {
        let Some(mut t) = self.ann.text.take() else {
            return;
        };
        let lines = match t.lines() {
            Ok(lines) => lines,
            Err(err) => {
                t.warning = err.to_string();
                self.ann.text = Some(t);
                return;
            }
        };
        let old = self.h.doc.clone();
        let [r, g, b] = t.rgb;
        let ink = u32::from_be_bytes([0, r, g, b]);
        let name = format!(
            "文字 · {}",
            t.body
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(16)
                .collect::<String>()
        );
        let id =
            t.id.unwrap_or_else(|| self.h.doc.add("标注", &name, ink, 1.));
        let Ok(l) = self.h.doc.edit(id) else { return };
        if l.editable().is_err() {
            self.note("图层不可编辑");
            return;
        }
        if l.name.starts_with("文字 · ") {
            l.name = name
        }
        self.ann.font = t.size;
        self.ann.bold = t.bold;
        self.ann.ink = ink;
        l.mark = Mark::Text {
            body: t.body,
            size: t.size,
            bold: t.bold,
            basis: t.basis,
        };
        l.lines = lines.into();
        l.color = ink;
        self.annotation_done(id, old);
    }
    pub fn text_dialog(&mut self, c: &Context) {
        use crate::dialogs::*;
        let Some(t) = &mut self.ann.text else { return };
        let menu = Popup::is_any_open(c);
        let commit = !menu && c.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let mut cancel = false;
        let mut ok = false;
        modal("type_caption", self.shade).show(c, |ui| {
            let editing = t.id.is_some();
            cancel = head(
                ui,
                &self.icons,
                &mut self.shade,
                484.,
                "type",
                if editing {
                    "编辑文字"
                } else {
                    "添加文字"
                },
            );
            let toolbar = row(ui, 38.);
            let x = toolbar.left();
            let y = toolbar.top();
            label(ui.painter(), x, y + 19., "字号", 16., INK);
            let size_box = rect(x + 48., y, 177., 38.);
            bg(ui.painter(), size_box, Color32::from_rgb(246, 247, 251), 10);
            let mut delta = 0.;
            for (i, icon) in ["minus", "plus"].into_iter().enumerate() {
                let rx = if i == 0 {
                    size_box.left() + 2.
                } else {
                    size_box.right() - 36.
                };
                if self
                    .icons
                    .button(
                        ui,
                        rect(rx, y + 2., 34., 34.),
                        icon,
                        if i == 0 {
                            "减小字号"
                        } else {
                            "增大字号"
                        },
                        false,
                    )
                    .clicked()
                {
                    delta = if i == 0 { -1. } else { 1. }
                }
            }
            t.size = (t.size + delta).clamp(4., 512.);
            let s = rect(size_box.left() + 40., y + 3., 97., 32.);
            let mut number = region(ui, s);
            let style = number.style_mut();
            style.drag_value_text_style = TextStyle::Monospace;
            style
                .text_styles
                .insert(TextStyle::Monospace, FontId::monospace(16.));
            style.visuals.widgets.inactive.weak_bg_fill = W;
            style.visuals.widgets.inactive.corner_radius = 7.into();
            style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
            style.visuals.override_text_color = Some(INK);
            number
                .put(
                    s,
                    DragValue::new(&mut t.size)
                        .range(4.0..=512.)
                        .speed(1.)
                        .suffix(" px")
                        .max_decimals(1),
                )
                .on_hover_text("单击输入字号，或左右拖动调整");
            let bold = rect(x + 239., y, 81., 38.);
            if action(
                ui,
                "type-bold",
                bold,
                if t.bold { "已加粗" } else { "加粗" },
                if t.bold { Tone::Primary } else { Tone::Quiet },
                true,
            )
            .clicked()
            {
                t.bold ^= true
            }
            label(
                ui.painter(),
                toolbar.right() - 115.,
                y + 19.,
                "颜色",
                16.,
                INK,
            );
            if let Some(rgb) = crate::picker::button(
                ui,
                rect(toolbar.right() - 68., y, 68., 38.),
                "text-color",
                t.rgb,
            ) {
                t.rgb = rgb
            }
            ui.add_space(17.);
            let area = row(ui, 164.);
            let body = area.shrink2(vec2(15., 13.));
            let mut inner = region(ui, body);
            let response = ScrollArea::vertical()
                .id_salt("caption-scroll")
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(&mut inner, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut t.body)
                            .id(Id::new("caption-input"))
                            .hint_text("输入文字，按 Enter 换行")
                            .frame(false)
                            .margin(Margin::ZERO)
                            .font(FontId::proportional(19.))
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .min_size(vec2(0., body.height()))
                            .char_limit(512),
                    )
                })
                .inner;
            if t.first {
                response.request_focus();
                t.first = false
            }
            if response.changed() {
                t.warning.clear()
            }
            outline(ui, area, response.has_focus(), !t.warning.is_empty());
            ui.add_space(9.);
            let line = row(ui, 21.);
            if !t.warning.is_empty() {
                label(
                    ui.painter(),
                    line.left(),
                    line.center().y,
                    &t.warning,
                    14.,
                    DANGER,
                )
            }
            txt(
                ui.painter(),
                line.right_center(),
                &format!("{} / 512", t.body.chars().count()),
                14.,
                MUTED,
                Align2::RIGHT_CENTER,
            );
            let r = footer(ui);
            label(
                ui.painter(),
                r.left(),
                r.center().y,
                "Ctrl + Enter 确定",
                14.,
                MUTED,
            );
            let valid = !t.body.trim().is_empty();
            let (apply, back) = buttons(ui, r, if editing { "确定" } else { "添加文字" }, valid);
            ok = valid && (apply || commit);
            cancel |= back;
        });
        if cancel || (!menu && c.input(|i| i.key_pressed(Key::Escape))) {
            self.ann.text = None
        } else if ok {
            self.apply_text()
        }
    }
}
