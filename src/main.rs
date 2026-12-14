#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod annotations;
mod caption;
use annotations::Kind;
mod canvas;
#[cfg(test)]
mod check;
mod editor;
mod outline;
mod selection;
mod style;
mod transform;
mod ui;
use editor::*;
use egui::*;
use layerink::project::*;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
impl Editor {
    fn keys(&mut self, c: &Context) {
        if self.transform.is_some() {
            self.transform_keys(c);
            return;
        }
        if self.ann.draft.is_some() {
            self.draft_keys(c);
            return;
        }
        if self.dialog()
            || self.drag.is_some()
            || self.selection.pending.is_some()
            || Popup::is_any_open(c)
            || c.wants_keyboard_input()
        {
            return;
        }
        let (mods, keys) = c.input(|i| {
            (
                i.modifiers,
                i.keys_down
                    .iter()
                    .filter(|&&k| i.key_pressed(k))
                    .copied()
                    .collect::<Vec<_>>(),
            )
        });
        for k in keys {
            if mods.command {
                match k {
                    Key::T => self.start_transform(),
                    Key::S => {
                        self.save_ui(mods.shift);
                    }
                    Key::O => self.open_dialog(c),
                    Key::E => self.export_ui(c),
                    Key::Z => self.undo(mods.shift),
                    Key::Y => self.undo(true),
                    Key::J => self.add(true),
                    Key::N => self.add(false),
                    Key::Num0 => self.fit = Some(self.all()),
                    _ => {}
                }
            } else {
                match k {
                    Key::T => self.switch(Tool::Mark(Kind::Text)),
                    Key::R => self.switch(Tool::Mark(Kind::Box)),
                    Key::O => self.switch(Tool::Mark(Kind::Oval)),
                    Key::L => self.switch(Tool::Mark(Kind::Line)),
                    Key::A => self.switch(Tool::Mark(Kind::Arrow)),
                    Key::P => self.switch(Tool::Mark(Kind::Pencil)),
                    Key::M => self.switch(Tool::Mark(Kind::Marker)),
                    Key::V => self.switch(Tool::Pick),
                    Key::G => self.toggle_shade(),
                    Key::N => self.switch(Tool::New),
                    Key::B => self.switch(Tool::Pen),
                    Key::E => self.switch(Tool::Erase),
                    Key::H => self.switch(Tool::Pan),
                    Key::F => self.fit = Some(self.all()),
                    Key::Num1 => self.zoom = 1. / c.pixels_per_point(),
                    Key::S => self.toggle_solo(),
                    Key::Delete => self.delete(),
                    Key::F1 => self.help = true,
                    Key::F2 => self.edit_name(self.h.doc.active),
                    Key::Escape => {
                        self.unpin();
                        self.solo = None;
                        self.show_lines = true;
                        self.filter.clear()
                    }
                    Key::Tab => match self.mode {
                        Tool::Mark(Kind::Box) => self.switch(Tool::Mark(Kind::Oval)),
                        Tool::Mark(Kind::Oval) => self.switch(Tool::Mark(Kind::Box)),
                        Tool::Mark(Kind::Line) => self.switch(Tool::Mark(Kind::Arrow)),
                        Tool::Mark(Kind::Arrow) => self.switch(Tool::Mark(Kind::Line)),
                        Tool::Mark(Kind::Blur) => self.switch(Tool::Mark(Kind::Mosaic)),
                        Tool::Mark(Kind::Mosaic) => self.switch(Tool::Mark(Kind::Blur)),
                        _ => self.show_lines ^= true,
                    },
                    Key::Enter => self.focus(self.h.doc.active),
                    Key::OpenBracket | Key::CloseBracket => {
                        let f = if k == Key::OpenBracket { 0.82 } else { 1.22 };
                        if let Tool::Mark(k) = self.mode {
                            let s = self.ann.size(k);
                            *s = match k {
                                Kind::Text | Kind::Number => (*s * f).clamp(4., 512.),
                                Kind::Mosaic | Kind::Blur | Kind::Marker => {
                                    (*s * f).clamp(1., 350.)
                                }
                                _ => (*s * f).clamp(0.3, 48.),
                            };
                        } else if self.mode == Tool::Erase {
                            self.rubber = (self.rubber * f).clamp(1., 350.)
                        } else {
                            self.pen = (self.pen * f).clamp(0.3, 48.);
                            if self.mode != Tool::New
                                && self
                                    .h
                                    .doc
                                    .selected()
                                    .is_some_and(|l| l.editable().is_ok() && !l.mark.filled())
                            {
                                let old = self.h.doc.clone();
                                self.h.doc.edit(old.active).unwrap().width = self.pen;
                                self.changed(old)
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    fn dialogs(&mut self, c: &Context) {
        if self.ann.text.is_some() {
            self.text_dialog(c);
            return;
        }
        if self.help {
            let response = Modal::new(Id::new("shortcuts")).show(c, |ui| {
                ui.set_width(416.);
                ui.heading("画拆分");
                ui.add_space(10.);
                for (key, desc) in [
                    ("R / O / L / A", "矩形、椭圆、直线、箭头，Shift 约束"),
                    ("P / M / T", "铅笔、马克笔、文字，双击可改文字"),
                    ("折线", "逐点单击，双击或 Enter 完成，Esc 取消"),
                    ("Tab", "切换矩形与椭圆、直线与箭头、两种滤镜"),
                    ("Ctrl + T", "自由变换，框内双击确认，Esc 取消"),
                    ("N", "新分件，靠近起点出现圆环时松手闭合"),
                    ("B  /  E", "修线或橡皮，只改选中图层"),
                    ("V  /  单击彩线", "定位并聚焦部件，Shift 点击切换重叠线"),
                    ("G  /  Esc", "切换 75% 灰色遮罩，或解除聚焦"),
                    ("双击图层", "放大到部件，按 F 查看全图"),
                    ("滚轮  /  空格拖动", "缩放或平移画布，按 1 回到实际像素"),
                    ("S  /  Tab", "独显当前层或在选层时隐藏彩线"),
                    ("F2  /  Delete", "更改名称和分组，或删除图层（也可右键）"),
                    ("[   ]", "调整笔宽或橡皮直径"),
                    ("Ctrl + Z  /  Y", "撤销或重做，变换时只调整本轮操作"),
                    ("Ctrl + S  /  E", "保存可编辑工程或导出可见画面"),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [135., 27.],
                            Label::new(RichText::new(key).color(crate::style::ACC)),
                        );
                        ui.label(desc);
                    });
                }
                ui.add_space(10.);
                ui.label("将 SVG 工程或 PNG、JPEG、WebP 原画拖入窗口即可打开。");
                ui.add_space(10.);
                if ui.button("知道了").clicked() {
                    self.help = false
                }
            });
            if response.should_close() {
                self.help = false
            }
        }
        if let Some((id, mut name, mut group, focus)) = self.rename.take() {
            let mut ok = false;
            let mut cancel = false;
            Modal::new(Id::new("rename")).show(c, |ui| {
                ui.set_width(330.);
                ui.heading("编辑部件");
                ui.add_space(10.);
                ui.label("名称");
                let r = ui.add(
                    TextEdit::singleline(&mut name)
                        .desired_width(f32::INFINITY)
                        .char_limit(64),
                );
                if focus {
                    r.request_focus()
                }
                ui.label("分组");
                ui.add(
                    TextEdit::singleline(&mut group)
                        .desired_width(f32::INFINITY)
                        .char_limit(64),
                );
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    ok = ui.button("确定").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                    cancel =
                        ui.button("取消").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
            if ok && !name.trim().is_empty() && !group.trim().is_empty() {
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
            } else if !cancel {
                self.rename = Some((id, name, group, false))
            }
        }
        if self.pending.is_some() {
            let mut choice = 0;
            Modal::new(Id::new("dirty")).show(c, |ui| {
                ui.heading("保存当前改动？");
                ui.add_space(8.);
                ui.label("继续前可以保存当前彩线工程。");
                ui.add_space(14.);
                ui.horizontal(|ui| {
                    if ui.button("保存并继续").clicked() {
                        choice = 1
                    }
                    if ui.button("放弃改动").clicked() {
                        choice = 2
                    }
                    if ui.button("取消").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        choice = 3
                    }
                });
            });
            if choice > 0 {
                let p = self.pending.take().unwrap();
                if choice == 2 || choice == 1 && self.save_ui(false) {
                    self.execute(p, c)
                }
            }
        }
    }
}
impl eframe::App for Editor {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        if self.first {
            log(&format!(
                "ui_first_update_ms={}",
                self.start.elapsed().as_millis()
            ));
            self.first = false
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            if self.ann.text.is_some() || self.ann.draft.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.note("请先完成标注或按 Esc 取消");
                return;
            }
            if self.transform.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.note("请先确定或取消自由变换");
                return;
            }
            if self.drag.is_some() {
                self.end_line(false)
            }
            if self.h.dirty() || self.export_rx.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if self.export_rx.is_some() {
                    self.note("请等导出完成")
                } else {
                    self.pending = Some(Pending::Quit)
                }
            }
        }
        if !self.dialog()
            && self.transform.is_none()
            && self.ann.draft.is_none()
            && self.drag.is_none()
            && let Some(p) = ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone()))
        {
            self.request(Pending::Open(p), ctx)
        }
        self.keys(ctx);
        self.ui_main(ctx);
        self.dialogs(ctx);
        if self.live_check {
            ctx.request_repaint_after(Duration::from_millis(100));
            if self.start.elapsed() > Duration::from_secs(22) {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
        }
        if (self.qa || self.review) && !self.closing {
            let captured = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(pic) = captured {
                log(&format!(
                    "frame_readback_ms={} size={:?} full={}",
                    self.start.elapsed().as_millis(),
                    pic.size,
                    self.full
                ));
                let raw: Vec<u8> = pic.pixels.iter().flat_map(|p| p.to_array()).collect();
                let _ = image::save_buffer(
                    path_root().join(if self.qa { "qa.png" } else { "review.png" }),
                    &raw,
                    pic.width() as _,
                    pic.height() as _,
                    image::ColorType::Rgba8,
                );
                if self.qa {
                    self.qa = false;
                    self.closing = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close)
                }
                if self.review {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    self.review = false;
                }
            } else {
                self.shots += 1;
                if self.full && self.shots >= 3 {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
                }
                ctx.request_repaint_after(Duration::from_millis(25));
            }
        }
    }
}
fn main() -> eframe::Result {
    let start = Instant::now();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let review = args.iter().any(|s| s == "--review");
    let qa = args.iter().any(|s| s == "--qa");
    let live = cfg!(feature = "test-session") && args.iter().any(|s| s == "--live-check");
    let file = args
        .iter()
        .find(|s| !s.starts_with("--"))
        .map(PathBuf::from)
        .or_else(|| {
            if qa || review || live {
                return None;
            }
            fs::read_to_string(recent())
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
        })
        .unwrap_or_else(sample);
    let path = std::path::absolute(&file).unwrap_or(file);
    let load_job = std::thread::spawn(move || {
        let timer = Instant::now();
        let mut project = load(&path);
        log(&format!("load_ms={}", timer.elapsed().as_millis()));
        if let Ok(ref mut p) = project {
            let bytes = p.art.bytes.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            p.ready = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(bitmap(&bytes, 16384).map_err(|e| e.to_string()));
            });
        }
        (path, project)
    });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/mark.png")).unwrap();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("层绘    ·    彩线分层")
            .with_icon(icon)
            .with_inner_size([1440., 920.])
            .with_min_inner_size([1024., 640.])
            .with_active(!(qa || review || live))
            .with_visible(!(qa || review || live)),
        centered: true,
        vsync: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "LayerInk",
        options,
        Box::new(move |cc| {
            if live {
                cc.egui_ctx
                    .send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            style::init(&cc.egui_ctx);
            let mut pair = load_job.join().unwrap();
            if let Err(ref e) = pair.1 {
                if !qa && !review && !live && pair.0.exists() {
                    rfd::MessageDialog::new()
                        .set_title("层绘 · 无法打开")
                        .set_description(e.to_string())
                        .show();
                }
                if qa || review || live {
                    log(&e.to_string());
                    std::process::exit(1)
                }
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("打开原画或工程", &["jpg", "jpeg", "png", "webp", "svg"])
                    .pick_file()
                {
                    pair = (p.clone(), load(&p))
                } else {
                    std::process::exit(0)
                }
            }
            Ok(Box::new(Editor::new(
                &cc.egui_ctx,
                pair.0,
                pair.1.map_err(|e| std::io::Error::other(e.to_string()))?,
                start,
                review,
                qa,
            )))
        }),
    )
}
