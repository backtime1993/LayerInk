mod layer_tree;
use super::*;
use layerink::agent::apply;
use serde_json::json;
fn frame(c: &Context, e: &mut Editor, ev: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
        events: ev,
        ..Default::default()
    };
    let result = c.run(raw, |cx| {
        e.keys(cx);
        e.ui_main(cx);
        e.dialogs(cx)
    });
    let _ = c.tessellate(result.shapes, result.pixels_per_point);
}
fn press(p: Pos2, down: bool) -> Event {
    Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed: down,
        modifiers: Modifiers::NONE,
    }
}
fn click(c: &Context, e: &mut Editor, x: f32, y: f32) {
    let p = pos2(x, y);
    frame(c, e, vec![Event::PointerMoved(p)]);
    frame(c, e, vec![press(p, true)]);
    frame(c, e, vec![press(p, false)]);
}
fn key(c: &Context, e: &mut Editor, k: Key) {
    let event = |pressed| Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    frame(c, e, vec![event(true)]);
    frame(c, e, vec![event(false)]);
}
fn fresh_artwork() -> (Context, Editor) {
    let c = Context::default();
    style::init(&c);
    let src = PathBuf::from("assets/mark.png");
    let mut e = Editor::new(
        &c,
        src.clone(),
        load(&src).unwrap(),
        Instant::now(),
        false,
        false,
    );
    settle(&c, &mut e);
    (c, e)
}

#[test]
fn custom_first_part_cancel_create_undo_and_draw() {
    let (c, mut e) = fresh_artwork();
    assert!(e.h.doc.layers.is_empty() && e.mode == Tool::New);
    tap(&c, &mut e, "new-part");
    tap(&c, &mut e, "dialog-cancel");
    assert!(!e.h.dirty() && e.h.doc.next == 1);
    shortcut(&c, &mut e, Key::N, false);
    settle(&c, &mut e);
    frame(&c, &mut e, vec![Event::Text(" 虹膜 ".into())]);
    tap(&c, &mut e, "group-field");
    shortcut(&c, &mut e, Key::A, false);
    frame(&c, &mut e, vec![Event::Text("眼睛".into())]);
    tap(&c, &mut e, "dialog-apply");
    let layer = e.h.doc.selected().unwrap();
    assert_eq!(
        (layer.group.as_str(), layer.name.as_str()),
        ("眼睛", "虹膜")
    );
    assert!(e.mode == Tool::Pen);
    e.undo(false);
    assert!(e.h.doc.layers.is_empty() && !e.h.dirty());
    for mode in [Tool::Pen, Tool::New] {
        e.switch(mode);
        let a = canvas_point(&e, pos2(10., 10.));
        let b = canvas_point(&e, pos2(52., 28.));
        transform_drag(&c, &mut e, a, b);
        assert_eq!(e.h.doc.layers.len(), 1);
        assert_eq!(e.h.doc.selected().unwrap().lines.len(), 1);
        e.undo(false);
    }
}

#[test]
fn review_is_explicit_revision_bound_and_undoable() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (c, mut e) = fresh_artwork();
    tap(&c, &mut e, "parts-agent");
    tap(&c, &mut e, "dialog-cancel");
    assert!(!e.dialog() && !e.h.dirty());
    let rev = e.h.rev;
    let preview = e
        .agent_action(&json!({"action":"artwork","rev":rev}))
        .unwrap();
    let png = STANDARD.decode(preview["png"].as_str().unwrap()).unwrap();
    assert_eq!(
        image::load_from_memory(&png).unwrap().to_rgba8(),
        image::load_from_memory(&e.art.bytes).unwrap().to_rgba8()
    );
    let req = json!({"action":"propose","rev":rev,"parts":[
        {"group":"眼睛","name":"虹膜 "},{"group":"眼睛","name":"虹膜"},{"group":"眼睛","name":"瞳孔"},{"group":"眼睛","name":"高光"}
    ]});
    assert_eq!(e.agent_action(&req).unwrap()["suggested"], 3);
    assert!(e.agent_action(&json!({"action":"undo","rev":rev})).is_err());
    assert!(e.h.doc.layers.is_empty() && !e.h.dirty());
    settle(&c, &mut e);
    key(&c, &mut e, Key::Escape);
    assert!(!e.dialog() && !e.h.dirty());
    e.agent_action(&req).unwrap();
    settle(&c, &mut e);
    tap(&c, &mut e, "parts-toggle");
    tap(&c, &mut e, "dialog-apply");
    assert!(e.dialog() && e.h.doc.layers.is_empty());
    let Some(parts::Panel::Review(rows)) = &mut e.parts else {
        panic!()
    };
    rows[0].1 = true;
    rows[2].1 = true;
    settle(&c, &mut e);
    tap(&c, &mut e, "dialog-apply");
    assert_eq!(
        e.h.doc
            .layers
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        vec!["虹膜", "高光"]
    );
    assert!(e.agent_action(&req).is_err());
    assert!(
        e.agent_action(&json!({"action":"artwork","rev":rev}))
            .is_err()
    );
    assert_eq!(
        e.suggest(&json!([{"group":"眼睛","name":"虹膜"}])).unwrap(),
        0
    );
    assert!(!e.dialog());
    e.undo(false);
    assert!(e.h.doc.layers.is_empty() && !e.h.dirty());
    e.undo(true);
    assert_eq!(e.h.doc.layers.len(), 2);
}

#[test]
fn malformed_suggestions_never_mutate() {
    let (_, mut e) = fresh_artwork();
    for p in [
        json!([]),
        json!([{"group":" ","name":"A"}]),
        json!([{"group":"g","name":"a","op":"delete"}]),
        json!([{"group":"g","name":"a"},{"group":"g","name":"a\nb"}]),
        json!(vec![json!({"group":"g","name":"a"}); 257]),
    ] {
        assert!(e.suggest(&p).is_err());
        assert!(!e.dialog() && !e.h.dirty());
    }
}

#[test]
fn prune_only_unmodified_visible_legacy_layers() {
    let (c, mut e) = setup();
    e.h.doc.edit(1).unwrap().locked = true;
    e.h.doc.edit(2).unwrap().visible = false;
    e.h.doc.edit(3).unwrap().name = "自建".into();
    e.h.doc.edit(4).unwrap().color = 0;
    e.h.doc.edit(5).unwrap().width = 99.;
    e.h.doc.edit(6).unwrap().group = "特别".into();
    attach_path(&mut e, 7, "M10 10 L50 60");
    let custom = e.h.doc.add("自建", "发丝", 0x88ffff, 2.);
    let before = svg(&e.art, &e.h.doc);
    e.parts = Some(parts::Panel::Connect);
    settle(&c, &mut e);
    tap(&c, &mut e, "parts-prune");
    assert_eq!(svg(&e.art, &e.h.doc), before);
    tap(&c, &mut e, "dialog-apply");
    assert_eq!(e.h.doc.layers.len(), 8);
    assert!(e.h.doc.get(custom).is_ok() && e.h.doc.get(7).is_ok());
    e.undo(false);
    assert_eq!(svg(&e.art, &e.h.doc), before);
}

fn setup() -> (Context, Editor) {
    let c = Context::default();
    style::init(&c);
    let src = PathBuf::from("assets/mark.png");
    let mut e = Editor::new(
        &c,
        src.clone(),
        {
            let mut p = load(&src).unwrap();
            p.doc = layerink::model::Doc::template(p.art.w);
            p
        },
        Instant::now(),
        false,
        false,
    );
    frame(&c, &mut e, vec![]);
    frame(&c, &mut e, vec![]);
    (c, e)
}
fn transform_drag(c: &Context, e: &mut Editor, from: Pos2, to: Pos2) {
    frame(c, e, vec![Event::PointerMoved(from)]);
    frame(c, e, vec![press(from, true)]);
    frame(c, e, vec![Event::PointerMoved(to)]);
    frame(c, e, vec![press(to, false)]);
}
#[test]
fn transform_handles_preview_commit_and_undo() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M70 70 L170 70 L170 150 L70 150 Z");
    attach_path(&mut e, 2, "M10 10 L25 25");
    let original = svg(&e.art, &e.h.doc);
    let unrelated = e.h.doc.get(2).unwrap().lines.clone();
    let width = e.h.doc.get(1).unwrap().width;
    click(&c, &mut e, 218., 82.);
    assert!(e.transform.is_some());
    let zoom = e.zoom;
    let a = canvas_point(&e, pos2(70., 70.));
    let b = canvas_point(&e, pos2(170., 150.));
    transform_drag(&c, &mut e, b, b + (b - a) * 0.25);
    let tx = e.transform.as_ref().unwrap();
    assert!((tx.pose.scale - Vec2::splat(1.25)).length() < 0.001);
    assert!(tx.preview.bounds().min.distance(pos2(70., 70.)) < 0.01);
    let right = canvas_point(&e, pos2(195., 120.));
    transform_drag(&c, &mut e, right, right + vec2(25. * zoom, 0.));
    assert!((e.transform.as_ref().unwrap().pose.scale - vec2(1.5, 1.25)).length() < 0.001);
    let mid = canvas_point(&e, pos2(145., 120.));
    let step = vec2(10., 7.) * zoom;
    transform_drag(&c, &mut e, mid, mid + step);
    let center = mid + step;
    let radius = 50. * zoom + 29.;
    transform_drag(
        &c,
        &mut e,
        center - vec2(0., radius),
        center + vec2(radius, 0.),
    );
    let tx = e.transform.as_ref().unwrap();
    assert!((tx.pose.angle.to_degrees() - 90.).abs() < 0.01);
    assert!(tx.preview.bounds().center().distance(pos2(155., 127.)) < 0.01);
    assert!(
        tx.unmap_screen(tx.map_screen(a, mid, zoom), mid, zoom)
            .distance(a)
            < 0.01
    );
    assert_eq!(svg(&e.art, &e.h.doc), original);
    assert!(!e.h.dirty());
    assert!(e.agent_action(&json!({"action":"undo","rev":1})).is_err());
    key(&c, &mut e, Key::Enter);
    assert!(e.transform.is_none());
    let layer = e.h.doc.get(1).unwrap();
    assert!((layer.bounds().size() - vec2(100., 150.)).length() < 0.01);
    assert_eq!(layer.width, width);
    assert!(layer.lines[0].path().ends_with('Z'));
    assert!(std::sync::Arc::ptr_eq(
        &unrelated,
        &e.h.doc.get(2).unwrap().lines
    ));
    let encoded = svg(&e.art, &e.h.doc);
    let reopened = parse(&encoded).unwrap();
    assert_eq!(reopened.doc.get(1).unwrap().bounds(), layer.bounds());
    assert_eq!(e.h.rev, 2);
    e.undo(false);
    assert_eq!(svg(&e.art, &e.h.doc), original);
    e.undo(true);
    assert_eq!(svg(&e.art, &e.h.doc), encoded);
}
#[test]
fn transform_cancel_locks_and_curve_preservation() {
    let (c, mut e) = setup();
    e.start_transform();
    assert!(e.transform.is_none());
    attach_path(&mut e, 1, "M26 60 Q53 19 65 91 C110 114 178 102 185 55");
    e.h.doc.edit(1).unwrap().locked = true;
    e.start_transform();
    assert!(e.transform.is_none());
    e.h.doc.edit(1).unwrap().locked = false;
    e.h.doc.edit(1).unwrap().visible = false;
    e.start_transform();
    assert!(e.transform.is_none());
    e.h.doc.edit(1).unwrap().visible = true;
    let original = svg(&e.art, &e.h.doc);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
        modifiers: ctrl,
        events: vec![Event::Key {
            key: Key::T,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: ctrl,
        }],
        ..Default::default()
    };
    let _ = c.run(raw, |cx| e.keys(cx));
    assert!(e.transform.is_some());
    key(&c, &mut e, Key::ArrowRight);
    assert_eq!(e.transform.as_ref().unwrap().pose.offset.x, 1.);
    key(&c, &mut e, Key::Escape);
    assert!(e.transform.is_none());
    assert!(!e.h.dirty());
    assert_eq!(svg(&e.art, &e.h.doc), original);
    e.start_transform();
    e.transform.as_mut().unwrap().pose.angle = 0.5;
    click(&c, &mut e, 938., 82.);
    assert_eq!(e.transform.as_ref().unwrap().pose.angle, 0.);
    key(&c, &mut e, Key::ArrowUp);
    click(&c, &mut e, 1058., 82.);
    let d = e.h.doc.get(1).unwrap().lines[0].path();
    assert!(d.contains('Q') && d.contains('C') && !d.ends_with('Z'));
    assert_eq!(e.h.doc.get(1).unwrap().lines[0].points[0], pos2(26., 59.));
    assert_eq!(e.h.rev, 2);
}
// The list starts after the two contour actions and one group header.
fn first_layer_y(c: &Context) -> f32 {
    widget(c, "contour-merge").bottom() + 63.
}
fn second_layer_y(c: &Context) -> f32 {
    first_layer_y(c) + 34.
}
#[test]
fn ui_clicks() {
    let (c, mut e) = setup();
    let n = e.h.doc.layers.len();
    click(&c, &mut e, 1126., first_layer_y(&c));
    assert!(!e.h.doc.get(1).unwrap().visible, "eye toggled");
    click(&c, &mut e, 1126., first_layer_y(&c));
    assert!(e.h.doc.get(1).unwrap().visible);
    click(&c, &mut e, 1225., second_layer_y(&c));
    assert_eq!(e.h.doc.active, 2);
    click(&c, &mut e, 69., 81.);
    assert_eq!(e.mode, Tool::New);
    let a = pos2(450., 420.);
    let b = pos2(676., 420.);
    let z = pos2(660., 540.);
    frame(&c, &mut e, vec![Event::PointerMoved(a), press(a, true)]);
    frame(&c, &mut e, vec![Event::PointerMoved(b)]);
    frame(&c, &mut e, vec![Event::PointerMoved(z)]);
    frame(&c, &mut e, vec![press(z, false)]);
    assert_eq!(e.h.doc.layers.len(), n + 1);
    let id = e.h.doc.active;
    let line = &e.h.doc.get(id).unwrap().lines[0];
    assert_ne!(line.points.first(), line.points.last());
    assert_eq!(line.points.len(), 3);
    assert!(!line.path().ends_with('Z'));
    key(&c, &mut e, Key::E);
    assert_eq!(e.mode, Tool::Erase);
    click(&c, &mut e, 451., 421.);
    let er = e.h.doc.get(id).unwrap().lines[0].points[0];
    e.undo(false);
    assert_ne!(e.h.doc.get(id).unwrap().lines[0].points[0], er);
    key(&c, &mut e, Key::B);
    assert_eq!(e.mode, Tool::Pen);
    click(&c, &mut e, 570., 420.);
    assert_eq!(e.h.doc.get(id).unwrap().lines.len(), 2);
    click(&c, &mut e, 1412., 895.);
    assert!(e.h.doc.get(id).is_err());
    e.undo(false);
    assert!(e.h.doc.get(id).is_ok());
}
#[test]
fn multi_motion_and_single_undo() {
    let (c, mut e) = setup();
    key(&c, &mut e, Key::N);
    let n = e.h.doc.layers.len();
    let a = pos2(410., 460.);
    let b = pos2(500., 310.);
    let z = pos2(565., 418.);
    frame(
        &c,
        &mut e,
        vec![
            Event::PointerMoved(a),
            press(a, true),
            Event::PointerMoved(b),
            Event::PointerMoved(z),
            press(z, false),
        ],
    );
    assert_eq!(e.h.doc.layers.len(), n + 1);
    assert_eq!(e.h.doc.selected().unwrap().lines[0].points.len(), 3);
    e.undo(false);
    assert_eq!(e.h.doc.layers.len(), n);
    assert!(!e.h.dirty());
}
#[test]
fn unfinished_strokes_keep_the_end_outside_join_radius() {
    let (_ctx, mut e) = setup();
    for tool in [Tool::New, Tool::Pen] {
        for end in [pos2(141., 190.), pos2(147., 50.)] {
            let first = pos2(140., 50.);
            e.begin_line(tool, first);
            e.continue_line(pos2(50., 70.));
            e.continue_line(pos2(45., 130.));
            e.continue_line(end);
            e.end_line(false);
            let line = e.h.doc.selected().unwrap().lines.last().unwrap();
            assert_eq!(line.points.last(), Some(&end));
            assert_eq!(line.points.len(), 4);
            assert!(!line.path().ends_with('Z'));
            let encoded = svg(&e.art, &e.h.doc);
            let decoded = parse(&encoded).unwrap();
            let line = decoded.doc.selected().unwrap().lines.last().unwrap();
            assert_eq!(line.points.last(), Some(&end));
            assert_ne!(line.points.first(), line.points.last());
            e.undo(false);
            e.undo(true);
            assert_eq!(
                e.h.doc
                    .selected()
                    .unwrap()
                    .lines
                    .last()
                    .unwrap()
                    .points
                    .last(),
                Some(&end)
            );
        }
    }
}
fn attach_path(e: &mut Editor, id: u64, path: &str) {
    let l = e.h.doc.edit(id).unwrap();
    l.lines = std::sync::Arc::new(layerink::model::parse_d(path, 1., Pos2::ZERO).unwrap());
}
fn canvas_point(e: &Editor, q: Pos2) -> Pos2 {
    pos2(1440. * (1. - 0.235) * 0.5, 149. + (920. - 188.) * 0.5) + (q - e.pivot) * e.zoom
}
#[test]
fn canvas_pin_reveals_exact_row_and_keeps_document_clean() {
    let (c, mut e) = setup();
    let l = e.h.doc.layers.last().unwrap();
    let (id, group) = (l.id, l.group.clone());
    attach_path(&mut e, id, "M40 40 L210 40 L210 210 L40 210 Z");
    e.hidden.insert(group.clone());
    e.filter = "未匹配".into();
    key(&c, &mut e, Key::V);
    let pt = canvas_point(&e, pos2(100., 40.));
    let view = (e.zoom, e.pivot);
    click(&c, &mut e, pt.x, pt.y);
    frame(&c, &mut e, vec![]);
    assert!(e.filter.is_empty() && !e.hidden.contains(&group));
    assert_eq!(e.h.doc.active, id);
    assert_eq!(e.focused_id(), Some(id));
    assert_eq!(view, (e.zoom, e.pivot));
    let row = e
        .selection
        .row
        .expect("the actual layer row should be in view");
    assert!(
        row.left() > 1090. && row.top() >= 154. && row.bottom() <= 823.5,
        "{row:?}"
    );
    assert!(!e.h.doc.selected().unwrap().locked);
    let before = svg(&e.art, &e.h.doc);
    click(&c, &mut e, 940., 82.);
    assert_eq!(e.picked(), Some(id));
    assert_eq!(e.focused_id(), None);
    key(&c, &mut e, Key::G);
    assert_eq!(e.focused_id(), Some(id));
    key(&c, &mut e, Key::Escape);
    assert_eq!(e.picked(), None);
    assert_eq!(before, svg(&e.art, &e.h.doc));
    assert_eq!(e.h.rev, 1);
    assert!(!e.h.dirty());
    click(&c, &mut e, row.center().x, row.center().y);
    assert_eq!(e.focused_id(), Some(id));
    click(&c, &mut e, 535., 450.);
    assert_eq!(e.picked(), None);
}
#[test]
fn pin_cycle_respects_visibility_solo_and_distance() {
    use selection::{choose, hits};
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M30 40 L210 40");
    attach_path(&mut e, 2, "M30 41 L210 41");
    attach_path(&mut e, 3, "M30 41 L210 41");
    e.h.doc.edit(3).unwrap().visible = false;
    e.h.doc.edit(2).unwrap().locked = true;
    let pt = pos2(86., 41.);
    let list = hits(&e.h.doc, pt, 2., None);
    assert_eq!(list, [2, 1]);
    assert_eq!(choose(&list, None, false), Some(2));
    assert_eq!(choose(&list, Some(2), true), Some(1));
    assert_eq!(choose(&list, Some(1), true), Some(2));
    assert_eq!(hits(&e.h.doc, pt, 2., Some(1)), [1]);
    assert_eq!(hits(&e.h.doc, pt, 20., None), [2]);
    key(&c, &mut e, Key::V);
    let pos = canvas_point(&e, pt);
    click(&c, &mut e, pos.x, pos.y);
    assert_eq!(e.picked(), Some(2));
    assert!(e.h.doc.selected().unwrap().locked);
    let shift_click = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::SHIFT,
    };
    frame(&c, &mut e, vec![shift_click(true), shift_click(false)]);
    assert_eq!(e.picked(), Some(1));
    assert!(!e.h.dirty());
}
#[test]
fn tap_picks_drag_draws_even_on_a_line() {
    let (c, mut e) = setup();
    attach_path(&mut e, 2, "M30 40 L210 40");
    let n = e.h.doc.layers.len();
    let pos = canvas_point(&e, pos2(86., 40.));
    key(&c, &mut e, Key::N);
    click(&c, &mut e, pos.x, pos.y);
    assert_eq!(e.picked(), Some(2));
    assert_eq!(e.h.doc.layers.len(), n);
    assert_eq!(e.mode, Tool::Pick);
    assert!(!e.h.dirty());
    key(&c, &mut e, Key::N);
    let end = pos + vec2(110., 60.);
    frame(
        &c,
        &mut e,
        vec![press(pos, true), Event::PointerMoved(pos + vec2(2., 0.))],
    );
    assert!(e.selection.pending.is_some() && e.drag.is_none());
    frame(
        &c,
        &mut e,
        vec![Event::PointerMoved(end), press(end, false)],
    );
    assert_eq!(e.picked(), None);
    assert_eq!(e.h.doc.layers.len(), n + 1);
    let line = &e.h.doc.selected().unwrap().lines[0];
    assert_eq!(line.points.len(), 3);
    assert!(!line.path().ends_with('Z'));
    e.undo(false);
    assert!(!e.h.dirty());
    key(&c, &mut e, Key::B);
    e.select(1);
    click(&c, &mut e, pos.x, pos.y);
    assert_eq!(e.picked(), Some(2));
    assert_eq!(e.mode, Tool::Pen);
    assert!(e.h.doc.get(1).unwrap().lines.is_empty());
    assert!(!e.h.dirty());
}
#[test]
fn grey_75_percent_preserves_visible_gaps_and_previews_touching_caps() {
    let (_, mut e) = setup();
    attach_path(&mut e, 2, "M40 40 L210 40 L210 210 L40 210 Z");
    let (_, image) = selection::build_mask(e.h.doc.get(2).unwrap()).unwrap();
    assert_eq!(image[(0, 0)], Color32::WHITE);
    assert_eq!(e.shade.tint().a(), 191);
    assert_eq!(image[(image.width() / 2, image.height() / 2)].a(), 0);
    attach_path(&mut e, 2, "M40 40 L210 40 L210 210 L40 210 L40 40.1");
    let original = svg(&e.art, &e.h.doc);
    assert!(selection::build_mask(e.h.doc.get(2).unwrap()).is_some());
    assert_eq!(original, svg(&e.art, &e.h.doc));
    attach_path(&mut e, 2, "M40 40 L210 40 L210 210 L40 210 L40 56");
    assert!(selection::build_mask(e.h.doc.get(2).unwrap()).is_none());
}
#[test]
fn old_hand_strokes_can_focus_together_without_modifying_them() {
    let (_, mut e) = setup();
    attach_path(&mut e, 2, "M40 40 L160 40 L160 160 M40 41 L40 160 L159 160");
    let original = svg(&e.art, &e.h.doc);
    let (_, image) = selection::build_mask(e.h.doc.get(2).unwrap()).unwrap();
    assert_eq!(image[(image.width() / 2, image.height() / 2)].a(), 0);
    assert_eq!(original, svg(&e.art, &e.h.doc));
    attach_path(&mut e, 2, "M40 40 L160 40 L160 160 M40 95 L40 160 L159 160");
    assert!(selection::build_mask(e.h.doc.get(2).unwrap()).is_none());
}
#[test]
fn handmade_loop_closes_on_release_and_focus_survives_reselection() {
    for tool in [Tool::New, Tool::Pen] {
        let (c, mut e) = setup();
        let count = e.h.doc.layers.len();
        e.switch(tool);
        let a = pos2(400., 340.);
        let b = pos2(620., 340.);
        let d = pos2(620., 540.);
        let f = pos2(400., 540.);
        let near = pos2(400., 346.);
        frame(
            &c,
            &mut e,
            vec![
                Event::PointerMoved(a),
                press(a, true),
                Event::PointerMoved(b),
                Event::PointerMoved(d),
                Event::PointerMoved(f),
                Event::PointerMoved(near),
            ],
        );
        let id = e.h.doc.active;
        let l = e.h.doc.get(id).unwrap();
        assert!(outline::closing_outline(&l.lines, outline::join_radius(e.zoom)).is_some());
        assert_ne!(l.lines[0].points.first(), l.lines[0].points.last());
        assert_eq!(e.h.rev, 1);
        frame(&c, &mut e, vec![press(near, false)]);
        frame(&c, &mut e, vec![]);
        assert_eq!(e.mode, tool);
        assert_eq!(e.h.rev, 2);
        assert_eq!(e.h.doc.layers.len(), count + usize::from(tool == Tool::New));
        assert_eq!(e.focused_id(), Some(id));
        assert!(e.selection.row.is_some());
        let layer = e.h.doc.get(id).unwrap();
        let line = &layer.lines[0];
        assert_eq!(line.points.first(), line.points.last());
        assert!(line.path().ends_with('Z'));
        let q = canvas_point(&e, line.points[1]);
        let (_, image) = selection::build_mask(layer).unwrap();
        assert_eq!(image[(image.width() / 2, image.height() / 2)].a(), 0);
        let reopened = parse(&svg(&e.art, &e.h.doc)).unwrap();
        assert!(selection::build_mask(reopened.doc.get(id).unwrap()).is_some());
        key(&c, &mut e, Key::Escape);
        key(&c, &mut e, Key::V);
        click(&c, &mut e, q.x, q.y);
        assert_eq!(e.focused_id(), Some(id));
        assert_eq!(
            e.agent_action(&json!({"action":"status"})).unwrap()["shade"],
            0.75
        );
        e.undo(false);
        assert_eq!(e.h.doc.layers.len(), count);
        assert!(!e.h.dirty());
        e.undo(true);
        assert!(selection::build_mask(e.h.doc.get(id).unwrap()).is_some());
    }
}
#[test]
fn closing_a_multipart_outline_only_joins_its_own_strokes() {
    let (_, mut e) = setup();
    e.zoom = 1.;
    attach_path(
        &mut e,
        1,
        "M15 15 L16 18 M50 50 L190 50 M190 190 L190 51 M50 191 L189 190",
    );
    attach_path(&mut e, 2, "M50 50 L50 190");
    let other = e.h.doc.get(2).unwrap().lines.clone();
    let previous = e.h.doc.get(1).unwrap().lines.clone();
    e.begin_line(Tool::Pen, pos2(50., 188.));
    e.continue_line(pos2(50., 55.));
    e.end_line(false);
    let l = e.h.doc.get(1).unwrap();
    assert_eq!(l.lines.len(), 2);
    assert_eq!(l.lines[0].path(), previous[0].path());
    assert!(l.lines[1].path().ends_with('Z'));
    assert_eq!(e.focused_id(), Some(1));
    assert!(selection::build_mask(l).is_some());
    assert!(std::sync::Arc::ptr_eq(
        &other,
        &e.h.doc.get(2).unwrap().lines
    ));
    e.undo(false);
    assert!(std::sync::Arc::ptr_eq(
        &previous,
        &e.h.doc.get(1).unwrap().lines
    ));
    e.begin_line(Tool::Pen, pos2(50., 188.));
    e.continue_line(pos2(50., 97.));
    e.end_line(false);
    assert_eq!(e.h.doc.get(1).unwrap().lines.len(), 5);
    assert!(selection::build_mask(e.h.doc.get(1).unwrap()).is_none());
}
#[test]
fn only_small_gaps_on_real_loops_qualify() {
    use layerink::model::parse_d;
    let candidate = |path: &str, z: f32| {
        outline::closing_outline(
            &parse_d(path, 1., Pos2::ZERO).unwrap(),
            outline::join_radius(z),
        )
        .is_some()
    };
    let path = "M10 10 L120 10 L120 120 L10 120 L10 15";
    assert!(candidate(path, 1.));
    assert!(!candidate(path, 3.));
    assert!(!candidate("M0 0 L400 0 L400 400 L0 400 L0 20", 0.1));
    assert!(!candidate("M0 0 L8 0 L8 8 L0 8 L0 6", 1.));
    assert!(!candidate("M0 0 L80 80 L40 40 L1 1", 1.));
    assert!(!candidate("M0 0 L1 1", 1.));
}
#[test]
fn select_on_character_then_erase_and_undo() {
    let src = PathBuf::from("assets/demo.svg");
    let c = Context::default();
    style::init(&c);
    let mut e = Editor::new(
        &c,
        src.clone(),
        load(&src).unwrap(),
        Instant::now(),
        false,
        false,
    );
    for _ in 0..3 {
        frame(&c, &mut e, vec![])
    }
    assert_eq!(e.mode, Tool::Pick);
    let l =
        e.h.doc
            .layers
            .iter()
            .find(|l| l.name == "围巾飘带")
            .unwrap();
    let id = l.id;
    let paths = l.lines.clone();
    let pt = paths[0]
        .points
        .iter()
        .copied()
        .find(|q| selection::hits(&e.h.doc, *q, e.zoom, None) == vec![id])
        .unwrap();
    let q = canvas_point(&e, pt);
    click(&c, &mut e, q.x, q.y);
    frame(&c, &mut e, vec![]);
    assert_eq!(e.focused_id(), Some(id));
    assert!(e.selection.row.is_some());
    assert_eq!(e.h.rev, 1);
    assert!(!e.h.dirty());
    key(&c, &mut e, Key::S);
    assert_eq!(e.solo, Some(id));
    assert_eq!(e.focused_id(), None);
    key(&c, &mut e, Key::G);
    assert_eq!(e.solo, None);
    assert_eq!(e.focused_id(), Some(id));
    key(&c, &mut e, Key::E);
    click(&c, &mut e, q.x, q.y);
    assert_eq!(e.h.rev, 2);
    assert!(e.h.dirty());
    assert_eq!(e.focused_id(), Some(id));
    assert!(selection::build_mask(e.h.doc.get(id).unwrap()).is_none());
    e.undo(false);
    frame(&c, &mut e, vec![]);
    assert!(std::sync::Arc::ptr_eq(
        &paths,
        &e.h.doc.get(id).unwrap().lines
    ));
    assert_eq!(e.focused_id(), Some(id));
    assert!(selection::build_mask(e.h.doc.get(id).unwrap()).is_some());
    assert!(!e.h.dirty());
}
#[test]
fn ui_perf() {
    let src = PathBuf::from("assets/demo.svg");
    let c = Context::default();
    style::init(&c);
    let mut e = Editor::new(
        &c,
        src.clone(),
        load(&src).unwrap(),
        Instant::now(),
        false,
        false,
    );
    for _ in 0..3 {
        frame(&c, &mut e, vec![])
    }
    let t = Instant::now();
    for k in 0..100 {
        e.h.doc.layers[0].visible = k % 2 == 1;
        frame(&c, &mut e, vec![])
    }
    println!(
        "egui update+tessellation for demo edit {:?} per frame, GPU excluded",
        t.elapsed() / 100
    );
    let d = apply(
        &e.h.doc,
        &json!({"ops":[{"op":"set","id":e.h.doc.active,"locked":true}]}),
    )
    .unwrap();
    e.h.doc = d;
    e.begin_line(Tool::Erase, pos2(610., 515.));
    assert!(e.drag.is_none());
}

#[test]
fn annotation_buttons_draw_independent_layers_and_roundtrip() {
    use layerink::markup::Mark;
    let (c, mut e) = setup();
    let n = e.h.doc.layers.len();
    let mut initial = e.h.doc.clone();
    let a = canvas_point(&e, pos2(35., 50.));
    let b = canvas_point(&e, pos2(185., 135.));
    for (i, k) in [
        Kind::Box,
        Kind::Oval,
        Kind::Line,
        Kind::Poly,
        Kind::Arrow,
        Kind::Pencil,
        Kind::Marker,
        Kind::Mosaic,
        Kind::Blur,
        Kind::Text,
        Kind::Number,
    ]
    .into_iter()
    .enumerate()
    {
        let x =
            311. + i as f32 * 38. + if i >= 5 { 10. } else { 0. } + if i >= 9 { 10. } else { 0. };
        click(&c, &mut e, x, 82.);
        assert_eq!(e.mode, Tool::Mark(k));
        match k {
            Kind::Poly => {
                click(&c, &mut e, a.x, a.y);
                click(&c, &mut e, b.x, a.y);
                click(&c, &mut e, b.x, b.y);
                key(&c, &mut e, Key::Enter);
                assert_eq!(e.h.doc.selected().unwrap().lines[0].points.len(), 3);
            }
            Kind::Text => {
                click(&c, &mut e, a.x, a.y);
                frame(&c, &mut e, vec![]);
                frame(
                    &c,
                    &mut e,
                    vec![Event::Text("刘海 & <A> \"示例\"\n测试".into())],
                );
                e.apply_text();
                assert!(e.ann.text.is_none());
            }
            Kind::Number => click(&c, &mut e, b.x, b.y),
            _ => transform_drag(&c, &mut e, a, b),
        }
        frame(&c, &mut e, vec![]);
        let l = e.h.doc.selected().unwrap();
        assert_eq!(e.h.doc.layers.len(), n + i + 1, "{k:?}");
        assert_eq!(l.group, "标注");
        assert!(l.bounds().is_finite());
        assert!(match k {
            Kind::Text => matches!(l.mark, Mark::Text { .. }),
            Kind::Arrow => l.mark == Mark::Solid,
            Kind::Number => l.mark == Mark::Number(1),
            Kind::Marker => l.mark == Mark::Marker,
            Kind::Mosaic | Kind::Blur => l.mark.filter(),
            _ => l.mark == Mark::Stroke,
        });
    }
    let encoded = svg(&e.art, &e.h.doc);
    let reopened = parse(&encoded).unwrap();
    assert_eq!(reopened.doc.layers.len(), n + 11);
    for (before, after) in e.h.doc.layers.iter().zip(&reopened.doc.layers) {
        assert_eq!(before.mark, after.mark);
        assert_eq!(before.lines.len(), after.lines.len());
    }
    for _ in 0..11 {
        e.undo(false)
    }
    // Layer IDs are intentionally never reused, even when undoing all marks.
    assert_eq!(initial.next + 11, e.h.doc.next);
    initial.next = e.h.doc.next;
    assert!(svg(&e.art, &initial) == svg(&e.art, &e.h.doc));
    assert!(!e.h.dirty());
    for _ in 0..11 {
        e.undo(true)
    }
    assert!(encoded == svg(&e.art, &e.h.doc));
}

#[test]
fn caption_reedit_after_transform_preserves_basis_and_lock() {
    use layerink::markup::Mark;
    let (c, mut e) = setup();
    key(&c, &mut e, Key::T);
    assert_eq!(e.mode, Tool::Mark(Kind::Text));
    let p = canvas_point(&e, pos2(48., 54.));
    click(&c, &mut e, p.x, p.y);
    frame(&c, &mut e, vec![]);
    frame(&c, &mut e, vec![Event::Text("直线".into())]);
    e.apply_text();
    let id = e.h.doc.active;
    e.start_transform();
    e.transform.as_mut().unwrap().pose.angle = 0.45;
    e.finish_transform(true);
    let l = e.h.doc.get(id).unwrap();
    let b = l.bounds();
    let Mark::Text { basis, .. } = l.mark else {
        panic!()
    };
    assert_ne!(basis[0][1], basis[1][1]);
    let p = canvas_point(&e, b.center());
    click(&c, &mut e, p.x, p.y);
    assert!(e.ann.text.is_some());
    e.apply_text();
    let l = e.h.doc.get(id).unwrap();
    assert!((l.bounds().size() - b.size()).length() < 0.01);
    e.h.doc.edit(id).unwrap().locked = true;
    e.begin_text(b.center(), Some(id));
    assert!(e.ann.text.is_none());
}
#[test]
fn filled_shape_export_cancel_and_brush_effects() {
    use layerink::{markup::*, model::*};
    let (c, mut e) = setup();
    key(&c, &mut e, Key::R);
    let a = canvas_point(&e, pos2(32., 50.));
    let b = canvas_point(&e, pos2(196., 190.));
    click(&c, &mut e, 365., 127.);
    assert!(e.ann.fill);
    transform_drag(&c, &mut e, a, b);
    let id = e.h.doc.active;
    let ink = e.ann.ink;
    assert_eq!(e.h.doc.selected().unwrap().mark, Mark::Solid);
    assert_eq!(selection::hits(&e.h.doc, pos2(102., 104.), 1., None)[0], id);
    let path = std::env::temp_dir().join(format!("layerink-check-{}.png", std::process::id()));
    export(&path, &e.art, &e.h.doc).unwrap();
    let out = image::open(&path).unwrap().into_rgba8();
    assert_eq!(&out.get_pixel(100, 110).0[..3], &ink.to_be_bytes()[1..]);
    std::fs::remove_file(path).unwrap();
    key(&c, &mut e, Key::A);
    frame(&c, &mut e, vec![Event::PointerMoved(a)]);
    frame(&c, &mut e, vec![press(a, true), Event::PointerMoved(b)]);
    key(&c, &mut e, Key::Escape);
    frame(&c, &mut e, vec![press(b, false)]);
    assert_eq!(e.h.doc.active, id);
    assert_eq!(e.h.rev, 2);
    let mut source = Source::default();
    for k in [Kind::Mosaic, Kind::Blur] {
        e.ann.region = false;
        e.switch(Tool::Mark(k));
        transform_drag(&c, &mut e, a, b);
        let l = e.h.doc.selected().unwrap();
        assert!(matches!(l.mark, Mark::Filter { area: false, .. }));
        let patch = patch(l, &e.art, &mut source, 1.).unwrap().unwrap();
        assert!(patch.pixels.pixels().iter().any(|p| p.alpha() > 0));
        assert_eq!(patch.pixels.pixels()[0].alpha(), 0);
    }
    let mut ink_layer = Layer::new(999, "标注", "高亮", ink, 12.);
    ink_layer.lines = vec![Line::new(vec![pos2(20., 20.), pos2(90., 80.)])].into();
    ink_layer.mark = Mark::Marker;
    let m = patch(&ink_layer, &e.art, &mut source, 1.).unwrap().unwrap();
    assert_eq!(m.pixels.pixels().iter().map(|p| p.alpha()).max(), Some(104));
}

#[test]
fn constraints_and_arrow_styles() {
    let (_, mut e) = setup();
    let a = pos2(25., 25.);
    let b = pos2(150., 112.);
    for k in [Kind::Box, Kind::Oval, Kind::Line, Kind::Arrow] {
        e.switch(Tool::Mark(k));
        e.start_mark(k, a, false);
        e.ann.update(b, true, 1.);
        e.finish_mark();
        let r = e.h.doc.selected().unwrap().bounds();
        assert!((r.width() - r.height()).abs() < 0.1, "{k:?} {r:?}")
    }
    for style in [1, 2] {
        e.ann.arrow = style;
        e.start_mark(Kind::Arrow, a, false);
        e.ann.update(b, false, 1.);
        e.finish_mark();
        assert_eq!(e.h.doc.selected().unwrap().lines.len(), style)
    }
}

#[test]
fn tab_pairing_and_double_click_finish() {
    let (c, mut e) = setup();
    for (a, b) in [
        (Kind::Line, Kind::Arrow),
        (Kind::Box, Kind::Oval),
        (Kind::Mosaic, Kind::Blur),
    ] {
        e.switch(Tool::Mark(a));
        key(&c, &mut e, Key::Tab);
        assert_eq!(e.mode, Tool::Mark(b));
        key(&c, &mut e, Key::Tab);
        assert_eq!(e.mode, Tool::Mark(a));
        assert!(e.show_lines);
    }
    e.switch(Tool::Mark(Kind::Poly));
    click(&c, &mut e, 417., 372.);
    click(&c, &mut e, 572., 400.);
    click(&c, &mut e, 572., 400.);
    assert!(e.ann.draft.is_none());
    assert_eq!(e.h.doc.selected().unwrap().lines[0].points.len(), 2);
    assert_eq!(e.h.rev, 2);
}

fn shortcut(c: &Context, e: &mut Editor, key: Key, shift: bool) {
    let modifiers = Modifiers {
        ctrl: true,
        command: true,
        shift,
        ..Default::default()
    };
    for pressed in [true, false] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
            modifiers,
            events: vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = c.run(input, |ctx| {
            e.keys(ctx);
            e.ui_main(ctx);
            e.dialogs(ctx)
        });
    }
}

#[test]
fn transform_active_undo_rotation_only_then_continue_and_commit() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M65 75 H165 V155 H65 Z");
    let initial = svg(&e.art, &e.h.doc);
    let original = e.h.doc.get(1).unwrap().lines.clone();
    shortcut(&c, &mut e, Key::T, false);
    let mid = canvas_point(&e, pos2(115., 115.));
    let step = vec2(13., 9.) * e.zoom;
    transform_drag(&c, &mut e, mid, mid + step);
    let moved = e.transform.as_ref().unwrap().pose;
    assert!((moved.offset - vec2(13., 9.)).length() < 0.01);
    let corner = canvas_point(&e, pos2(165., 155.)) + step;
    let zoom = e.zoom;
    transform_drag(&c, &mut e, corner, corner + vec2(20., 16.) * zoom);
    let scaled = e.transform.as_ref().unwrap().pose;
    assert!((scaled.scale - Vec2::splat(1.2)).length() < 0.01);
    let expanded = e.transform.as_ref().unwrap().preview.bounds();
    let center = canvas_point(&e, expanded.center());
    let from = canvas_point(&e, expanded.right_top()) + vec2(14., -12.);
    let v = from - center;
    let to = center + vec2(-v.y, v.x);
    transform_drag(&c, &mut e, from, to);
    let rotated = e.transform.as_ref().unwrap().pose;
    assert!((rotated.angle.to_degrees() - 90.).abs() < 0.01);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, scaled);
    assert_eq!(e.transform.as_ref().unwrap().preview.bounds(), expanded);
    assert!(std::sync::Arc::ptr_eq(
        &original,
        &e.h.doc.get(1).unwrap().lines
    ));
    assert!(!e.h.dirty());
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, rotated);
    click(&c, &mut e, 992., 28.);
    assert_eq!(e.transform.as_ref().unwrap().pose, scaled);
    click(&c, &mut e, 1030., 28.);
    assert_eq!(e.transform.as_ref().unwrap().pose, rotated);
    shortcut(&c, &mut e, Key::Z, false);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, moved);
    shortcut(&c, &mut e, Key::Z, true);
    assert_eq!(e.transform.as_ref().unwrap().pose, scaled);
    key(&c, &mut e, Key::ArrowRight);
    let adjusted = e.transform.as_ref().unwrap().pose;
    assert_eq!(adjusted.offset, scaled.offset + Vec2::RIGHT);
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(
        e.transform.as_ref().unwrap().pose,
        adjusted,
        "branching after undo discards stale redo"
    );
    let destination = e.transform.as_ref().unwrap().preview.bounds();
    let p = canvas_point(&e, destination.center());
    click(&c, &mut e, p.x, p.y);
    assert!(e.transform.is_some());
    click(&c, &mut e, p.x, p.y);
    assert!(e.transform.is_none());
    assert_eq!(e.h.rev, 2);
    assert!(
        e.h.doc
            .get(1)
            .unwrap()
            .bounds()
            .center()
            .distance(destination.center())
            < 0.01
    );
    shortcut(&c, &mut e, Key::Z, false);
    assert!(svg(&e.art, &e.h.doc) == initial);
}

#[test]
fn transform_history_isolated_from_document_and_numeric_drag_is_one_step() {
    let (c, mut e) = setup();
    e.switch(Tool::Mark(Kind::Arrow));
    transform_drag(&c, &mut e, pos2(417., 350.), pos2(695., 460.));
    let before = svg(&e.art, &e.h.doc);
    let rev = e.h.rev;
    e.start_transform();
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.h.rev, rev);
    assert!(e.transform.is_some());
    let a = pos2(175., 82.);
    frame(&c, &mut e, vec![Event::PointerMoved(a)]);
    frame(&c, &mut e, vec![press(a, true)]);
    for offset in [15., 30., 50.] {
        frame(&c, &mut e, vec![Event::PointerMoved(a + vec2(offset, 0.))]);
    }
    frame(&c, &mut e, vec![press(a + vec2(50., 0.), false)]);
    let changed = e.transform.as_ref().unwrap().pose;
    assert!(changed.scale.x > 1.);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, Default::default());
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, changed);
    click(&c, &mut e, 941., 82.);
    assert_eq!(e.transform.as_ref().unwrap().pose, Default::default());
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, changed);
    key(&c, &mut e, Key::Escape);
    assert!(e.transform.is_none());
    assert_eq!(e.h.rev, rev);
    assert!(svg(&e.art, &e.h.doc) == before);
}

#[test]
fn corner_cursor_is_clockwise_and_handles_keep_scaling() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M60 68 H173 V160 H60 Z");
    e.start_transform();
    frame(&c, &mut e, vec![]);
    for (q, d) in [
        (pos2(60., 68.), vec2(-1., -1.)),
        (pos2(173., 68.), vec2(1., -1.)),
        (pos2(173., 160.), vec2(1., 1.)),
        (pos2(60., 160.), vec2(-1., 1.)),
    ] {
        let corner = canvas_point(&e, q);
        for (delta, expected) in [
            (
                0.,
                if d.x * d.y > 0. {
                    CursorIcon::ResizeNwSe
                } else {
                    CursorIcon::ResizeNeSw
                },
            ),
            (13., CursorIcon::None),
            (48., CursorIcon::Default),
        ] {
            let p = corner + d * delta;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
                events: vec![Event::PointerMoved(p)],
                ..Default::default()
            };
            let out = c.run(raw, |ctx| e.ui_main(ctx));
            assert_eq!(out.platform_output.cursor_icon, expected, "{p:?}");
            if expected == CursorIcon::None {
                assert!(out.shapes.iter().any(|s|matches!(&s.shape,Shape::Path(q) if q.points.len()==33 && q.points[0].distance(p)<11. && q.points[32].x>p.x+7.)));
            }
        }
    }
}

#[test]
fn panels_keep_normal_color_through_drawing_and_transform() {
    let (c, mut e) = setup();
    let run = |e: &mut Editor| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
            ..Default::default()
        };
        let out = c.run(input, |cx| e.ui_main(cx));
        for p in [pos2(640., 15.), pos2(1122., 120.), pos2(600., 901.)] {
            assert!(
                out.shapes.iter().any(
                    |s| matches!(&s.shape,Shape::Rect(r) if r.rect.contains(p)&&r.fill==style::BG)
                ),
                "panel at {p:?} was dimmed during {:?}",
                e.mode
            );
        }
    };
    let n = e.h.doc.layers.len();
    let a = canvas_point(&e, pos2(40., 60.));
    let b = canvas_point(&e, pos2(120., 134.));
    for k in [
        Kind::Box,
        Kind::Oval,
        Kind::Arrow,
        Kind::Line,
        Kind::Poly,
        Kind::Pencil,
        Kind::Marker,
        Kind::Mosaic,
        Kind::Blur,
    ] {
        e.switch(Tool::Mark(k));
        frame(&c, &mut e, vec![Event::PointerMoved(a)]);
        frame(&c, &mut e, vec![press(a, true)]);
        frame(&c, &mut e, vec![Event::PointerMoved(b)]);
        assert!(e.ann.draft.is_some());
        run(&mut e);
        key(&c, &mut e, Key::Escape);
        frame(&c, &mut e, vec![press(b, false)]);
        assert!(e.ann.draft.is_none());
        assert_eq!(e.h.doc.layers.len(), n);
    }
    attach_path(&mut e, 1, "M45 80 H120 V150 Z");
    e.start_transform();
    run(&mut e);
    click(&c, &mut e, 1126., first_layer_y(&c));
    assert!(e.h.doc.get(1).unwrap().visible);
}

#[test]
fn undo_while_mouse_is_down_and_manual_entry_preserve_prior_step() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M55 50 H180 V160 H55 Z");
    e.start_transform();
    key(&c, &mut e, Key::ArrowDown);
    let moved = e.transform.as_ref().unwrap().pose;
    let a = canvas_point(&e, pos2(100., 110.));
    let b = a + vec2(30., 40.);
    frame(&c, &mut e, vec![Event::PointerMoved(a)]);
    frame(&c, &mut e, vec![press(a, true)]);
    frame(&c, &mut e, vec![Event::PointerMoved(b)]);
    assert_ne!(e.transform.as_ref().unwrap().pose, moved);
    shortcut(&c, &mut e, Key::Z, false);
    frame(&c, &mut e, vec![press(b, false)]);
    assert_eq!(e.transform.as_ref().unwrap().pose, moved);
    click(&c, &mut e, 423., 82.);
    frame(&c, &mut e, vec![]);
    frame(&c, &mut e, vec![Event::Text("37".into())]);
    key(&c, &mut e, Key::Enter);
    assert!((e.transform.as_ref().unwrap().pose.angle.to_degrees() - 37.).abs() < 0.01);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.transform.as_ref().unwrap().pose, moved);
    assert_eq!(e.h.rev, 1);
}

#[test]
fn undo_number_then_place_again_and_delete_middle_arrow() {
    let (c, mut e) = setup();
    e.switch(Tool::Mark(Kind::Number));
    e.ann.next = 7;
    click(&c, &mut e, 421., 355.);
    click(&c, &mut e, 506., 355.);
    assert_eq!(e.ann.next, 9);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.ann.next, 8);
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(e.ann.next, 9);
    shortcut(&c, &mut e, Key::Z, false);
    click(&c, &mut e, 585., 355.);
    assert_eq!(
        e.h.doc.selected().unwrap().mark,
        layerink::markup::Mark::Number(8)
    );
    e.switch(Tool::Mark(Kind::Arrow));
    let mut ids = vec![];
    for y in [350., 400., 450.] {
        transform_drag(&c, &mut e, pos2(420., y), pos2(505., y));
        ids.push(e.h.doc.active);
    }
    e.select(ids[1]);
    e.delete();
    transform_drag(&c, &mut e, pos2(420., 500.), pos2(505., 500.));
    assert_ne!(
        e.h.doc.get(ids[2]).unwrap().name,
        e.h.doc.selected().unwrap().name
    );
}

#[test]
fn quick_clicks_in_different_places_do_not_confirm_transform() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M45 55 H195 V180 H45 Z");
    e.start_transform();
    click(&c, &mut e, 453., 430.);
    click(&c, &mut e, 511., 466.);
    assert!(e.transform.is_some());
    assert!(!e.h.dirty());
    let p = pos2(512., 466.);
    frame(&c, &mut e, vec![Event::PointerMoved(p), press(p, true)]);
    frame(&c, &mut e, vec![press(p + vec2(1., 1.), false)]);
    assert!(e.transform.is_none());
    assert!(!e.h.dirty());
}

fn open_row_menu(c: &Context, e: &mut Editor, p: Pos2) {
    frame(c, e, vec![Event::PointerMoved(p)]);
    for pressed in [true, false] {
        frame(
            c,
            e,
            vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    for _ in 0..3 {
        frame(c, e, vec![])
    }
}
fn menu_item(c: &Context, id: u64) -> Response {
    c.read_response(Id::new(("remove-layer", id)))
        .expect("the right-click menu should show the layer delete action")
}
#[test]
fn context_delete_targets_clicked_row_and_undo_restores_it() {
    let (c, mut e) = setup();
    attach_path(&mut e, 2, "M10 20 L110 150");
    e.pin(1, false);
    e.solo = Some(1);
    let before = svg(&e.art, &e.h.doc);
    open_row_menu(&c, &mut e, pos2(1220., second_layer_y(&c)));
    assert!(Popup::is_any_open(&c));
    assert_eq!(e.h.doc.active, 1);
    let b = menu_item(&c, 2).rect.center();
    click(&c, &mut e, b.x, b.y);
    assert!(e.h.doc.get(2).is_err());
    assert_eq!(e.h.doc.active, 1);
    assert_eq!(e.solo, Some(1));
    assert_eq!(e.selection.pinned, Some(1));
    assert!(!Popup::is_any_open(&c));
    shortcut(&c, &mut e, Key::Z, false);
    assert!(svg(&e.art, &e.h.doc) == before);
    shortcut(&c, &mut e, Key::Y, false);
    assert!(e.h.doc.get(2).is_err());
    assert!(e.h.doc.get(1).is_ok());
}

#[test]
fn right_click_locked_layer_escape_and_delete_key_are_scoped() {
    let (c, mut e) = setup();
    e.h.doc.edit(2).unwrap().locked = true;
    let before = svg(&e.art, &e.h.doc);
    open_row_menu(&c, &mut e, pos2(1409., second_layer_y(&c)));
    let b = menu_item(&c, 2).rect.center();
    click(&c, &mut e, b.x, b.y);
    assert!(svg(&e.art, &e.h.doc) == before);
    open_row_menu(&c, &mut e, pos2(1225., second_layer_y(&c)));
    key(&c, &mut e, Key::Delete);
    assert!(svg(&e.art, &e.h.doc) == before);
    key(&c, &mut e, Key::Escape);
    assert!(!Popup::is_any_open(&c));
    e.h.doc.edit(2).unwrap().locked = false;
    open_row_menu(&c, &mut e, pos2(1125., second_layer_y(&c)));
    assert!(e.h.doc.get(2).unwrap().visible);
    key(&c, &mut e, Key::Delete);
    assert!(e.h.doc.get(2).is_err());
    assert_eq!(e.h.doc.active, 1);
    assert_eq!(e.h.rev, 2);
}
#[test]
fn right_click_search_results_and_non_layer_rows() {
    let (c, mut e) = setup();
    for y in [172., 847.] {
        open_row_menu(&c, &mut e, pos2(1205., y));
        assert!(!Popup::is_any_open(&c));
    }
    let id = e.h.doc.layers.last().unwrap().id;
    e.h.doc.edit(id).unwrap().name = "仅此一层".into();
    e.filter = "仅此一层".into();
    frame(&c, &mut e, vec![]);
    open_row_menu(&c, &mut e, pos2(1170., first_layer_y(&c)));
    let p = menu_item(&c, id).rect.center();
    click(&c, &mut e, p.x, p.y);
    assert!(e.h.doc.get(id).is_err());
    assert_eq!(e.h.doc.active, 1);
    assert_eq!(e.filter, "仅此一层");
}

fn settle(c: &Context, e: &mut Editor) {
    for _ in 0..4 {
        frame(c, e, vec![])
    }
}
fn widget(c: &Context, id: impl std::hash::Hash) -> Rect {
    c.read_response(Id::new(id)).expect("visible widget").rect
}
fn tap(c: &Context, e: &mut Editor, id: impl std::hash::Hash) {
    let at = widget(c, id).center();
    click(c, e, at.x, at.y);
    settle(c, e);
}

#[test]
fn rename_replaces_selection_rejects_empty_and_avoids_noop() {
    let (c, mut e) = setup();
    key(&c, &mut e, Key::F2);
    settle(&c, &mut e);
    key(&c, &mut e, Key::Enter);
    assert!(e.rename.is_none() && !e.h.dirty());
    key(&c, &mut e, Key::F2);
    settle(&c, &mut e);
    frame(&c, &mut e, vec![Event::Text("  ".into())]);
    key(&c, &mut e, Key::Enter);
    assert!(e.rename.is_some() && !e.h.dirty());
    tap(&c, &mut e, "dialog-cancel");
    key(&c, &mut e, Key::F2);
    settle(&c, &mut e);
    frame(&c, &mut e, vec![Event::Text(" 新名称 ".into())]);
    key(&c, &mut e, Key::Enter);
    assert_eq!(e.h.doc.selected().unwrap().name, "新名称");
    assert_eq!(e.h.rev, 2);
}

#[test]
fn group_dropdown_escape_only_closes_the_top_level() {
    let (c, mut e) = setup();
    e.h.doc.edit(2).unwrap().group = "已有分组".into();
    e.edit_name(1);
    settle(&c, &mut e);
    let at = widget(&c, "group-field").right_center() + vec2(21., 0.);
    click(&c, &mut e, at.x, at.y);
    settle(&c, &mut e);
    assert!(Popup::is_any_open(&c));
    key(&c, &mut e, Key::Escape);
    assert!(!Popup::is_any_open(&c) && e.rename.is_some());
    click(&c, &mut e, at.x, at.y);
    settle(&c, &mut e);
    tap(&c, &mut e, ("choose-group", "已有分组"));
    assert!(!Popup::is_any_open(&c) && e.rename.is_some());
    tap(&c, &mut e, "dialog-apply");
    assert_eq!(e.h.doc.get(1).unwrap().group, "已有分组");
    e.edit_name(1);
    settle(&c, &mut e);
    key(&c, &mut e, Key::Escape);
    assert!(e.rename.is_none());
}
#[test]
fn text_picker_cancel_and_hex_entry_then_commit_once() {
    let (c, mut e) = setup();
    e.begin_text(pos2(20., 20.), None);
    settle(&c, &mut e);
    frame(&c, &mut e, vec![Event::Text("Ink".into())]);
    tap(&c, &mut e, "text-color");
    assert!(Popup::is_any_open(&c));
    key(&c, &mut e, Key::Escape);
    assert!(e.ann.text.is_some() && !Popup::is_any_open(&c));
    tap(&c, &mut e, "text-color");
    tap(&c, &mut e, "picker-hex");
    shortcut(&c, &mut e, Key::A, false);
    frame(&c, &mut e, vec![Event::Text("zzz".into())]);
    tap(&c, &mut e, "apply-color");
    assert!(Popup::is_any_open(&c));
    tap(&c, &mut e, "picker-hex");
    shortcut(&c, &mut e, Key::A, false);
    frame(&c, &mut e, vec![Event::Text("#3412AB".into())]);
    tap(&c, &mut e, "apply-color");
    assert!(e.ann.text.is_some() && !Popup::is_any_open(&c) && !e.h.dirty());
    shortcut(&c, &mut e, Key::Enter, false);
    assert!(e.ann.text.is_none());
    assert_eq!(e.h.rev, 2);
    assert_eq!(e.h.doc.selected().unwrap().color, 0x3412ab);
}
#[test]
fn save_prompt_cancel_and_shortcut_tabs_preserve_document() {
    let (c, mut e) = setup();
    e.help = true;
    settle(&c, &mut e);
    tap(&c, &mut e, ("help-tab", 2usize));
    assert_eq!(
        c.data_mut(|d| d.get_temp::<usize>(Id::new("help-category"))),
        Some(2)
    );
    key(&c, &mut e, Key::Escape);
    assert!(!e.help);
    e.pending = Some(Pending::Quit);
    settle(&c, &mut e);
    key(&c, &mut e, Key::Escape);
    assert!(!e.closing && !e.dialog());
    e.pending = Some(Pending::Open("not-a-project".into()));
    settle(&c, &mut e);
    tap(&c, &mut e, "dialog-cancel");
    assert!(!e.closing && !e.dialog() && !e.h.dirty());
}

#[test]
fn shade_sliders_preview_without_history_and_reset() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M40 40 H180 V180 H40 Z");
    let before = svg(&e.art, &e.h.doc);
    e.pin(1, true);
    settle(&c, &mut e);
    tap(&c, &mut e, "shade-options");
    let strength = widget(&c, "shade-strength");
    let grey = widget(&c, "shade-lightness");
    transform_drag(&c, &mut e, strength.center(), strength.left_center());
    assert_eq!(e.shade.strength, 0);
    assert_eq!(e.shade.tint(), Color32::TRANSPARENT);
    assert_eq!(e.shade.mix(Color32::RED), Color32::RED);
    click(&c, &mut e, strength.right(), strength.center().y);
    click(&c, &mut e, grey.left(), grey.center().y);
    assert_eq!(e.shade.tint(), Color32::BLACK);
    click(&c, &mut e, grey.right(), grey.center().y);
    assert_eq!(e.shade.mix(Color32::RED), Color32::WHITE);
    assert_eq!(
        e.agent_action(&json!({"action":"status"})).unwrap()["shade"],
        1.
    );
    key(&c, &mut e, Key::Escape);
    assert_eq!(e.focused_id(), Some(1));
    assert!(!Popup::is_any_open(&c));
    e.unpin();
    e.pin(1, true);
    settle(&c, &mut e);
    assert_eq!(e.shade.strength, 100);
    tap(&c, &mut e, "shade-options");
    tap(&c, &mut e, "shade-reset");
    assert_eq!(e.shade, shade::Shade::default());
    key(&c, &mut e, Key::Escape);
    e.start_transform();
    settle(&c, &mut e);
    tap(&c, &mut e, "shade-options");
    key(&c, &mut e, Key::Escape);
    assert!(e.transform.is_some() && !Popup::is_any_open(&c));
    assert_eq!(svg(&e.art, &e.h.doc), before);
    assert_eq!(e.h.rev, 1);
    assert!(!e.h.dirty());
}
#[test]
fn shade_preferences_roundtrip_invalid_falls_back() {
    let path = std::env::temp_dir().join(format!("layerink-shade-{}.json", std::process::id()));
    let wanted = shade::Shade {
        strength: 23,
        lightness: 80,
        dim: 33,
    };
    wanted.save(&path).unwrap();
    assert_eq!(shade::Shade::load(&path), wanted);
    for bad in ["", r#"{"strength":101,"lightness":33,"dim":42}"#] {
        fs::write(&path, bad).unwrap();
        assert_eq!(shade::Shade::load(&path), shade::Shade::default());
    }
    fs::remove_file(path).unwrap();
}
#[test]
fn compact_window_keeps_shade_control_and_text_dialog_in_view() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M50 50 L100 100");
    e.pin(1, true);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1024., 640.));
    for id in ["shade-options", "caption-input", "dialog-apply"] {
        if id == "caption-input" {
            e.begin_text(pos2(15., 20.), None);
        }
        for _ in 0..4 {
            let _ = c.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |cx| {
                    e.ui_main(cx);
                    e.dialogs(cx)
                },
            );
        }
        assert!(screen.contains_rect(widget(&c, id)));
    }
}
#[test]
fn dim_background_is_shared_but_independent_of_focus_and_history() {
    let (c, mut e) = setup();
    e.edit_name(1);
    settle(&c, &mut e);
    tap(&c, &mut e, "dim-options");
    let r = widget(&c, "dim-strength");
    transform_drag(&c, &mut e, r.center(), r.left_center());
    assert_eq!(e.shade.backdrop().a(), 0);
    assert_eq!(e.shade.strength, 75);
    key(&c, &mut e, Key::Escape);
    assert!(e.rename.is_some() && !Popup::is_any_open(&c));
    tap(&c, &mut e, "dialog-cancel");
    e.pending = Some(Pending::Quit);
    settle(&c, &mut e);
    tap(&c, &mut e, "dim-options");
    assert_eq!(e.shade.dim, 0);
    tap(&c, &mut e, "dim-reset");
    assert_eq!(e.shade.dim, 38);
    key(&c, &mut e, Key::Escape);
    assert!(e.pending.is_some() && !e.closing);
    key(&c, &mut e, Key::Escape);
    assert!(!e.dialog() && !e.closing && !e.h.dirty());
}

#[test]
fn psd_background_cancel_failure_and_success_preserve_work() {
    let (c, mut e) = setup();
    let src = e.source.clone();
    let path = PathBuf::from(format!("target/import-check-{}.psd", std::process::id()));
    fs::create_dir_all("target").unwrap();
    fs::write(&path, b"8BPS").unwrap();
    e.request(Pending::Open(path.clone()), &c);
    assert!(e.dialog());
    key(&c, &mut e, Key::Escape);
    assert!(!e.dialog() && e.source == src);
    let wait = |e: &mut Editor| {
        let until = Instant::now() + Duration::from_secs(5);
        while e.importing.is_some() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
            e.poll(&c);
        }
    };
    e.request(Pending::Open(path.clone()), &c);
    wait(&mut e);
    assert!(e.import_error.is_some() && e.source == src);
    settle(&c, &mut e);
    tap(&c, &mut e, "import-close");
    assert!(!e.dialog());
    let mut file = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
    file.extend(20u32.to_be_bytes());
    file.extend(40u32.to_be_bytes());
    file.extend([0, 8, 0, 3]);
    file.extend([0; 14]);
    file.extend([90; 40 * 20 * 3]);
    fs::write(&path, &file).unwrap();
    e.add(false);
    settle(&c, &mut e);
    tap(&c, &mut e, "dialog-apply");
    assert!(e.h.dirty());
    e.request(Pending::Open(path.clone()), &c);
    assert!(e.pending.is_some() && e.importing.is_none());
    settle(&c, &mut e);
    tap(&c, &mut e, "dialog-cancel");
    assert!(e.h.dirty() && e.source == src);
    assert!(OPEN_TYPES.contains(&"psd"));
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
        dropped_files: vec![DroppedFile {
            path: Some(path.clone()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let _ = c.run(raw, |ctx| e.drop_file(ctx));
    settle(&c, &mut e);
    tap(&c, &mut e, "discard");
    wait(&mut e);
    assert_eq!(e.source, path);
    assert!(!e.dialog() && !e.h.dirty() && e.path.is_none());
    assert!(e.h.doc.layers.is_empty());
    assert_eq!((e.art.w, e.art.h), (40, 20));
    assert_eq!(fs::read(&path).unwrap(), file);
    fs::remove_file(path).unwrap();
}
#[test]
fn nodes_drag_preview_undo_and_persistence() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M30 100Q70 25 110 100C140 180 180 160 205 100Z");
    attach_path(&mut e, 2, "M23 25L68 30");
    let other = e.h.doc.get(2).unwrap().lines.clone();
    e.pin(1, true);
    let original = svg(&e.art, &e.h.doc);
    click(&c, &mut e, 257., 82.);
    assert_eq!(e.mode, Tool::Nodes);
    let a = canvas_point(&e, pos2(110., 100.));
    let b = canvas_point(&e, pos2(124., 108.));
    frame(&c, &mut e, vec![Event::PointerMoved(a), press(a, true)]);
    frame(&c, &mut e, vec![Event::PointerMoved(b)]);
    assert!(e.nodes.dragging());
    assert_ne!(
        e.nodes.preview().unwrap().lines[0].path(),
        e.h.doc.selected().unwrap().lines[0].path()
    );
    assert_eq!(svg(&e.art, &e.h.doc), original);
    let rev = e.h.rev;
    assert!(e.agent_action(&json!({"action":"save","rev":rev})).is_err());
    key(&c, &mut e, Key::Escape);
    frame(&c, &mut e, vec![press(b, false)]);
    assert_eq!(svg(&e.art, &e.h.doc), original);
    assert!(!e.nodes.dragging() && e.mode == Tool::Pick);
    key(&c, &mut e, Key::D);
    transform_drag(&c, &mut e, a, b);
    assert_eq!(e.h.rev, rev + 1);
    let result = svg(&e.art, &e.h.doc);
    let reopened = parse(&result).unwrap();
    let line = &reopened.doc.get(1).unwrap().lines[0];
    assert!(line.path().contains('C') && line.path().ends_with('Z'));
    assert!(
        line.points
            .iter()
            .any(|v| v.distance(pos2(124., 108.)) < 0.01)
    );
    assert!(std::sync::Arc::ptr_eq(
        &other,
        &e.h.doc.get(2).unwrap().lines
    ));
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(svg(&e.art, &e.h.doc), original);
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(svg(&e.art, &e.h.doc), result);
}

#[test]
fn nodes_double_click_entry_split_and_delete_only_current_stroke() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M22 50L208 50 M22 175L208 175");
    e.switch(Tool::Pick);
    let n = e.h.doc.layers.len();
    let a = canvas_point(&e, pos2(140., 175.));
    click(&c, &mut e, a.x, a.y);
    click(&c, &mut e, a.x, a.y);
    assert_eq!(e.mode, Tool::Nodes);
    assert_eq!(e.h.rev, 1);
    let first = e.h.doc.get(1).unwrap().lines[0].path();
    let b = canvas_point(&e, pos2(105., 175.));
    // Separate the two double-click gestures.
    for _ in 0..35 {
        frame(&c, &mut e, vec![]);
    }
    click(&c, &mut e, b.x, b.y);
    click(&c, &mut e, b.x, b.y);
    assert_eq!(e.h.rev, 2);
    assert_eq!(e.h.doc.get(1).unwrap().lines[1].points.len(), 3);
    key(&c, &mut e, Key::Delete);
    key(&c, &mut e, Key::Delete);
    assert_eq!(e.h.doc.layers.len(), n);
    assert_eq!(e.h.doc.get(1).unwrap().lines[0].path(), first);
    assert_eq!(e.h.doc.get(1).unwrap().lines[1].points.len(), 2);
    assert_eq!(e.h.rev, 3);
    assert!(!e.h.doc.get(1).unwrap().lines[1].path().ends_with('Z'));
}

#[test]
fn nodes_respect_visibility_lock_and_drag_scope() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M22 50L110 80L208 50");
    e.pin(1, true);
    key(&c, &mut e, Key::D);
    e.h.doc.edit(1).unwrap().locked = true;
    key(&c, &mut e, Key::Delete);
    assert_eq!(e.h.rev, 1);
    e.h.doc.edit(1).unwrap().locked = false;
    e.h.doc.edit(1).unwrap().visible = false;
    key(&c, &mut e, Key::Delete);
    assert_eq!(e.h.rev, 1);
    assert_eq!(e.h.doc.get(1).unwrap().lines[0].points.len(), 3);
}

// Set LAYERINK_TEST_SVG to exercise an arbitrary local project without writing to it.
#[test]
fn node_handle_roundtrip_on_native_project() {
    use layerink::{markup::Mark, model::P};
    use svgtypes::{SimplePathSegment::*, SimplifyingPathParser};
    let c = Context::default();
    style::init(&c);
    let path = std::env::var_os("LAYERINK_TEST_SVG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("assets/demo.svg"));
    let proj = load(&path).unwrap();
    let mut e = Editor::new(&c, path.clone(), proj, Instant::now(), false, false);
    settle(&c, &mut e);
    let filter = std::env::var("LAYERINK_TEST_LAYER").ok();
    let mut exercised = 0;
    for layer in e.h.doc.layers.clone() {
        if layer.mark != Mark::Stroke
            || layer.editable().is_err()
            || filter.as_ref().is_some_and(|name| name != &layer.name)
        {
            continue;
        }
        let Some(line) = layer.lines.first() else {
            continue;
        };
        let Some(raw) = line.raw.as_deref() else {
            continue;
        };
        let mut path_segments = SimplifyingPathParser::from(raw);
        let Some(Ok(MoveTo { x, y })) = path_segments.next() else {
            continue;
        };
        let anchor = pos2(x as f32, y as f32);
        let handle = match path_segments.next() {
            Some(Ok(CurveTo { x1, y1, .. })) => pos2(x1 as f32, y1 as f32),
            Some(Ok(Quadratic { x1, y1, .. })) => anchor.lerp(pos2(x1 as f32, y1 as f32), 2. / 3.),
            _ => continue,
        };
        if handle.distance(anchor) < 1. {
            continue;
        }
        e.focus(layer.id);
        settle(&c, &mut e);
        e.start_nodes(Some(anchor));
        let original = svg(&e.art, &e.h.doc);
        let from = canvas_point(&e, handle);
        let to = from + vec2(12., -9.);
        let prev = e.h.rev;
        transform_drag(&c, &mut e, from, to);
        assert_eq!(e.h.rev, prev + 1, "{}", layer.name);
        let edited = svg(&e.art, &e.h.doc);
        let loaded = parse(&edited).unwrap();
        let rebuilt = &loaded.doc.get(layer.id).unwrap().lines[0];
        assert!(rebuilt.points.first().unwrap().distance(anchor) < 0.001);
        let mut pieces = SimplifyingPathParser::from(rebuilt.raw.as_deref().unwrap());
        let Some(Ok(CurveTo { x1, y1, .. })) = pieces.nth(1) else {
            panic!("missing cubic")
        };
        let actual = P::new(x1 as f32, y1 as f32);
        assert!(actual.distance(handle + (to - from) / e.zoom) < 0.002);
        assert_eq!(loaded.doc.layers.len(), e.h.doc.layers.len());
        let mut restored = loaded.doc;
        *restored.edit(layer.id).unwrap() = layer.clone();
        assert!(svg(&loaded.art, &restored) == original);
        shortcut(&c, &mut e, Key::Z, false);
        assert!(svg(&e.art, &e.h.doc) == original);
        println!(
            "{} | {} | {} layers | one handle moved, other layers intact, undo OK",
            path.display(),
            layer.name,
            e.h.doc.layers.len()
        );
        exercised += 1;
        break;
    }
    assert_eq!(exercised, 1);
}

#[test]
fn contour_merge_ui_preserves_curves_and_undo() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M20 30 C40 10 80 10 100 30 L100 100 L20 100 Z");
    attach_path(&mut e, 2, "M60 50 L60 120 L135 120 Q160 90 135 50 Z");
    attach_path(&mut e, 3, "M80 75 L86 75 L86 81 L80 81 Z");
    let old = svg(&e.art, &e.h.doc);
    let count = e.h.doc.layers.len();
    settle(&c, &mut e);
    tap(&c, &mut e, "contour-merge");
    tap(&c, &mut e, ("contour-row", 2_u64));
    tap(&c, &mut e, ("contour-row", 3_u64));
    tap(&c, &mut e, "contour-before");
    tap(&c, &mut e, "contour-after");
    assert_eq!(e.h.rev, 1);
    assert_eq!(svg(&e.art, &e.h.doc), old);
    tap(&c, &mut e, "dialog-apply");
    assert_eq!(e.h.doc.layers.len(), count - 2);
    assert_eq!(e.h.rev, 2);
    assert_eq!(e.mode, Tool::Nodes);
    let merged = &e.h.doc.get(1).unwrap();
    assert_eq!(merged.lines.len(), 1);
    let d = merged.lines[0].path();
    assert!(d.ends_with('Z') && d.contains('C'), "{d}");
    assert!(!merged.hit(pos2(60., 80.), 1.));
    assert!(merged.hit(pos2(89., 120.), 1.));
    let after = svg(&e.art, &e.h.doc);
    let reopened = parse(&after).unwrap();
    assert_eq!(reopened.doc.get(1).unwrap().lines[0].path(), d);
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(svg(&e.art, &e.h.doc), old);
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(svg(&e.art, &e.h.doc), after);
}

fn test_refinement() -> serde_json::Value {
    json!({"action":"refine","id":1,"rev":1,"parts":[
        {"name":"上缘","d":"M10 10 H110 V60 Q50 40 10 60 Z"},
        {"name":"底边","d":"M10 60 Q50 40 110 60 V110 H10 Z"}
    ]})
}

#[test]
fn refine_stages_closed_paths_before_atomic_replace() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H110 V110 H10 Z");
    let old = svg(&e.art, &e.h.doc);
    let count = e.h.doc.layers.len();
    let base = e.h.doc.get(1).unwrap().clone();
    let next = e.h.doc.next;
    tap(&c, &mut e, "contour-refine");
    assert!(e.dialog() && e.mail.is_none());
    tap(&c, &mut e, "dialog-cancel");
    let req = test_refinement();
    for cancel in [true, false] {
        let ret = e.agent_action(&req).unwrap();
        assert_eq!(ret["suggested"], 2);
        assert_eq!(ret["pending_refine"], true);
        assert!(!e.h.dirty());
        assert_eq!(old, svg(&e.art, &e.h.doc));
        assert!(
            e.agent_action(&json!({"action":"apply","rev":1,"ops":[{"op":"delete","id":1}]}))
                .is_err()
        );
        settle(&c, &mut e);
        if cancel {
            tap(&c, &mut e, "dialog-cancel");
        }
    }
    tap(&c, &mut e, "dialog-apply");
    assert_eq!(e.h.rev, 2);
    assert!(e.h.doc.get(1).is_err());
    assert_eq!(e.h.doc.layers.len(), count + 1);
    assert_eq!(e.h.doc.next, next + 2);
    assert_eq!(e.h.doc.active, next);
    let after = svg(&e.art, &e.h.doc);
    let reopened = parse(&after).unwrap();
    for n in 0..2 {
        let child = &reopened.doc.layers[n];
        assert_eq!(child.group, base.group);
        assert_eq!(child.width, base.width);
        assert_eq!(
            child.lines[0].path(),
            req["parts"][n]["d"].as_str().unwrap()
        );
    }
    shortcut(&c, &mut e, Key::Z, false);
    assert!(!e.h.dirty() && e.h.doc.get(1).is_ok() && e.h.doc.get(next).is_err());
    assert_eq!(
        e.h.doc.get(1).unwrap().lines[0].path(),
        base.lines[0].path()
    );
    shortcut(&c, &mut e, Key::Y, false);
    assert_eq!(after, svg(&e.art, &e.h.doc));
}

#[test]
fn refine_rejects_unsafe_or_invalid_suggestions_without_edits() {
    let (_c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H110 V110 H10 Z");
    let mut req = test_refinement();
    for (key, val) in [("rev", 2), ("id", 9999)] {
        let mut bad = req.clone();
        bad[key] = json!(val);
        assert!(e.agent_action(&bad).is_err());
    }
    for d in [
        "M20 20 L50 30",
        "M10 20 Z",
        "M1000 1000 H1200 V1300 Z",
        "M5 5 L10 5 V10Z M20 20 H25 V25Z",
        "M10 10 H110 V60 Q50 40 10 60 Z",
        "invalid",
    ] {
        req["parts"][1]["d"] = json!(d);
        assert!(e.agent_action(&req).is_err(), "{d}");
    }
    e.h.doc.edit(1).unwrap().locked = true;
    assert!(e.agent_action(&test_refinement()).is_err());
    assert!(e.parts.is_none() && !e.h.dirty());
}

#[test]
fn merge_tree_keeps_order_checks_and_local_navigation() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H90 V90 H10 Z");
    attach_path(&mut e, 2, "M60 10 H140 V90 H60 Z");
    attach_path(&mut e, 3, "M40 10 H80 V100 H40 Z");
    attach_path(&mut e, 4, "M50 10 H100 V100 H50 Z");
    e.h.doc.edit(3).unwrap().locked = true;
    e.h.doc.edit(4).unwrap().visible = false;
    let hidden = e.hidden.clone();
    let first_group = e.h.doc.layers[0].group.clone();
    let original = svg(&e.art, &e.h.doc);
    tap(&c, &mut e, "contour-merge");
    let group = ("contour-group", 0_usize);
    let row = |id: u64| ("contour-row", id);
    let first = widget(&c, row(1));
    for id in 2..=4 {
        assert_eq!(
            widget(&c, row(id)).top() - first.top(),
            35. * (id - 1) as f32
        );
    }
    // Locked, hidden and the main layer are visible but do not toggle.
    for id in [1, 3, 4, 2] {
        tap(&c, &mut e, row(id));
    }
    tap(&c, &mut e, group);
    assert!(c.read_response(Id::new(row(1))).is_none());
    let search = widget(&c, group).center() - vec2(0., 42.);
    click(&c, &mut e, search.x, search.y);
    frame(&c, &mut e, vec![Event::Text(first_group)]);
    settle(&c, &mut e);
    assert!(c.read_response(Id::new(row(2))).is_some());
    assert!(
        c.read_response(Id::new(("contour-group", 4_usize)))
            .is_none()
    );
    assert_eq!(e.hidden, hidden);
    assert!(e.filter.is_empty());
    assert!(original == svg(&e.art, &e.h.doc));
    tap(&c, &mut e, "dialog-apply");
    assert!(e.h.doc.get(1).is_ok() && e.h.doc.get(2).is_err());
    assert!(e.h.doc.get(3).unwrap().locked && !e.h.doc.get(4).unwrap().visible);
    assert_eq!(e.h.rev, 2);
}

#[test]
fn refine_tree_previews_replacement_in_its_group_without_editing_the_editor() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H110 V110 H10 Z");
    let next = e.h.doc.next;
    let before = svg(&e.art, &e.h.doc);
    let hidden = e.hidden.clone();
    e.agent_action(&test_refinement()).unwrap();
    settle(&c, &mut e);
    let r = |id: u64| ("contour-row", id);
    assert!(c.read_response(Id::new(r(1))).is_none());
    let y = widget(&c, r(next)).center().y;
    assert_eq!(widget(&c, r(next + 1)).center().y, y + 35.);
    assert_eq!(widget(&c, r(2)).center().y, y + 70.);
    tap(&c, &mut e, ("contour-group", 0_usize));
    assert!(c.read_response(Id::new(r(next))).is_none());
    tap(&c, &mut e, "dialog-cancel");
    assert!(!e.dialog() && !e.h.dirty());
    assert_eq!(e.hidden, hidden);
    assert!(before == svg(&e.art, &e.h.doc));
}

#[test]
fn export_options_share_default_and_never_change_document() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H110 V110 H10 Z");
    attach_path(&mut e, 2, "M60 20 H170 V150 H60 Z");
    e.h.doc.edit(2).unwrap().visible = false;
    e.solo = Some(1);
    let before = svg(&e.art, &e.h.doc);
    shortcut(&c, &mut e, Key::E, false);
    settle(&c, &mut e);
    assert!(e.delivery.as_ref().unwrap().skips_hidden());
    tap(&c, &mut e, "group-export");
    tap(&c, &mut e, "skip-hidden");
    assert!(!e.delivery.as_ref().unwrap().skips_hidden());
    tap(&c, &mut e, "doc-export");
    assert!(!e.delivery.as_ref().unwrap().skips_hidden());
    tap(&c, &mut e, "group-bg");
    tap(&c, &mut e, "dialog-cancel");
    assert!(!e.dialog() && e.solo == Some(1));
    assert!(before == svg(&e.art, &e.h.doc));
    e.export_ui(&c);
    assert!(e.delivery.as_ref().unwrap().skips_hidden());
}

#[test]
fn contour_real_project_roundtrip() {
    let Some(file) = std::env::var_os("LAYERINK_CONTOUR_SVG") else {
        return;
    };
    let path = PathBuf::from(file);
    let c = Context::default();
    style::init(&c);
    let mut e = Editor::new(
        &c,
        path.clone(),
        load(&path).unwrap(),
        Instant::now(),
        false,
        false,
    );
    let ids = std::env::var("LAYERINK_CONTOUR_IDS")
        .unwrap()
        .split(',')
        .map(|n| n.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    e.pin(ids[0], false);
    settle(&c, &mut e);
    let old = svg(&e.art, &e.h.doc);
    let initial = e.h.doc.clone();
    tap(&c, &mut e, "contour-merge");
    for &id in &ids[1..] {
        tap(&c, &mut e, ("contour-row", id));
    }
    tap(&c, &mut e, "dialog-apply");
    let after = svg(&e.art, &e.h.doc);
    let proj = parse(&after).unwrap();
    assert_eq!(proj.doc.layers.len(), initial.layers.len() + 1 - ids.len());
    let layer = proj.doc.get(ids[0]).unwrap();
    assert_eq!(layer.lines.len(), 1);
    let raw = layer.lines[0].path();
    let cubic = raw.matches('C').count();
    let quadratic = raw.matches('Q').count();
    assert!(cubic + quadratic > 0 && raw.ends_with('Z'), "{raw}");
    println!(
        "{} / {} -> {} closed Bézier contour, {cubic} cubics and {quadratic} quadratics",
        path.display(),
        ids.len(),
        layer.lines.len()
    );
    shortcut(&c, &mut e, Key::Z, false);
    assert!(old == svg(&e.art, &e.h.doc));
    let mut req = layerink::agent::read(&PathBuf::from(
        std::env::var_os("LAYERINK_PROPOSAL").unwrap(),
    ))
    .unwrap();
    req["rev"] = json!(e.h.rev);
    let n = req["parts"].as_array().unwrap().len();
    e.agent_action(&req).unwrap();
    settle(&c, &mut e);
    assert!(old == svg(&e.art, &e.h.doc));
    tap(&c, &mut e, "dialog-apply");
    let after = svg(&e.art, &e.h.doc);
    let proj = parse(&after).unwrap();
    assert_eq!(proj.doc.layers.len(), initial.layers.len() + n - 1);
    assert!(proj.doc.get(ids[0]).is_err());
    for l in initial.layers.iter().filter(|l| l.id != ids[0]) {
        let next = proj.doc.get(l.id).unwrap();
        assert!(
            l.lines
                .iter()
                .map(|s| s.path())
                .eq(next.lines.iter().map(|s| s.path()))
        );
    }
    for i in 0..n {
        let l = proj.doc.get(initial.next + i as u64).unwrap();
        assert_eq!(l.lines[0].path(), req["parts"][i]["d"].as_str().unwrap());
    }
    shortcut(&c, &mut e, Key::Z, false);
    assert_eq!(e.h.doc.layers.len(), initial.layers.len());
    assert!(!e.h.dirty());
    println!(
        "{} -> {} children, reload, other paths, undo OK",
        layer.name, n
    );
}
