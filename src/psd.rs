//! Read only the compatibility composite. Seek over layer pixels and metadata
//! instead of copying the source file into the SVG.
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
use anyhow::{Context, Result, bail, ensure};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

const MISSING: &str = "PSD 缺少合成图。请在 Photoshop 中开启「最大兼容性」后重新保存，或导出 PNG。";
const INVALID: &str = "PSD 数据不完整或已损坏，请检查源文件。";
const MODE: &str = "暂不支持此 PSD 颜色模式或位深。请转为 RGB 模式后保存，或导出 PNG。";

fn bytes<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
    let mut a = [0; N];
    r.read_exact(&mut a).context(INVALID)?;
    Ok(a)
}
fn word(r: &mut impl Read) -> Result<u16> {
    Ok(u16::from_be_bytes(bytes(r)?))
}
fn size(r: &mut impl Read) -> Result<u64> {
    Ok(u32::from_be_bytes(bytes(r)?) as u64)
}
fn jump(r: &mut impl Seek, at: u64) -> Result<()> {
    r.seek(SeekFrom::Start(at))?;
    Ok(())
}
fn section(r: &mut (impl Read + Seek), limit: u64) -> Result<(u64, u64)> {
    let n = size(r)?;
    let end = r.stream_position()? + n;
    ensure!(end <= limit, INVALID);
    Ok((n, end))
}
#[derive(Default)]
struct Info {
    transparent_index: Option<u16>,
    merged_alpha: bool,
}
fn resources(r: &mut (impl Read + Seek), end: u64, info: &mut Info) -> Result<()> {
    // Pascal names and resource bodies are padded to even lengths.
    while r.stream_position()? + 12 <= end {
        let _signature = bytes::<4>(r)?;
        let id = word(r)?;
        let n = bytes::<1>(r)?[0] as i64;
        r.seek(SeekFrom::Current(n + (1 + n) % 2))?;
        let (len, next) = section(r, end)?;
        match id {
            1057 if len >= 5 => {
                let version = bytes::<5>(r)?;
                ensure!(version[4] != 0, MISSING);
            }
            1047 if len >= 2 => info.transparent_index = Some(word(r)?),
            _ => {}
        }
        jump(r, next + len % 2)?;
    }
    jump(r, end)
}
fn layers(r: &mut (impl Read + Seek), end: u64, info: &mut Info) -> Result<()> {
    if r.stream_position()? + 4 > end {
        return jump(r, end);
    }
    let (n, next) = section(r, end)?;
    if n >= 2 {
        info.merged_alpha = (word(r)? as i16) < 0;
    }
    jump(r, next)?;
    // For 16- and 32-bit PSDs the layer count can be in a global tagged block.
    if !info.merged_alpha && r.stream_position()? + 4 <= end {
        let (_, after_mask) = section(r, end)?;
        jump(r, after_mask)?;
        while r.stream_position()? + 12 <= end {
            if !matches!(&bytes::<4>(r)?, b"8BIM" | b"8B64") {
                break;
            }
            let key = bytes::<4>(r)?;
            let (n, next) = section(r, end)?;
            if matches!(&key, b"Mtrn" | b"Mt16" | b"Mt32")
                || (matches!(&key, b"Layr" | b"Lr16" | b"Lr32") && n >= 2 && (word(r)? as i16) < 0)
            {
                info.merged_alpha = true;
                break;
            }
            jump(r, next + (4 - n % 4) % 4)?;
        }
    }
    jump(r, end)
}

// Each PackBits row is self-contained. Reject partial runs instead of
// spilling a damaged row into another scanline or channel.
fn unpack(mut input: &[u8], mut out: &mut [u8]) -> Result<()> {
    while let Some((&op, tail)) = input.split_first() {
        input = tail;
        if op == 128 {
            continue;
        }
        let n = if op < 128 {
            op as usize + 1
        } else {
            257 - op as usize
        };
        ensure!(n <= out.len(), INVALID);
        let (run, rest) = out.split_at_mut(n);
        if op < 128 {
            run.copy_from_slice(input.get(..n).context(INVALID)?);
            input = &input[n..];
        } else {
            let (&value, next) = input.split_first().context(INVALID)?;
            run.fill(value);
            input = next;
        }
        out = rest;
    }
    ensure!(out.is_empty(), INVALID);
    Ok(())
}
fn predict(row: &mut [u8], depth: u16, scratch: &mut Vec<u8>) {
    if depth == 16 {
        let mut last = 0u16;
        for pair in row.chunks_exact_mut(2) {
            last = last.wrapping_add(u16::from_be_bytes([pair[0], pair[1]]));
            pair.copy_from_slice(&last.to_be_bytes());
        }
    } else {
        for i in 1..row.len() {
            row[i] = row[i].wrapping_add(row[i - 1])
        }
        if depth == 32 {
            scratch.clear();
            scratch.extend_from_slice(row);
            let w = row.len() / 4;
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                for i in 0..4 {
                    p[i] = scratch[i * w + x]
                }
            }
        }
    }
}
fn to_byte(v: &[u8], linear: bool) -> u8 {
    match v.len() {
        1 => v[0],
        2 => ((u16::from_be_bytes([v[0], v[1]]) as u32 + 128) / 257) as u8,
        _ => {
            let mut f = f32::from_be_bytes([v[0], v[1], v[2], v[3]]).clamp(0., 1.);
            if linear {
                f = if f <= 0.0031308 {
                    f * 12.92
                } else {
                    1.055 * f.powf(1. / 2.4) - 0.055
                };
            }
            (f * 255.).round() as u8
        }
    }
}
fn clean_edges(pixels: &mut [u8]) {
    // Photoshop stores semi-transparent composite RGB against white.
    // Some third-party writers already supply straight RGB.
    let straight = pixels
        .chunks_exact(4)
        .any(|p| p[3] > 0 && p[3] < 255 && p[..3].iter().any(|&v| v.saturating_add(p[3]) < 253));
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[..3].fill(0)
        } else if !straight && a < 255 {
            for v in &mut px[..3] {
                *v = 255u32.saturating_sub(((255 - *v as u32) * 255 + a / 2) / a) as u8;
            }
        }
    }
}

pub fn composite(path: &Path, cancelled: impl Fn() -> bool) -> Result<(Vec<u8>, &'static str)> {
    let file = File::open(path).context("无法读取 PSD 文件。")?;
    let len = file.metadata()?.len();
    let mut r = BufReader::with_capacity(128 * 1024, file);
    ensure!(&bytes::<4>(&mut r)? == b"8BPS", "文件不是有效的 PSD。");
    ensure!(
        word(&mut r)? == 1,
        "请使用标准 PSD，PSB 大型文档请先导出为 PNG。"
    );
    let _reserved = bytes::<6>(&mut r)?;
    let channels = word(&mut r)? as usize;
    let h = size(&mut r)?;
    let w = size(&mut r)?;
    ensure!(
        (1..=30000).contains(&w) && (1..=30000).contains(&h) && w * h <= 120_000_000,
        "PSD 底图尺寸超出范围，请缩小后再试。"
    );
    let (w, h) = (w as usize, h as usize);
    let depth = word(&mut r)?;
    let mode = word(&mut r)?;
    let base = match (mode, depth) {
        (1, 8 | 16 | 32) | (2, 8) => 1,
        (3, 8 | 16 | 32) => 3,
        (4, 8 | 16) => 4,
        _ => bail!(MODE),
    };
    ensure!((base..=56).contains(&channels), INVALID);
    let (n, end) = section(&mut r, len)?;
    let mut palette = [0u8; 768];
    if mode == 2 {
        ensure!(n >= 768, INVALID);
        r.read_exact(&mut palette).context(INVALID)?;
    }
    jump(&mut r, end)?;
    let mut info = Info::default();
    let (_, end) = section(&mut r, len)?;
    resources(&mut r, end, &mut info)?;
    let (_, end) = section(&mut r, len)?;
    layers(&mut r, end, &mut info)?;
    ensure!(len > end + 2, MISSING);
    let compression = word(&mut r)?;
    ensure!(
        compression <= 3,
        "不支持此 PSD 压缩方式，请在 Photoshop 中重新保存。"
    );
    let bpp = depth as usize / 8;
    let has_alpha = info.merged_alpha && channels > base;
    let take = base + usize::from(has_alpha);
    let alpha = has_alpha || (mode == 2 && info.transparent_index.is_some());
    let stride = if alpha { 4 } else { 3 };
    let mut lengths = Vec::new();
    if compression == 0 {
        ensure!(len - end - 2 >= (w * h * channels * bpp) as u64, INVALID);
    } else if compression == 1 {
        let count = h * channels;
        ensure!(len - end - 2 >= count as u64 * 2, INVALID);
        lengths = vec![0; count * 2];
        r.read_exact(&mut lengths).context(INVALID)?;
        let total: u64 = lengths
            .chunks_exact(2)
            .map(|s| u16::from_be_bytes([s[0], s[1]]) as u64)
            .sum();
        ensure!(total <= len - r.stream_position()?, INVALID);
    }
    let mut stream: Box<dyn Read> = if compression >= 2 {
        Box::new(flate2::read::ZlibDecoder::new(r))
    } else {
        Box::new(r)
    };
    let mut row = vec![0u8; w * bpp];
    let mut scratch = Vec::new();
    ensure!(!cancelled(), "已取消导入");
    let mut pixels = vec![255; w * h * stride];
    for plane in 0..take {
        for (y, dest) in pixels.chunks_exact_mut(w * stride).enumerate() {
            if y % 32 == 0 && cancelled() {
                bail!("已取消导入")
            }
            if compression == 1 {
                let idx = (plane * h + y) * 2;
                let n = u16::from_be_bytes([lengths[idx], lengths[idx + 1]]) as usize;
                scratch.resize(n, 0);
                stream.read_exact(&mut scratch).context(INVALID)?;
                unpack(&scratch, &mut row)?;
            } else {
                stream.read_exact(&mut row).context(INVALID)?;
                if compression == 3 {
                    predict(&mut row, depth, &mut scratch)
                }
            }
            for (sample, px) in row.chunks_exact(bpp).zip(dest.chunks_exact_mut(stride)) {
                let v = to_byte(sample, plane < base);
                if plane == base {
                    px[3] = v
                } else if mode == 1 {
                    px[..3].fill(v)
                } else if mode == 2 {
                    let i = v as usize;
                    px[..3].copy_from_slice(&[palette[i], palette[256 + i], palette[512 + i]]);
                    if info.transparent_index == Some(v as u16) {
                        px[3] = 0;
                    }
                } else if plane == 3 {
                    // PSD stores inverted CMYK. Apply the remaining black channel.
                    for c in &mut px[..3] {
                        *c = ((*c as u16 * v as u16 + 127) / 255) as u8
                    }
                } else {
                    px[plane] = v
                }
            }
        }
    }
    if compression >= 2 && take == channels {
        ensure!(stream.read(&mut [0]).context(INVALID)? == 0, INVALID);
    }
    if alpha && mode == 3 {
        clean_edges(&mut pixels)
    }
    ensure!(!cancelled(), "已取消导入");
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Sub).write_image(
        &pixels,
        w as u32,
        h as u32,
        if alpha {
            ExtendedColorType::Rgba8
        } else {
            ExtendedColorType::Rgb8
        },
    )?;
    ensure!(
        png.len() <= 330_000_000,
        "合成图过大，请缩小 PSD 后重新打开。"
    );
    let note = if mode == 4 {
        "PSD 已导入为底图，CMYK 颜色为近似预览"
    } else if depth == 32 {
        "PSD 已导入为底图，HDR 已转为 8 位预览"
    } else {
        "PSD 合成图已作为底图导入"
    };
    Ok((png, note))
}
