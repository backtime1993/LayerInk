use super::*;

pub(super) fn request(ui: &mut Ui, main: &Layer, off: bool) -> &'static str {
    let name = format!("{}   /   {}", main.group, main.name);
    ui.label(RichText::new(name).size(17.).color(ACC));
    ui.add_space(14.);
    let help = "将请求粘贴给已接入的 AI 助手。助手查看底图和所选轮廓后，会把子部件彩线发回这里。你确认后才会替换原层。";
    ui.label(RichText::new(help).size(16.).color(INK));
    ui.add_space(14.);
    let note = if off {
        "开启 Agent 后，本机程序可读取、编辑和保存当前工程。层绘不会自动上传图片。"
    } else {
        "本机会话已开启。复制请求不会自动上传图片。"
    };
    ui.label(RichText::new(note).size(14.).color(MUTED));
    if off {
        "开启并复制"
    } else {
        "复制请求"
    }
}

use crate::ui::tree;
use std::collections::HashSet;

/// The dialog owns its navigation. Filtering and folding must not mutate
/// the user's view or the working document while reviewing a suggestion.
pub(super) struct Browser {
    hidden: HashSet<String>,
    filter: String,
    reveal: bool,
}

impl Browser {
    pub fn new(editor: &Editor, main: u64, selected: &[u64]) -> Self {
        let mut hidden = editor.hidden.clone();
        for id in std::iter::once(&main).chain(selected) {
            if let Ok(l) = editor.h.doc.get(*id) {
                hidden.remove(&l.group);
            }
        }
        Self {
            hidden,
            filter: String::new(),
            reveal: true,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        icons: &Icons,
        main: &Layer,
        layers: &[Layer],
        mode: tree::Mode<'_>,
    ) -> Option<u64> {
        let merging = matches!(mode, tree::Mode::Merge(_));
        let header = row(ui, 36.);
        let tile = rect(
            header.left(),
            header.top(),
            header.width() - 40.,
            header.height(),
        );
        bg(ui.painter(), tile, TINT, 8);
        let m = tile.center().y;
        bg(
            ui.painter(),
            rect(tile.left() + 10., m - 8., 18., 16.),
            color(main.color),
            4,
        );
        let clip = rect(
            tile.left() + 37.,
            tile.top(),
            tile.width() - 86.,
            tile.height(),
        );
        label(&ui.painter_at(clip), clip.left(), m, &main.name, 15., INK);
        txt(
            ui.painter(),
            pos2(tile.right() - 10., m),
            if merging { "主层" } else { "原层" },
            13.,
            ACC,
            Align2::RIGHT_CENTER,
        );
        ui.interact(tile, ui.id().with("source-layer"), Sense::hover())
            .on_hover_text(format!("{} / {}", main.group, main.name));
        if icons
            .button(
                ui,
                rect(header.right() - 33., header.top() + 2., 32., 32.),
                "layers",
                "全部折叠或展开",
                false,
            )
            .clicked()
        {
            tree::toggle_all(&mut self.hidden, layers);
            self.reveal = true;
        }
        ui.add_space(7.);
        let note = if merging {
            "保留主层的名称、颜色和层序"
        } else {
            "新增部件将替换原层，保留原分组"
        };
        ui.label(RichText::new(note).size(14.).color(MUTED));
        ui.add_space(10.);
        let search = row(ui, 33.);
        if tree::search(ui, icons, search, &mut self.filter) {
            self.reveal = true;
        }
        ui.add_space(8.);
        let view = ui.available_rect_before_wrap();
        let active = match mode {
            tree::Mode::Review(children) => children[0].id,
            _ => main.id,
        };
        let list = tree::Tree {
            icons,
            layers,
            hidden: &self.hidden,
            query: &self.filter,
            active,
            mode,
            reveal: std::mem::take(&mut self.reveal),
        };
        match list.show(ui, view).action {
            Some(tree::Action::Fold(i)) => tree::toggle(&mut self.hidden, &layers[i].group),
            Some(tree::Action::Toggle(id)) => return Some(id),
            _ => {}
        }
        None
    }
}

#[derive(Default)]
pub(super) struct View {
    before: bool,
    zoom: f32,
    pan: Vec2,
    bounds: Option<Rect>,
}
impl View {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        img: Option<&TextureHandle>,
        all: Rect,
        stage: &Stage,
        main: &Layer,
    ) -> bool {
        let (before, after, merging) = match stage {
            Stage::Merge {
                original, result, ..
            } => (
                original.as_slice(),
                result.as_ref().map(|p| p.to.as_slice()).unwrap_or_default(),
                true,
            ),
            Stage::Review(plan, _) => (std::slice::from_ref(main), plan.to.as_slice(), false),
            Stage::Request => unreachable!(),
        };
        let left = rect(r.left(), r.top(), 96., 34.);
        let right = left.translate(vec2(101., 0.));
        let compare = !after.is_empty();
        let first = self.before || !compare;
        if action(
            ui,
            "contour-before",
            left,
            "原轮廓",
            if first {
                Tone::Primary
            } else {
                Tone::Secondary
            },
            true,
        )
        .clicked()
        {
            self.before = true;
        }
        if action(
            ui,
            "contour-after",
            right,
            if merging { "合并后" } else { "拆细后" },
            if !first {
                Tone::Primary
            } else {
                Tone::Secondary
            },
            compare,
        )
        .clicked()
            && compare
        {
            self.before = false;
        }
        label(
            ui.painter(),
            r.right() - 214.,
            left.center().y,
            "滚轮缩放   拖动平移   双击复位",
            14.,
            MUTED,
        );
        let b = rect(r.left(), r.top() + 45., r.width(), r.height() - 45.);
        let res = ui
            .interact(b, Id::new("contour-canvas"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        // The caller resets the view whenever the candidate selection changes.
        let bounds = *self.bounds.get_or_insert_with(|| {
            before
                .iter()
                .chain(after)
                .fold(Rect::NOTHING, |acc, l| acc.union(l.bounds()))
        });
        let base = ((b.width() - 64.) / bounds.width().max(1.))
            .min((b.height() - 64.) / bounds.height().max(1.));
        if self.zoom == 0. {
            self.zoom = 1.;
        }
        if res.hovered()
            && let Some(p) = res.hover_pos()
        {
            let delta = ui.input(|s| s.smooth_scroll_delta.y);
            let new = (self.zoom * (delta * 0.005).exp()).clamp(0.5, 18.);
            self.pan += (p - b.center() - self.pan) * (1. - new / self.zoom);
            self.zoom = new;
        }
        if res.dragged() {
            self.pan += res.drag_delta();
        }
        if res.double_clicked() {
            self.pan = Vec2::ZERO;
            self.zoom = 1.;
        }
        let k = base * self.zoom;
        let screen = |q: P| b.center() + self.pan + (q - bounds.center()) * k;
        let p = ui.painter_at(b);
        bg(&p, b, HOVER, 8);
        if let Some(tex) = img {
            p.image(
                tex.id(),
                Rect::from_min_max(screen(all.min), screen(all.max)),
                Rect::from_min_max(P::ZERO, pos2(1., 1.)),
                W,
            );
        }
        let draw = |l: &Layer| {
            for s in l.lines.iter() {
                let points: Vec<_> = s.points.iter().copied().map(screen).collect();
                p.add(Shape::line(
                    points.clone(),
                    Stroke::new(4.0_f32, Color32::from_black_alpha(135)),
                ));
                p.add(Shape::line(points, Stroke::new(2.2_f32, color(l.color))));
            }
        };
        if self.before || !compare {
            for l in before {
                draw(l);
            }
        } else {
            for l in after {
                draw(l);
            }
        }
        p.rect_stroke(b, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        compare
    }
}
