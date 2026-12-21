use egui::*;
use layerink::model::*;
use std::collections::HashMap;
pub const INK: Color32 = Color32::from_rgb(41, 42, 52);
pub const SUB: Color32 = Color32::from_rgb(115, 117, 134);
pub const ACC: Color32 = Color32::from_rgb(103, 85, 221);
pub const TINT: Color32 = Color32::from_rgb(237, 234, 255);
pub const BG: Color32 = Color32::from_rgb(250, 250, 252);
pub const LINE: Color32 = Color32::from_rgb(227, 227, 235);
pub const HOVER: Color32 = Color32::from_rgb(239, 239, 245);
pub const W: Color32 = Color32::WHITE;
pub fn color(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn bg(p: &Painter, r: Rect, c: Color32, rad: u8) {
    p.rect_filled(r, rad, c);
}
pub fn txt(p: &Painter, at: P, s: &str, size: f32, c: Color32, align: Align2) {
    p.text(at, align, s, FontId::proportional(size), c);
}
pub fn label(p: &Painter, x: f32, y: f32, s: &str, size: f32, c: Color32) {
    txt(p, pos2(x, y), s, size, c, Align2::LEFT_CENTER)
}
pub fn center(p: &Painter, r: Rect, s: &str, size: f32, c: Color32) {
    txt(p, r.center(), s, size, c, Align2::CENTER_CENTER)
}
pub fn init(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let fonts =
        std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
    for file in ["msyh.ttc", "simhei.ttf"] {
        if let Ok(bytes) = std::fs::read(fonts.join(file)) {
            defs.font_data.insert(
                "zh".into(),
                std::sync::Arc::new(FontData::from_owned(bytes)),
            );
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                defs.families.entry(family).or_default().push("zh".into())
            }
            break;
        }
    }
    ctx.set_fonts(defs);
    let mut v = Visuals::light();
    v.override_text_color = Some(INK);
    v.selection.bg_fill = Color32::from_rgb(218, 212, 255);
    v.selection.stroke.color = W;
    v.widgets.active.bg_fill = TINT;
    v.widgets.active.weak_bg_fill = TINT;
    v.widgets.inactive.weak_bg_fill = HOVER;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(230, 227, 250);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(191, 184, 238));
    v.widgets.active.bg_stroke = Stroke::new(1.4_f32, ACC);
    v.widgets.inactive.corner_radius = 8.into();
    v.widgets.hovered.corner_radius = 8.into();
    v.widgets.active.corner_radius = 8.into();
    v.widgets.open.corner_radius = 8.into();
    v.widgets.hovered.bg_fill = TINT;
    v.widgets.inactive.bg_fill = HOVER;
    v.window_corner_radius = 14.into();
    v.window_fill = W;
    v.extreme_bg_color = W;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.animation_time = 0.12;
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(16.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(14.));
        s.interaction.tooltip_delay = 0.36;
        s.spacing.button_padding = vec2(12., 6.);
        s.spacing.scroll = style::ScrollStyle::thin();
    });
}
pub struct Icons(HashMap<&'static str, Vec<Line>>);
impl Icons {
    pub fn new() -> Self {
        let mut a = HashMap::new();
        for (id, d) in [
            (
                "folder",
                "M3 18V6Q3 4 5 4H10L12 7H19Q21 7 21 10H7L4 19H19L22 10H20",
            ),
            (
                "save",
                "M5 3H16L21 8V19Q21 21 19 21H5Q3 21 3 19V5Q3 3 5 3Z M8 3V9H15V3 M8 21V14H16V21",
            ),
            (
                "saveas",
                "M13 3H4V20H10 M8 3V9H13 M12 19L19 12L22 15L15 22H12Z",
            ),
            (
                "export",
                "M12 16V3M7 8L12 3L17 8 M3 14V19Q3 21 5 21H19Q21 21 21 19V14",
            ),
            (
                "eye",
                "M2 12 Q12 -3 22 12 Q12 27 2 12Z M15 12 A3 3 0 1 0 9 12 A3 3 0 1 0 15 12",
            ),
            (
                "hide",
                "M2 10 Q12 24 22 10 M6 15L4 18 M12 17V21 M18 15L20 18",
            ),
            (
                "lock",
                "M5 10H19V21H5Z M8 10V7 A4 4 0 0 1 16 7V10 M12 14V17",
            ),
            ("unlock", "M5 10H19V21H5Z M8 10V7 A4 4 0 0 1 16 7 M12 14V17"),
            ("plus", "M12 5V19 M5 12H19"),
            ("minus", "M5 12H19"),
            (
                "split",
                "M4 21L6 14L16 4Q18 2 20 4Q22 6 20 8L10 18Z M14 6L18 10 M3 6H9 M6 3V9",
            ),
            (
                "nodes",
                "M2 19Q2 7 10 7 M14 7Q22 7 22 19 M10 5H14V9H10Z M5 7H10 M14 7H19 M2 5.5H5V8.5H2Z M19 5.5H22V8.5H19Z M1 18H4V21H1Z M20 18H23V21H20Z",
            ),
            (
                "pen",
                "M3 21L5 15L17 3Q18 2 20 4Q22 6 21 7L9 19Z M14 6L18 10 M5 15L9 19",
            ),
            (
                "erase",
                "M3 13L13 3Q14 2 15 3L21 9Q22 10 21 11L11 21H9L3 15Q2 14 3 13Z M8 8L16 16 M10 21H22",
            ),
            (
                "transform",
                "M3 3H8V8H3Z M16 3H21V8H16Z M3 16H8V21H3Z M16 16H21V21H16Z M8 5.5H16 M8 18.5H16 M5.5 8V16 M18.5 8V16",
            ),
            ("box", "M3 5H21V19H3Z"),
            ("oval", "M3 12C3 2 21 2 21 12C21 22 3 22 3 12Z"),
            ("line", "M4 20L20 4"),
            ("poly", "M2 18L8 6L15 15L22 4 M6 6H10 M15 13V17"),
            ("arrow", "M3 21L20 4 M8 5L20 4L19 16"),
            (
                "pencil",
                "M3 17L16 4Q18 2 20 4Q22 6 20 8L7 21H3Z M14 6L18 10 M3 17L7 21",
            ),
            (
                "marker",
                "M5 13L15 3L21 9L11 19Z M6 14L3 17L7 21L10 18 M2 22H14",
            ),
            (
                "mosaic",
                "M3 3H21V21H3Z M9 3V21 M15 3V21 M3 9H21 M3 15H21 M6 4V8 M12 10V14 M18 16V20 M18 4V8 M6 16V20",
            ),
            (
                "blur",
                "M12 2C10 6 5 10 5 15C5 24 19 24 19 15C19 10 14 6 12 2Z M9 14Q8 17 12 18",
            ),
            ("type", "M4 8V4H20V8 M12 4V20 M8 20H16"),
            (
                "number",
                "M12 2A10 10 0 1 0 12 22A10 10 0 1 0 12 2Z M9 10L12 7V17 M9 17H15",
            ),
            ("pick", "M5 3L21 13L14 14L10 21Z"),
            (
                "hand",
                "M6 12V7Q8 4 9 7V11V4Q11 1 12 4V11V3Q14 1 15 4V11V6Q17 4 18 7V15Q18 22 12 22Q7 22 3 13Q2 10 5 11L8 14",
            ),
            ("undo", "M9 5L3 11L9 17 M4 11H14Q21 11 21 19"),
            ("redo", "M15 5L21 11L15 17 M20 11H10Q3 11 3 19"),
            (
                "delete",
                "M3 6H21 M9 6V3H15V6 M6 6L7 21H17L18 6 M10 10V17 M14 10V17",
            ),
            ("copy", "M8 8H21V21H8Z M4 16H3V3H16V4"),
            ("fit", "M3 9V4H9M15 4H21V9 M21 15V20H15M9 20H3V15"),
            (
                "search",
                "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10 M15 15L21 21",
            ),
            ("up", "M6 15L12 9L18 15"),
            ("down", "M6 9L12 15L18 9"),
            ("right", "M9 6L15 12L9 18"),
            (
                "keyboard",
                "M4 5H20Q22 5 22 7V17Q22 19 20 19H4Q2 19 2 17V7Q2 5 4 5Z M5 9H7 M9 9H11 M13 9H15 M17 9H19 M5 12H7 M9 12H11 M13 12H15 M17 12H19 M7 15H17",
            ),
            ("cross", "M6 6L18 18 M6 18L18 6"),
            ("check", "M5 12L10 17L19 7"),
            (
                "solo",
                "M12 3V6 M12 18V21 M3 12H6 M18 12H21 M19 12A7 7 0 1 1 5 12A7 7 0 1 1 19 12",
            ),
            (
                "layers",
                "M12 3L22 8L12 13L2 8Z M2 12L12 17L22 12 M2 16L12 21L22 16",
            ),
            (
                "agent",
                "M4 7H20Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18V9Q3 7 4 7 M12 7V3H15 M8 12V15 M16 12V15",
            ),
            (
                "picture",
                "M3 4H21V20H3Z M3 17L9 11L14 16L17 13L21 17 M15 9L16 9",
            ),
        ] {
            a.insert(id, parse_d(d, 1., P::ZERO).unwrap());
        }
        Self(a)
    }
    pub fn draw(&self, p: &Painter, id: &str, m: P, size: f32, c: Color32) {
        if let Some(lines) = self.0.get(id) {
            for line in lines {
                p.add(Shape::line(
                    line.points
                        .iter()
                        .map(|q| m + (*q - pos2(12., 12.)) * (size / 24.))
                        .collect(),
                    Stroke::new((size * 0.083).max(1.3), c),
                ));
            }
        }
    }
    pub fn button(&self, ui: &mut Ui, r: Rect, icon: &str, tip: &str, on: bool) -> Response {
        let res = ui
            .interact(
                r,
                ui.id().with((icon, tip, r.left() as i32, r.top() as i32)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if on || res.hovered() {
            bg(ui.painter(), r, if on { TINT } else { HOVER }, 8)
        }
        self.draw(
            ui.painter(),
            icon,
            r.center(),
            r.height().min(34.) * 0.59,
            if on { ACC } else { INK },
        );
        res.on_hover_text(tip)
    }
}
