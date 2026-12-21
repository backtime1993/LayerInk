use super::*;

fn modified_click(c: &Context, e: &mut Editor, p: Pos2, mods: Modifiers) {
    for down in [true, false] {
        let ev = Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: down,
            modifiers: mods,
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 920.))),
            modifiers: mods,
            events: vec![Event::PointerMoved(p), ev],
            ..Default::default()
        };
        let _ = c.run(input, |ctx| {
            e.keys(ctx);
            e.ui_main(ctx);
            e.dialogs(ctx)
        });
    }
}

fn ids(e: &Editor) -> Vec<u64> {
    e.h.doc.layers.iter().take(6).map(|l| l.id).collect()
}

#[test]
fn ctrl_shift_and_filtered_range_keep_active_and_only_visible_rows() {
    let (c, mut e) = setup();
    let y = first_layer_y(&c);
    click(&c, &mut e, 1220., y);
    modified_click(&c, &mut e, pos2(1220., y + 70.), Modifiers::CTRL);
    assert_eq!(e.selected_layers(), [3, 1]);
    modified_click(&c, &mut e, pos2(1220., y + 105.), Modifiers::SHIFT);
    assert_eq!(e.selected_layers(), [4, 3]);
    modified_click(&c, &mut e, pos2(1220., y + 105.), Modifiers::CTRL);
    assert_eq!(e.selected_layers(), [3]);
    click(&c, &mut e, 1220., y + 35.);
    assert_eq!(e.selected_layers(), [2]);
    e.filter = "左".into();
    e.pick_row(5, Modifiers::SHIFT);
    assert_eq!(e.selected_layers(), [5, 2]);
    e.pin(1, true);
    assert_eq!(e.selected_layers(), [1]);
    assert!(!e.h.dirty());
}

#[test]
fn drag_selected_into_collapsed_group_preserves_order_and_undo() {
    let (c, mut e) = setup();
    let y = first_layer_y(&c);
    e.h.doc.edit(2).unwrap().visible = false;
    click(&c, &mut e, 1220., y + 35.);
    modified_click(&c, &mut e, pos2(1220., y + 105.), Modifiers::CTRL);
    let old = svg(&e.art, &e.h.doc);
    assert!(e.hidden.contains("前发"));
    transform_drag(&c, &mut e, pos2(1220., y + 35.), pos2(1220., y + 140.));
    assert_eq!(ids(&e), [1, 3, 2, 4, 5, 6]);
    assert_eq!(e.selected_layers(), [4, 2]);
    assert!(!e.hidden.contains("前发"));
    assert!(!e.h.doc.get(2).unwrap().visible);
    for id in [2, 4] {
        assert_eq!(e.h.doc.get(id).unwrap().group, "前发");
    }
    e.undo(false);
    assert!(old == svg(&e.art, &e.h.doc));
    e.undo(true);
    assert_eq!(ids(&e), [1, 3, 2, 4, 5, 6]);
}

#[test]
fn drag_single_above_below_and_cancel_outside() {
    let (c, mut e) = setup();
    let y = first_layer_y(&c);
    transform_drag(&c, &mut e, pos2(1220., y + 70.), pos2(1220., y - 8.));
    assert_eq!(ids(&e), [3, 1, 2, 4, 5, 6]);
    transform_drag(&c, &mut e, pos2(1220., y), pos2(1220., y + 113.));
    assert_eq!(ids(&e), [1, 2, 4, 3, 5, 6]);
    let rev = e.h.rev;
    transform_drag(&c, &mut e, pos2(1220., y + 35.), pos2(940., y + 120.));
    assert_eq!(e.h.rev, rev);
}

#[test]
fn arrows_move_a_block_across_folders_and_lock_is_atomic() {
    let (c, mut e) = setup();
    e.pick_row(3, Modifiers::NONE);
    e.pick_row(4, Modifiers::CTRL);
    click(&c, &mut e, 1355., 894.);
    assert_eq!(e.h.doc.get(3).unwrap().group, "前发");
    assert_eq!(e.h.doc.get(4).unwrap().group, "前发");
    click(&c, &mut e, 1355., 894.);
    assert_eq!(ids(&e), [1, 2, 5, 3, 4, 6]);
    click(&c, &mut e, 1299., 894.);
    click(&c, &mut e, 1299., 894.);
    assert_eq!(e.h.doc.get(3).unwrap().group, "刘海");
    assert_eq!(ids(&e), [1, 2, 3, 4, 5, 6]);
    let rev = e.h.rev;
    e.h.doc.edit(3).unwrap().locked = true;
    e.nudge_rows(false);
    e.move_rows(0, 0);
    assert_eq!(rev, e.h.rev);
}

#[test]
fn double_click_folder_and_layer_rename_and_folder_picker() {
    let (c, mut e) = setup();
    let y = first_layer_y(&c);
    for _ in 0..2 {
        click(&c, &mut e, 1220., y - 35.);
    }
    settle(&c, &mut e);
    assert!(e.rename.is_some());
    frame(&c, &mut e, vec![Event::Text("前发".into())]);
    key(&c, &mut e, Key::Enter);
    assert!(e.rename.is_some() && !e.h.dirty());
    shortcut(&c, &mut e, Key::A, false);
    frame(&c, &mut e, vec![Event::Text("刘海新组".into())]);
    key(&c, &mut e, Key::Enter);
    assert!(e.h.doc.layers[..4].iter().all(|l| l.group == "刘海新组"));
    assert_eq!(e.h.doc.layers[4].group, "前发");
    assert!(!e.hidden.contains("刘海新组"));
    e.undo(false);
    for _ in 0..9 {
        settle(&c, &mut e);
    }
    for _ in 0..2 {
        click(&c, &mut e, 1220., y + 35.);
    }
    settle(&c, &mut e);
    assert!(e.rename.is_some());
    frame(&c, &mut e, vec![Event::Text("新图层".into())]);
    key(&c, &mut e, Key::Enter);
    assert_eq!(e.h.doc.get(2).unwrap().name, "新图层");
    settle(&c, &mut e);
    tap(&c, &mut e, "move-to-folder");
    tap(&c, &mut e, ("move-folder", 5u64));
    assert_eq!(e.h.doc.get(2).unwrap().group, "前发");
    assert_eq!(ids(&e), [1, 3, 4, 2, 5, 6]);
}

#[test]
fn merge_uses_multi_selection_with_active_as_primary() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M10 10 H110 V110 H10 Z");
    attach_path(&mut e, 2, "M60 20 H170 V150 H60 Z");
    e.pin(1, false);
    e.pick_row(2, Modifiers::CTRL);
    tap(&c, &mut e, "contour-merge");
    tap(&c, &mut e, "dialog-apply");
    assert!(e.h.doc.get(2).is_ok() && e.h.doc.get(1).is_err());
    e.undo(false);
    assert!(e.h.doc.get(1).is_ok() && e.h.doc.get(2).is_ok());
}

#[test]
fn logged_out_blocks_cloud_button_without_mutating_document() {
    let (c, mut e) = setup();
    attach_path(&mut e, 1, "M2 2 H12 V13 H2 Z");
    let rev = e.h.rev;
    e.export_ui(&c);
    settle(&c, &mut e);
    tap(&c, &mut e, "doc-export");
    assert!(c.read_response(Id::new("feishu-account")).is_some());
    assert!(
        !c.read_response(Id::new("dialog-apply"))
            .unwrap()
            .sense
            .senses_click()
    );
    tap(&c, &mut e, "dialog-apply");
    assert!(matches!(
        e.delivery,
        Some(crate::delivery::Panel::Options(..))
    ));
    assert_eq!(rev, e.h.rev);
}

#[test]
fn move_real_project_roundtrip() {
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
    let rows = &e.h.doc.layers;
    let dest = rows.iter().position(|l| l.group != rows[0].group).unwrap();
    let target = rows[dest].group.clone();
    let selected = [rows[0].id, rows[1].id];
    e.pin(selected[0], false);
    e.pick_row(selected[1], Modifiers::CTRL);
    let old = svg(&e.art, &e.h.doc);
    e.move_rows(dest, dest);
    let next = svg(&e.art, &e.h.doc);
    let project = parse(&next).unwrap();
    for id in selected {
        let l = project.doc.get(id).unwrap();
        assert_eq!(l.group, target);
        let before = e.h.doc.get(id).unwrap();
        assert_eq!(l.lines[0].path(), before.lines[0].path());
    }
    e.undo(false);
    assert!(old == svg(&e.art, &e.h.doc));
}
