//! Agent requests are staged for review. Only the user can accept a suggestion.
use crate::{dialogs::*, editor::*, style::*};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use egui::*;
use layerink::{
    agent::Mail,
    model::{Doc, PAL},
};
use std::{collections::HashSet, io::Cursor};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    group: String,
    name: String,
}
pub enum Panel {
    Contours(Box<crate::contours::Dialog>),
    Connect,
    Review(Vec<(Item, bool)>),
    Prune(Vec<u64>),
}

impl Editor {
    pub fn artwork_preview(&self) -> Result<String> {
        let mut img = image::load_from_memory(&self.art.bytes)?;
        if img.width().max(img.height()) > 1600 {
            img = img.thumbnail(1600, 1600);
        }
        let mut bytes = Cursor::new(Vec::new());
        img.into_rgba8()
            .write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(STANDARD.encode(bytes.into_inner()))
    }

    pub fn suggest(&mut self, parts: &serde_json::Value) -> Result<usize> {
        ensure!(
            parts
                .as_array()
                .is_some_and(|v| (1..=256).contains(&v.len())),
            "请提供 1 到 256 个候选部件"
        );
        let mut seen: HashSet<_> = self
            .h
            .doc
            .layers
            .iter()
            .map(|l| (l.group.trim().to_owned(), l.name.trim().to_owned()))
            .collect();
        let mut rows = Vec::new();
        for value in parts.as_array().unwrap() {
            let mut item: Item = serde_json::from_value(value.clone())?;
            for text in [&mut item.group, &mut item.name] {
                ensure!(
                    !text.chars().any(char::is_control)
                        && (1..=64).contains(&text.trim().chars().count()),
                    "分组与部件名须为 1 到 64 个可见字符"
                );
                *text = text.trim().into();
            }
            if seen.insert((item.group.clone(), item.name.clone())) {
                rows.push((item, true));
            }
        }
        let count = rows.len();
        if count > 0 {
            self.parts = Some(Panel::Review(rows));
        }
        Ok(count)
    }

    pub fn parts_changed(&mut self, old: Doc) {
        self.changed(old);
        self.filter.clear();
        self.show_lines = true;
        self.solo = None;
        self.select(self.h.doc.active);
        self.mode = if self.h.doc.layers.is_empty() {
            Tool::New
        } else {
            Tool::Pen
        };
    }

    fn template_ids(&self) -> Vec<u64> {
        let template = Doc::template(self.art.w);
        if self.h.doc.next < template.next {
            return Vec::new();
        }
        self.h
            .doc
            .layers
            .iter()
            .filter(|l| {
                !l.locked
                    && l.visible
                    && l.lines.is_empty()
                    && template.get(l.id).is_ok_and(|t| {
                        t.name == l.name
                            && t.group == l.group
                            && t.mark == l.mark
                            && t.color == l.color
                            && t.width == l.width
                    })
            })
            .map(|l| l.id)
            .collect()
    }

    pub fn empty_parts(&mut self, ui: &mut Ui, view: Rect) {
        let w = (view.width() - 24.).min(254.);
        let x = view.center().x - w / 2.;
        let y = view.top() + ((view.height() - 236.) * 0.37).max(0.);
        let tile = rect(view.center().x - 27., y, 54., 54.);
        let p = ui.painter();
        bg(p, tile, TINT, 17);
        self.icons.draw(p, "layers", tile.center(), 28., ACC);
        center(p, rect(x, y + 66., w, 30.), "从原画开始", 19., INK);
        center(
            p,
            rect(x, y + 99., w, 23.),
            "直接在画布落笔，自动新建一层",
            14.,
            MUTED,
        );
        if action(
            ui,
            "new-part",
            rect(x, y + 145., w, 42.),
            "新建部件",
            Tone::Primary,
            true,
        )
        .clicked()
        {
            self.add(false);
        }
        if action(
            ui,
            "parts-agent",
            rect(x, y + 197., w, 42.),
            "交给 Agent 按图建议",
            Tone::Secondary,
            true,
        )
        .clicked()
        {
            self.parts = Some(Panel::Connect);
        }
    }

    pub fn parts_dialog(&mut self, c: &Context) {
        let Some(mut panel) = self.parts.take() else {
            return;
        };
        if let Panel::Contours(dialog) = panel {
            self.contours_dialog(c, *dialog);
            return;
        }
        let mut cancel = false;
        let mut confirm = false;
        let mut prune = None;
        let resp=modal("parts",self.shade).show(c,|ui|{
            let (icon,title)=match &panel{
                Panel::Contours(_)=>unreachable!(),
                Panel::Connect=>("agent","按图建议部件"),
                Panel::Review(_)=>("layers","选择要新建的部件"),
                Panel::Prune(_)=>("layers","清理旧模板空层"),
            };
            cancel=head(ui,&self.icons,&mut self.shade,456.,icon,title);
            let (button,enabled)=match &mut panel{
                Panel::Contours(_)=>unreachable!(),
                Panel::Connect=>{
                    let off=self.mail.is_none();
                    ui.label(RichText::new("复制请求，发给已接入的 Agent。它会查看当前原画，建议的部件由你勾选后创建。").size(16.).color(INK));
                    ui.add_space(12.);
                    let note=if off{"开启接口后，本机程序可读取、编辑和保存当前工程。层绘不会自动发送图片。"}else{"已开启本机接口。层绘只复制请求，不会自动发送图片。"};
                    ui.label(RichText::new(note).size(14.).color(MUTED));
                    if !self.h.doc.layers.is_empty(){
                        let ids=self.template_ids();
                        if !ids.is_empty(){
                            ui.add_space(18.);
                            let r=row(ui,40.);
                            if action(ui,"parts-prune",r,&format!("清理旧模板空层（{}）",ids.len()),Tone::Secondary,true).clicked(){prune=Some(ids);}
                        }
                    }
                    (if off {"开启并复制"} else {"复制请求"},true)
                }
                Panel::Prune(ids)=>{
                    ui.label(RichText::new(format!("将移除 {} 个仍与旧模板一致的空层。已绘制、改名、隐藏、锁定或改过样式的部件会保留。",ids.len())).size(16.).color(INK));
                    ui.add_space(10.);
                    ui.label(RichText::new("可用 Ctrl+Z 一次撤销。").size(14.).color(MUTED));
                    ("确认清理",true)
                }
                Panel::Review(rows)=>{
                    let mut all=rows.iter().all(|(_,selected)|*selected);
                    let r=row(ui,36.);
                    if action(ui,"parts-toggle",rect(r.right()-84.,r.top(),84.,32.),if all{"全不选"}else{"全选"},Tone::Quiet,true).clicked(){
                        all=!all;
                        for (_,checked) in rows.iter_mut(){*checked=all;}
                    }
                    label(ui.painter(),r.left(),r.center().y,"只新增空层，保留现有部件和线条",15.,MUTED);
                    ui.add_space(8.);
                    ScrollArea::vertical().max_height(284.).auto_shrink([false,true]).show(ui,|ui|{
                        ui.spacing_mut().item_spacing.y=6.;
                        for (i,(item,checked)) in rows.iter_mut().enumerate(){
                            ui.push_id(i,|ui|{
                                ui.checkbox(checked,RichText::new(format!("{}   /   {}",item.group,item.name)).size(16.).color(INK));
                            });
                        }
                    });
                    ("创建图层",rows.iter().any(|(_,s)| *s))
                }
            };
            let r=footer(ui);
            if let Panel::Review(rows)=&panel{
                label(ui.painter(),r.left(),r.center().y, &format!("已选 {} / {}",rows.iter().filter(|(_,s)| *s).count(),rows.len()),15.,ACC);
            }
            let (ok,back)=buttons(ui,r,button,enabled);
            confirm=ok;
            cancel|=back;
        });
        if cancel || resp.should_close() {
            return;
        }
        if let Some(ids) = prune {
            self.parts = Some(Panel::Prune(ids));
            return;
        }
        if !confirm {
            self.parts = Some(panel);
            return;
        }
        let old = self.h.doc.clone();
        match panel {
            Panel::Contours(_) => unreachable!(),
            Panel::Connect => {
                if self.mail.is_none() {
                    self.mail = Mail::open(c.clone()).ok();
                    self.published = 0;
                }
                if let Some(mail) = &self.mail {
                    c.copy_text(format!("请用 $layerink-split 查看层绘会话 {} 的当前底图。按实际可见部件分组，通过 propose 提交候选清单供我勾选。不要调用本地模型，不画线、不保存。",mail.key));
                    self.note("请求已复制，请粘贴给接入的 Agent");
                } else {
                    self.note("无法建立本机会话");
                }
                return;
            }
            Panel::Review(rows) => {
                let width = (self.art.w as f32 / 1300.).clamp(1.5, 10.);
                for (item, checked) in rows.into_iter().rev() {
                    if checked {
                        self.h.doc.add(
                            &item.group,
                            &item.name,
                            PAL[(self.h.doc.next as usize) % 9],
                            width,
                        );
                    }
                }
            }
            Panel::Prune(ids) => {
                for id in ids {
                    let _ = self.h.doc.remove(id);
                }
            }
        }
        self.parts_changed(old);
        self.note("已更新部件    Ctrl+Z 可整批撤销");
    }
}
