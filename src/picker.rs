//! A shared color popover for both the brush and caption tools.
//! Keep the draft local until Apply, so dragging a slider adds no history entries.
use crate::{dialogs::*, style::*};
use egui::*;

#[derive(Clone)]
struct Swatch {
    hsv: (f32, f32, f32),
    hex: String,
}
fn rgb(hsv: (f32, f32, f32)) -> [u8; 3] {
    ecolor::rgb_from_hsv(hsv).map(|v| (255. * v).round() as u8)
}
fn hex_label([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
impl Swatch {
    fn new(value: [u8; 3]) -> Self {
        Self {
            hsv: ecolor::hsv_from_rgb(value.map(|v| v as f32 / 255.)),
            hex: hex_label(value),
        }
    }
    fn parse(&self) -> Option<[u8; 3]> {
        let s = self.hex.trim();
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(s, 16).ok()?.to_be_bytes();
        Some([r, g, b])
    }
}
fn gradient(ui: &mut Ui, id: &str, r: Rect, value: &mut Swatch, hue: bool) {
    let button = ui
        .interact(r.expand(3.), Id::new(id), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    if (button.dragged() || button.clicked() || button.is_pointer_button_down_on())
        && let Some(p) = button.interact_pointer_pos()
    {
        let pos = (p - r.min) / r.size();
        if hue {
            value.hsv.0 = pos.x.clamp(0., 1.)
        } else {
            value.hsv.1 = pos.x.clamp(0., 1.);
            value.hsv.2 = 1. - pos.y.clamp(0., 1.)
        }
        value.hex = hex_label(rgb(value.hsv));
    }
    let (nx, ny) = if hue { (36, 1) } else { (22, 14) };
    let mut mesh = Mesh::default();
    for i in 0..=ny {
        for j in 0..=nx {
            let (x, y) = (j as f32 / nx as f32, i as f32 / ny as f32);
            let [red, g, b] = rgb(if hue {
                (x, 1., 1.)
            } else {
                (value.hsv.0, x, 1. - y)
            });
            mesh.colored_vertex(r.min + vec2(x, y) * r.size(), Color32::from_rgb(red, g, b));
            if i < ny && j < nx {
                let k = i * (nx + 1) + j;
                mesh.add_triangle(k, k + 1, k + nx + 1);
                mesh.add_triangle(k + 1, k + nx + 2, k + nx + 1);
            }
        }
    }
    let p = ui.painter();
    p.add(Shape::mesh(mesh));
    let pos = r.min
        + r.size()
            * if hue {
                vec2(value.hsv.0, 0.5)
            } else {
                vec2(value.hsv.1, 1. - value.hsv.2)
            };
    p.circle_stroke(
        pos,
        7.5,
        Stroke::new(3.5_f32, Color32::from_black_alpha(85)),
    );
    p.circle_stroke(pos, 7., Stroke::new(2.3_f32, W));
}

pub fn button(ui: &mut Ui, r: Rect, id: &str, value: [u8; 3]) -> Option<[u8; 3]> {
    let btn = ui
        .interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let [red, g, b] = value;
    let popup = Popup::from_toggle_button_response(&btn)
        .gap(8.)
        .frame(surface(18, 16))
        .width(316.)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    outline(ui, r, popup.is_open(), false);
    bg(ui.painter(), r.shrink(4.), Color32::from_rgb(red, g, b), 6);
    let data_id = btn.id.with("picker");
    let mut state = if btn.clicked() {
        Swatch::new(value)
    } else {
        ui.ctx()
            .data_mut(|d| d.get_temp::<Swatch>(data_id))
            .unwrap_or_else(|| Swatch::new(value))
    };
    let mut result = None;
    let visible = popup.show(|ui| {
        ui.set_width(278.);
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        let bar = row(ui, 28.);
        label(
            ui.painter(),
            bar.left(),
            bar.center().y,
            "自定义颜色",
            18.,
            INK,
        );
        let reset = ui
            .interact(
                rect(bar.right() - 66., bar.top(), 66., 28.),
                Id::new("reset-color"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        center(
            ui.painter(),
            reset.rect,
            "恢复原色",
            14.,
            if reset.hovered() { ACC } else { MUTED },
        );
        if reset.clicked() {
            state = Swatch::new(value)
        }
        ui.add_space(14.);
        let area = row(ui, 147.);
        gradient(ui, "saturation-value", area, &mut state, false);
        ui.add_space(16.);
        let hue = row(ui, 14.);
        gradient(ui, "hue", hue, &mut state, true);
        ui.add_space(18.);
        let footer = row(ui, 40.);
        let [red, g, b] = rgb(state.hsv);
        let chip = rect(footer.left(), footer.top(), 40., 40.);
        bg(ui.painter(), chip, Color32::from_rgb(red, g, b), 9);
        ui.painter().rect_stroke(
            chip,
            9,
            Stroke::new(1.0_f32, Color32::from_black_alpha(24)),
            StrokeKind::Inside,
        );
        let input = rect(footer.left() + 50., footer.top(), 134., 40.);
        let mut hex = region(ui, input.shrink2(vec2(10., 0.)));
        let resp = hex.add(
            TextEdit::singleline(&mut state.hex)
                .id(Id::new("picker-hex"))
                .font(FontId::monospace(17.))
                .frame(false)
                .vertical_align(Align::Center)
                .margin(Margin::ZERO)
                .min_size(hex.available_size())
                .char_limit(7),
        );
        let parsed = state.parse();
        if resp.changed()
            && let Some(v) = parsed
        {
            state.hsv = Swatch::new(v).hsv
        }
        outline(ui, input, resp.has_focus(), parsed.is_none());
        let ok = action(
            ui,
            "apply-color",
            rect(footer.right() - 84., footer.top(), 84., 40.),
            "应用",
            Tone::Primary,
            parsed.is_some(),
        );
        if parsed.is_some() && (ok.clicked() || ui.input(|i| i.key_pressed(Key::Enter))) {
            result = parsed;
            ui.close()
        }
    });
    if visible.is_some() {
        ui.ctx().data_mut(|d| d.insert_temp(data_id, state))
    } else {
        btn.on_hover_text("自定义颜色");
    }
    result
}
