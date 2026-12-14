use layerink::{agent::*, model::*, project::*};
use serde_json::json;
use std::path::PathBuf;
fn sample() -> PathBuf {
    PathBuf::from("assets/demo.svg")
}
#[test]
fn preview_scales_overlays_and_ignores_hidden_layers() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut p = load(std::path::Path::new("assets/mark.png")).unwrap();
    p.art.w = 3200;
    p.art.h = 900;
    p.doc.bg = false;
    let id = p.doc.add("sample", "solid", 0xff0000, 4.);
    let l = p.doc.edit(id).unwrap();
    l.mark = layerink::markup::Mark::Solid;
    l.lines = std::sync::Arc::new(
        parse_d("M2200 100 L2400 100 L2400 300 L2200 300 Z", 1., P::ZERO).unwrap(),
    );
    let id = p.doc.add("sample", "stroke", 0x00ff00, 12.);
    let l = p.doc.edit(id).unwrap();
    l.lines = std::sync::Arc::new(parse_d("M1800 200 L2000 200", 1., P::ZERO).unwrap());
    let render = |d: &Doc| {
        let png = STANDARD.decode(preview(&p.art, d).unwrap()).unwrap();
        image::load_from_memory(&png).unwrap().to_rgba8()
    };
    let pix = render(&p.doc);
    assert_eq!(pix.dimensions(), (1600, 450));
    assert_eq!(pix.get_pixel(1150, 100).0, [255, 0, 0, 255]);
    assert_eq!(pix.get_pixel(950, 100).0, [0, 255, 0, 255]);
    p.doc.edit(id).unwrap().visible = false;
    assert_eq!(render(&p.doc).get_pixel(950, 100).0, [0; 4]);
}

#[test]
fn eraser_intersections_only() {
    let mut l = Layer::new(1, "组", "测试", 0xff, 2.);
    l.lines = std::sync::Arc::new(parse_d("M0 10L120 10M1 40Q2 20 4 30", 1., P::ZERO).unwrap());
    assert!(l.erase(P::new(53., 10.), 4.));
    assert_eq!(l.lines.len(), 3);
    assert!(!l.hit(P::new(53., 10.), 1.));
    assert!(l.hit(P::new(90., 10.), 1.));
    let prev = l.lines[2].path();
    l.sweep(P::new(90., 0.), P::new(90., 20.), 2.);
    assert!(!l.hit(P::new(90., 10.), 1.));
    assert_eq!(l.lines.last().unwrap().path(), prev);
}
#[test]
fn import_native_rollback() {
    let p = load(std::path::Path::new("assets/mark.png")).unwrap();
    assert!(p.doc.layers.is_empty() && p.doc.active == 0 && p.doc.next == 1);
    let mut d = p.doc.clone();
    std::fs::create_dir_all("target").unwrap();
    let test = PathBuf::from(format!("target/test-{}.svg", tick()));
    let id = d.add("测试", "手套 & 左袖", 0xffaaff, 2.);
    d.edit(id).unwrap().lines =
        std::sync::Arc::new(parse_d("M20 20 C30 15 50 90 100 80 Z", 1., P::ZERO).unwrap());
    save(&test, &p.art, &d, None).unwrap();
    let st = stamp(&test);
    let second = load(&test).unwrap();
    assert_eq!(second.doc.get(id).unwrap().name, "手套 & 左袖");
    assert_eq!(
        second.doc.get(id).unwrap().lines[0].path(),
        "M20 20 C30 15 50 90 100 80 Z"
    );
    d.remove(id).unwrap();
    save(&test, &p.art, &d, st).unwrap();
    assert!(save(&test, &p.art, &d, st).is_err());
    let reopened = load(&test).unwrap();
    assert!(reopened.doc.layers.is_empty());
    assert_eq!(reopened.doc.next, id + 1);
    let b = test.with_file_name(format!(
        "{}·滚动回退.svg",
        test.file_stem().unwrap().to_string_lossy()
    ));
    assert!(load(&b).unwrap().doc.get(id).is_ok());
    d.bg = false;
    save(&test, &p.art, &d, stamp(&test)).unwrap();
    assert!(load(&b).unwrap().doc.get(id).is_err());
    assert!(!load(&test).unwrap().doc.bg);
    std::fs::remove_file(test).unwrap();
    std::fs::remove_file(b).unwrap();
}
#[test]
fn agent_atomic() {
    let src = Doc::template(1200);
    let id = src.active;
    assert!(apply(&src, &json!({"ops":[{"op":"add","name":"a"},{"op":"bad"}]})).is_err());
    let doc=apply(&src,&json!({"ops":[{"op":"set","id":id,"visible":false},{"op":"add","group":"发饰","name":"金属","d":"M2 2L100 100"},{"op":"erase","radius":6,"points":[[44,44]]}]})).unwrap();
    assert_eq!(doc.layers.len(), src.layers.len() + 1);
    assert_eq!(doc.selected().unwrap().lines.len(), 2);
    assert!(src.get(id).unwrap().visible && !doc.get(id).unwrap().visible);
    assert!(
        apply(
            &doc,
            &json!({"ops":[{"op":"set","locked":true},{"op":"delete"}]})
        )
        .is_err()
    );
    let mut h = History::new(src.clone());
    h.doc = doc;
    h.record(src);
    assert!(h.dirty());
    assert!(h.step(false));
    assert!(!h.dirty());
    assert!(h.doc.get(id).unwrap().visible);
    assert!(h.step(true));
    assert!(h.dirty())
}
#[test]
fn master_speed() {
    let start = std::time::Instant::now();
    let p = load(&sample()).unwrap();
    let load_time = start.elapsed();
    let mut h = History::new(p.doc);
    assert_eq!((p.art.w, p.art.h), (1200, 840));
    assert!(h.doc.layers.len() >= 12);
    while h.doc.layers.len() < 128 {
        h.doc.add("性能测试", "空白", 0xabcdef, 2.);
    }
    let t = std::time::Instant::now();
    for _ in 0..1000 {
        let prev = h.doc.clone();
        h.doc.layers[0].visible ^= true;
        h.record(prev);
    }
    let edit = t.elapsed();
    let s = svg(&p.art, &h.doc);
    let q = parse(&s).unwrap();
    assert_eq!(h.doc.layers.len(), q.doc.layers.len());
    for (a, b) in h.doc.layers.iter().zip(&q.doc.layers) {
        assert_eq!(
            (a.id, &a.name, a.color, a.visible),
            (b.id, &b.name, b.color, b.visible)
        );
        assert_eq!(a.lines.len(), b.lines.len());
    }
    println!(
        "128 layers, load {:?}, toggle with history: {:?} per operation",
        load_time,
        edit / 1000
    );
}
#[test]
fn png_dimensions_and_transparency() {
    let mut p = load(std::path::Path::new("assets/mark.png")).unwrap();
    p.doc.bg = false;
    let d=apply(&p.doc,&json!({"ops":[{"op":"add","name":"笔触","color":"#ff4411","width":6,"points":[[20,20],[100,20]]}]})).unwrap();
    std::fs::create_dir_all("target").unwrap();
    let file = PathBuf::from(format!("target/test-{}.png", tick()));
    export(&file, &p.art, &d).unwrap();
    let m = image::open(&file).unwrap().to_rgba8();
    assert_eq!(m.dimensions(), (256, 256));
    assert_eq!(m.get_pixel(50, 20).0, [255, 68, 17, 255]);
    assert_eq!(m.get_pixel(10, 90).0[3], 0);
    std::fs::remove_file(file).unwrap()
}
