//! One tree for the editor, the merge picker, and the proposed split.
use super::*;
use std::collections::HashSet;

const HEIGHT: f32 = 35.;

pub(crate) fn search(ui: &mut Ui, icons: &Icons, r: Rect, query: &mut String) -> bool {
    let p = ui.painter();
    bg(p, r, HOVER, 9);
    icons.draw(p, "search", pos2(r.left() + 17., r.top() + 16.), 17., SUB);
    let response = ui.put(
        rect(r.left() + 33., r.top() + 6., r.width() - 65., 23.),
        TextEdit::singleline(query)
            .id(ui.id().with("layer-filter"))
            .hint_text("搜索部件或分组")
            .frame(false)
            .font(FontId::proportional(15.)),
    );
    if !query.is_empty()
        && icons
            .button(
                ui,
                rect(r.right() - 28., r.top() + 3., 27., 27.),
                "cross",
                "清除搜索",
                false,
            )
            .clicked()
    {
        query.clear();
        true
    } else {
        response.changed()
    }
}

pub(crate) fn toggle_all(hidden: &mut HashSet<String>, layers: &[Layer]) {
    if hidden.is_empty() {
        hidden.extend(layers.iter().map(|l| l.group.clone()));
    } else {
        hidden.clear();
    }
}

pub(crate) fn toggle(hidden: &mut HashSet<String>, group: &str) {
    if !hidden.remove(group) {
        hidden.insert(group.into());
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Mode<'a> {
    Edit {
        pinned: Option<u64>,
        nodes: bool,
        extra: &'a HashSet<u64>,
    },
    Merge(&'a [u64]),
    Review(&'a [Layer]),
}

pub(crate) struct Tree<'a> {
    pub icons: &'a Icons,
    pub layers: &'a [Layer],
    pub hidden: &'a HashSet<String>,
    pub query: &'a str,
    pub active: u64,
    pub reveal: bool,
    pub mode: Mode<'a>,
}

pub(crate) enum Action {
    Fold(usize),
    Toggle(u64),
    Visibility(std::ops::Range<usize>),
    Solo(u64),
    Pin(u64, Modifiers),
    Rename(u64),
    RenameGroup(usize),
    Drop {
        from: u64,
        slot: usize,
        target: usize,
    },
    Lock(u64),
    Remove(u64),
}

#[derive(Default)]
pub(crate) struct Output {
    pub action: Option<Action>,
    pub active_rect: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Row {
    Group(usize, usize),
    Layer(usize),
}

fn rows(layers: &[Layer], hidden: &HashSet<String>, query: &str) -> Vec<Row> {
    let f = query.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut start = 0;
    // Contiguous runs are separate headings, including repeated group names.
    for group in layers.chunk_by(|a, b| a.group == b.group) {
        let name = &group[0].group;
        let end = start + group.len();
        let whole = f.is_empty() || name.to_lowercase().contains(&f);
        let items = (start..end).filter(|&i| whole || layers[i].name.to_lowercase().contains(&f));
        let mut items = items.peekable();
        if items.peek().is_some() {
            rows.push(Row::Group(start, end));
            if !hidden.contains(name) || !f.is_empty() {
                rows.extend(items.map(Row::Layer));
            }
        }
        start = end;
    }
    rows
}

pub(crate) fn visible_range(
    layers: &[Layer],
    hidden: &HashSet<String>,
    query: &str,
    start: u64,
    end: u64,
) -> Vec<u64> {
    let visible: Vec<_> = rows(layers, hidden, query)
        .into_iter()
        .filter_map(|r| match r {
            Row::Layer(i) => Some(layers[i].id),
            Row::Group(..) => None,
        })
        .collect();
    match (
        visible.iter().position(|&id| id == start),
        visible.iter().position(|&id| id == end),
    ) {
        (Some(a), Some(b)) => visible[a.min(b)..=a.max(b)].to_vec(),
        _ => vec![end],
    }
}

struct RowDrag(u64);

// egui counts successive clicks across widgets. Only rename when both hit this row.
fn same_row_double(res: &Response) -> bool {
    if !res.clicked() {
        return false;
    }
    let key = Id::new("tree-previous-click");
    let prev = res.ctx.data_mut(|d| {
        let prev = d.get_temp::<Id>(key);
        d.insert_temp(key, res.id);
        prev
    });
    prev == Some(res.id) && res.double_clicked()
}

impl Tree<'_> {
    pub fn show(&self, ui: &mut Ui, view: Rect) -> Output {
        let mut output = Output::default();
        let rows = rows(self.layers, self.hidden, self.query);
        if rows.is_empty() {
            center(ui.painter(), view, "未找到部件", 14., SUB);
            return output;
        }
        let editing = matches!(self.mode, Mode::Edit { .. });
        ui.scope_builder(UiBuilder::new().max_rect(view), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut scroll = ScrollArea::vertical()
                .id_salt(("layers", editing))
                .auto_shrink([false, false]);
            if self.reveal {
                let at = rows
                    .iter()
                    .position(|r| matches!(r, Row::Layer(i) if self.layers[*i].id==self.active));
                let offset = at.map_or(0., |n| (n as f32 * HEIGHT - view.height() * 0.4).max(0.));
                scroll = scroll.vertical_scroll_offset(offset);
            }
            scroll.show_rows(ui, HEIGHT, rows.len(), |ui, range| {
                let drag = if editing && ui.is_enabled() {
                    DragAndDrop::payload::<RowDrag>(ui.ctx())
                } else {
                    None
                };
                let pointer = ui
                    .input(|i| i.pointer.interact_pos())
                    .filter(|p| view.contains(*p));
                if let (Some(_), Some(p)) = (&drag, pointer) {
                    let delta = if p.y < view.top() + 22. {
                        10.
                    } else if p.y > view.bottom() - 22. {
                        -10.
                    } else {
                        0.
                    };
                    if delta != 0. {
                        ui.scroll_with_delta(vec2(0., delta));
                        ui.ctx().request_repaint();
                    }
                }
                for k in range {
                    let (i, end) = match rows[k] {
                        Row::Group(i, e) => (i, Some(e)),
                        Row::Layer(i) => (i, None),
                    };
                    let l = &self.layers[i];
                    let row = crate::dialogs::row(ui, HEIGHT);
                    let m = row.center().y;
                    let a = row.left();
                    let b = row.right() - 3.;
                    let row_box = rect(a + 1., row.top() + 1., b - a - 2., HEIGHT - 2.);
                    let active = end.is_none() && l.id == self.active;
                    let selected = end.is_none()
                        && match self.mode {
                            Mode::Edit { extra, .. } => active || extra.contains(&l.id),
                            Mode::Merge(ids) => ids.contains(&l.id),
                            Mode::Review(children) => children.iter().any(|c| c.id == l.id),
                        };
                    let pinned = match self.mode {
                        Mode::Edit { pinned, .. } => pinned == Some(l.id),
                        Mode::Merge(_) => active,
                        Mode::Review(_) => false,
                    };
                    if active && view.contains(row_box.center()) {
                        output.active_rect = Some(row_box);
                    }
                    let pal = ui.painter();
                    if selected {
                        bg(pal, row_box, TINT, 7);
                        if pinned {
                            bg(pal, rect(row_box.left() + 1., m - 9., 3., 18.), ACC, 2);
                            pal.rect_stroke(
                                row_box,
                                7,
                                Stroke::new(1.0_f32, Color32::from_rgb(207, 199, 253)),
                                StrokeKind::Inside,
                            );
                        }
                    } else if ui.rect_contains_pointer(row_box) {
                        bg(pal, row_box, HOVER, 7);
                    }
                    if let (Some(drag), Some(at)) = (&drag, pointer)
                        && row.contains(at)
                        && (end.is_some() || drag.0 != l.id)
                    {
                        let below = at.y > m && end.is_none();
                        if end.is_some() {
                            bg(pal, row_box, TINT, 7);
                            pal.rect_stroke(
                                row_box,
                                7,
                                Stroke::new(1.5_f32, ACC),
                                StrokeKind::Inside,
                            );
                        } else {
                            let y = if below {
                                row.bottom() - 1.
                            } else {
                                row.top() + 1.
                            };
                            pal.line_segment(
                                [pos2(a + 37., y), pos2(b - 4., y)],
                                Stroke::new(2_f32, ACC),
                            );
                            pal.circle_filled(pos2(a + 37., y), 3., ACC);
                        }
                        if ui.input(|i| i.pointer.primary_released()) {
                            output.action = Some(Action::Drop {
                                from: drag.0,
                                slot: i + usize::from(below),
                                target: i,
                            });
                        }
                    }
                    let vis =
                        end.map_or(l.visible, |e| self.layers[i..e].iter().any(|x| x.visible));
                    let er = rect(a + 2., m - 15., 31., 30.);
                    let eye = if editing {
                        click(ui, er, ("eye", k)).on_hover_text("显示 / 隐藏   Alt 点击独显")
                    } else {
                        ui.interact(er, ui.id().with(("visibility", k)), Sense::hover())
                            .on_hover_text(if vis {
                                "主界面中可见"
                            } else {
                                "主界面中已隐藏"
                            })
                    };
                    self.icons.draw(
                        pal,
                        if vis { "eye" } else { "hide" },
                        pos2(a + 17., m),
                        17.,
                        if (editing && eye.hovered()) || selected {
                            ACC
                        } else if vis {
                            SUB
                        } else {
                            Color32::from_gray(177)
                        },
                    );
                    if editing && eye.clicked() {
                        output.action = Some(if ui.input(|i| i.modifiers.alt) && end.is_none() {
                            Action::Solo(l.id)
                        } else {
                            Action::Visibility(i..end.unwrap_or(i + 1))
                        });
                    }
                    if let Some(e) = end {
                        let hit = rect(a + 34., m - 16., b - a - 35., 32.);
                        let res = if editing {
                            click(ui, hit, ("group", l.id))
                                .on_hover_text("单击展开或折叠，双击重命名文件夹")
                        } else {
                            ui.interact(hit, Id::new(("contour-group", i)), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                        };
                        let collapsed =
                            self.hidden.contains(&l.group) && self.query.trim().is_empty();
                        self.icons.draw(
                            pal,
                            if collapsed { "right" } else { "down" },
                            pos2(a + 45., m),
                            15.,
                            SUB,
                        );
                        label(
                            pal,
                            a + 61.,
                            m,
                            &short(&l.group, ((view.width() - 111.) / 14.) as usize),
                            14.,
                            if self.layers[i..e].iter().any(|l| l.id == self.active) {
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
                        if editing
                            && same_row_double(&res)
                            && res.interact_pointer_pos().is_some_and(|p| p.x > a + 57.)
                        {
                            output.action = Some(Action::RenameGroup(i));
                        } else if res.clicked() {
                            output.action = Some(Action::Fold(i));
                        }
                        continue;
                    }
                    let sw = rect(a + 45., m - 8., 18., 16.);
                    let col = color(l.color);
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
                    let unavailable = matches!(self.mode, Mode::Merge(_)) && !eligible(l);
                    label(
                        pal,
                        a + 75.,
                        m,
                        &short(&l.name, ((view.width() - 116.) / 14.) as usize),
                        14.,
                        if selected {
                            ACC
                        } else if l.visible && !unavailable {
                            INK
                        } else {
                            SUB
                        },
                    );
                    match self.mode {
                        Mode::Edit { nodes, .. } => {
                            let res = ui
                                .interact(
                                    rect(a + 35., m - 16., b - a - 68., 32.),
                                    ui.id().with(("layer", l.id)),
                                    Sense::click_and_drag(),
                                )
                                .on_hover_cursor(CursorIcon::Grab)
                                .on_hover_text(format!(
                                    "{}\nCtrl 多选 · Shift 连选 · 拖动排序 · 双击改名",
                                    l.name
                                ));
                            let mods = ui.input(|i| i.modifiers);
                            if !l.locked {
                                res.dnd_set_drag_payload(RowDrag(l.id));
                                if res.drag_started() && !selected {
                                    output.action = Some(Action::Pin(l.id, Modifiers::NONE));
                                }
                            }
                            if same_row_double(&res) && !mods.shift && !mods.command && !mods.ctrl {
                                output.action = Some(Action::Rename(l.id))
                            } else if res.clicked() {
                                output.action = Some(Action::Pin(l.id, mods))
                            }
                            let lock = click(ui, rect(b - 31., m - 15., 29., 30.), ("lock", l.id));
                            if l.locked || ui.rect_contains_pointer(row_box) {
                                self.icons.draw(
                                    pal,
                                    if l.locked { "lock" } else { "unlock" },
                                    pos2(b - 16., m),
                                    15.,
                                    if lock.hovered() { ACC } else { SUB },
                                );
                            }
                            if delete_menu(self.icons, l, nodes, res, eye, lock.clone()) {
                                output.action = Some(Action::Remove(l.id));
                            }
                            if lock.on_hover_text("锁定 / 解锁").clicked() {
                                output.action = Some(Action::Lock(l.id));
                            }
                        }
                        Mode::Merge(_) | Mode::Review(_) => {
                            let merge = matches!(self.mode, Mode::Merge(_));
                            let enabled = merge && !active && !unavailable;
                            let hit = rect(a + 34., m - 16., b - a - 35., 32.);
                            let response = ui.interact(
                                hit,
                                Id::new(("contour-row", l.id)),
                                if enabled {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                },
                            );
                            let at = pos2(b - 16., m);
                            if enabled {
                                checkbox(pal, at, selected);
                                if response
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(&l.name)
                                    .clicked()
                                {
                                    output.action = Some(Action::Toggle(l.id));
                                }
                            } else {
                                if l.locked {
                                    self.icons.draw(pal, "lock", at, 15., SUB);
                                } else if selected {
                                    txt(
                                        pal,
                                        pos2(b - 5., m),
                                        if merge { "主层" } else { "新增" },
                                        12.,
                                        ACC,
                                        Align2::RIGHT_CENTER,
                                    );
                                }
                                let tip = if unavailable {
                                    "仅可勾选可见、未锁定且有线条的部件"
                                } else {
                                    &l.name
                                };
                                response.on_hover_text(tip);
                            }
                        }
                    }
                }
            });
        });
        output
    }
}

fn eligible(layer: &Layer) -> bool {
    layer.editable().is_ok()
        && layer.mark == layerink::markup::Mark::Stroke
        && !layer.lines.is_empty()
}

pub(crate) fn checkbox(p: &Painter, c: Pos2, selected: bool) {
    let box_rect = Rect::from_center_size(c, vec2(17., 17.));
    p.rect(
        box_rect,
        4.,
        if selected { ACC } else { W },
        Stroke::new(1.0_f32, if selected { ACC } else { LINE }),
        StrokeKind::Inside,
    );
    if selected {
        p.add(Shape::line(
            vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
            Stroke::new(1.9_f32, W),
        ));
    }
}

fn delete_menu(
    icons: &Icons,
    l: &Layer,
    nodes: bool,
    res: Response,
    eye: Response,
    lock: Response,
) -> bool {
    let mut remove = false;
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
                ui.interact(title, ui.id().with("menu-layer-title"), Sense::hover())
                    .on_hover_text(&l.name);
                ui.separator();
                let (b, _) = ui.allocate_exact_size(vec2(222., 40.), Sense::hover());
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
                icons.draw(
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
                let del = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
                if !l.locked && (btn.clicked() || (del && !nodes)) {
                    remove = true;
                    ui.close();
                }
            });
    }

    remove
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_runs_keep_document_order_and_search_opens_matching_rows() {
        let mut layers = vec![];
        for (id, group, name) in [
            (4, "眉眼", "眉"),
            (3, "后发", "发顶主体"),
            (2, "后发", "披肩后发"),
            (1, "长辫", "辫根"),
            (5, "眉眼", "眼白"),
        ] {
            layers.push(Layer::new(id, group, name, 0x123456, 1.));
        }
        layers[1].visible = false;
        layers[2].locked = true;
        let hidden = HashSet::from([String::from("后发")]);
        use Row::{Group, Layer as Item};
        assert_eq!(
            rows(&layers, &hidden, ""),
            vec![
                Group(0, 1),
                Item(0),
                Group(1, 3),
                Group(3, 4),
                Item(3),
                Group(4, 5),
                Item(4)
            ]
        );
        assert_eq!(
            rows(&layers, &hidden, " 后发 "),
            vec![Group(1, 3), Item(1), Item(2)]
        );
        assert_eq!(rows(&layers, &hidden, "披肩"), vec![Group(1, 3), Item(2)]);
        assert_eq!(
            rows(&layers, &hidden, "眉眼"),
            vec![Group(0, 1), Item(0), Group(4, 5), Item(4)]
        );
        assert!(rows(&layers, &hidden, "不存在").is_empty());
    }
}
