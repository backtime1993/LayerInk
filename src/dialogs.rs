//! Shared dialog surfaces. Keep text input native to egui for IME, selection and paste.
use crate::{editor::*, style::*};
use egui::*;
use std::collections::HashSet;

pub const MUTED: Color32 = Color32::from_rgb(103, 107, 127);
pub const DANGER: Color32 = Color32::from_rgb(197, 47, 69);
const EDGE: Color32 = Color32::from_rgb(213, 215, 227);
const SOFT: Color32 = Color32::from_rgb(246, 247, 251);

pub fn surface(pad: i8, radius: u8) -> Frame {
    Frame::new()
        .inner_margin(pad)
        .corner_radius(radius)
        .fill(W)
        .stroke(Stroke::new(1.0_f32, Color32::from_black_alpha(14)))
        .shadow(epaint::Shadow {
            offset: [0, 9],
            blur: 32,
            spread: 1,
            color: Color32::from_rgba_unmultiplied(23, 22, 53, 48),
        })
}
pub fn modal(key: &str, shade: crate::shade::Shade) -> Modal {
    Modal::new(Id::new(key))
        .frame(surface(26, 20))
        .backdrop_color(shade.backdrop())
}
pub fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
pub fn region(ui: &mut Ui, r: Rect) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    )
}
pub fn head(
    ui: &mut Ui,
    icons: &Icons,
    shade: &mut crate::shade::Shade,
    width: f32,
    icon: &str,
    title: &str,
) -> bool {
    ui.set_width(width);
    ui.spacing_mut().item_spacing = vec2(8., 0.);
    let bar = row(ui, 44.);
    let p = ui.painter();
    let tile = rect(bar.left(), bar.top(), 44., 44.);
    bg(p, tile, TINT, 13);
    icons.draw(p, icon, tile.center(), 24., ACC);
    label(p, bar.left() + 58., bar.center().y, title, 23., INK);
    shade.backdrop_button(ui, rect(bar.right() - 72., bar.top() + 5., 34., 34.));
    let close = icons.button(
        ui,
        rect(bar.right() - 32., bar.top() + 5., 34., 34.),
        "cross",
        "关闭   Esc",
        false,
    );
    ui.add_space(22.);
    close.clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Secondary,
    Quiet,
    Destructive,
}
pub fn action(ui: &mut Ui, id: &str, r: Rect, title: &str, tone: Tone, enabled: bool) -> Response {
    let res = ui.interact(
        r,
        Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover = res.hovered() && enabled;
    let down = res.is_pointer_button_down_on();
    let (fill, fg) = match tone {
        Tone::Primary if !enabled => (
            Color32::from_rgb(227, 224, 250),
            Color32::from_rgb(132, 123, 185),
        ),
        Tone::Primary => (
            if down {
                Color32::from_rgb(71, 54, 174)
            } else if hover {
                Color32::from_rgb(85, 67, 208)
            } else {
                ACC
            },
            W,
        ),
        Tone::Secondary => (
            if down {
                LINE
            } else if hover {
                HOVER
            } else {
                W
            },
            INK,
        ),
        Tone::Quiet => (
            if hover { TINT } else { SOFT },
            if hover { ACC } else { INK },
        ),
        Tone::Destructive => (
            if hover {
                Color32::from_rgb(255, 238, 241)
            } else {
                W
            },
            DANGER,
        ),
    };
    let p = ui.painter();
    bg(p, r, fill, 10);
    if tone == Tone::Secondary {
        p.rect_stroke(r, 10, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
    }
    if res.has_focus() {
        p.rect_stroke(
            r.expand(3.),
            13,
            Stroke::new(1.5_f32, ACC),
            StrokeKind::Outside,
        );
    }
    center(p, r, title, 16., fg);
    if enabled {
        res.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        res
    }
}

pub fn footer(ui: &mut Ui) -> Rect {
    ui.add_space(21.);
    let line = row(ui, 1.);
    bg(ui.painter(), line, LINE, 0);
    ui.add_space(19.);
    row(ui, 42.)
}
pub fn buttons(ui: &mut Ui, r: Rect, primary: &str, ready: bool) -> (bool, bool) {
    let w = if primary.chars().count() > 3 {
        128.
    } else {
        106.
    };
    let cancel = action(
        ui,
        "dialog-cancel",
        rect(r.right() - w - 104., r.top(), 92., r.height()),
        "取消",
        Tone::Secondary,
        true,
    );
    let ok = action(
        ui,
        "dialog-apply",
        rect(r.right() - w, r.top(), w, r.height()),
        primary,
        Tone::Primary,
        ready,
    );
    (ok.clicked() && ready, cancel.clicked())
}
pub fn caption(ui: &mut Ui, name: &str, hint: &str) {
    let r = row(ui, 23.);
    label(ui.painter(), r.left(), r.center().y, name, 16., INK);
    txt(
        ui.painter(),
        r.right_top() + vec2(0., 11.5),
        hint,
        14.,
        MUTED,
        Align2::RIGHT_CENTER,
    );
    ui.add_space(8.);
}
pub fn outline(ui: &Ui, r: Rect, focused: bool, invalid: bool) {
    let p = ui.painter();
    let col = if invalid {
        DANGER
    } else if focused {
        ACC
    } else if ui.rect_contains_pointer(r) {
        Color32::from_rgb(165, 163, 191)
    } else {
        EDGE
    };
    if focused {
        p.rect_stroke(
            r.expand(1.5),
            12,
            Stroke::new(
                2.7_f32,
                if invalid {
                    Color32::from_rgb(255, 235, 236)
                } else {
                    TINT
                },
            ),
            StrokeKind::Outside,
        );
    }
    p.rect_stroke(
        r,
        10,
        Stroke::new(if focused { 1.6_f32 } else { 1.0_f32 }, col),
        StrokeKind::Inside,
    );
}
fn field(
    ui: &mut Ui,
    r: Rect,
    id: Id,
    value: &mut String,
    hint: &str,
    first: bool,
    limit: usize,
) -> Response {
    let mut content = region(ui, r);
    let mut out = TextEdit::singleline(value)
        .frame(false)
        .margin(Margin::ZERO)
        .id(id)
        .hint_text(hint)
        .font(FontId::proportional(18.))
        .vertical_align(Align::Center)
        .desired_width(r.width())
        .min_size(r.size())
        .char_limit(limit)
        .show(&mut content);
    if first {
        out.response.request_focus();
        let all = text::CCursorRange::two(
            text::CCursor::new(0),
            text::CCursor::new(value.chars().count()),
        );
        out.state.cursor.set_char_range(Some(all));
        out.state.store(ui.ctx(), id);
    }
    out.response
}

fn groups(ui: &mut Ui, icons: &Icons, doc: &layerink::model::Doc, group: &mut String) {
    let r = row(ui, 48.);
    if doc.layers.is_empty() {
        let input = field(
            ui,
            r.shrink2(vec2(16., 0.)),
            Id::new("group-field"),
            group,
            "输入新分组",
            false,
            64,
        );
        outline(ui, r, input.has_focus(), group.trim().is_empty());
        return;
    }
    let btn = icons.button(
        ui,
        rect(r.right() - 43., r.top() + 5., 38., 38.),
        "down",
        "选择已有分组",
        false,
    );
    let id = Id::new("group-field");
    let input = field(
        ui,
        rect(r.left() + 42., r.top(), r.width() - 88., r.height()),
        id,
        group,
        "选择或输入新分组",
        false,
        64,
    );
    icons.draw(
        ui.painter(),
        "folder",
        r.left_center() + vec2(22., 0.),
        20.,
        MUTED,
    );
    let menu = Popup::from_toggle_button_response(&btn)
        .anchor(r)
        .gap(5.)
        .width(r.width())
        .frame(surface(7, 13))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    outline(
        ui,
        r,
        input.has_focus() || menu.is_open(),
        group.trim().is_empty(),
    );
    menu.show(|ui| {
        ui.set_width(r.width() - 16.);
        ui.spacing_mut().item_spacing = vec2(0., 1.);
        let mut seen = HashSet::new();
        ScrollArea::vertical()
            .id_salt("document-groups")
            .max_height(194.)
            .show(ui, |ui| {
                for item in &doc.layers {
                    if !seen.insert(&item.group) {
                        continue;
                    }
                    let row = row(ui, 38.);
                    let res = ui
                        .interact(row, Id::new(("choose-group", &item.group)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let on = group.trim() == item.group;
                    if on || res.hovered() || res.has_focus() {
                        bg(ui.painter(), row, if on { TINT } else { SOFT }, 8)
                    }
                    label(
                        &ui.painter()
                            .with_clip_rect(row.shrink2(vec2(10., 0.)).intersect(ui.clip_rect())),
                        row.left() + 12.,
                        row.center().y,
                        &item.group,
                        16.,
                        if on { ACC } else { INK },
                    );
                    if on {
                        icons.draw(
                            ui.painter(),
                            "check",
                            row.right_center() - vec2(18., 0.),
                            18.,
                            ACC,
                        )
                    }
                    if res.clicked() {
                        *group = item.group.clone();
                        ui.close();
                    }
                }
            });
    });
}

impl Editor {
    pub fn dialogs(&mut self, c: &Context) {
        if self.delivery.is_some() {
            self.delivery_dialog(c)
        } else if self.parts.is_some() {
            self.parts_dialog(c)
        } else if self.importing.is_some() || self.import_error.is_some() {
            self.import_dialog(c)
        } else if self.ann.text.is_some() {
            self.text_dialog(c)
        } else if self.help {
            self.shortcuts(c)
        } else if self.rename.is_some() {
            self.rename_dialog(c)
        } else if self.pending.is_some() {
            self.save_dialog(c)
        }
    }
    fn import_dialog(&mut self, c: &Context) {
        let error = self.import_error.as_deref();
        let waiting = error.is_none();
        let menu = Popup::is_any_open(c);
        if waiting
            && self
                .importing
                .as_ref()
                .is_some_and(|job| job.started.elapsed().as_millis() < 180)
        {
            if c.input(|i| i.key_pressed(Key::Escape)) {
                self.importing = None;
            }
            return;
        }
        let mut cancel = false;
        modal(
            if waiting { "psd-opening" } else { "psd-error" },
            self.shade,
        )
        .show(c, |ui| {
            cancel = head(
                ui,
                &self.icons,
                &mut self.shade,
                420.,
                "picture",
                if waiting {
                    "正在导入 PSD"
                } else {
                    "无法导入 PSD"
                },
            );
            if let Some(msg) = error {
                ui.label(RichText::new(msg).size(17.).color(INK));
            } else {
                ui.horizontal(|ui| {
                    ui.add(Spinner::new().size(20.).color(ACC));
                    ui.label(
                        RichText::new("正在读取合成画面，原文件保持不变。")
                            .size(16.)
                            .color(MUTED),
                    );
                });
            }
            let r = footer(ui);
            cancel |= action(
                ui,
                "import-close",
                rect(r.right() - 112., r.top(), 112., 42.),
                if waiting { "取消导入" } else { "知道了" },
                if waiting {
                    Tone::Secondary
                } else {
                    Tone::Primary
                },
                true,
            )
            .clicked();
        });
        if cancel
            || (!menu
                && c.input(|i| i.key_pressed(Key::Escape) || !waiting && i.key_pressed(Key::Enter)))
        {
            self.importing = None;
            self.import_error = None;
        }
    }
    fn rename_dialog(&mut self, c: &Context) {
        use crate::layer_ops::Rename;
        let Some((target, mut name, mut group, first)) = self.rename.take() else {
            return;
        };
        let folder = matches!(target, Rename::Folder(_));
        let id = match target {
            Rename::Folder(id) | Rename::Layer(id) => id,
        };
        let fresh = layerink::model::Layer::new(0, "", "", self.ink, self.pen);
        let layer = if id == 0 {
            &fresh
        } else if let Ok(l) = self.h.doc.get(id) {
            l
        } else {
            return;
        };
        let menu_open = Popup::is_any_open(c);
        let mut cancel = false;
        let mut apply = false;
        modal("rename", self.shade).show(c, |ui| {
            cancel = head(
                ui,
                &self.icons,
                &mut self.shade,
                426.,
                "layers",
                if folder {
                    "重命名文件夹"
                } else if id == 0 {
                    "新建部件"
                } else {
                    "编辑部件"
                },
            );
            caption(
                ui,
                if folder {
                    "文件夹名称"
                } else {
                    "部件名称"
                },
                &format!("{} / 64", name.chars().count()),
            );
            let r = row(ui, 48.);
            let dot = r.left_center() + vec2(22., 0.);
            if folder {
                self.icons.draw(ui.painter(), "folder", dot, 18., ACC);
            } else {
                ui.painter().circle(
                    dot,
                    7.5,
                    color(layer.color),
                    Stroke::new(1.0_f32, Color32::from_black_alpha(25)),
                );
            }
            let edit = field(
                ui,
                rect(r.left() + 41., r.top(), r.width() - 55., r.height()),
                Id::new(("part-name", id)),
                &mut name,
                if folder {
                    "输入文件夹名称"
                } else {
                    "输入部件名称"
                },
                first,
                64,
            );
            let duplicate = folder
                && name.trim() != group
                && self.h.doc.layers.iter().any(|l| l.group == name.trim());
            let invalid_name = name.trim().is_empty() || duplicate;
            if invalid_name && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                edit.request_focus();
            }
            outline(ui, r, edit.has_focus(), invalid_name);
            if !folder {
                ui.add_space(19.);
                caption(ui, "所属分组", "可直接输入新分组");
                groups(ui, &self.icons, &self.h.doc, &mut group);
            }
            let valid =
                !name.trim().is_empty() && !duplicate && (folder || !group.trim().is_empty());
            let r = footer(ui);
            let msg = if name.trim().is_empty() {
                if folder {
                    "请填写文件夹名称"
                } else {
                    "请填写部件名称"
                }
            } else if duplicate {
                "已存在同名文件夹"
            } else if folder {
                ""
            } else if group.trim().is_empty() {
                "请填写分组"
            } else if !self.h.doc.layers.iter().any(|l| l.group == group.trim()) {
                "将创建新分组"
            } else {
                ""
            };
            label(
                ui.painter(),
                r.left(),
                r.center().y,
                msg,
                14.,
                if valid { ACC } else { DANGER },
            );
            let (ok, back) = buttons(ui, r, if id == 0 { "创建" } else { "确定" }, valid);
            cancel |= back;
            apply = valid
                && (ok
                    || (!menu_open
                        && !first
                        && ui.input(|i| i.key_pressed(Key::Enter))
                        && !ui.ctx().memory(|m| m.has_focus(Id::new("dialog-cancel")))));
        });
        if cancel || (!menu_open && c.input(|i| i.key_pressed(Key::Escape))) {
            return;
        }
        if !apply {
            self.rename = Some((target, name, group, false));
            return;
        }
        if folder {
            self.rename_folder(id, name.trim());
            return;
        }
        if id == 0 {
            let old = self.h.doc.clone();
            self.h
                .doc
                .add(group.trim(), name.trim(), self.ink, self.pen);
            self.parts_changed(old);
            return;
        }
        if name.trim() == layer.name && group.trim() == layer.group {
            return;
        }
        let prev = self.h.doc.clone();
        if let Some(i) = self.h.doc.index(id) {
            let mut l = self.h.doc.layers.remove(i);
            l.name = name.trim().into();
            let pos = if group.trim() != l.group {
                l.group = group.trim().into();
                self.h
                    .doc
                    .layers
                    .iter()
                    .position(|a| a.group == l.group)
                    .unwrap_or(0)
            } else {
                i
            };
            self.h.doc.layers.insert(pos, l);
            self.changed(prev);
            self.filter.clear();
            self.select(id)
        }
    }
    fn save_dialog(&mut self, c: &Context) {
        let quit = matches!(self.pending, Some(Pending::Quit));
        let mut choice = None;
        let res = modal("dirty", self.shade).show(c, |ui| {
            if head(
                ui,
                &self.icons,
                &mut self.shade,
                444.,
                "save",
                "保存当前改动？",
            ) {
                choice = Some(0)
            }
            let file = self
                .path
                .as_ref()
                .unwrap_or(&self.source)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let file_row = row(ui, 50.);
            bg(ui.painter(), file_row, SOFT, 10);
            self.icons.draw(
                ui.painter(),
                "picture",
                file_row.left_center() + vec2(23., 0.),
                21.,
                SUB,
            );
            let mut clip = file_row.shrink2(vec2(12., 0.));
            clip.min.x += 30.;
            label(
                &ui.painter().with_clip_rect(clip),
                clip.left(),
                clip.center().y,
                &file,
                17.,
                INK,
            );
            ui.add_space(13.);
            let info = row(ui, 24.);
            label(
                ui.painter(),
                info.left(),
                info.center().y,
                if quit {
                    "退出前请保存，未保存的改动会丢失。"
                } else {
                    "打开其他工程前请保存，未保存的改动会丢失。"
                },
                16.,
                MUTED,
            );
            let r = footer(ui);
            if action(
                ui,
                "discard",
                rect(r.left(), r.top(), 86., 42.),
                "不保存",
                Tone::Destructive,
                true,
            )
            .clicked()
            {
                choice = Some(2)
            }
            let (ok, cancel) = buttons(
                ui,
                r,
                if quit {
                    "保存并退出"
                } else {
                    "保存并打开"
                },
                true,
            );
            if ok {
                choice = Some(1)
            }
            if cancel {
                choice = Some(0)
            }
        });
        if res.should_close() {
            choice = Some(0)
        }
        if let Some(n) = choice
            && let Some(p) = self.pending.take()
            && (n == 2 || n == 1 && self.save_ui(false))
        {
            self.execute(p, c)
        }
    }
    fn shortcuts(&mut self, c: &Context) {
        let tab_id = Id::new("help-category");
        let mut tab = c.data_mut(|d| d.get_temp::<usize>(tab_id).unwrap_or_default());
        let mut close = false;
        let res = modal("shortcuts", self.shade).show(c, |ui| {
            close = head(ui, &self.icons, &mut self.shade, 558., "keyboard", "快捷键");
            let tabs = row(ui, 44.);
            bg(ui.painter(), tabs, HOVER, 12);
            let w = (tabs.width() - 8.) / 3.;
            for (idx, title) in ["绘制与标注", "图层与聚焦", "变换与文件"]
                .iter()
                .enumerate()
            {
                let b = rect(tabs.left() + 4. + w * idx as f32, tabs.top() + 4., w, 36.);
                let item = ui
                    .interact(b, Id::new(("help-tab", idx)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if item.clicked() {
                    tab = idx
                }
                if idx == tab {
                    bg(ui.painter(), b, W, 9)
                }
                center(
                    ui.painter(),
                    b,
                    title,
                    16.,
                    if idx == tab || item.hovered() {
                        ACC
                    } else {
                        MUTED
                    },
                );
            }
            let items = &SHORTCUTS[tab];
            ui.add_space(14.);
            let height = (c.screen_rect().height() - 245.).clamp(175., 360.);
            ScrollArea::vertical()
                .id_salt(("help", tab))
                .auto_shrink([false, false])
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    for (j, &(name, keys)) in items.iter().enumerate() {
                        let r = row(ui, 44.);
                        label(ui.painter(), r.left() + 5., r.center().y, name, 16., INK);
                        let mut x = r.right() - 8.;
                        for k in keys.split('|').rev() {
                            let w = (ui
                                .painter()
                                .layout_no_wrap(k.into(), FontId::proportional(14.), INK)
                                .size()
                                .x
                                + 20.)
                                .max(30.);
                            let b = rect(x - w, r.top() + 8., w, 28.);
                            ui.painter().rect(
                                b,
                                7,
                                SOFT,
                                Stroke::new(1.0_f32, LINE),
                                StrokeKind::Inside,
                            );
                            center(ui.painter(), b, k, 14., INK);
                            x -= w + 6.;
                        }
                        if j + 1 < items.len() {
                            bg(
                                ui.painter(),
                                rect(r.left() + 4., r.bottom() - 1., r.width() - 10., 1.),
                                SOFT,
                                0,
                            )
                        }
                    }
                });
            ui.add_space(12.);
            let hint = row(ui, 23.);
            label(
                ui.painter(),
                hint.left() + 4.,
                hint.center().y,
                "可拖入 SVG、PNG、JPEG、WebP 或 PSD。PSD 按单张底图导入。",
                14.,
                MUTED,
            );
        });
        c.data_mut(|d| d.insert_temp(tab_id, tab));
        if close || res.should_close() {
            self.help = false
        }
    }
}
const SHORTCUTS: [&[(&str, &str)]; 3] = [
    &[
        ("新分件，接近起点松手闭合", "N"),
        ("修线、橡皮", "B|E"),
        ("矩形、椭圆、直线、箭头", "R|O|L|A"),
        ("铅笔、马克笔、文字", "P|M|T"),
        ("切换成对工具", "Tab"),
        ("约束形状或角度", "Shift"),
        ("完成折线，退格可撤回上一点", "Enter|双击"),
        ("调整笔宽或橡皮直径", "[|]"),
    ],
    &[
        ("选择图层、临时点选", "V|Alt + 单击"),
        ("切换重叠线", "Shift + 单击"),
        ("节点编辑，双击线段加点", "双击|D"),
        ("放大部件、查看全图", "Enter|F"),
        ("开关聚焦、解除聚焦", "G|Esc"),
        ("独显当前层", "S"),
        ("图层树多选、连续选择", "Ctrl + 单击|Shift + 单击"),
        ("重命名图层或文件夹", "双击名称"),
        ("图层排序、移入文件夹", "拖动|上下按钮"),
        ("编辑部件、删除当前图层", "F2|Delete"),
        ("新增图层、复制图层", "Ctrl + N|Ctrl + J"),
        ("选层时隐藏或显示彩线", "Tab"),
    ],
    &[
        ("自由变换，角外拖动旋转", "Ctrl + T"),
        ("确定变换、取消变换", "Enter|Esc"),
        ("单侧调柄、删节点、退出编辑", "Alt|Delete|Esc"),
        ("撤销、重做，变换时逐步调整", "Ctrl + Z|Ctrl + Y"),
        ("平移画布、恢复原始大小", "空格拖动|1"),
        ("打开工程、保存工程", "Ctrl + O|Ctrl + S"),
        ("另存为", "Ctrl + Shift + S"),
        ("导出图片或拆分说明", "Ctrl + E"),
    ],
];
