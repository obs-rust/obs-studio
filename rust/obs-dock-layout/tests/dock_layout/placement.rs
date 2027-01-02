//! Placement changes by the user: kept, also with a window change at the
//! same time (rule R4, #5230).

use obs_dock_layout::{Area, Axis, Cause, Snapshot};

use crate::dock_layout::fixture::{FULL, applied, bottom, full_record, lengths, settle, started};

#[test]
fn hide_and_show_round_trip() {
    let (mut model, _) = started(Some(&full_record()), "h1", &bottom(1600, 900, 200, &FULL));
    // Qt gives the hidden Mixer's space to its neighbour.
    let mut hidden = bottom(
        1600,
        900,
        200,
        &[("scenes", 597), ("sources", 995), ("mixer", 0)],
    );
    hidden.docks[2].shown = false;
    let hidden = settle(&mut model, hidden);
    assert_eq!(lengths(&hidden, Area::Bottom), vec![797, 795]);
    // Shown again, Qt gives it some space; the model puts the shares back.
    let shown = settle(
        &mut model,
        bottom(
            1600,
            900,
            200,
            &[("scenes", 597), ("sources", 595), ("mixer", 396)],
        ),
    );
    assert_eq!(lengths(&shown, Area::Bottom), vec![597, 595, 396]);
    assert_eq!(model.record("h1"), full_record());
}

#[test]
fn floating_a_dock_while_the_window_retiles_keeps_the_sizes() {
    // P7: a tiling window manager halves the tile in the same turn. The
    // squeezed row is not the user's layout.
    let (mut model, _) = started(Some(&full_record()), "h1", &bottom(1600, 900, 200, &FULL));
    let mut floated = bottom(
        800,
        900,
        200,
        &[("scenes", 396), ("sources", 396), ("mixer", 400)],
    );
    floated.docks[2].floating = true;
    let floated = settle(&mut model, floated);
    // 597:595 of 792 px is within a pixel of what Qt shows: no resize.
    assert_eq!(lengths(&floated, Area::Bottom), vec![396, 396]);
    assert_eq!(model.record("h1"), full_record());
}

#[test]
fn a_dock_moved_to_another_area_gets_a_new_length() {
    let (mut model, _) = started(Some(&full_record()), "h1", &bottom(1600, 900, 200, &FULL));
    // Mixer goes to the left area alone; Scenes and Sources share the row.
    let mut moved = bottom(
        1600,
        900,
        200,
        &[("scenes", 797), ("sources", 795), ("mixer", 400)],
    );
    moved.docks[2].area = Some(Area::Left);
    moved.docks[2].rect = obs_dock_layout::Rect {
        x: 0,
        y: 0,
        width: 300,
        height: 696,
    };
    model.observe(&moved, Cause::Change);
    assert!(!model.sizes().length.contains_key("mixer"));
    // Back in the row, it is learned from the screen, in the row's scale.
    let back = bottom(
        1600,
        900,
        200,
        &[("scenes", 597), ("sources", 595), ("mixer", 396)],
    );
    let out = model.observe(&back, Cause::Change);
    assert_eq!(out.resizes, vec![]);
    assert_eq!(model.sizes().length["mixer"], 396);
}

#[test]
fn a_plugin_dock_created_after_the_restore_keeps_its_recorded_length() {
    // E14: the dock is in the record but not in the restored snapshot.
    let record = "v1;h1;aB=200;dmixer=396;dplugin=300;dscenes=597;dsources=595";
    let (mut model, _) = started(Some(record), "h1", &bottom(1600, 900, 200, &FULL));
    let added = bottom(
        1600,
        900,
        200,
        &[
            ("scenes", 450),
            ("sources", 450),
            ("mixer", 300),
            ("plugin", 384),
        ],
    );
    let out = model.observe(&added, Cause::Change);
    assert_eq!(
        lengths(&applied(&added, &out), Area::Bottom),
        vec![501, 499, 332, 252]
    );
    assert_eq!(model.record("h1"), record);
}

#[test]
fn a_tab_click_keeps_the_sizes() {
    let (mut model, _) = started(Some(&full_record()), "h1", &bottom(1600, 900, 200, &FULL));
    let mut tabbed = bottom(
        1600,
        900,
        200,
        &[
            ("scenes", 597),
            ("sources", 595),
            ("mixer", 396),
            ("audio", 396),
        ],
    );
    tabbed.docks[2].tabs = vec!["audio".into()];
    tabbed.docks[3].tabs = vec!["mixer".into()];
    tabbed.docks[3].rect = tabbed.docks[2].rect;
    tabbed.docks[3].shown = false;
    model.observe(&tabbed, Cause::Change);
    let mut clicked = tabbed.clone();
    clicked.docks[2].shown = false;
    clicked.docks[3].shown = true;
    let out = model.observe(&clicked, Cause::Change);
    assert_eq!(out.resizes, vec![]);
    assert_eq!(model.sizes().length["audio"], 396);
}

/// `FULL` with Audio in a tab with Mixer, Mixer shown. Qt moves the dock of a
/// background tab out of the window and still calls it visible. It keeps the
/// size it had when it was last shown.
fn with_tabs(row: &[(&str, i32); 3]) -> Snapshot {
    let mut snap = bottom(1600, 900, 200, row);
    let mut audio = snap.docks[2].clone();
    audio.name = "audio".into();
    audio.tabs = vec!["mixer".into()];
    snap.docks[2].tabs = vec!["audio".into()];
    snap.docks.push(audio);
    to_background(&mut snap, 3);
    snap
}

fn to_background(snap: &mut Snapshot, dock: usize) {
    let rect = &mut snap.docks[dock].rect;
    rect.x = -500 - rect.width;
    rect.y = -500 - rect.height;
}

/// A click on the tab of the pair in the background: the row stays as it is.
fn click_tab(snap: &Snapshot) -> Snapshot {
    let mut clicked = snap.clone();
    let (from, to) = if snap.docks[2].rect.x >= 0 {
        (2, 3)
    } else {
        (3, 2)
    };
    clicked.docks[to].rect = snap.docks[from].rect;
    to_background(&mut clicked, from);
    clicked
}

/// #7665: the user drags with one tab shown, then clicks the other tab. The
/// tab group has the size the user gave it, whichever tab was shown then.
#[test]
fn a_tab_click_after_a_drag_keeps_the_sizes() {
    let (mut model, _) = started(Some(&full_record()), "h1", &bottom(1600, 900, 200, &FULL));
    let mut snap = with_tabs(&FULL);
    model.observe(&snap, Cause::Change);
    // Both tabs have been shown once.
    for _ in 0..2 {
        snap = click_tab(&snap);
        assert_eq!(model.observe(&snap, Cause::Change).resizes, vec![]);
    }

    let mut dragged = with_tabs(&[("scenes", 597), ("sources", 395), ("mixer", 596)]);
    dragged.docks[3].rect = snap.docks[3].rect;
    assert_eq!(
        model.observe(&dragged, Cause::SeparatorDrag).resizes,
        vec![]
    );
    snap = dragged;
    for _ in 0..3 {
        snap = click_tab(&snap);
        assert_eq!(model.observe(&snap, Cause::Change).resizes, vec![]);
    }
    assert_eq!(model.sizes().length["mixer"], 596);
    assert_eq!(model.sizes().length["audio"], 596);
}

/// A saved layout from before #7665 can hold two lengths for one tab group:
/// the shown tab's is the one on screen.
#[test]
fn a_record_with_two_lengths_for_a_tab_group_keeps_the_shown_one() {
    let record = "v1;h1;aB=200;daudio=150;dmixer=396;dscenes=597;dsources=595";
    let snap = with_tabs(&FULL);
    let (mut model, out) = started(Some(record), "h1", &snap);
    assert_eq!(out.resizes, vec![]);
    let out = model.observe(&click_tab(&snap), Cause::Change);
    assert_eq!(out.resizes, vec![]);
}

/// The depth of an area is kept with a tab in the background too.
#[test]
fn an_area_with_a_background_tab_keeps_its_depth() {
    let (mut model, _) = started(Some(&full_record()), "h1", &with_tabs(&FULL));
    let mut squeezed = with_tabs(&FULL);
    for dock in &mut squeezed.docks[..3] {
        dock.rect.height = 120;
    }
    let out = model.observe(&squeezed, Cause::Change);
    let sizes: Vec<_> = out.resizes.iter().map(|r| (r.axis, &r.sizes)).collect();
    assert_eq!(sizes, vec![(Axis::Vertical, &vec![200])]);
}
