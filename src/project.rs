use crate::{
    markup::{Mark, Source, patch},
    model::*,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use image::ImageReader;
use roxmltree::Node;
use std::{
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
#[derive(Clone)]
pub struct Art {
    pub bytes: Arc<Vec<u8>>,
    pub w: u32,
    pub h: u32,
    pub mime: &'static str,
    pub thumb: Option<Arc<Vec<u8>>>,
}
pub struct Project {
    pub art: Art,
    pub doc: Doc,
    pub native: bool,
    pub note: String,
    pub ready: Option<std::sync::mpsc::Receiver<Result<egui::ColorImage, String>>>,
}
fn art(bytes: Vec<u8>) -> Result<Art> {
    let mime = match image::guess_format(&bytes)? {
        image::ImageFormat::Jpeg => "jpeg",
        image::ImageFormat::Png => "png",
        image::ImageFormat::WebP => "webp",
        _ => bail!("请使用 PNG、JPEG 或 WebP"),
    };
    let (w, h) = ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()?
        .into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && w as u64 * h as u64 <= 120_000_000,
        "底图尺寸超出范围"
    );
    Ok(Art {
        bytes: Arc::new(bytes),
        w,
        h,
        mime,
        thumb: None,
    })
}
fn attr<'a, 'b>(n: Node<'a, 'b>, k: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == k).map(|a| a.value())
}
fn label(n: Node<'_, '_>) -> String {
    attr(n, "label")
        .or_else(|| {
            n.children()
                .find(|q| q.has_tag_name("title"))
                .and_then(|q| q.text())
        })
        .unwrap_or("")
        .trim()
        .to_owned()
}
fn visible(n: Node<'_, '_>) -> bool {
    !n.ancestors().any(|q| {
        attr(q, "display") == Some("none")
            || attr(q, "style").is_some_and(|v| v.replace(' ', "").contains("display:none"))
    })
}
fn inherits<'a, 'b>(n: Node<'a, 'b>, k: &str) -> Option<&'a str> {
    n.ancestors().find_map(|q| attr(q, k))
}
pub const OPEN_TYPES: &[&str] = &["svg", "psd", "png", "jpg", "jpeg", "webp"];
pub fn is_psd(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("psd"))
}
pub fn load(p: &Path) -> Result<Project> {
    load_with_cancel(p, || false)
}
pub fn load_with_cancel(p: &Path, cancelled: impl Fn() -> bool) -> Result<Project> {
    let (bytes, note) = if is_psd(p) {
        crate::psd::composite(p, cancelled)?
    } else {
        ensure!(p.metadata()?.len() < 450_000_000, "工程过大");
        let data = fs::read(p).with_context(|| format!("无法打开 {}", p.display()))?;
        if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("svg")) {
            return parse(std::str::from_utf8(&data)?);
        }
        (data, "已载入原画，可直接绘制第一个部件")
    };
    let art = art(bytes)?;
    let doc = Doc::default();
    Ok(Project {
        art,
        doc,
        native: false,
        ready: None,
        note: note.into(),
    })
}
pub fn parse(xml: &str) -> Result<Project> {
    let tree = roxmltree::Document::parse(xml)?;
    let root = tree.root_element();
    let native = attr(root, "data-layerink") == Some("1");
    let img = tree
        .descendants()
        .find(|n| n.has_tag_name("image"))
        .context("请打开带内嵌原画的彩线 SVG")?;
    let data = attr(img, "href").context("缺少底图")?;
    ensure!(data.starts_with("data:image/"), "仅支持内嵌原画");
    let bytes = B64.decode(data.split_once("base64,").context("底图编码无效")?.1.trim())?;
    let mut art = art(bytes)?;
    if native {
        art.thumb = tree
            .descendants()
            .find(|n| n.has_tag_name("metadata"))
            .and_then(|n| n.text())
            .and_then(|s| B64.decode(s.trim()).ok())
            .map(Arc::new)
    }
    let iw = attr(img, "width")
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(art.w as f32);
    let scale = art.w as f32 / iw;
    ensure!(scale.is_finite() && scale > 0., "底图比例错误");
    let mut doc = Doc {
        bg: visible(img),
        ..Default::default()
    };
    if native {
        for n in tree
            .descendants()
            .filter(|n| n.has_tag_name("g") && attr(*n, "data-key").is_some())
        {
            let id = attr(n, "data-key").unwrap().parse::<u64>()?;
            ensure!(
                (1..1_000_000_000).contains(&id) && doc.index(id).is_none(),
                "图层编号冲突"
            );
            let mut l = Layer::new(
                id,
                attr(n, "data-folder").unwrap_or("分件"),
                &label(n),
                parse_color(attr(n, "stroke").unwrap_or("#ffeb00"))?,
                attr(n, "stroke-width").unwrap_or("4").parse()?,
            );
            ensure!((0.05..=500.).contains(&l.width), "线宽无效");
            if let Some(data) = attr(n, "data-mark") {
                l.mark = serde_json::from_str(data)?;
                l.mark.validate()?;
            }
            l.visible = visible(n);
            l.locked = attr(n, "data-locked") == Some("1");
            for d in n
                .children()
                .filter(|m| m.has_tag_name("path"))
                .filter_map(|m| attr(m, "d"))
            {
                Arc::make_mut(&mut l.lines).extend(parse_d(d, 1., P::ZERO)?);
            }
            doc.next = doc.next.max(id + 1);
            doc.layers.push(l)
        }
        doc.layers.reverse();
        doc.next = doc.next.max(
            attr(root, "data-next")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1)
                .min(999_999_999),
        );
    } else {
        for n in tree.descendants().filter(|n| {
            n.has_tag_name("path")
                && !n.ancestors().any(|q| {
                    q.has_tag_name("defs") || q.has_tag_name("mask") || q.has_tag_name("clipPath")
                })
        }) {
            let Some(d) = attr(n, "d") else { continue };
            let Some(col) = inherits(n, "stroke") else {
                continue;
            };
            if col == "none" {
                continue;
            }
            let matrix = n
                .ancestors()
                .filter_map(|q| attr(q, "transform"))
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" ")
                .parse::<svgtypes::Transform>()?;
            let factor = (matrix.a * matrix.d - matrix.b * matrix.c).abs().sqrt() as f32;
            ensure!(factor.is_finite() && factor > 0., "变换无效");
            let group = n
                .ancestors()
                .find(|p| p.has_tag_name("g") && attr(*p, "groupmode") == Some("layer"))
                .map(label)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "彩线".into());
            let name = n
                .ancestors()
                .map(label)
                .find(|s| !s.is_empty() && *s != group)
                .unwrap_or_else(|| format!("部件 {}", doc.next));
            let width = inherits(n, "stroke-width")
                .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                .unwrap_or(3.)
                * scale
                * factor;
            let mut l = Layer::new(
                doc.next,
                &group,
                &name,
                parse_color(col)?,
                width.clamp(0.1, 400.),
            );
            l.visible = visible(n);
            let mut lines = parse_d(d, 1., P::ZERO)?;
            if matrix != svgtypes::Transform::default() || scale != 1. {
                for line in &mut lines {
                    line.raw = None;
                    for p in &mut line.points {
                        let x = p.x as f64;
                        let y = p.y as f64;
                        p.x = (x * matrix.a + y * matrix.c + matrix.e) as f32 * scale;
                        p.y = (x * matrix.b + y * matrix.d + matrix.f) as f32 * scale;
                        ensure!(
                            p.is_finite() && p.x.abs() <= 1e7 && p.y.abs() <= 1e7,
                            "变换坐标越界"
                        );
                    }
                }
            }
            l.lines = Arc::new(lines);
            doc.layers.push(l);
            doc.next += 1;
        }
        ensure!(!doc.layers.is_empty(), "找不到可编辑的彩线路径");
    }
    doc.active = attr(root, "data-active")
        .and_then(|v| v.parse().ok())
        .filter(|&v| doc.index(v).is_some())
        .or_else(|| {
            doc.layers
                .iter()
                .find(|l| l.visible)
                .or(doc.layers.first())
                .map(|l| l.id)
        })
        .unwrap_or(0);
    let note = if native {
        String::new()
    } else if xml.contains("<mask") {
        "已导入轮廓，原有蒙版和透明度未套用".into()
    } else {
        "彩线已逐条分层，请另存为新工程".into()
    };
    Ok(Project {
        art,
        doc,
        native,
        note,
        ready: None,
    })
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
pub fn svg(a: &Art, d: &Doc) -> String {
    let mut s = String::with_capacity(a.bytes.len() * 4 / 3 + 250_000);
    let (w, h) = (a.w, a.h);
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="{w}" height="{h}" viewBox="0 0 {w} {h}" data-layerink="1" data-next="{}" data-active="{}">"#,
        d.next, d.active
    );
    if let Some(thumb) = &a.thumb {
        s.push_str("<metadata>");
        B64.encode_string(thumb.as_slice(), &mut s);
        s.push_str("</metadata>\n")
    }
    let _ = write!(
        s,
        r#"<g id="original" inkscape:groupmode="layer" inkscape:label="原画"{}><image width="{w}" height="{h}" xlink:href="data:image/{};base64,"#,
        if d.bg { "" } else { " display=\"none\"" },
        a.mime
    );
    B64.encode_string(a.bytes.as_slice(), &mut s);
    s.push_str("\"/></g>\n");
    let mut source = Source::default();
    let mut folder = String::new();
    for l in d.layers.iter().rev() {
        if folder != l.group {
            if !folder.is_empty() {
                s.push_str("</g>\n")
            }
            folder = l.group.clone();
            if !folder.is_empty() {
                let _ = writeln!(
                    s,
                    r#"<g inkscape:groupmode="layer" inkscape:label="{}">"#,
                    esc(&folder)
                );
            }
        }
        let _ = writeln!(
            s,
            r#"<g id="part-{}" data-key="{}" data-locked="{}" data-folder="{}" inkscape:groupmode="layer" inkscape:label="{}" fill="none" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"{}{}>"#,
            l.id,
            l.id,
            l.locked as u8,
            esc(&l.group),
            esc(&l.name),
            hex(l.color),
            l.width,
            if l.mark == Mark::Stroke {
                String::new()
            } else {
                format!(
                    " data-mark=\"{}\"",
                    esc(&serde_json::to_string(&l.mark).unwrap())
                )
            },
            if l.visible { "" } else { " display=\"none\"" }
        );
        if l.mark.filter() {
            if let Ok(Some(p)) = patch(l, a, &mut source, 1.)
                && let Ok(bytes) = p.pixels.encode_png()
            {
                let _ = write!(
                    s,
                    r#"<image x="{}" y="{}" width="{}" height="{}" xlink:href="data:image/png;base64,"#,
                    p.bounds.left(),
                    p.bounds.top(),
                    p.pixels.width(),
                    p.pixels.height()
                );
                B64.encode_string(&bytes, &mut s);
                s.push_str("\"/>\n");
            }
            for line in l.lines.iter() {
                let _ = writeln!(s, "<path display=\"none\" d=\"{}\"/>", esc(&line.path()));
            }
        } else if l.mark.filled() && !l.lines.is_empty() {
            let _ = write!(
                s,
                r#"<path stroke="none" fill="{}" fill-rule="evenodd" d=""#,
                hex(l.color)
            );
            for line in l.lines.iter() {
                s.push_str(&esc(&line.path()))
            }
            s.push_str("\"/>\n");
        } else {
            let opacity = if l.mark == Mark::Marker {
                " stroke-opacity=\"0.408\""
            } else {
                ""
            };
            for line in l.lines.iter() {
                let _ = writeln!(s, "<path{} d=\"{}\"/>", opacity, esc(&line.path()));
            }
        }
        s.push_str("</g>\n")
    }
    if !folder.is_empty() {
        s.push_str("</g>\n")
    }
    s.push_str("</svg>");
    s
}
pub fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = p.metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}
pub fn save(p: &Path, a: &Art, d: &Doc, expected: Option<(SystemTime, u64)>) -> Result<()> {
    ensure!(
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")),
        "请使用 .svg 扩展名"
    );
    let s = svg(a, d);
    ensure!(s.len() < 450_000_000, "工程过大，请缩小底图后再保存");
    let tmp = p.with_extension(format!("{}.{}.tmp", std::process::id(), d.next));
    ensure!(stamp(p) == expected, "文件已被改动，请另存为");
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| -> Result<()> {
        f.write_all(s.as_bytes())?;
        f.sync_all()?;
        drop(f);
        ensure!(stamp(p) == expected, "保存冲突，请另存为");
        if expected.is_some() {
            let prior = p.with_file_name(format!(
                "{}·滚动回退.svg",
                p.file_stem().unwrap().to_string_lossy()
            ));
            replace(p, &tmp, &prior)?;
        } else {
            fs::hard_link(&tmp, p).or_else(|e| {
                if !p.exists() {
                    fs::rename(&tmp, p)
                } else {
                    Err(e)
                }
            })?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
#[cfg(windows)]
fn replace(p: &Path, tmp: &Path, prior: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::ReplaceFileW(
            wide(p).as_ptr(),
            wide(tmp).as_ptr(),
            wide(prior).as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    ensure!(ok != 0, "{}", std::io::Error::last_os_error());
    Ok(())
}
pub fn thumbnail(a: &mut Art) -> Result<()> {
    let img = image::load_from_memory(&a.bytes)?
        .thumbnail(1500, 1500)
        .to_rgb8();
    let mut b = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 86).encode_image(&img)?;
    a.thumb = Some(Arc::new(b));
    Ok(())
}
pub fn export(p: &Path, a: &Art, d: &Doc) -> Result<()> {
    // Keep unmarked, partially transparent pixels exact when saving the background.
    if d.bg && !d.layers.iter().any(|l| l.visible && !l.lines.is_empty()) {
        image::load_from_memory(&a.bytes)?.save_with_format(p, image::ImageFormat::Png)?;
    } else {
        render(a, d, a.w, a.h)?.save_png(p)?;
    }
    Ok(())
}

/// Reuse one decoded background per export. Draw at the original coordinates,
/// then restore only the region touched by the group, including its antialiasing.
pub struct GroupRenderer {
    canvas: tiny_skia::Pixmap,
}

impl GroupRenderer {
    pub fn new(art: &Art, background: bool) -> Result<Self> {
        Ok(Self {
            canvas: surface(art, background, art.w, art.h)?,
        })
    }

    /// The caller has already selected which strokes to include, even hidden ones.
    fn with_group<T>(
        &mut self,
        layers: &[&Layer],
        write: impl FnOnce(&tiny_skia::Pixmap, tiny_skia::IntRect) -> Result<T>,
    ) -> Result<T> {
        let area = detail_area(self.canvas.width(), self.canvas.height(), layers)?;
        let original = self.canvas.clone_rect(area).context("截图区域无效")?;
        for layer in layers.iter().rev() {
            draw_stroke(&mut self.canvas, layer, tiny_skia::Transform::identity());
        }
        let result = write(&self.canvas, area);
        let stride = self.canvas.width() as usize;
        let width = area.width() as usize;
        let offset = area.y() as usize * stride + area.x() as usize;
        for (row, pixels) in original.pixels().chunks_exact(width).enumerate() {
            let start = offset + row * stride;
            self.canvas.pixels_mut()[start..start + width].copy_from_slice(pixels);
        }
        result
    }

    pub fn save_group(&mut self, path: &Path, layers: &[&Layer]) -> Result<()> {
        self.with_group(layers, |pix, _| Ok(pix.save_png(path)?))
    }

    pub fn save_detail(&mut self, path: &Path, layers: &[&Layer]) -> Result<(u32, u32)> {
        let detail = self.with_group(layers, |pix, area| {
            pix.clone_rect(area).context("截图区域无效")
        })?;
        save_detail(path, detail)
    }
}

fn detail_area(w: u32, h: u32, layers: &[&Layer]) -> Result<tiny_skia::IntRect> {
    let mut bounds = egui::Rect::NOTHING;
    for layer in layers {
        bounds = bounds.union(layer.bounds().expand(layer.width));
    }
    let pad = (bounds.size().max_elem() * 0.12).max(12.);
    let frame = egui::Rect::from_min_max(P::ZERO, P::new(w as f32, h as f32));
    let b = bounds.expand(pad).intersect(frame);
    let b = if b.is_positive() { b } else { frame };
    let x = b.min.x.floor() as i32;
    let y = b.min.y.floor() as i32;
    let w = b.max.x.ceil() as u32 - x as u32;
    let h = b.max.y.ceil() as u32 - y as u32;
    tiny_skia::IntRect::from_xywh(x, y, w, h).context("无效的截图区域")
}

fn save_detail(path: &Path, detail: tiny_skia::Pixmap) -> Result<(u32, u32)> {
    let (w, h) = (detail.width(), detail.height());
    if w.max(h) > 1650 {
        let pixels = image::RgbaImage::from_raw(w, h, detail.take()).context("像素数据不完整")?;
        let mut small = image::DynamicImage::ImageRgba8(pixels)
            .thumbnail(1650, 1650)
            .into_rgba8();
        for pixel in small.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            if alpha > 0 && alpha < 255 {
                for channel in &mut pixel.0[..3] {
                    *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        small.save_with_format(path, image::ImageFormat::Png)?;
        Ok((small.width(), small.height()))
    } else {
        detail.save_png(path)?;
        Ok((w, h))
    }
}

/// The same visible layers as PNG export, reduced in memory for the Agent.
pub fn preview(a: &Art, d: &Doc) -> Result<String> {
    let max = a.w.max(a.h) as u64;
    let dim = |n: u32| ((n as u64 * max.min(1600) + max / 2) / max).max(1) as u32;
    let bytes = render(a, d, dim(a.w), dim(a.h))?.encode_png()?;
    Ok(B64.encode(bytes))
}

fn surface(a: &Art, background: bool, w: u32, h: u32) -> Result<tiny_skia::Pixmap> {
    use tiny_skia::*;
    if background {
        let image = image::load_from_memory(&a.bytes)?;
        let image = if (w, h) == (a.w, a.h) {
            image
        } else {
            image.thumbnail_exact(w, h)
        };
        let mut bytes = image.into_rgba8().into_raw();
        for c in bytes.as_chunks_mut::<4>().0 {
            if c[3] != 255 {
                for i in 0..3 {
                    c[i] = (c[i] as u16 * c[3] as u16 / 255) as u8
                }
            }
        }
        Pixmap::from_vec(bytes, IntSize::from_wh(w, h).unwrap()).context("底图")
    } else {
        Pixmap::new(w, h).context("内存不足")
    }
}

fn render(a: &Art, d: &Doc, w: u32, h: u32) -> Result<tiny_skia::Pixmap> {
    use tiny_skia::*;
    let tr = Transform::from_scale(w as f32 / a.w as f32, h as f32 / a.h as f32);
    let mut pix = surface(a, d.bg, w, h)?;
    let mut source = Source::default();
    for l in d.layers.iter().rev().filter(|l| l.visible) {
        if l.mark != Mark::Stroke {
            if let Some(overlay) = patch(l, a, &mut source, 1.)? {
                pix.draw_pixmap(
                    overlay.bounds.left() as i32,
                    overlay.bounds.top() as i32,
                    overlay.pixels.as_ref(),
                    &PixmapPaint::default(),
                    tr,
                    None,
                );
            }
            continue;
        }
        draw_stroke(&mut pix, l, tr);
    }
    Ok(pix)
}

fn draw_stroke(pix: &mut tiny_skia::Pixmap, l: &Layer, tr: tiny_skia::Transform) {
    use tiny_skia::*;
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        (l.color >> 16) as u8,
        (l.color >> 8) as u8,
        l.color as u8,
        255,
    );
    let stroke = Stroke {
        width: l.width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    for line in l.lines.iter() {
        let mut path = PathBuilder::new();
        if let Some(a) = line.points.first() {
            path.move_to(a.x, a.y);
            if line.points.len() == 1 {
                path.line_to(a.x + 0.002, a.y)
            }
            for b in &line.points[1..] {
                path.line_to(b.x, b.y)
            }
            if let Some(q) = path.finish() {
                pix.stroke_path(&q, &paint, &stroke, tr, None)
            }
        }
    }
}
pub fn path_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("LayerInk-Community")
}
