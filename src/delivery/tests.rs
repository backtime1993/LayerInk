use super::*;
use layerink::{
    model::{P, parse_d},
    project::{load, svg},
};
use std::sync::Arc;

fn fixture() -> Doc {
    let mut doc = Doc::default();
    for (i, group) in ["后发", "后发", "前/发", "其他", "后发"].iter().enumerate() {
        let mut layer = Layer::new(i as u64 + 1, group, &format!("部件{i}"), 0x00ff00, 2.);
        layer.lines = Arc::new(parse_d("M2 2 L16 16 M6 2 L2 8", 1., P::ZERO).unwrap());
        layer.visible = i != 1 && i != 3;
        doc.layers.push(layer)
    }
    doc.layers[0].locked = true;
    doc
}
#[test]
fn visibility_and_group_boundaries() {
    let doc = fixture();
    let visible = groups(&doc, true);
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[0].layers.len(), 1);
    assert_eq!(visible[0].detail(), "部件0");
    assert_eq!(visible[0].layers[0].lines.len(), 2);
    assert_eq!(visible[2].key, 5);
    assert_eq!(safe_name(visible[1].name), "前_发");
    let all = groups(&doc, false);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].layers.len(), 2);
    assert_eq!(all[0].layers[1].id, doc.layers[1].id);
    assert!(std::ptr::eq(all[0].layers[1], &doc.layers[1]));
    assert!(!doc.layers[1].visible);
    assert_eq!(
        canvas(&doc, true, Some(1), true)
            .layers
            .iter()
            .filter(|l| l.visible)
            .count(),
        1
    );
    assert_eq!(
        canvas(&doc, false, Some(1), false)
            .layers
            .iter()
            .filter(|l| l.visible)
            .count(),
        5
    );
}

#[test]
fn annotations_and_empty_strokes_not_counted() {
    let mut doc = fixture();
    doc.layers[0].mark = Mark::Number(1);
    doc.layers[2].lines = Arc::default();
    let visible = groups(&doc, true);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].detail(), "部件4");
    let all = groups(&doc, false);
    assert_eq!(all.len(), 3);
}

fn form(kind: Kind) -> Form {
    Form {
        template: Default::default(),
        kind,
        skip_hidden: true,
        background: true,
        title: "雪景 | 拆分需求表".into(),
        link: String::new(),
        deadline: String::new(),
        psd: None,
        notes: HashMap::new(),
    }
}

#[test]
fn separate_png_pixels_and_document_escaping() {
    let img = load(Path::new("assets/mark.png")).unwrap().art;
    let mut doc = fixture();
    doc.layers.truncate(3);
    doc.layers[2].lines = Arc::new(parse_d("M40 32 L62 32", 1., P::ZERO).unwrap());
    doc.layers[2].color = 0xff0000;
    let dst =
        std::env::temp_dir().join(format!("layerink-export-test-{}", layerink::agent::tick()));
    fs::create_dir(&dst).unwrap();
    let run = |form| {
        Job {
            art: img.clone(),
            doc: doc.clone(),
            form,
            stem: "图".into(),
            destination: dst.clone(),
        }
        .run()
        .unwrap()
    };
    let mut opt = form(Kind::Groups);
    opt.background = false;
    let a = run(opt.clone());
    let b = run(opt);
    assert_ne!(a.path, b.path);
    let p1 = image::open(a.path.join("01-后发.png"))
        .unwrap()
        .into_rgba8();
    let p2 = image::open(a.path.join("02-前_发.png"))
        .unwrap()
        .into_rgba8();
    assert_eq!(p1.dimensions(), (img.w, img.h));
    assert!(p1.get_pixel(10, 10)[3] > 0 && p1.get_pixel(50, 32)[3] == 0);
    assert!(p2.get_pixel(10, 10)[3] == 0 && p2.get_pixel(50, 32)[3] > 0);
    let mut options = form(Kind::Report);
    options.title = "示例 <图> & A".into();
    options.notes.insert(1, "刘海 & 两侧".into());
    options.link = "https://example.org/?a=1&b=2".into();
    let done = run(options);
    let mut zip = zip::ZipArchive::new(fs::File::open(done.report.unwrap().file).unwrap()).unwrap();
    use std::io::Read;
    for name in [
        "word/document.xml",
        "word/_rels/document.xml.rels",
        "[Content_Types].xml",
    ] {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        let _ = roxmltree::Document::parse(&s).unwrap();
        if name == "word/document.xml" {
            assert!(s.contains("刘海 &amp; 两侧") && !s.contains("部件1"));
            assert_eq!(s.matches("<w:drawing>").count(), 2);
        }
    }
    drop(zip);
    fs::remove_dir_all(dst).unwrap();
}

#[test]
fn export_open_project_samples() {
    let Some(path) = std::env::var_os("LAYERINK_EXPORT_SVG") else {
        return;
    };
    let dst = PathBuf::from(std::env::var_os("LAYERINK_EXPORT_DIR").unwrap());
    let src = PathBuf::from(path);
    let proj = load(&src).unwrap();
    let before = svg(&proj.art, &proj.doc);
    let stem = src
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .replace("彩线拆分", "");
    let expected = groups(&proj.doc, true);
    for kind in [Kind::Groups, Kind::Report] {
        let mut form = form(kind);
        form.title = format!("雪景 | 拆分需求表 - {stem}");
        let done = Job {
            art: proj.art.clone(),
            doc: proj.doc.clone(),
            form,
            stem: stem.clone(),
            destination: dst.clone(),
        }
        .run()
        .unwrap();
        let files = fs::read_dir(&done.path)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "png"))
            .collect::<Vec<_>>();
        assert_eq!(files.len(), expected.len());
        if kind == Kind::Groups {
            for f in &files {
                assert_eq!(
                    image::image_dimensions(f).unwrap(),
                    (proj.art.w, proj.art.h)
                );
            }
        }
        println!("{}  {}", done.path.display(), done.message);
    }
    assert!(before == svg(&proj.art, &proj.doc));
}

#[test]
fn reused_canvas_matches_isolated_exports_including_hidden_and_edge_strokes() {
    let art = load(Path::new("assets/mark.png")).unwrap().art;
    let mut doc = fixture();
    for (i, path) in [
        "M-3 12 C1 60 40 10 32 20",
        "M5 15 L36 36",
        "M31 17 L60 30",
        "M30 32 L40 40",
        "M5 35 L49 17",
    ]
    .iter()
    .enumerate()
    {
        doc.layers[i].lines = Arc::new(parse_d(path, 1., P::ZERO).unwrap());
        doc.layers[i].color = 0x22ff44 + (i as u32 * 0x210005);
    }
    let dst = std::env::temp_dir().join(format!("layerink-groups-{}", std::process::id()));
    fs::create_dir(&dst).unwrap();
    let grouped = dst.join("group.png");
    let isolated = dst.join("reference.png");
    let list = groups(&doc, false);
    for bg in [false, true] {
        let mut renderer = GroupRenderer::new(&art, bg).unwrap();
        // A failed write must restore the canvas too.
        assert!(renderer.save_group(&dst, &list[0].layers).is_err());
        for g in list.iter().rev() {
            let layers = g
                .layers
                .iter()
                .map(|&l| {
                    let mut copy = l.clone();
                    copy.visible = true;
                    copy
                })
                .collect();
            let reference = Doc {
                bg,
                layers,
                ..Default::default()
            };
            export(&isolated, &art, &reference).unwrap();
            renderer.save_group(&grouped, &g.layers).unwrap();
            assert!(fs::read(&grouped).unwrap() == fs::read(&isolated).unwrap());
        }
    }
    assert!(!doc.layers[1].visible && !doc.layers[3].visible);
    fs::remove_file(grouped).unwrap();
    fs::remove_file(isolated).unwrap();
    fs::remove_dir(dst).unwrap();
}
