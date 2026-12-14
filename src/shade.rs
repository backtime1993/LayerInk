//! View-only focus settings. The cached cutout stores coverage, so changing
//! either slider only changes the mesh tint, never the geometry or document.
use crate::{dialogs::*, editor::*, style::*};
use egui::*;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shade {
    pub strength: u8,
    pub lightness: u8,
    pub dim: u8,
}
impl Default for Shade {
    fn default() -> Self {
        Self {
            strength: 75,
            lightness: 50,
            dim: 38,
        }
    }
}
fn channel(v: u8) -> u8 {
    ((v.min(100) as u16 * 255 + 50) / 100) as u8
}
impl Shade {
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|v| v.strength <= 100 && v.lightness <= 100 && v.dim <= 100)
            .unwrap_or_default()
    }
    pub fn save(self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        fs::write(path, serde_json::to_vec(&self)?)
    }
    pub fn tint(self) -> Color32 {
        let a = channel(self.strength);
        let c = ((channel(self.lightness) as u16 * a as u16 + 127) / 255) as u8;
        Color32::from_rgba_premultiplied(c, c, c, a)
    }
    pub fn mix(self, col: Color32) -> Color32 {
        let a = channel(self.strength) as u16;
        let grey = channel(self.lightness) as u16;
        let mix = |v: u8| ((v as u16 * (255 - a) + grey * a + 127) / 255) as u8;
        Color32::from_rgb(mix(col.r()), mix(col.g()), mix(col.b()))
    }
}

impl Shade {
    fn persist(self) -> bool {
        cfg!(test)
            || self
                .save(&layerink::project::path_root().join("shade.json"))
                .is_ok()
    }
    pub fn backdrop(self) -> Color32 {
        Color32::from_rgba_unmultiplied(18, 20, 41, channel(self.dim))
    }
    pub fn backdrop_button(&mut self, ui: &mut Ui, r: Rect) {
        let button = ui
            .interact(r, Id::new("dim-options"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let menu = Popup::from_toggle_button_response(&button)
            .gap(4.)
            .width(272.)
            .frame(surface(18, 15))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let active = button.hovered() || menu.is_open();
        if active {
            bg(ui.painter(), r, TINT, 9);
        }
        let ink = if active { ACC } else { MUTED };
        let c = r.center();
        ui.painter()
            .circle_stroke(c, 7.4, Stroke::new(1.6_f32, ink));
        let half = (0..=18)
            .map(|i| c + Vec2::angled(std::f32::consts::PI * (0.5 + i as f32 / 18.)) * 7.2)
            .collect();
        ui.painter()
            .add(Shape::convex_polygon(half, ink, Stroke::NONE));
        if !menu.is_open() {
            button.on_hover_text("调整弹窗背景灰度");
        }
        menu.show(|ui| {
            ui.set_width(234.);
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            let commit = control(ui, "dim-strength", "弹窗背景灰度", &mut self.dim, false);
            let line = row(ui, 28.);
            label(
                ui.painter(),
                line.left(),
                line.center().y,
                "适用于所有弹窗",
                14.,
                MUTED,
            );
            let reset = ui
                .interact(
                    rect(line.right() - 70., line.top(), 70., 28.),
                    Id::new("dim-reset"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            center(
                ui.painter(),
                reset.rect,
                "恢复默认",
                14.,
                if reset.hovered() { INK } else { ACC },
            );
            if reset.clicked() {
                self.dim = Self::default().dim;
            }
            if (commit || reset.clicked()) && !self.persist() {
                log("failed to save dialog shading preference");
            }
        });
    }
}

fn control(ui: &mut Ui, id: &str, name: &str, value: &mut u8, grey: bool) -> bool {
    let header = row(ui, 24.);
    let r = row(ui, 34.).shrink2(vec2(9., 0.));
    let bar = ui
        .interact(
            r.expand2(vec2(8., 0.)),
            Id::new(id),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let mut commit = bar.drag_stopped() || bar.clicked();
    if (bar.is_pointer_button_down_on() || commit || bar.dragged())
        && let Some(pos) = bar.interact_pointer_pos()
    {
        *value = (((pos.x - r.left()) / r.width()).clamp(0., 1.) * 100.).round() as u8;
        bar.request_focus();
    }
    if bar.has_focus() {
        let step = ui.input(|i| {
            i.num_presses(Key::ArrowRight) as i32 - i.num_presses(Key::ArrowLeft) as i32
        });
        if step != 0 {
            *value = (*value as i32 + step).clamp(0, 100) as u8;
            commit = true;
        }
    }
    let p = ui.painter();
    label(p, header.left(), header.center().y, name, 16., INK);
    txt(
        p,
        header.right_center(),
        &format!("{}%", *value),
        16.,
        ACC,
        Align2::RIGHT_CENTER,
    );
    let y = r.center().y;
    let knob = pos2(r.left() + r.width() * (*value as f32 / 100.), y);
    if grey {
        let mut mesh = Mesh::default();
        for (dy, dx, v) in [(-4., 0., 0), (-4., 1., 255), (4., 1., 255), (4., 0., 0)] {
            mesh.colored_vertex(
                pos2(r.left() + dx * r.width(), y + dy),
                Color32::from_gray(v),
            );
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
        p.rect_stroke(
            rect(r.left(), y - 4., r.width(), 8.),
            2,
            Stroke::new(1.0_f32, Color32::from_black_alpha(25)),
            StrokeKind::Inside,
        );
    } else {
        p.line_segment(
            [r.left_center(), r.right_center()],
            Stroke::new(7.0_f32, LINE),
        );
        p.line_segment([r.left_center(), knob], Stroke::new(7.0_f32, ACC));
    }
    if bar.hovered() || bar.has_focus() {
        p.circle_filled(knob, 14., ACC.gamma_multiply(0.16));
    }
    p.circle(knob, 8., W, Stroke::new(2.5_f32, ACC));
    commit
}
impl Editor {
    pub fn shade_button(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let r = rect(x, y - 16., 140., 32.);
        let toggle = ui
            .interact(
                rect(x, y - 16., 105., 32.),
                Id::new("shade"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("开关聚焦   G");
        if toggle.clicked() {
            self.toggle_shade()
        }
        let more = ui
            .interact(
                rect(x + 105., y - 16., 35., 32.),
                Id::new("shade-options"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let popup = Popup::from_toggle_button_response(&more)
            .anchor(r)
            .gap(8.)
            .width(308.)
            .frame(surface(20, 16))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let open = popup.is_open();
        let mut commit = false;
        popup.show(|ui| {
            ui.set_width(266.);
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            let h = row(ui, 28.);
            label(ui.painter(), h.left(), h.center().y, "聚焦遮罩", 19., INK);
            let reset = ui
                .interact(
                    rect(h.right() - 72., h.top(), 72., 28.),
                    Id::new("shade-reset"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            center(
                ui.painter(),
                reset.rect,
                "恢复默认",
                15.,
                if reset.hovered() { ACC } else { MUTED },
            );
            let before = self.shade;
            if reset.clicked() {
                self.shade = Shade {
                    dim: self.shade.dim,
                    ..Default::default()
                };
                commit = true;
            }
            ui.add_space(16.);
            commit |= control(
                ui,
                "shade-strength",
                "遮罩强度",
                &mut self.shade.strength,
                false,
            );
            ui.add_space(10.);
            commit |= control(
                ui,
                "shade-lightness",
                "灰色明暗",
                &mut self.shade.lightness,
                true,
            );
            if self.shade != before && self.focused_id().is_none() {
                self.toggle_shade()
            }
            ui.add_space(10.);
            let foot = row(ui, 22.);
            label(
                ui.painter(),
                foot.left(),
                foot.center().y,
                "仅影响预览，保存和导出保留原色",
                14.,
                MUTED,
            );
        });
        if commit && !self.shade.persist() {
            self.note("无法保存遮罩设置，本次调整仍然有效");
        }
        let on = self.focused_id().is_some();
        let p = ui.painter();
        let col = if on { ACC } else { SUB };
        bg(p, r, if on || open { TINT } else { HOVER }, 9);
        if toggle.hovered() || more.hovered() || open {
            bg(
                p,
                if more.hovered() || open {
                    more.rect
                } else {
                    toggle.rect
                },
                ACC.gamma_multiply(0.09),
                8,
            )
        }
        self.icons.draw(p, "solo", pos2(x + 17., y), 16., col);
        let text = format!("聚焦  {}%", self.shade.strength);
        label(p, x + 31., y, if on { &text } else { "开启聚焦" }, 14., col);
        bg(
            p,
            rect(x + 104., y - 8., 1., 16.),
            col.gamma_multiply(0.22),
            0,
        );
        self.icons.draw(p, "down", more.rect.center(), 18., col);
        if !open {
            more.on_hover_text("调整遮罩强度和灰色明暗");
        }
    }
}
