#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod annotations;
mod caption;
use annotations::Kind;
mod canvas;
#[cfg(test)]
mod check;
mod contours;
mod delivery;
mod dialogs;
mod editor;
mod layer_ops;
mod nodes;
mod outline;
mod parts;
mod picker;
mod selection;
mod shade;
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
    fn drop_file(&mut self, ctx: &Context) {
        if !self.dialog()
            && self.transform.is_none()
            && self.ann.draft.is_none()
            && self.drag.is_none()
            && !self.nodes.dragging()
            && self.selection.pending.is_none()
            && self.width_start.is_none()
            && let Some(p) = ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone()))
        {
            self.request(Pending::Open(p), ctx)
        }
    }
    fn keys(&mut self, c: &Context) {
        if Popup::is_any_open(c) || DragAndDrop::has_any_payload(c) {
            return;
        }
        if self.transform.is_some() {
            self.transform_keys(c);
            return;
        }
        if self.ann.draft.is_some() {
            self.draft_keys(c);
            return;
        }
        if self.nodes.dragging() {
            if c.input(|i| i.key_pressed(Key::Escape)) {
                self.switch(Tool::Pick)
            } else if c.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) {
                self.nodes = Default::default();
                self.note("已取消本次拖动");
            }
            return;
        }
        if self.dialog()
            || self.drag.is_some()
            || self.selection.pending.is_some()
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
                    Key::D => self.start_nodes(None),
                    Key::V => self.switch(Tool::Pick),
                    Key::G => self.toggle_shade(),
                    Key::N => self.switch(Tool::New),
                    Key::B => self.switch(Tool::Pen),
                    Key::E => self.switch(Tool::Erase),
                    Key::H => self.switch(Tool::Pan),
                    Key::F => self.fit = Some(self.all()),
                    Key::Num1 => self.zoom = 1. / c.pixels_per_point(),
                    Key::S => self.toggle_solo(),
                    Key::Delete if self.mode == Tool::Nodes => self.delete_node(),
                    Key::Delete => self.delete(),
                    Key::F1 => self.help = true,
                    Key::F2 => self.edit_name(self.h.doc.active),
                    Key::Escape if self.mode == Tool::Nodes => self.switch(Tool::Pick),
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
            if self.importing.is_some() || self.import_error.is_some() {
                self.importing = None;
                self.import_error = None;
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                return;
            }
            if self.delivery.is_some()
                || self.parts.is_some()
                || self.rename.is_some()
                || self.help
                || self.pending.is_some()
            {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                return;
            }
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
            if self.nodes.dragging() {
                self.switch(Tool::Pick);
            }
            if self.drag.is_some() {
                self.end_line(false)
            }
            if self.h.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.pending = Some(Pending::Quit)
            }
        }
        self.drop_file(ctx);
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
                if self.full
                    && self.shots >= 3
                    && !self
                        .delivery
                        .as_ref()
                        .is_some_and(delivery::Panel::checking)
                {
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
            .with_title("层绘    ·    彩线分层    /    贝塞尔与部件编辑版    ·    分组导出")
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
                    .add_filter("彩线工程或底图", OPEN_TYPES)
                    .add_filter("Photoshop 合成图", &["psd"])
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
