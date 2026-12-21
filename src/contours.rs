//! Combine outlines and review agent-drawn parts without mutating the open document.
mod geometry;
mod preview;

use crate::ui::tree::Mode;
use crate::{dialogs::*, editor::*, parts::Panel, style::*};
use anyhow::{Context as _, Result, ensure};
use egui::*;
use geometry::{Plan, merge, refine, source};
use layerink::{
    agent::{Mail, read},
    model::*,
};
use serde_json::Value;
use std::path::Path;

pub struct Dialog {
    rev: u64,
    main: u64,
    stage: Stage,
    view: preview::View,
    browser: preview::Browser,
}
enum Stage {
    Merge {
        ids: Vec<u64>,
        original: Vec<Layer>,
        result: Result<Plan>,
    },
    Request,
    Review(Plan, Vec<Layer>),
}

impl Dialog {
    fn choose(&mut self, ui: &mut Ui, icons: &Icons, doc: &Doc, main: &Layer) {
        match &mut self.stage {
            Stage::Merge {
                ids,
                original,
                result,
            } => {
                if let Some(id) = self
                    .browser
                    .show(ui, icons, main, &doc.layers, Mode::Merge(ids))
                {
                    if let Some(i) = ids.iter().position(|&key| key == id) {
                        ids.remove(i);
                        original.remove(i);
                    } else if let Ok(layer) = source(doc, id) {
                        ids.push(id);
                        original.push(layer.clone());
                    }
                    *result = merge(doc, ids);
                    self.view = Default::default();
                }
            }
            Stage::Review(plan, layers) => {
                self.browser
                    .show(ui, icons, main, layers, Mode::Review(&plan.to));
            }
            Stage::Request => unreachable!(),
        }
    }

    fn summary(&self) -> (String, Color32) {
        match &self.stage {
            Stage::Merge {
                result: Ok(plan), ..
            } => {
                let n = plan.from.len();
                let loops = plan.to[0].lines.len();
                let auto = if plan.open == 0 {
                    String::new()
                } else {
                    format!("    自动闭合 {} 条开放路径", plan.open)
                };
                (
                    format!("{n} 个部件合成 1 层    ·    {loops} 条闭合外轮廓{auto}"),
                    ACC,
                )
            }
            Stage::Merge {
                result: Err(error),
                ids,
                ..
            } if ids.len() > 1 => (error.to_string(), DANGER),
            Stage::Review(plan, _) => (
                format!("原层将替换为 {} 个子部件    ·    可一次撤销", plan.to.len()),
                ACC,
            ),
            _ => ("请在右侧勾选要合并的部件".into(), MUTED),
        }
    }
}

impl Editor {
    fn stage(&mut self, main: u64, stage: Stage) {
        let selected: &[u64] = match &stage {
            Stage::Merge { ids, .. } => ids,
            _ => &[],
        };
        let browser = preview::Browser::new(self, main, selected);
        self.parts = Some(Panel::Contours(Box::new(Dialog {
            browser,
            rev: self.h.rev,
            main,
            stage,
            view: Default::default(),
        })));
    }

    fn begin_merge(&mut self, ids: Vec<u64>) -> Result<()> {
        let main = *ids.first().context("请选择主层")?;
        // Strokes are shared via Arc. Snapshot the selected layers once, not on each redraw.
        let original = ids
            .iter()
            .map(|&id| source(&self.h.doc, id).cloned())
            .collect::<Result<_>>()?;
        let result = merge(&self.h.doc, &ids);
        self.stage(
            main,
            Stage::Merge {
                ids,
                original,
                result,
            },
        );
        Ok(())
    }

    pub fn reviewing_refine(&self) -> bool {
        matches!(&self.parts, Some(Panel::Contours(d)) if matches!(&d.stage, Stage::Review(..)))
    }

    pub fn offer_refine(&mut self, id: u64, parts: &Value) -> Result<usize> {
        let plan = refine(&self.h.doc, id, parts)?;
        let count = plan.to.len();
        let proposed = plan.clone().apply(&self.h.doc)?;
        self.stage(id, Stage::Review(plan, proposed.layers));
        Ok(count)
    }

    fn read_proposal(&mut self, path: &Path, target: Option<u64>) -> Result<()> {
        let req = read(path)?;
        let id = req["id"].as_u64().context("建议文件缺少图层 id")?;
        ensure!(target.is_none_or(|t| t == id), "建议文件与当前图层不匹配");
        ensure!(
            req["rev"].as_u64() == Some(self.h.rev),
            "工程版本不匹配，请重新获取建议"
        );
        self.offer_refine(id, &req["parts"])?;
        Ok(())
    }

    // CLI previews use the same confirmation dialog and cannot auto-apply.
    pub fn contour_args(&mut self) -> Result<()> {
        for arg in std::env::args() {
            if let Some(ids) = arg.strip_prefix("--merge=") {
                let mut list = vec![];
                for value in ids.split(',') {
                    let id = value.parse::<u64>()?;
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
                return self.begin_merge(list);
            }
            if let Some(path) = arg.strip_prefix("--refine=") {
                return self.read_proposal(Path::new(path), None);
            }
        }
        Ok(())
    }

    pub fn contour_buttons(&mut self, ui: &mut Ui, r: Rect) {
        let id = self.h.doc.active;
        let w = (r.width() - 8.) * 0.5;
        for (i, key, title, hint) in [
            (
                0,
                "contour-merge",
                "合并",
                "以当前层为主层，勾选要合并的部件",
            ),
            (
                1,
                "contour-refine",
                "拆细",
                "先查看子部件彩线，再确认替换原层",
            ),
        ] {
            let b = rect(r.left() + i as f32 * (w + 8.), r.top(), w, r.height());
            if action(ui, key, b, title, Tone::Secondary, true)
                .on_hover_text(hint)
                .clicked()
            {
                if let Err(err) = source(&self.h.doc, id) {
                    self.note(err.to_string());
                } else if i == 0 {
                    if let Err(err) = self.begin_merge(self.selected_layers()) {
                        self.note(err.to_string());
                    }
                } else {
                    self.stage(id, Stage::Request);
                }
            }
        }
    }

    fn copy_refine(&mut self, c: &Context, id: u64) -> Result<()> {
        if self.mail.is_none() {
            self.mail = Some(Mail::open(c.clone())?);
            self.published = 0;
        }
        let mail = self.mail.as_ref().context("无法建立本机会话")?;
        let rev = self.h.rev;
        let helper = std::env::current_exe()?.with_file_name("层绘助手.exe");
        c.copy_text(format!(r#"请用 $layerink-split 给层绘会话 {key} 的图层 {id} 做拆细建议。先核对 sessions、inspect(id={id}) 的版本 {rev} 并查看 artwork。仅按该层原有轮廓与原画可见结构划分，覆盖原部件，保留必要的遮挡延伸。每个子部件用原图坐标绘制一条闭合 SVG 贝塞尔路径。用 layerink_refine 提交预览，参数 session="{key}", rev={rev}, id={id}, parts 为 2 至 32 个含 name 和 d 的对象。若无此 MCP 工具，用本机「{helper}」的 live {key} 请求文件.json，提交 {{"action":"refine","rev":{rev},"id":{id},"parts":[{{"name":"子部件名","d":"M… C… Z"}},…]}}。只提交建议，等我在层绘确认。不要调用本地识别模型，不要 apply 或保存工程。"#, key=mail.key, helper=helper.display()));
        self.note("已复制拆细请求，请粘贴给 AI 助手");
        Ok(())
    }

    fn commit_plan(&mut self, rev: u64, plan: Plan) -> Result<()> {
        ensure!(rev == self.h.rev, "工程已更改，请重新预览");
        let split = plan.to.len() > 1;
        let bounds = plan
            .to
            .iter()
            .fold(Rect::NOTHING, |b, l| b.union(l.bounds()));
        let next = plan.apply(&self.h.doc)?;
        let old = std::mem::replace(&mut self.h.doc, next);
        self.parts_changed(old);
        self.fit = Some(bounds.expand(bounds.size().max_elem() * 0.35 + 12.));
        if split {
            self.switch(Tool::Pick);
            self.unpin();
        } else {
            self.start_nodes(None);
        }
        self.note(if split {
            "已拆细    Ctrl+Z 可恢复原层"
        } else {
            "已合并外轮廓    Ctrl+Z 可恢复原层"
        });
        Ok(())
    }

    pub fn contours_dialog(&mut self, c: &Context, mut dialog: Dialog) {
        let Ok(main) = source(&self.h.doc, dialog.main) else {
            return;
        };
        let id = main.id;
        let mut cancel = false;
        let mut ok = false;
        let mut file = None;
        let request = matches!(dialog.stage, Stage::Request);
        let merging = matches!(dialog.stage, Stage::Merge { .. });
        let (title, icon, width) = match dialog.stage {
            Stage::Merge { .. } => ("合并外轮廓", "layers", 828.),
            Stage::Request => ("AI 拆细", "agent", 492.),
            Stage::Review(..) => ("确认拆细建议", "agent", 828.),
        };
        let all = self.all();
        let resp = modal("contours", self.shade).show(c, |ui| {
            cancel = head(ui, &self.icons, &mut self.shade, width, icon, title);
            let (name, ready) = if request {
                (preview::request(ui, main, self.mail.is_none()), true)
            } else {
                let height = (c.screen_rect().height() - 262.).clamp(310., 448.);
                let b = row(ui, height);
                let mut side = region(ui, rect(b.right() - 290., b.top(), 290., height));
                let left = rect(b.left(), b.top(), b.width() - 312., height);
                dialog.choose(&mut side, &self.icons, &self.h.doc, main);
                let ready = dialog
                    .view
                    .draw(ui, left, self.img.as_ref(), all, &dialog.stage, main);
                (
                    if merging {
                        "确认合并"
                    } else {
                        "执行拆细"
                    },
                    ready,
                )
            };
            let r = footer(ui);
            if request {
                let button = rect(r.left(), r.top(), 168., r.height());
                if action(
                    ui,
                    "refine-file",
                    button,
                    "读取建议文件…",
                    Tone::Quiet,
                    true,
                )
                .clicked()
                {
                    file = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file();
                }
            } else {
                let (msg, tint) = dialog.summary();
                let clip = Rect::from_min_max(r.min, r.max - vec2(244., 0.));
                label(
                    &ui.painter_at(clip),
                    r.left(),
                    r.center().y,
                    &msg,
                    15.,
                    tint,
                );
            }
            let (apply, back) = buttons(ui, r, name, ready);
            ok = apply && ready;
            cancel |= back;
        });
        if cancel || resp.should_close() {
            return;
        }
        let result = if let Some(path) = file {
            self.read_proposal(&path, Some(id))
        } else if ok {
            match dialog.stage {
                Stage::Request => self.copy_refine(c, id),
                Stage::Merge {
                    result: Ok(plan), ..
                }
                | Stage::Review(plan, _) => self.commit_plan(dialog.rev, plan),
                _ => return,
            }
        } else {
            self.parts = Some(Panel::Contours(Box::new(dialog)));
            return;
        };
        if let Err(err) = result {
            self.note(err.to_string());
        }
    }
}
