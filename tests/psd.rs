use layerink::project::*;
use std::{fs, io::Write, path::PathBuf};

fn section(b: &mut Vec<u8>, data: &[u8]) {
    b.extend((data.len() as u32).to_be_bytes());
    b.extend(data);
}
// Tiny two-pixel composites with independently specified channel planes.
fn file(
    mode: u16,
    depth: u16,
    channels: u16,
    resources: &[u8],
    layers: &[u8],
    compression: u16,
    pixels: &[u8],
) -> Vec<u8> {
    let mut b = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
    b.extend(channels.to_be_bytes());
    b.extend(1u32.to_be_bytes());
    b.extend(2u32.to_be_bytes());
    b.extend(depth.to_be_bytes());
    b.extend(mode.to_be_bytes());
    if mode == 2 {
        let mut palette = [0; 768];
        palette[0] = 214;
        palette[257] = 87;
        section(&mut b, &palette);
    } else {
        section(&mut b, &[]);
    }
    section(&mut b, resources);
    section(&mut b, layers);
    b.extend(compression.to_be_bytes());
    if compression >= 2 {
        let mut zip = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        zip.write_all(pixels).unwrap();
        b.extend(zip.finish().unwrap());
    } else {
        b.extend(pixels);
    }
    b
}
struct Image(PathBuf);
impl Image {
    fn new(data: &[u8]) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        fs::create_dir_all("target").unwrap();
        let p = PathBuf::from(format!("target/合成图 {n}-{}.PsD", std::process::id()));
        fs::write(&p, data).unwrap();
        Self(p)
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn rgba(data: &[u8]) -> Vec<u8> {
    let p = Image::new(data);
    let project = load(&p.0).unwrap();
    assert!(!project.native);
    assert_eq!(project.art.mime, "png");
    assert_eq!((project.art.w, project.art.h), (2, 1));
    image::load_from_memory(&project.art.bytes)
        .unwrap()
        .into_rgba8()
        .into_raw()
}
#[test]
fn planar_psd_compressions_and_extra_selection() {
    let expected = [30, 10, 255, 255, 20, 10, 0, 255];
    for method in [0, 2] {
        assert_eq!(
            rgba(&file(
                3,
                8,
                4,
                &[],
                &[],
                method,
                &[30, 20, 10, 10, 255, 0, 0, 0]
            )),
            expected
        );
    }
    let packed = [0, 3, 0, 2, 0, 4, 1, 30, 20, 255, 10, 128, 1, 255, 0];
    assert_eq!(rgba(&file(3, 8, 3, &[], &[], 1, &packed)), expected);
    assert_eq!(
        rgba(&file(3, 8, 3, &[], &[], 3, &[30, 246, 10, 0, 255, 1])),
        expected
    );
}
#[test]
fn sixteen_bit_carries_and_global_layer_transparency() {
    let layers = b"\0\0\0\0\0\0\0\08BIMLr16\0\0\0\x02\xff\xff\0\0";
    // 0x00ff + 0x8000 = 0x80ff. The alpha plane wraps on the next pixel.
    let data = [0, 255, 128, 0, 255, 255, 0, 1];
    assert_eq!(
        rgba(&file(1, 16, 2, &[], layers, 3, &data)),
        [1, 1, 1, 255, 128, 128, 128, 0]
    );
}
#[test]
fn cmyk_indexed_and_linear_float_planes() {
    assert_eq!(
        rgba(&file(
            4,
            8,
            4,
            &[],
            &[],
            0,
            &[255, 0, 0, 255, 0, 0, 255, 128]
        )),
        [255, 0, 0, 255, 0, 128, 0, 255]
    );
    let tr = b"8BIM\x04\x17\0\0\0\0\0\x02\0\x01";
    assert_eq!(
        rgba(&file(2, 8, 1, tr, &[], 0, &[0, 1])),
        [214, 0, 0, 255, 0, 87, 0, 0]
    );
    assert_eq!(
        rgba(&file(
            1,
            32,
            1,
            &[],
            &[],
            3,
            &[0, 63, 193, 128, 128, 0, 0, 0]
        )),
        [0, 0, 0, 255, 255, 255, 255, 255]
    );
}
#[test]
fn psd_round_trip_preserves_alpha_without_psd_layer_data() {
    let layers = b"\0\0\0\x08\xff\xffSECRET\0\0\0\0";
    let input = file(3, 8, 4, &[], layers, 0, &[255, 0, 127, 0, 127, 0, 128, 0]);
    let p = Image::new(&input);
    let src = load(&p.0).unwrap();
    let svg_path = Image(p.0.with_extension("svg"));
    let png = Image(p.0.with_extension("png"));
    assert!(!src.native && src.doc.layers.iter().all(|l| l.lines.is_empty()));
    assert!(save(&p.0, &src.art, &src.doc, stamp(&p.0)).is_err());
    save(&svg_path.0, &src.art, &src.doc, None).unwrap();
    assert_eq!(fs::read(&p.0).unwrap(), input);
    drop(p);
    let reopened = load(&svg_path.0).unwrap();
    assert!(reopened.native);
    assert!(!reopened.art.bytes.windows(6).any(|w| w == b"SECRET"));
    export(&png.0, &reopened.art, &reopened.doc).unwrap();
    assert_eq!(
        image::open(&png.0).unwrap().into_rgba8().into_raw(),
        [255, 0, 0, 128, 0, 0, 0, 0]
    );
}
#[test]
fn absent_composite_bad_runs_and_limits_do_not_import() {
    let version = b"8BIM\x04\x21\0\0\0\0\0\x05\0\0\0\x01\0\0";
    let disabled = Image::new(&file(3, 8, 3, version, &[], 0, &[0; 6]));
    assert!(
        load(&disabled.0)
            .err()
            .unwrap()
            .to_string()
            .contains("最大兼容性")
    );
    let valid = file(3, 8, 3, &[], &[], 0, &[0; 6]);
    let cancelled = Image::new(&valid);
    assert!(load_with_cancel(&cancelled.0, || true).is_err());
    let mut large = valid.clone();
    large[14..22].fill(255);
    let mut overrun = valid.clone();
    overrun[30..34].fill(255);
    for b in [
        file(1, 8, 1, &[], &[], 1, &[0, 2, 254, 0]),
        file(1, 8, 1, &[], &[], 1, &[0, 2, 1, 0]),
        file(3, 8, 3, &[], &[], 2, &[3; 4]),
        file(3, 8, 3, &[], &[], 0, &[]),
        large,
        overrun,
        valid[..9].to_vec(),
    ] {
        assert!(load(&Image::new(&b).0).is_err());
    }
}
