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
fn setup() -> (Context, Editor) {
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
    key(&c, &mut e, Key::T);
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
#[test]
fn ui_clicks() {
    let (c, mut e) = setup();
    let n = e.h.doc.layers.len();
    click(&c, &mut e, 1126., 207.);
    assert!(!e.h.doc.get(1).unwrap().visible, "eye toggled");
    click(&c, &mut e, 1126., 207.);
    assert!(e.h.doc.get(1).unwrap().visible);
    click(&c, &mut e, 1225., 241.);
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
    pos2(1440. * (1. - 0.235) * 0.5, 108. + (920. - 147.) * 0.5) + (q - e.pivot) * e.zoom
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
    assert_eq!(image[(0, 0)].a(), 191);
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
