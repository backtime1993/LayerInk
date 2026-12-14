//! The same appearance, mask and image patch are used by the editor, SVG and PNG.
use crate::{model::*, project::Art};
use anyhow::{Context, Result, ensure};
use egui::{Rect, pos2, vec2};
use image::{RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use tiny_skia::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    Stroke,
    Solid,
    Marker,
    Text {
        body: String,
        size: f32,
        bold: bool,
        basis: [[f32; 2]; 3],
    },
    Number(u32),
    Filter {
        blur: bool,
        block: u8,
        area: bool,
    },
}
impl Mark {
    pub fn filled(&self) -> bool {
        matches!(
            self,
            Self::Solid | Self::Text { .. } | Self::Number(_) | Self::Filter { area: true, .. }
        )
    }
    pub fn filter(&self) -> bool {
        matches!(self, Self::Filter { .. })
    }
    pub fn map(&mut self, f: impl Fn(P) -> P) {
        if let Self::Text { basis, .. } = self {
            for v in basis {
                *v = f(P::from(*v)).into()
            }
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Text {
                body, size, basis, ..
            } => {
                ensure!(
                    (4.0..=512.).contains(size)
                        && body.chars().count() <= 512
                        && basis
                            .iter()
                            .flatten()
                            .all(|v| v.is_finite() && v.abs() < 1e7),
                    "文字参数无效"
                );
            }
            Self::Filter { block, .. } => ensure!((2..=96).contains(block), "滤镜强度无效"),
            _ => {}
        }
        Ok(())
    }
}

// Decode the original at most once, and only if a filter is in use.
#[derive(Default)]
pub struct Source(Option<RgbaImage>);
impl Source {
    fn get(&mut self, a: &Art) -> Result<&RgbaImage> {
        if self.0.is_none() {
            self.0 = Some(image::load_from_memory(&a.bytes)?.into_rgba8())
        }
        self.0.as_ref().context("底图不可用")
    }
}
pub struct Patch {
    pub bounds: Rect,
    pub pixels: Pixmap,
}
pub fn patch(l: &Layer, a: &Art, src: &mut Source, scale: f32) -> Result<Option<Patch>> {
    let b = l
        .bounds()
        .expand(if l.mark.filled() {
            1.
        } else {
            l.width * 0.5 + 1.
        })
        .intersect(Rect::from_min_max(P::ZERO, pos2(a.w as f32, a.h as f32)));
    if !b.is_positive() || !b.is_finite() {
        return Ok(None);
    }
    let (x, y) = (b.left().floor() as u32, b.top().floor() as u32);
    let (w, h) = (b.right().ceil() as u32 - x, b.bottom().ceil() as u32 - y);
    let bounds = Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as _, h as _));
    let (pw, ph) = if l.mark.filter() {
        (w, h)
    } else {
        (
            ((w as f32 * scale).ceil() as u32).max(1),
            ((h as f32 * scale).ceil() as u32).max(1),
        )
    };
    let mut pix = Pixmap::new(pw, ph).context("标注范围过大")?;
    let mut builder = PathBuilder::new();
    for s in l.lines.iter() {
        if let Some(first) = s.points.first() {
            builder.move_to(first.x, first.y);
            for q in &s.points[1..] {
                builder.line_to(q.x, q.y)
            }
            if l.mark.filled() {
                builder.close()
            } else if s.points.len() == 1 {
                builder.line_to(first.x + 0.002, first.y)
            }
        }
    }
    let Some(path) = builder.finish() else {
        return Ok(None);
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        (l.color >> 16) as u8,
        (l.color >> 8) as u8,
        l.color as u8,
        if l.mark == Mark::Marker { 104 } else { 255 },
    );
    let tr = Transform::from_scale(pw as f32 / w as f32, ph as f32 / h as f32)
        .pre_translate(-(x as f32), -(y as f32));
    if l.mark.filled() {
        pix.fill_path(&path, &paint, FillRule::EvenOdd, tr, None)
    } else {
        let pen = Stroke {
            width: l.width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pix.stroke_path(&path, &paint, &pen, tr, None)
    }
    if let Mark::Filter { blur, block, .. } = l.mark {
        let original = src.get(a)?;
        let crop = imageops::crop_imm(original, x, y, w, h);
        let k = block as u32;
        let effect = if blur {
            imageops::fast_blur(&crop.to_image(), block as f32 * 0.5)
        } else {
            let small = imageops::resize(
                &*crop,
                w.div_ceil(k),
                h.div_ceil(k),
                imageops::FilterType::Triangle,
            );
            imageops::resize(&small, w, h, imageops::FilterType::Nearest)
        };
        for (dst, c) in pix.data_mut().chunks_exact_mut(4).zip(effect.pixels()) {
            let alpha = dst[3] as u16 * c[3] as u16 / 255;
            for i in 0..3 {
                dst[i] = (c[i] as u16 * alpha / 255) as u8
            }
            dst[3] = alpha as u8;
        }
    }
    Ok(Some(Patch {
        bounds,
        pixels: pix,
    }))
}
