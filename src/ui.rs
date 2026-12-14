use crate::{annotations::Kind, editor::*, style::*};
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
        self.ann.text.is_some()
            || self.parts.is_some()
            || self.rename.is_some()
            || self.pending.is_some()
            || self.help
            || self.importing.is_some()
            || self.import_error.is_some()
    }
    pub fn switch(&mut self, mode: Tool) {
        if mode != self.mode {
            self.ann.draft = None
        }
        if matches!(mode, Tool::Mark(_)) {
            self.unpin()
        }
        if mode == Tool::Pen || mode == Tool::Pick || mode == Tool::Pan {
            if let Some(l) = self.h.doc.selected() {
                self.ink = l.color;
                self.pen = l.width
            }
        }
        self.mode = mode;
    }
    fn history_buttons(&mut self, ui: &mut Ui, right: f32) {
        for (i, icon) in ["undo", "redo"].iter().enumerate() {
            let redo = i == 1;
            let tip = match (self.transform.is_some(), redo) {
                (true, false) => "撤销本轮变换  Ctrl+Z",
                (true, true) => "重做本轮变换  Ctrl+Y",
                (false, false) => "撤销  Ctrl+Z",
                (false, true) => "重做  Ctrl+Y",
            };
            if self
                .icons
                .button(
                    ui,
                    rect(right - 465. + 38. * i as f32, 11., 34., 34.),
                    icon,
                    tip,
                    false,
                )
                .clicked()
            {
                if let Some(t) = &mut self.transform {
                    t.step(redo)
                } else {
                    self.undo(redo)
                }
            }
        }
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
            ("folder", "打开工程或导入原画（含 PSD）  Ctrl+O"),
            ("save", "保存  Ctrl+S"),
            ("saveas", "另存为  Ctrl+Shift+S"),
        ]
        .into_iter()
        .enumerate()
        {
            if self
                .icons
                .button(ui, ic(i as f32 + 2.5), key, tip, false)
                .clicked()
            {
                trigger = Some(i)
            }
        }
        divider(&p, x - 382., 17., 22.);
        match trigger {
            Some(0) => self.open_dialog(&ctx),
            Some(1) => {
                self.save_ui(false);
            }
            Some(2) => {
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
    fn shelf(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        bg(&p, r, W, 0);
        let y = r.top() + 25.;
        for (i, (icon, tip, tool)) in [
            (
                "pick",
                "选择彩线  V    Alt 临时点选    Shift 切换重叠线",
                Tool::Pick,
            ),
            ("split", "新分件  N    每笔一层，靠近起点闭合", Tool::New),
            ("pen", "修线  B    在选中图层上续画", Tool::Pen),
            ("erase", "橡皮  E    擦除选中图层的线条", Tool::Erase),
            ("hand", "平移  H    按住空格临时平移", Tool::Pan),
        ]
        .into_iter()
        .enumerate()
        {
            if self
                .icons
                .button(
                    ui,
                    rect(12. + i as f32 * 38., y - 17., 34., 34.),
                    icon,
                    tip,
                    tool == self.mode,
                )
                .clicked()
            {
                self.switch(tool)
            }
        }
        if self
            .icons
            .button(
                ui,
                rect(202., y - 17., 34., 34.),
                "transform",
                "自由变换   Ctrl+T    移动、缩放、旋转",
                false,
            )
            .clicked()
        {
            self.start_transform();
            ui.ctx().request_repaint()
        }
        divider(&p, 245., y - 11., 22.);
        for (i, (icon, tip, k)) in [
            ("box", "矩形  R    Shift 正方形", Kind::Box),
            ("oval", "椭圆  O    Shift 正圆", Kind::Oval),
            ("line", "直线  L    Shift 限制角度", Kind::Line),
            (
                "poly",
                "折线    单击添加节点，双击或 Enter 完成",
                Kind::Poly,
            ),
            ("arrow", "箭头  A    Shift 限制角度", Kind::Arrow),
            ("pencil", "铅笔  P    自由标注，每笔独立成层", Kind::Pencil),
            ("marker", "马克笔  M    半透明高亮", Kind::Marker),
            ("mosaic", "马赛克    框选或涂抹原画", Kind::Mosaic),
            ("blur", "模糊    框选或涂抹原画", Kind::Blur),
            ("type", "文字  T    点击输入，点击文字可修改", Kind::Text),
            ("number", "序号    单击放置，自动递增", Kind::Number),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 256.
                + 38. * i as f32
                + if i >= 5 { 10. } else { 0. }
                + if i >= 9 { 10. } else { 0. };
            if i == 5 || i == 9 {
                divider(&p, x - 8., y - 10., 20.)
            }
            if self
                .icons
                .button(
                    ui,
                    rect(x, y - 17., 34., 34.),
                    icon,
                    tip,
                    self.mode == Tool::Mark(k),
                )
                .clicked()
            {
                self.switch(Tool::Mark(k))
            }
        }
        let pin = self.picked();
        if pin.is_some() && r.width() > 940. {
            self.shade_button(ui, r.right() - 236., y);
            if self
                .icons
                .button(
                    ui,
                    rect(r.right() - 89., y - 16., 32., 32.),
                    "fit",
                    "放大到当前部件   F 回到全图",
                    false,
                )
                .clicked()
            {
                self.focus(pin.unwrap())
            }
            if self
                .icons
                .button(
                    ui,
                    rect(r.right() - 51., y - 16., 32., 32.),
                    "cross",
                    "取消聚焦   Esc",
                    false,
                )
                .clicked()
            {
                self.unpin()
            }
        } else if r.width() > 910. {
            txt(
                &p,
                pos2(r.right() - 18., y),
                "Alt 点选图层     ·     空格平移",
                13.,
                SUB,
                Align2::RIGHT_CENTER,
            )
        }
        let y = r.top() + 70.;
        bg(&p, rect(0., r.top() + 49., r.width(), 1.), LINE, 0);
        bg(&p, rect(0., r.bottom() - 1., r.width(), 1.), LINE, 0);
        let (name, hint) = match self.mode {
            Tool::Pick => (
                "选择",
                "单击定位图层     ·     Shift 切换重叠线     ·     双击文字编辑",
            ),
            Tool::Pan => (
                "平移",
                "拖动画布平移     ·     滚轮缩放     ·     F 查看全图",
            ),
            Tool::New => ("新分件", "每笔一层，靠近起点闭合"),
            Tool::Pen => ("修线", "续画选中图层"),
            Tool::Erase => ("橡皮", "只擦除当前图层的线条"),
            Tool::Mark(k) => (
                k.name(),
                match k {
                    Kind::Box | Kind::Oval => "Shift 等比绘制",
                    Kind::Line | Kind::Arrow => "Shift 按 45° 对齐",
                    Kind::Poly => "单击加点，双击完成，Esc 取消",
                    Kind::Pencil => "每笔独立成层",
                    Kind::Marker => "半透明高亮",
                    Kind::Mosaic | Kind::Blur => "效果仅覆盖原画，分享请导出 PNG",
                    Kind::Text => "点击画布输入或修改文字",
                    Kind::Number => "单击放置，自动递增",
                },
            ),
        };
        label(&p, 19., y, name, 14., ACC);
        divider(&p, 80., y - 9., 18.);
        if matches!(self.mode, Tool::Pick | Tool::Pan) {
            let mut x = 96.;
            if let Some(id) = pin
                && let Ok(l) = self.h.doc.get(id)
            {
                p.circle_filled(pos2(100., y), 5., color(l.color));
                let tag = short(&format!("{}   /   {}", l.group, l.name), 26);
                label(&p, 115., y, &tag, 14., INK);
                x = 522.;
            }
            if r.width() - x > 455. {
                label(&p, x, y, hint, 13., SUB)
            }
            return;
        }
        let effect = matches!(self.mode,Tool::Mark(k) if k.effect());
        let large = matches!(self.mode, Tool::Mark(Kind::Number | Kind::Text));
        let broad = matches!(
            self.mode,
            Tool::Erase | Tool::Mark(Kind::Marker | Kind::Blur | Kind::Mosaic)
        );
        let mut x = 94.;
        if !effect || !self.ann.region {
            let mut width = match self.mode {
                Tool::Mark(k) => *self.ann.size(k),
                Tool::Erase => self.rubber,
                _ => self.pen,
            };
            let before = width;
            let sizes = if large {
                [16., 24., 36., 48., 72.]
            } else if broad {
                [6., 12., 22., 36., 64.]
            } else {
                [1., 2., 4., 7., 12.]
            };
            for (i, &s) in sizes.iter().enumerate() {
                let b = rect(x, y - 13., 25., 26.);
                let resp = click(ui, b, ("width", i)).on_hover_text(format!("{s} px"));
                let on = (width - s).abs() < 0.04;
                if on || resp.hovered() {
                    bg(&p, b, if on { TINT } else { HOVER }, 6)
                }
                p.circle_filled(b.center(), 2. + i as f32 * 1.32, if on { ACC } else { INK });
                if resp.clicked() {
                    width = s
                }
                x += 26.;
            }
            let range = if large {
                4.0..=512.
            } else if broad {
                1.0..=350.
            } else {
                0.3..=48.
            };
            let res = ui.put(
                rect(x + 4., y - 13., 71., 26.),
                DragValue::new(&mut width)
                    .range(range)
                    .clamp_existing_to_range(false)
                    .speed(if broad || large { 1. } else { 0.2 })
                    .suffix(" px")
                    .max_decimals(1),
            );
            if before != width || res.changed() {
                match self.mode {
                    Tool::Mark(k) => *self.ann.size(k) = width,
                    Tool::Erase => self.rubber = width,
                    Tool::New => self.pen = width,
                    _ if self
                        .h
                        .doc
                        .selected()
                        .is_some_and(|l| l.editable().is_ok() && !l.mark.filled()) =>
                    {
                        self.width_start.get_or_insert_with(|| self.h.doc.clone());
                        self.pen = width;
                        let id = self.h.doc.active;
                        self.h.doc.edit(id).unwrap().width = width;
                    }
                    _ => {}
                }
            }
            x += 90.;
        }
        if !ui.input(|i| i.pointer.primary_down())
            && let Some(prev) = self.width_start.take()
        {
            self.changed(prev)
        }
        let mut options = |names: &[&str], selected: usize| {
            let mut chosen = selected;
            for (i, name) in names.iter().enumerate() {
                let r = rect(x, y - 13., 46., 26.);
                let res = click(ui, r, ("opt", name));
                let on = selected == i;
                if on || res.hovered() {
                    bg(&p, r, if on { TINT } else { HOVER }, 7)
                }
                center(&p, r, name, 13., if on { ACC } else { SUB });
                if res.clicked() {
                    chosen = i
                }
                x += 48.;
            }
            x += 10.;
            chosen
        };
        match self.mode {
            Tool::Mark(Kind::Box | Kind::Oval) => {
                self.ann.fill = options(&["空心", "实心"], self.ann.fill as usize) != 0
            }
            Tool::Mark(Kind::Arrow) => {
                self.ann.arrow = options(&["单向", "双向", "线型"], self.ann.arrow)
            }
            Tool::Mark(Kind::Text) => {
                self.ann.bold = options(&["常规", "加粗"], self.ann.bold as usize) != 0
            }
            Tool::Mark(Kind::Number) => {
                label(&p, x, y, "序号", 13., SUB);
                ui.put(
                    rect(x + 35., y - 13., 65., 26.),
                    DragValue::new(&mut self.ann.next).range(1..=9999),
                );
                x += 116.;
            }
            Tool::Mark(Kind::Mosaic | Kind::Blur) => {
                self.ann.region = options(&["框选", "涂抹"], (!self.ann.region) as usize) == 0;
                label(&p, x, y, "强度", 13., SUB);
                ui.put(
                    rect(x + 42., y - 13., 151., 26.),
                    Slider::new(&mut self.ann.strength, 2..=96),
                );
                x += 220.;
            }
            _ => {}
        }
        if !effect && self.mode != Tool::Erase {
            divider(&p, x, y - 10., 20.);
            x += 16.;
            let active = if let Tool::Mark(k) = self.mode {
                self.ann.color(k)
            } else {
                self.ink
            };
            let colors = [
                0xff364b, 0xff8325, 0xffe001, 0x72cc23, 0x03b996, 0x10bbed, 0x2467fc, 0x8e52f1,
                0x16171d, 0xff78a3, 0xffb769, 0xfff487, 0xb3fc29, 0x00ee91, 0x13f3ff, 0x80bbff,
                0xff44c7, 0xffffff,
            ];
            for (i, &c) in colors.iter().enumerate() {
                let point = pos2(x + 20. * (i % 9) as f32 + 8., y - 9. + 18. * (i / 9) as f32);
                let r = Rect::from_center_size(point, vec2(16., 14.));
                let b = click(ui, r.expand(1.5), ("color", i)).on_hover_text(hex(c));
                bg(&p, r, color(c), 3);
                p.rect_stroke(
                    r,
                    3,
                    Stroke::new(0.6_f32, Color32::from_black_alpha(32)),
                    StrokeKind::Inside,
                );
                if c == active || b.hovered() {
                    p.rect_stroke(
                        r.expand(1.),
                        4,
                        Stroke::new(1.5_f32, INK),
                        StrokeKind::Outside,
                    );
                    p.rect_stroke(r, 3, Stroke::new(1.0_f32, W), StrokeKind::Inside);
                }
                if b.clicked() {
                    self.change_color(c)
                }
            }
            let rgb: [u8; 3] = color(active).to_array()[..3].try_into().unwrap();
            x += 190.;
            if let Some([red, g, b]) =
                crate::picker::button(ui, rect(x, y - 15., 42., 30.), "ink-color", rgb)
            {
                self.change_color(u32::from_be_bytes([0, red, g, b]));
            }
            x += 52.;
        }
        if x + hint.chars().count() as f32 * 13. + 28. < r.right() {
            txt(
                &p,
                pos2(r.right() - 16., y),
                hint,
                13.,
                SUB,
                Align2::RIGHT_CENTER,
            )
        }
    }
    fn change_color(&mut self, c: u32) {
        if let Tool::Mark(k) = self.mode {
            if k == Kind::Marker {
                self.ann.highlight = c
            } else {
                self.ann.ink = c
            }
            return;
        }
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
        if count > 0
            && self
                .icons
                .button(
                    ui,
                    rect(right - 155., y + 10., 32., 32.),
                    "agent",
                    "按图建议部件 / 清理旧模板空层",
                    false,
                )
                .clicked()
        {
            self.parts = Some(crate::parts::Panel::Connect);
        }
        let mut cmd = 0;
        for (i, (ico, tip)) in [
            ("layers", "全部折叠或展开"),
            ("eye", "全部显示或隐藏"),
            ("plus", "新建部件  Ctrl+N"),
        ]
        .into_iter()
        .enumerate()
        {
            if count == 0 && i < 2 {
                continue;
            }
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
        if count == 0 {
            self.empty_parts(ui, rect(x + 14., y + 55., w - 28., r.height() - 153.));
        } else {
            self.layer_rows(ui, r);
        }
        self.layer_footer(ui, r);
    }
    fn layer_rows(&mut self, ui: &mut Ui, r: Rect) {
        let (x, y, w, right) = (r.left(), r.top(), r.width(), r.right());
        let p = ui.painter().clone();
        let sr = rect(x + 14., y + 53., w - 28., 33.);
        bg(&p, sr, HOVER, 9);
        self.icons
            .draw(&p, "search", pos2(x + 31., y + 69.), 17., SUB);
        ui.put(
            rect(x + 47., y + 59., w - 93., 23.),
            TextEdit::singleline(&mut self.filter)
                .hint_text("搜索部件或分组")
                .frame(false)
                .font(FontId::proportional(15.)),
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
            center(&p, view, "未找到部件", 14., SUB)
        }
        let mut action = None;
        let mut remove_id = None;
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
                        // Bind the menu to a stable layer ID, even if this is not the selected row.
                        let target = res.union(eye).union(lock.clone());
                        if target.enabled() {
                            Popup::context_menu(&target)
                                .frame(crate::dialogs::surface(8, 14))
                                .show(|ui| {
                                    ui.set_width(222.);
                                    ui.spacing_mut().item_spacing = vec2(0., 3.);
                                    let title = crate::dialogs::row(ui, 34.);
                                    ui.painter().circle(
                                        title.left_center() + vec2(17., 0.),
                                        6.5,
                                        color(l.color),
                                        Stroke::new(1.0_f32, Color32::from_black_alpha(20)),
                                    );
                                    label(
                                        ui.painter(),
                                        title.left() + 35.,
                                        title.center().y,
                                        &short(&l.name, 11),
                                        15.,
                                        INK,
                                    );
                                    ui.interact(
                                        title,
                                        ui.id().with("menu-layer-title"),
                                        Sense::hover(),
                                    )
                                    .on_hover_text(&l.name);
                                    ui.separator();
                                    let (b, _) =
                                        ui.allocate_exact_size(vec2(222., 40.), Sense::hover());
                                    let id = Id::new(("remove-layer", l.id));
                                    let btn = ui.interact(
                                        b,
                                        id,
                                        if l.locked {
                                            Sense::hover()
                                        } else {
                                            Sense::click()
                                        },
                                    );
                                    let ink = if l.locked {
                                        SUB
                                    } else {
                                        Color32::from_rgb(207, 49, 70)
                                    };
                                    if btn.hovered() && !l.locked {
                                        bg(ui.painter(), b, Color32::from_rgb(255, 235, 239), 6);
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    self.icons.draw(
                                        ui.painter(),
                                        if l.locked { "lock" } else { "delete" },
                                        pos2(b.left() + 16., b.center().y),
                                        17.,
                                        ink,
                                    );
                                    label(
                                        ui.painter(),
                                        b.left() + 32.,
                                        b.center().y,
                                        "删除图层",
                                        16.,
                                        ink,
                                    );
                                    txt(
                                        ui.painter(),
                                        pos2(b.right() - 9., b.center().y),
                                        if l.locked { "已锁定" } else { "Delete" },
                                        14.,
                                        SUB,
                                        Align2::RIGHT_CENTER,
                                    );
                                    let del = ui
                                        .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
                                    if !l.locked && (btn.clicked() || del) {
                                        remove_id = Some(l.id);
                                        ui.close();
                                    }
                                });
                        }
                        if lock.on_hover_text("锁定 / 解锁").clicked() {
                            action = Some((i, None, 5))
                        }
                    }
                }
            });
        });
        if let Some(id) = remove_id {
            self.delete_layer(id)
        } else if let Some((i, e, op)) = action {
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
    }
    fn layer_footer(&mut self, ui: &mut Ui, r: Rect) {
        let (x, w, right) = (r.left(), r.width(), r.right());
        let p = ui.painter().clone();
        let count = self.h.doc.layers.len();
        let active = self.h.doc.active;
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
        if count == 0 {
            center(
                &p,
                rect(x, bottom - 51., w, 51.),
                "N   直接绘制新部件",
                14.,
                SUB,
            );
            return;
        }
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
        let compact = self.picked().is_some() && x <= 940. && self.transform.is_none();
        if compact {
            self.shade_button(ui, x - 373., y);
        }
        p.circle_filled(pos2(19., y), 4.5, color(self.ink));
        label(
            &p,
            33.,
            y,
            &short(
                &msg,
                ((x - if compact { 426. } else { 416. }) / 14.).max(14.) as usize,
            ),
            13.,
            SUB,
        );
        if !compact {
            txt(
                &p,
                pos2(x - 246., y),
                &format!("{} × {}", self.art.w, self.art.h),
                12.,
                SUB,
                Align2::RIGHT_CENTER,
            );
        }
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
        // When Tab is a canvas shortcut egui would also move focus to a toolbar
        // widget, swallowing the next shortcut. Keep normal text-field navigation.
        let canvas_tab =
            !self.dialog() && !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Tab));
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            let w = r.width();
            let h = r.height();
            let side = (w * 0.235).clamp(270., 345.);
            let x = w - side;
            if self.dialog() {
                ui.disable();
                ui.set_opacity(1.);
            }
            let transforming = self.transform.is_some();
            let drawing=self.ann.draft.is_some() || self.drag.is_some() || self.selection.pending.is_some();
            ui.scope_builder(UiBuilder::new().max_rect(r),|ui|{
                if transforming || drawing{
                    // Block stray clicks without changing the appearance of the surrounding panels.
                    let opacity=ui.opacity();
                    ui.disable();
                    ui.set_opacity(opacity);
                }
                self.header(ui,rect(0.,0.,w,57.));
                self.layer_list(ui,rect(x,57.,side,h-57.));
                self.status(ui,rect(0.,h-39.,x,39.));
                if !transforming{self.history_buttons(ui,w)}
            });
            if transforming {
                self.history_buttons(ui,w);
                self.transform_bar(ui,rect(0.,57.,x,51.));
                bg(ui.painter(),rect(0.,108.,x,41.),BG,0);
                label(ui.painter(),18.,128.,"框内拖动移动，双击确定     ·     拖角缩放，角外旋转     ·     Ctrl+Z 撤销     ·     Esc 取消",13.,SUB);
                if self.picked().is_some(){self.shade_button(ui,x-154.,128.);}
            }else{
                self.shelf(ui,rect(0.,57.,x,92.));
            }
            self.canvas(ui, rect(0., 149., x, h - 188.));
        });
        if canvas_tab {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id)
                }
            })
        }
    }
}
