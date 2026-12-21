use crate::{layer_ops::Rename, style::*};
use anyhow::{Context as AnyCtx, Result, bail, ensure};
use egui::*;
use layerink::{agent::*, model::*, project::*};
use serde_json::{Value as V, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Instant, SystemTime},
};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Mark(crate::annotations::Kind),
    Pick,
    Nodes,
    New,
    Pen,
    Erase,
    Pan,
}
pub enum Pending {
    Open(PathBuf),
    Quit,
}
pub struct Drag {
    pub before: Doc,
    pub last: P,
    pub changed: bool,
    pub mode: Tool,
    pub id: u64,
}
pub struct PsdImport {
    // Dropping the job invalidates the decoder's weak reference.
    _active: std::sync::Arc<()>,
    pub path: PathBuf,
    pub started: Instant,
    pub rx: mpsc::Receiver<Result<Project, String>>,
}
pub struct Editor {
    pub importing: Option<PsdImport>,
    pub import_error: Option<String>,
    pub ann: crate::annotations::Annotations,
    pub nodes: crate::nodes::Nodes,
    pub transform: Option<crate::transform::Transform>,
    pub shade: crate::shade::Shade,
    pub selection: crate::selection::Selection,
    pub h: History,
    pub art: Art,
    pub source: PathBuf,
    pub path: Option<PathBuf>,
    pub stamp: Option<(SystemTime, u64)>,
    pub img: Option<TextureHandle>,
    pub rx: Option<mpsc::Receiver<Result<ColorImage, String>>>,
    pub logo: TextureHandle,
    pub icons: Icons,
    pub zoom: f32,
    pub pivot: P,
    pub fit: Option<Rect>,
    pub mode: Tool,
    pub pen: f32,
    pub rubber: f32,
    pub ink: u32,
    pub drag: Option<Drag>,
    pub hidden: HashSet<String>,
    pub solo: Option<u64>,
    pub reveal: bool,
    pub filter: String,
    pub parts: Option<crate::parts::Panel>,
    pub rename: Option<(Rename, String, String, bool)>,
    pub toast: (String, Instant),
    pub pending: Option<Pending>,
    pub closing: bool,
    pub mail: Option<Mail>,
    pub published: u64,
    pub qa: bool,
    pub review: bool,
    pub live_check: bool,
    pub shots: usize,
    pub start: Instant,
    pub first: bool,
    pub full: bool,
    pub delivery: Option<crate::delivery::Panel>,
    pub width_start: Option<Doc>,
    pub show_lines: bool,
    pub help: bool,
}
pub fn sample() -> PathBuf {
    let beside_exe = std::env::current_exe().unwrap().with_file_name("demo.svg");
    if beside_exe.is_file() {
        beside_exe
    } else {
        PathBuf::from("assets/demo.svg")
    }
}
pub fn recent() -> PathBuf {
    path_root().join("last.txt")
}
fn remember(p: &Path) {
    let _ = fs::create_dir_all(path_root());
    let _ = fs::write(recent(), p.to_string_lossy().as_bytes());
}
pub fn bitmap(b: &[u8], max: u32) -> Result<ColorImage> {
    let mut img = image::load_from_memory(b)?;
    if img.width() > max || img.height() > max {
        img = img.thumbnail(max, max)
    }
    let (w, h) = (img.width(), img.height());
    let pixels = if img.color().has_alpha() {
        ColorImage::from_rgba_unmultiplied([w as _, h as _], &img.into_rgba8())
    } else {
        ColorImage::from_rgb([w as _, h as _], &img.into_rgb8())
    };
    Ok(pixels)
}
pub fn log(s: &str) {
    let _ = fs::create_dir_all(path_root());
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path_root().join("run.log"))
    {
        let _ = writeln!(f, "{s}");
    }
}
impl Editor {
    pub fn new(
        c: &Context,
        source: PathBuf,
        p: Project,
        start: Instant,
        review: bool,
        qa: bool,
    ) -> Self {
        let h = History::new(p.doc);
        let logo = c.load_texture(
            "icon",
            bitmap(include_bytes!("../assets/mark.png"), 256).unwrap(),
            TextureOptions::LINEAR,
        );
        let mut s = Self {
            importing: None,
            import_error: None,
            ann: Default::default(),
            nodes: Default::default(),
            transform: None,
            shade: if cfg!(test) {
                Default::default()
            } else {
                crate::shade::Shade::load(&path_root().join("shade.json"))
            },
            selection: Default::default(),
            h,
            art: p.art,
            source: source.clone(),
            path: p.native.then_some(source.clone()),
            stamp: stamp(&source),
            img: None,
            rx: None,
            logo,
            icons: Icons::new(),
            zoom: 1.,
            pivot: P::ZERO,
            fit: None,
            mode: Tool::Pen,
            pen: 4.,
            rubber: 24.,
            ink: PAL[0],
            drag: None,
            hidden: HashSet::new(),
            solo: None,
            reveal: false,
            filter: String::new(),
            parts: None,
            rename: None,
            toast: (p.note, Instant::now()),
            pending: None,
            closing: false,
            mail: None,
            published: 0,
            qa,
            review,
            live_check: cfg!(feature = "test-session")
                && std::env::args().any(|s| s == "--live-check"),
            shots: 0,
            start,
            first: true,
            full: false,
            delivery: None,
            width_start: None,
            show_lines: true,
            help: false,
        };
        s.reset(c, p.ready);
        if !cfg!(test)
            && let Some(id) =
                std::env::args().find_map(|a| a.strip_prefix("--nodes=")?.parse::<u64>().ok())
            && s.h.doc.get(id).is_ok()
        {
            s.focus(id);
            s.start_nodes(None);
            // Leave context around the selected contour and space for the handles.
            s.fit = s.fit.map(|r| r.expand(r.size().max_elem() * 0.35));
        }
        if !cfg!(test)
            && std::env::args().any(|a| {
                matches!(a.as_str(), "--export=groups" | "--export=feishu")
                    || (qa && a == "--qa-export")
            })
        {
            s.delivery = Some(crate::delivery::Panel::preview(&s));
        }
        if !cfg!(test)
            && let Err(err) = s.contour_args()
        {
            s.note(err.to_string());
        }
        if qa
            && let Some(ids) =
                std::env::args().find_map(|s| s.strip_prefix("--qa-rows=").map(str::to_owned))
        {
            for id in ids.split(',').filter_map(|v| v.parse().ok()) {
                if s.h.doc.get(id).is_ok() {
                    s.pick_row(
                        id,
                        if s.selection.pinned.is_some() {
                            Modifiers::CTRL
                        } else {
                            Modifiers::NONE
                        },
                    );
                }
            }
            s.reveal = true;
        }
        if qa && std::env::args().any(|s| s == "--qa-tools") {
            s.switch(Tool::Mark(crate::annotations::Kind::Arrow))
        }
        if qa
            && let Some(id) =
                std::env::args().find_map(|a| a.strip_prefix("--qa-pick=")?.parse().ok())
        {
            s.pin(id, true);
            if std::env::args().any(|s| s == "--qa-transform") {
                s.start_transform()
            }
        }
        s
    }
    pub fn reset(
        &mut self,
        c: &Context,
        ready: Option<mpsc::Receiver<Result<ColorImage, String>>>,
    ) {
        self.ann = Default::default();
        self.ann.next = self
            .h
            .doc
            .layers
            .iter()
            .filter_map(|l| {
                if let layerink::markup::Mark::Number(n) = l.mark {
                    Some(n.saturating_add(1).min(9999))
                } else {
                    None
                }
            })
            .max()
            .unwrap_or(1);
        self.img = None;
        self.transform = None;
        self.nodes = Default::default();
        self.selection = Default::default();
        self.full = false;
        self.drag = None;
        self.width_start = None;
        self.filter.clear();
        self.solo = None;
        self.parts = None;
        self.rename = None;
        self.show_lines = true;
        self.zoom = 1.;
        self.hidden.clear();
        let first = self
            .h
            .doc
            .selected()
            .map(|l| l.group.clone())
            .unwrap_or_default();
        for l in &self.h.doc.layers {
            if l.group != first {
                self.hidden.insert(l.group.clone());
            }
        }
        self.select(self.h.doc.active);
        self.reveal = false;
        self.published = 0;
        self.mail = if self.live_check && !cfg!(test) {
            Mail::open(c.clone()).ok()
        } else {
            None
        };
        let max = c.input(|i| i.max_texture_side) as u32;
        if let Some(rc) = ready {
            self.rx = Some(rc)
        } else {
            let bytes = self.art.bytes.clone();
            let (tx, rx) = mpsc::channel();
            let ctx = c.clone();
            std::thread::spawn(move || {
                let _ = tx.send(bitmap(&bytes, max).map_err(|e| e.to_string()));
                ctx.request_repaint();
            });
            self.rx = Some(rx);
        }
        if let Some(t) = &self.art.thumb {
            if let Ok(im) = bitmap(t, max) {
                self.img = Some(c.load_texture("draft", im, TextureOptions::LINEAR))
            }
        }
        self.mode = if self.h.doc.layers.is_empty() {
            self.ink = PAL[0];
            self.pen = (self.art.w as f32 / 1300.).clamp(1.5, 10.);
            Tool::New
        } else if self
            .h
            .doc
            .layers
            .iter()
            .any(|l| l.visible && !l.lines.is_empty())
        {
            Tool::Pick
        } else {
            Tool::Pen
        };
        self.fit = Some(self.all());
        if !self.qa && !self.review && !self.live_check && self.source.exists() && !cfg!(test) {
            remember(&self.source)
        }
    }
    pub fn all(&self) -> Rect {
        rect(0., 0., self.art.w as _, self.art.h as _)
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.toast = (s.into(), Instant::now())
    }
    pub fn select(&mut self, id: u64) {
        self.selection.extra.clear();
        self.selection.anchor = None;
        if self.selection.pinned.is_some_and(|x| x != id) {
            self.unpin()
        }
        if let Ok(l) = self.h.doc.get(id) {
            self.ink = l.color;
            self.pen = l.width;
            self.hidden.remove(&l.group);
            self.h.doc.active = id;
            self.selection.row = None;
            self.reveal = true;
            if self.solo.is_some() {
                self.solo = Some(id)
            }
        }
    }
    pub fn focus(&mut self, id: u64) {
        self.pin(id, true);
        if let Ok(l) = self.h.doc.get(id) {
            let b = l.bounds();
            if b.is_finite() {
                self.fit = Some(b.expand(b.width().max(b.height()) * 0.18 + 14.));
            }
        }
    }
    pub fn changed(&mut self, old: Doc) {
        self.h.record(old);
        self.published = 0;
    }
    pub fn undo(&mut self, redo: bool) {
        if self.drag.is_some() {
            return;
        }
        let before = self.h.mark;
        if self.h.step(redo) {
            let number_step = if redo { self.h.mark } else { before };
            if let Some(&(_, n)) = self
                .ann
                .numbers
                .iter()
                .find(|(mark, _)| *mark == number_step)
            {
                self.ann.next = if redo { (n + 1).min(9999) } else { n };
            }
            self.solo = None;
            self.select(self.h.doc.active);
            self.note(if redo { "已重做" } else { "已撤销" })
        }
    }
    pub fn delete(&mut self) {
        self.delete_layer(self.h.doc.active)
    }
    pub fn delete_layer(&mut self, id: u64) {
        let d = self.h.doc.clone();
        match self.h.doc.remove(id) {
            Ok(()) => {
                self.selection.extra.remove(&id);
                if d.active == id {
                    self.solo = None;
                    self.select(self.h.doc.active);
                }
                self.changed(d);
                self.note("图层已删除    Ctrl+Z 撤销")
            }
            Err(e) => self.note(e.to_string()),
        }
    }
    pub fn add(&mut self, copy: bool) {
        if !copy {
            let g = self.h.doc.selected().map_or("自定义", |l| l.group.as_str());
            self.rename = Some((
                Rename::Layer(0),
                format!("新部件 {}", self.h.doc.next),
                g.into(),
                true,
            ));
            return;
        }
        let Some(mut layer) = self.h.doc.selected().cloned() else {
            return;
        };
        let old = self.h.doc.clone();
        let id = self
            .h
            .doc
            .add(&layer.group, &layer.name, layer.color, layer.width);
        layer.id = id;
        layer.name += " 副本";
        layer.locked = false;
        layer.visible = true;
        *self.h.doc.edit(id).unwrap() = layer;
        self.parts_changed(old);
    }
    pub fn edit_name(&mut self, id: u64) {
        if let Ok(l) = self.h.doc.get(id) {
            if l.locked {
                self.note("图层已锁定，请先解锁");
                return;
            }
            self.rename = Some((Rename::Layer(id), l.name.clone(), l.group.clone(), true))
        }
    }
    pub fn save(&mut self, ask: bool) -> Result<bool> {
        let path = if !ask { self.path.clone() } else { None };
        let (p, expected) = if let Some(p) = path {
            (p, self.stamp)
        } else {
            let Some(mut p) = rfd::FileDialog::new()
                .add_filter("层绘工程", &["svg"])
                .set_file_name(format!(
                    "{} · 拆分.svg",
                    self.source
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                ))
                .save_file()
            else {
                return Ok(false);
            };
            p.set_extension("svg");
            ensure!(
                p != self.source || self.path.is_some(),
                "导入的原稿需换名另存"
            );
            let st = stamp(&p);
            if self.path.as_ref() == Some(&p) {
                ensure!(st == self.stamp, "工程已在外部更新，请换名保存")
            };
            if st.is_some() {
                ensure!(load(&p).is_ok_and(|q| q.native), "请另存，避免覆盖原素材")
            }
            (p, st)
        };
        if self.art.thumb.is_none() && self.art.mime == "jpeg" {
            thumbnail(&mut self.art)?
        }
        save(&p, &self.art, &self.h.doc, expected)?;
        self.stamp = stamp(&p);
        self.path = Some(p.clone());
        self.source = p.clone();
        self.h.saved = self.h.mark;
        self.published = 0;
        if !self.qa && !self.live_check && !cfg!(test) {
            remember(&p)
        }
        self.note("工程已保存");
        Ok(true)
    }
    pub fn save_ui(&mut self, ask: bool) -> bool {
        match self.save(ask) {
            Ok(b) => b,
            Err(e) => {
                self.note(e.to_string());
                false
            }
        }
    }
    pub fn open_dialog(&mut self, c: &Context) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("彩线工程或底图", OPEN_TYPES)
            .add_filter("Photoshop 合成图", &["psd"])
            .pick_file()
        {
            self.request(Pending::Open(p), c)
        }
    }
    pub fn request(&mut self, p: Pending, c: &Context) {
        if self.h.dirty() {
            self.pending = Some(p)
        } else {
            self.execute(p, c)
        }
    }
    fn opened(&mut self, path: PathBuf, p: Project, c: &Context) {
        self.stamp = stamp(&path);
        self.path = p.native.then(|| path.clone());
        self.source = path;
        self.art = p.art;
        self.h = History::new(p.doc);
        self.note(p.note);
        self.reset(c, p.ready)
    }
    pub fn execute(&mut self, p: Pending, c: &Context) {
        match p {
            Pending::Quit => {
                self.closing = true;
                c.send_viewport_cmd(ViewportCommand::Close)
            }
            Pending::Open(path) if is_psd(&path) => {
                // Do not replace the open document until the composite is ready.
                let (tx, rx) = mpsc::channel();
                let active = std::sync::Arc::new(());
                let weak = std::sync::Arc::downgrade(&active);
                self.importing = Some(PsdImport {
                    _active: active,
                    path: path.clone(),
                    started: Instant::now(),
                    rx,
                });
                let ctx = c.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(
                        load_with_cancel(&path, || weak.strong_count() == 0)
                            .map_err(|e| e.to_string()),
                    );
                    ctx.request_repaint();
                });
            }
            Pending::Open(path) => match load(&path) {
                Ok(p) => self.opened(path, p, c),
                Err(e) => self.note(format!("打开失败  {e}")),
            },
        }
    }
    pub fn agent_action(&mut self, v: &V) -> Result<V> {
        let action = v["action"].as_str().unwrap_or("inspect");
        let mut ret = json!({"ok":true});
        match action {
            "inspect" | "status" => {
                if action == "inspect" {
                    ret = describe(
                        &self.h.doc,
                        &self.art,
                        &self.source,
                        v["detail"] == true,
                        v["id"].as_u64(),
                    );
                }
            }
            "artwork" | "preview" | "propose" | "refine" | "apply" | "undo" | "redo" | "save"
            | "focus" | "pick" | "unpin" => {
                ensure!(
                    self.transform.is_none()
                        && self.ann.text.is_none()
                        && self.ann.draft.is_none()
                        && self.drag.is_none()
                        && !self.nodes.dragging()
                        && self.selection.pending.is_none()
                        && self.width_start.is_none()
                        && self.importing.is_none()
                        && self.import_error.is_none()
                        && self.pending.is_none()
                        && self.parts.is_none()
                        && self.delivery.is_none()
                        && self.rename.is_none()
                        && !self.help,
                    "用户正在编辑，请稍后重试"
                );
                ensure!(
                    v["rev"].as_u64() == Some(self.h.rev),
                    "版本已变，请重新读取"
                );
                match action {
                    "artwork" => ret["png"] = json!(self.artwork_preview()?),
                    "preview" => {
                        ret["png"] = json!(layerink::project::preview(&self.art, &self.h.doc)?)
                    }
                    "refine" => {
                        let id = v["id"].as_u64().context("请指定拆细图层 id")?;
                        ret["suggested"] = json!(self.offer_refine(id, &v["parts"])?);
                    }
                    "propose" => ret["suggested"] = json!(self.suggest(&v["parts"])?),
                    "apply" => {
                        let old = self.h.doc.clone();
                        let doc = apply(&old, v)?;
                        self.h.doc = doc;
                        self.changed(old);
                        self.select(self.h.doc.active);
                        self.note("Agent 已更新图层    Ctrl+Z 可整批撤销");
                    }
                    "save" => {
                        ensure!(self.path.is_some(), "请先在界面中保存为本地工程");
                        self.save(false)?;
                    }
                    "unpin" => self.unpin(),
                    "pick" => {
                        let id = v["id"].as_u64().context("缺少 id")?;
                        self.h.doc.get(id)?;
                        self.pin(id, true);
                    }
                    "focus" => {
                        let id = v["id"].as_u64().context("缺少 id")?;
                        self.h.doc.get(id)?;
                        self.filter.clear();
                        self.focus(id)
                    }
                    _ => self.undo(action == "redo"),
                }
            }
            _ => bail!("不支持此动作"),
        };
        ret["pending_suggestions"] =
            json!(matches!(&self.parts, Some(crate::parts::Panel::Review(_))));
        ret["pending_refine"] = json!(self.reviewing_refine());
        ret["transforming"] = json!(self.transform.is_some());
        ret["rev"] = json!(self.h.rev);
        ret["dirty"] = json!(self.h.dirty());
        ret["active"] = json!(self.h.doc.active);
        ret["pinned"] = json!(self.picked());
        ret["shade"] = json!(self.focused_id().map(|_| self.shade.strength as f64 / 100.));
        ret["shade_lightness"] = json!(self.shade.lightness as f64 / 100.);
        ret["row_visible"] = json!(self.selection.row.is_some());
        ret["path"] = json!(self.source);
        ret["count"] = json!(self.h.doc.layers.len());
        Ok(ret)
    }
    pub fn poll(&mut self, c: &Context) {
        if let Some(job) = self.importing.take() {
            match job.rx.try_recv() {
                Ok(Ok(project)) => self.opened(job.path, project, c),
                Ok(Err(msg)) => self.import_error = Some(msg),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.import_error = Some("PSD 读取中断，请重试。".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.importing = Some(job);
                    c.request_repaint_after(std::time::Duration::from_millis(60));
                }
            }
        }
        if let Some(r) = self.rx.as_ref().and_then(|x| x.try_recv().ok()) {
            self.rx = None;
            match r {
                Ok(mut img) => {
                    let max = c.input(|i| i.max_texture_side);
                    if img.width().max(img.height()) > max {
                        if let Ok(sm) = bitmap(&self.art.bytes, max as u32) {
                            img = sm;
                        }
                    }
                    log(&format!("texture={:?} max={max}", img.size));
                    self.img = Some(c.load_texture("art", img, TextureOptions::LINEAR));
                    self.full = true;
                    log(&format!(
                        "full_texture_submitted_ms={}",
                        self.start.elapsed().as_millis()
                    ))
                }
                Err(s) => self.note(s),
            }
        }
        if self.rx.is_some() {
            c.request_repaint_after(std::time::Duration::from_millis(15))
        }
        if let Some((reply, v)) = self.mail.as_ref().and_then(|m| m.rx.try_recv().ok()) {
            let msg = self
                .agent_action(&v)
                .unwrap_or_else(|e| json!({"error":e.to_string(),"rev":self.h.rev}));
            let _ = put(&reply, &msg);
            c.request_repaint();
        }
        if let Some(m) = &self.mail {
            if self.published != self.h.rev && m.publish(&self.source, &self.h).is_ok() {
                self.published = self.h.rev
            }
        }
    }
}
