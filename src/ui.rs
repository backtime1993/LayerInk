use crate::{editor::*, style::*};
use egui::*;
use layerink::{agent::Mail, model::*};
fn click(ui: &Ui, r: Rect, id: impl std::hash::Hash) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
fn divider(p: &Painter, x: f32, y: f32, h: f32) {
    bg(p, rect(x, y, 1., h), LINE, 0)
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.into()
    }
}
impl Editor {
    pub fn dialog(&self) -> bool {
        self.rename.is_some() || self.pending.is_some() || self.help
    }
    pub fn switch(&mut self, mode: Tool) {
        if mode == Tool::Pen || mode == Tool::Pick || mode == Tool::Pan {
            if let Some(l) = self.h.doc.selected() {
                self.ink = l.color;
                self.pen = l.width
            }
        }
        self.mode = mode;
    }
    fn header(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let x = area.right();
        bg(&p, area, BG, 0);
        bg(&p, rect(0., area.bottom() - 1., x, 1.), LINE, 0);
        p.image(
            self.logo.id(),
            rect(17., 13., 31., 31.),
            rect(0., 0., 1., 1.),
            W,
        );
        label(&p, 57., 28., "层绘", 19., INK);
        divider(&p, 115., 16., 24.);
        let name = self
            .source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let mut title = short(&name, ((x - 660.) / 15.).clamp(8., 35.) as usize);
        if self.h.dirty() {
            title += "  •"
        }
        label(&p, 134., 28., &title, 15., INK);
        let ic = |i: f32| rect(x - 465. + 38. * i, 11., 34., 34.);
        let help = rect(x - 509., 13., 30., 30.);
        let hint = click(ui, help, "help").on_hover_text("操作说明  F1");
        if hint.hovered() {
            bg(&p, help, HOVER, 8)
        }
        p.circle_stroke(help.center(), 9., Stroke::new(1.3_f32, SUB));
        center(&p, help, "?", 14., SUB);
        if hint.clicked() {
            self.help = true
        }
        let mut trigger = None;
        for (i, (key, tip)) in [
            ("undo", "撤销  Ctrl+Z"),
            ("redo", "重做  Ctrl+Y"),
            ("folder", "打开工程或导入原画  Ctrl+O"),
            ("save", "保存  Ctrl+S"),
            ("saveas", "另存为  Ctrl+Shift+S"),
        ]
        .into_iter()
        .enumerate()
        {
            if self
                .icons
                .button(
                    ui,
                    ic(i as f32 + if i >= 2 { 0.5 } else { 0. }),
                    key,
                    tip,
                    false,
                )
                .clicked()
            {
                trigger = Some(i)
            }
        }
        divider(&p, x - 382., 17., 22.);
        match trigger {
            Some(0) => self.undo(false),
            Some(1) => self.undo(true),
            Some(2) => self.open_dialog(&ctx),
            Some(3) => {
                self.save_ui(false);
            }
            Some(4) => {
                self.save_ui(true);
            }
            _ => {}
        }
        let a = rect(x - 235., 12., 103., 32.);
        let res = click(ui, a, "agent-active")
            .on_hover_text("允许本机程序读取、编辑和保存当前工程。切换工程时关闭");
        bg(&p, a, if res.hovered() { TINT } else { HOVER }, 16);
        self.icons
            .draw(&p, "agent", pos2(a.left() + 19., 28.), 17., INK);
        label(&p, a.left() + 33., 28., "Agent", 13., INK);
        p.circle_filled(
            pos2(a.right() - 16., 28.),
            4.,
            if self.mail.is_some() {
                Color32::from_rgb(31, 176, 127)
            } else {
                SUB
            },
        );
        if res.clicked() {
            if self.mail.is_some() {
                self.mail = None;
                self.note("本机 Agent 编辑已关闭")
            } else {
                self.mail = Mail::open(ctx.clone()).ok();
                self.published = 0;
                if self.mail.is_some() {
                    self.note("已开启本机 Agent 编辑")
                } else {
                    self.note("无法建立本机会话")
                }
            }
        }
        let r = rect(x - 116., 10., 98., 36.);
        let res = click(ui, r, "png").on_hover_text("导出原尺寸可见图层  Ctrl+E");
        bg(
            &p,
            r,
            if res.hovered() {
                Color32::from_rgb(86, 68, 209)
            } else {
                ACC
            },
            10,
        );
        self.icons.draw(&p, "export", pos2(x - 91., 28.), 18., W);
        label(
            &p,
            x - 75.,
            28.,
            if self.export_rx.is_some() {
                "导出中"
            } else {
                "导出"
            },
            14.,
            W,
        );
        if res.clicked() {
            self.export_ui(&ctx)
        }
    }
    fn shade_button(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let p = ui.painter().clone();
        let r = rect(x, y - 15., 114., 30.);
        let b = click(ui, r, "shade").on_hover_text(format!(
            "G  切换其他区域的 {}% 灰色遮罩",
            crate::selection::SHADE_PERCENT
        ));
        let on = self.focused_id().is_some();
        let shade_label = format!("聚焦  {}%", crate::selection::SHADE_PERCENT);
        let col = if on { ACC } else { SUB };
        bg(
            &p,
            r,
            if b.hovered() {
                Color32::from_rgb(228, 224, 255)
            } else if on {
                TINT
            } else {
                HOVER
            },
            9,
        );
        self.icons.draw(&p, "solo", pos2(x + 18., y), 16., col);
        label(
            &p,
            x + 33.,
            y,
            if on { &shade_label } else { "开启聚焦" },
            13.,
            col,
        );
        if b.clicked() {
            self.toggle_shade()
        }
    }
    fn shelf(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let y = r.center().y;
        bg(&p, r, W, 0);
        bg(&p, rect(r.left(), r.bottom() - 1., r.width(), 1.), LINE, 0);
        for (i, (id, tip, t)) in [
            (
                "pick",
                "选择彩线  V    Alt 临时点选    Shift 轮换重叠线",
                Tool::Pick,
            ),
            (
                "split",
                "新分件  N    每笔一层，出现圆环时松手闭合",
                Tool::New,
            ),
            (
                "pen",
                "修线  B    在当前层续画，靠近另一端松手闭合",
                Tool::Pen,
            ),
            ("erase", "橡皮  E    仅擦除当前层", Tool::Erase),
            ("hand", "移动画布  H    按住空格临时平移", Tool::Pan),
        ]
        .into_iter()
        .enumerate()
        {
            if self
                .icons
                .button(
                    ui,
                    rect(12. + 38. * i as f32, y - 17., 34., 34.),
                    id,
                    tip,
                    t == self.mode,
                )
                .clicked()
            {
                self.switch(t)
            }
        }
        if self
            .icons
            .button(
                ui,
                rect(202., y - 17., 32., 34.),
                "transform",
                "自由变换   Ctrl+T    移动、缩放、旋转当前图层",
                false,
            )
            .clicked()
        {
            self.start_transform();
            ui.ctx().request_repaint()
        }
        divider(&p, 238., y - 11., 22.);
        label(
            &p,
            243.,
            y,
            match self.mode {
                Tool::Pick => "选层",
                Tool::New => "新分件",
                Tool::Pen => "修线",
                Tool::Erase => "橡皮",
                Tool::Pan => "平移",
            },
            14.,
            INK,
        );
        let erase = self.mode == Tool::Erase;
        if self.mode == Tool::Pick {
            if let Some(id) = self.picked()
                && let Ok(l) = self.h.doc.get(id)
            {
                let x = r.right() - 210.;
                p.circle(
                    pos2(292., y),
                    5.5,
                    color(l.color),
                    Stroke::new(1.0_f32, Color32::from_black_alpha(28)),
                );
                let name = if r.width() > 920. {
                    format!("{}    /    {}", l.group, l.name)
                } else {
                    l.name.clone()
                };
                label(
                    &p,
                    307.,
                    y,
                    &short(&name, ((x - 321.) / 14.) as usize),
                    14.,
                    INK,
                );
                self.shade_button(ui, x, y);
                if self
                    .icons
                    .button(
                        ui,
                        rect(x + 121., y - 16., 32., 32.),
                        "fit",
                        "放大到当前部件   F 回到全图",
                        false,
                    )
                    .clicked()
                {
                    self.focus(id)
                }
                if self
                    .icons
                    .button(
                        ui,
                        rect(x + 159., y - 16., 32., 32.),
                        "cross",
                        "取消聚焦   Esc",
                        false,
                    )
                    .clicked()
                {
                    self.unpin()
                }
            } else {
                label(&p, 285., y, "单击彩线定位图层", 14., SUB);
                txt(
                    &p,
                    pos2(r.right() - 20., y),
                    "Shift + 单击   切换重叠线",
                    13.,
                    SUB,
                    Align2::RIGHT_CENTER,
                );
            }
            return;
        }
        if r.width() > 945. && self.picked().is_some() {
            self.shade_button(ui, r.right() - 134., y);
        } else if r.width() > 1010. {
            txt(
                &p,
                pos2(r.right() - 20., y),
                match self.mode {
                    Tool::New => "每笔一层，靠近起点闭合",
                    Tool::Pen => "在选中图层上修线",
                    Tool::Erase => "只擦除选中图层",
                    Tool::Pick => "点击彩线选择图层",
                    Tool::Pan => "拖动画布平移",
                },
                13.,
                SUB,
                Align2::RIGHT_CENTER,
            );
        }
        let mut width = if erase { self.rubber } else { self.pen };
        let res = ui.put(
            rect(286., y - 15., 100., 30.),
            Slider::new(&mut width, if erase { 1.0..=350. } else { 0.3..=48. })
                .logarithmic(true)
                .show_value(false),
        );
        if res.changed() {
            if erase {
                self.rubber = width
            } else if self.mode == Tool::New {
                self.pen = width
            } else if self.h.doc.selected().is_some_and(|l| !l.locked) {
                if self.width_start.is_none() {
                    self.width_start = Some(self.h.doc.clone())
                }
                self.pen = width;
                let id = self.h.doc.active;
                self.h.doc.edit(id).unwrap().width = width;
            }
        }
        if !ui.input(|i| i.pointer.primary_down())
            && let Some(prev) = self.width_start.take()
        {
            self.changed(prev)
        }
        label(&p, 399., y, &format!("{:.1} px", width), 13., SUB);
        divider(&p, 464., y - 11., 22.);
        let step = ((r.width() - 532.) / 10.).clamp(13., 27.);
        for (i, c) in PAL.iter().enumerate() {
            let point = pos2(486. + step * i as f32, y);
            let rad = (step * 0.33).min(8.5);
            let b = click(
                ui,
                Rect::from_center_size(point, vec2(step, 30.)),
                ("color", i),
            );
            p.circle(
                point,
                rad,
                color(*c),
                Stroke::new(1.0_f32, Color32::from_black_alpha(20)),
            );
            if self.ink == *c || b.hovered() {
                p.circle_stroke(
                    point,
                    rad + 2.6,
                    Stroke::new(1.5_f32, if self.ink == *c { ACC } else { SUB }),
                );
            }
            if b.on_hover_text(hex(*c)).clicked() {
                self.change_color(*c)
            }
        }
        let c = color(self.ink).to_srgba_unmultiplied();
        let mut rgb = [c[0], c[1], c[2]];
        let last = 486. + step * 9.;
        if r.width() > last + 58. {
            ui.scope_builder(
                UiBuilder::new().max_rect(rect(last + 18., y - 10., 30., 20.)),
                |ui| {
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        self.change_color(
                            (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32,
                        )
                    }
                },
            );
        }
    }
    fn change_color(&mut self, c: u32) {
        if self.mode != Tool::New {
            let mut d = self.h.doc.clone();
            if let Ok(l) = d.edit(d.active) {
                if l.locked {
                    self.note("图层已锁定");
                    return;
                }
                if l.color != c {
                    l.color = c;
                    let prev = std::mem::replace(&mut self.h.doc, d);
                    self.changed(prev)
                }
            }
        }
        self.ink = c;
    }
    fn layer_list(&mut self, ui: &mut Ui, r: Rect) {
        let x = r.left();
        let y = r.top();
        let w = r.width();
        let right = r.right();
        let p = ui.painter().clone();
        bg(&p, r, BG, 0);
        divider(&p, x, y, r.height());
        label(&p, x + 18., y + 27., "图层", 17., INK);
        let count = self.h.doc.layers.len();
        let pill = rect(x + 62., y + 16., 44., 22.);
        bg(&p, pill, HOVER, 8);
        center(&p, pill, &count.to_string(), 13., SUB);
        let mut cmd = 0;
        for (i, (ico, tip)) in [
            ("layers", "全部折叠或展开"),
            ("eye", "全部显示或隐藏"),
            ("plus", "新建图层  Ctrl+Shift+N"),
        ]
        .into_iter()
        .enumerate()
        {
            if self
                .icons
                .button(
                    ui,
                    rect(right - 119. + i as f32 * 36., y + 10., 32., 32.),
                    ico,
                    tip,
                    false,
                )
                .clicked()
            {
                cmd = i + 1
            }
        }
        match cmd {
            1 => {
                if self.hidden.is_empty() {
                    self.hidden = self.h.doc.layers.iter().map(|l| l.group.clone()).collect()
                } else {
                    self.hidden.clear()
                }
            }
            2 => {
                let old = self.h.doc.clone();
                let on = !old.layers.iter().all(|l| l.visible);
                for l in &mut self.h.doc.layers {
                    l.visible = on
                }
                self.solo = None;
                self.show_lines = true;
                self.changed(old)
            }
            3 => self.add(false),
            _ => {}
        }
        let sr = rect(x + 14., y + 53., w - 28., 33.);
        bg(&p, sr, HOVER, 9);
        self.icons
            .draw(&p, "search", pos2(x + 31., y + 69.), 17., SUB);
        ui.put(
            rect(x + 47., y + 59., w - 93., 23.),
            TextEdit::singleline(&mut self.filter)
                .hint_text("搜索部件或分组")
                .frame(false)
                .font(FontId::proportional(14.)),
        );
        if !self.filter.is_empty()
            && self
                .icons
                .button(
                    ui,
                    rect(right - 42., y + 56., 27., 27.),
                    "cross",
                    "清除搜索",
                    false,
                )
                .clicked()
        {
            self.filter.clear()
        }
        let view = rect(x + 7., y + 97., w - 14., r.height() - 194.);
        let f = self.filter.trim().to_lowercase();
        let mut rows = vec![];
        let mut start = 0;
        let ls = &self.h.doc.layers;
        while start < ls.len() {
            let g = &ls[start].group;
            let end = (start + 1..ls.len())
                .find(|&k| ls[k].group != *g)
                .unwrap_or(ls.len());
            let items: Vec<usize> = (start..end)
                .filter(|&i| {
                    f.is_empty()
                        || g.to_lowercase().contains(&f)
                        || ls[i].name.to_lowercase().contains(&f)
                })
                .collect();
            if !items.is_empty() {
                rows.push((start, Some(end)));
                if !self.hidden.contains(g) || !f.is_empty() {
                    rows.extend(items.into_iter().map(|i| (i, None)))
                }
            }
            start = end;
        }
        if rows.is_empty() {
            center(
                &p,
                view,
                if count == 0 {
                    "点 + 新建分件图层"
                } else {
                    "未找到部件"
                },
                14.,
                SUB,
            )
        }
        let mut action = None;
        let active = self.h.doc.active;
        let scroll_y = self
            .reveal
            .then(|| {
                rows.iter()
                    .position(|(i, e)| e.is_none() && ls[*i].id == active)
            })
            .flatten()
            .map(|n| (n as f32 * 35. - view.height() * 0.4).max(0.));
        self.reveal = false;
        self.selection.row = None;
        ui.scope_builder(UiBuilder::new().max_rect(view), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut scroll = ScrollArea::vertical()
                .id_salt("layers")
                .auto_shrink([false, false]);
            if let Some(offset) = scroll_y {
                scroll = scroll.vertical_scroll_offset(offset)
            }
            scroll.show_rows(ui, 35., rows.len(), |ui, range| {
                for k in range {
                    let (i, end) = rows[k];
                    let l = &ls[i];
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
                    let m = row.center().y;
                    let a = row.left();
                    let b = row.right() - 3.;
                    let selected = end.is_none() && l.id == active;
                    let row_box = rect(a + 1., row.top() + 1., b - a - 2., 33.);
                    let pal = ui.painter();
                    if selected {
                        if view.contains(row_box.center()) {
                            self.selection.row = Some(row_box);
                        }
                        bg(pal, row_box, TINT, 7);
                        if self.selection.pinned == Some(l.id) {
                            bg(pal, rect(row_box.left() + 1., m - 9., 3., 18.), ACC, 2);
                            pal.rect_stroke(
                                row_box,
                                7,
                                Stroke::new(1.0_f32, Color32::from_rgb(207, 199, 253)),
                                StrokeKind::Inside,
                            );
                        }
                    } else if ui.rect_contains_pointer(row_box) {
                        bg(pal, row_box, HOVER, 7)
                    }
                    let vis = end.map_or(l.visible, |e| ls[i..e].iter().any(|x| x.visible));
                    let eye = click(ui, rect(a + 2., m - 15., 31., 30.), ("eye", k))
                        .on_hover_text("显示 / 隐藏   Alt 点击独显");
                    self.icons.draw(
                        pal,
                        if vis { "eye" } else { "hide" },
                        pos2(a + 17., m),
                        17.,
                        if eye.hovered() || selected {
                            ACC
                        } else if vis {
                            SUB
                        } else {
                            Color32::from_gray(177)
                        },
                    );
                    if eye.clicked() {
                        action = Some((
                            i,
                            end,
                            if ui.input(|i| i.modifiers.alt) && end.is_none() {
                                6
                            } else {
                                1
                            },
                        ))
                    }
                    if let Some(e) = end {
                        let res = click(ui, rect(a + 34., m - 16., b - a - 35., 32.), ("group", i));
                        self.icons.draw(
                            pal,
                            if self.hidden.contains(&l.group) && f.is_empty() {
                                "right"
                            } else {
                                "down"
                            },
                            pos2(a + 45., m),
                            15.,
                            SUB,
                        );
                        label(
                            pal,
                            a + 61.,
                            m,
                            &short(&l.group, ((w - 125.) / 14.) as usize),
                            14.,
                            if ls[i..e].iter().any(|l| l.id == active) {
                                ACC
                            } else {
                                INK
                            },
                        );
                        txt(
                            pal,
                            pos2(b - 13., m),
                            &(e - i).to_string(),
                            12.,
                            SUB,
                            Align2::RIGHT_CENTER,
                        );
                        if res.clicked() {
                            action = Some((i, end, 2))
                        }
                    } else {
                        let res = click(
                            ui,
                            rect(a + 35., m - 16., b - a - 68., 32.),
                            ("layer", l.id),
                        );
                        let col = color(l.color);
                        let sw = rect(a + 45., m - 8., 18., 16.);
                        if l.lines.is_empty() {
                            pal.rect_stroke(sw, 4, Stroke::new(1.4_f32, col), StrokeKind::Inside);
                        } else {
                            bg(pal, sw, col, 4);
                            pal.rect_stroke(
                                sw,
                                4,
                                Stroke::new(1.0_f32, Color32::from_black_alpha(20)),
                                StrokeKind::Inside,
                            );
                        }
                        label(
                            pal,
                            a + 75.,
                            m,
                            &short(&l.name, ((w - 130.) / 14.) as usize),
                            14.,
                            if selected {
                                ACC
                            } else if l.visible {
                                INK
                            } else {
                                SUB
                            },
                        );
                        if res.double_clicked() {
                            action = Some((i, None, 4))
                        } else if res.clicked() {
                            action = Some((i, None, 3))
                        }
                        let lock = click(ui, rect(b - 31., m - 15., 29., 30.), ("lock", l.id));
                        if l.locked || ui.rect_contains_pointer(row_box) {
                            self.icons.draw(
                                pal,
                                if l.locked { "lock" } else { "unlock" },
                                pos2(b - 16., m),
                                15.,
                                if lock.hovered() { ACC } else { SUB },
                            )
                        }
                        if lock.on_hover_text("锁定 / 解锁").clicked() {
                            action = Some((i, None, 5))
                        }
                    }
                }
            });
        });
        if let Some((i, e, op)) = action {
            let id = self.h.doc.layers[i].id;
            match op {
                1 => {
                    let prev = self.h.doc.clone();
                    let sl = &mut self.h.doc.layers[i..e.unwrap_or(i + 1)];
                    let val = !sl.iter().any(|l| l.visible);
                    for l in sl {
                        l.visible = val
                    }
                    self.solo = None;
                    self.show_lines = true;
                    self.changed(prev)
                }
                2 => {
                    let g = self.h.doc.layers[i].group.clone();
                    if !self.hidden.remove(&g) {
                        self.hidden.insert(g);
                    }
                }
                3 => self.pin(id, false),
                4 => {
                    self.filter.clear();
                    self.focus(id)
                }
                5 => {
                    let prev = self.h.doc.clone();
                    self.h.doc.layers[i].locked ^= true;
                    self.changed(prev)
                }
                _ => {
                    self.solo = if self.solo == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                    self.select(id);
                    self.reveal = false
                }
            }
        }
        let bottom = r.bottom();
        bg(&p, rect(x + 14., bottom - 95., w - 28., 1.), LINE, 0);
        if self
            .icons
            .button(
                ui,
                rect(x + 10., bottom - 88., 30., 30.),
                if self.h.doc.bg { "eye" } else { "hide" },
                "原画开关",
                false,
            )
            .clicked()
        {
            let old = self.h.doc.clone();
            self.h.doc.bg ^= true;
            self.changed(old)
        }
        self.icons
            .draw(&p, "picture", pos2(x + 59., bottom - 73.), 18., SUB);
        label(&p, x + 79., bottom - 73., "原画", 14., INK);
        self.icons
            .draw(&p, "lock", pos2(right - 28., bottom - 73.), 15., SUB);
        bg(&p, rect(x + 1., bottom - 51., w - 1., 1.), LINE, 0);
        for (i, (ico, tip)) in [
            ("solo", "独显当前层  S"),
            ("pen", "重命名或移动到组  F2"),
            ("copy", "复制图层  Ctrl+J"),
            ("up", "上移一层"),
            ("down", "下移一层"),
            ("delete", "删除所选图层  Delete"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = rect(
                x + 12. + i as f32 * ((w - 57.) / 5.),
                bottom - 42.,
                33.,
                33.,
            );
            if self
                .icons
                .button(ui, b, ico, tip, i == 0 && self.solo.is_some())
                .clicked()
            {
                match i {
                    0 => self.toggle_solo(),
                    1 => self.edit_name(active),
                    2 => self.add(true),
                    5 => self.delete(),
                    _ => {
                        if let Some(from) = self.h.doc.index(active) {
                            let to = if i == 3 {
                                from.saturating_sub(1)
                            } else {
                                (from + 1).min(count - 1)
                            };
                            if from != to {
                                let old = self.h.doc.clone();
                                if old.layers[from].group == old.layers[to].group {
                                    self.h.doc.layers.swap(from, to);
                                    self.changed(old);
                                    self.reveal = true
                                } else {
                                    self.note("跨组移动请按 F2 修改分组")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    pub fn toggle_solo(&mut self) {
        if self.solo.is_some() {
            self.solo = None
        } else if let Some(l) = self.h.doc.selected() {
            if !l.visible {
                self.note("当前层已隐藏，请先点眼睛");
                return;
            }
            self.solo = Some(l.id);
            self.show_lines = true
        }
    }
    fn status(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let y = r.center().y;
        let x = r.right();
        bg(&p, r, BG, 0);
        bg(&p, rect(0., r.top(), r.width(), 1.), LINE, 0);
        let msg = if self.toast.1.elapsed().as_secs() < 3 && !self.toast.0.is_empty() {
            ui.ctx().request_repaint_after_secs(3.);
            self.toast.0.clone()
        } else if let Some(l) = self.h.doc.selected() {
            format!(
                "{}{}   /   {}{}",
                if self.solo.is_some() { "独显   " } else { "" },
                l.group,
                l.name,
                if !l.visible {
                    "    已隐藏"
                } else if l.locked {
                    "    已锁定"
                } else {
                    ""
                }
            )
        } else {
            "选择一个部件开始绘制".into()
        };
        p.circle_filled(pos2(19., y), 4.5, color(self.ink));
        label(
            &p,
            33.,
            y,
            &short(&msg, ((x - 416.) / 13.).max(16.) as usize),
            13.,
            SUB,
        );
        txt(
            &p,
            pos2(x - 246., y),
            &format!("{} × {}", self.art.w, self.art.h),
            12.,
            SUB,
            Align2::RIGHT_CENTER,
        );
        for (i, ico, tip) in [
            (0, "eye", "预览原画  Tab"),
            (1, "minus", "缩小"),
            (3, "plus", "放大"),
            (4, "fit", "适合画布  F"),
        ] {
            let a = rect(
                x - 224. + 36. * i as f32 + if i > 2 { 34. } else { 0. },
                y - 14.,
                29.,
                28.,
            );
            if self
                .icons
                .button(ui, a, ico, tip, i == 0 && !self.show_lines)
                .clicked()
            {
                match i {
                    0 => self.show_lines ^= true,
                    1 => self.zoom = (self.zoom / 1.25).max(0.01),
                    3 => self.zoom = (self.zoom * 1.25).min(60.),
                    _ => self.fit = Some(self.all()),
                }
            }
        }
        let z = rect(x - 154., y - 14., 62., 28.);
        center(
            &p,
            z,
            &format!("{:.0}%", self.zoom * ui.ctx().pixels_per_point() * 100.),
            13.,
            INK,
        );
        if click(ui, z, "zoom1").on_hover_text("实际像素  1").clicked() {
            self.zoom = 1. / ui.ctx().pixels_per_point()
        }
    }
    pub fn ui_main(&mut self, ctx: &Context) {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            let w = r.width();
            let h = r.height();
            let side = (w * 0.235).clamp(270., 345.);
            let x = w - side;
            if self.dialog() {
                ui.disable()
            }
            if self.transform.is_some() {
                bg(ui.painter(), r, W, 0);
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    ui.disable();
                    ui.set_opacity(0.83);
                    self.header(ui, rect(0., 0., w, 57.));
                    self.layer_list(ui, rect(x, 57., side, h - 57.));
                    self.status(ui, rect(0., h - 39., x, 39.));
                });
                self.transform_bar(ui, rect(0., 57., x, 51.));
            } else {
                self.header(ui, rect(0., 0., w, 57.));
                self.shelf(ui, rect(0., 57., x, 51.));
                self.layer_list(ui, rect(x, 57., side, h - 57.));
                self.status(ui, rect(0., h - 39., x, 39.));
            }
            self.canvas(ui, rect(0., 108., x, h - 147.));
        });
    }
}
