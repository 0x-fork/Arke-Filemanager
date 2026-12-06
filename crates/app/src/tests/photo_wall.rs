//! GPUI tests for the photo wall (#289, `explorer/photos.rs`): a folder is laid out at its
//! pictures' own shapes, and the keyboard, clicks, Ctrl+wheel and the timeline work on it.

use gpui::{Modifiers, ScrollDelta, ScrollEvent, point, px};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::*;
use crate::explorer::ViewMode;

/// Shapes of the pictures, in name order: landscape, portrait, 2:1, 1:2, square...
const SHAPES: [(u32, u32); 12] = [
    (400, 300),
    (300, 400),
    (400, 200),
    (200, 400),
    (300, 300),
    (400, 300),
    (300, 400),
    (400, 300),
    (200, 400),
    (400, 200),
    (300, 300),
    (400, 300),
];

/// `C:\wall`: a folder, then twelve pictures taken a day apart in December 2026, named in that
/// order.
fn wall_fs() -> Arc<FakeFs> {
    let fs = FakeFs::new();
    let day = |d: usize| {
        let days = arke_core::time::days_from_civil(2026, 12, i64::try_from(d).unwrap());
        let secs = u64::try_from(days * 86_400 + 12 * 3600).unwrap();
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
    };
    let mut entries = vec![dir("albums")];
    for (i, &(w, h)) in SHAPES.iter().enumerate() {
        let name = format!("2026-12-{:02}.png", i + 1);
        let bytes = png_bytes(w, h);
        entries.push(Entry::new(
            name.as_str(),
            EntryKind::File,
            bytes.len() as u64,
            day(i + 1),
            0,
        ));
        fs.set_content(format!(r"C:\wall\{name}"), bytes);
    }
    fs.insert_dir(r"C:\wall", entries);
    fs
}

/// The wall shown and every picture's header read, drawn once more with them.
fn open_wall(cx: &mut TestAppContext) -> (Entity<Explorer>, &mut VisualTestContext) {
    let (view, cx) = setup(cx, wall_fs(), Arc::new(FakeShell::default()), r"C:\wall");
    wait_until(cx, &view, "load", loaded(r"C:\wall"));
    cx.simulate_keystrokes("ctrl-shift-9");
    assert_eq!(view.update(cx, |v, _| v.view_mode), ViewMode::Photos);
    wait_until(cx, &view, "headers", |v| {
        v.photo_headers_known_for_test() == SHAPES.len()
    });
    redraw(cx);
    (view, cx)
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn cells(
    view: &Entity<Explorer>,
    cx: &mut VisualTestContext,
) -> Vec<crate::explorer::photos::layout::Cell> {
    view.update(cx, |v, _| v.photo_cells_for_test())
        .expect("the wall is laid out")
        .1
}

/// Each picture keeps its own shape (nothing cropped), the folder is a square tile, nothing
/// overlaps, and the pictures are drawn.
#[gpui::test]
fn the_wall_lays_a_folder_out_at_its_pictures_shapes(cx: &mut TestAppContext) {
    let (view, cx) = open_wall(cx);
    let (cols, _) = view
        .update(cx, |v, _| v.photo_cells_for_test())
        .expect("laid out");
    assert!(cols >= 2, "{cols} columns");
    let cells = cells(&view, cx);
    let names: Vec<String> = view.update(cx, |v, _| {
        v.view()
            .map_or_default(|list| list.iter().map(|e| e.name.to_string()).collect())
    });
    assert_eq!(cells.len(), names.len());
    let cell = |name: &str| cells[names.iter().position(|n| n == name).unwrap()];
    let portrait = cell("2026-12-02.png");
    assert!(
        (portrait.h / portrait.w - 4. / 3.).abs() < 0.01,
        "{portrait:?}"
    );
    let wide = cell("2026-12-03.png");
    assert!((wide.h / wide.w - 0.5).abs() < 0.01, "{wide:?}");
    let folder = cell("albums");
    assert!((folder.h - folder.w).abs() < 0.01, "{folder:?}");
    for (i, a) in cells.iter().enumerate() {
        for b in &cells[i + 1..] {
            let apart =
                a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
            assert!(apart, "{a:?} and {b:?} overlap");
        }
    }
    assert!(cx.debug_bounds("photo-0").is_some(), "the folder is drawn");
    assert!(cx.debug_bounds("photo-1").is_some(), "a picture is drawn");
}

/// Up and Down stay in the column, Left and Right go through the folder's order, Home and End to
/// the ends, Shift extends, a click picks.
#[gpui::test]
fn the_keyboard_and_clicks_select_on_the_wall(cx: &mut TestAppContext) {
    let (view, cx) = open_wall(cx);
    let cells = cells(&view, cx);
    let cursor = |cx: &mut VisualTestContext| view.update(cx, |v, _| v.cursor);
    // The first picture with another under it, however many columns the window fits.
    let from = (0..cells.len())
        .find(|&i| {
            cells
                .iter()
                .any(|c| (c.x - cells[i].x).abs() < 0.5 && c.y > cells[i].y)
        })
        .expect("a column with two pictures");
    cx.simulate_keystrokes("home");
    assert_eq!(cursor(cx), Some(0));
    for _ in 0..from {
        cx.simulate_keystrokes("right");
    }
    assert_eq!(cursor(cx), Some(from));
    cx.simulate_keystrokes("down");
    let below = cursor(cx).unwrap();
    assert_ne!(below, from, "a picture under it: {cells:?}");
    assert_eq!(cells[below].x, cells[from].x, "in the same column");
    assert!(cells[below].y > cells[from].y);
    cx.simulate_keystrokes("up");
    assert_eq!(cursor(cx), Some(from), "and back up");
    cx.simulate_keystrokes("end");
    assert_eq!(cursor(cx), Some(SHAPES.len()));
    // From the last up to the picture above it, in the folder's order.
    cx.simulate_keystrokes("shift-up");
    assert!(view.update(cx, |v, _| v.selection.len()) >= 2);
    cx.simulate_keystrokes("home");
    redraw(cx);
    let bounds = cx.debug_bounds("photo-1").expect("drawn");
    cx.simulate_click(bounds.center(), Modifiers::none());
    assert_eq!(cursor(cx), Some(1));
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 1);
}

/// Ctrl+wheel makes the pictures bigger and the wall stays the wall.
#[gpui::test]
fn ctrl_wheel_sizes_the_pictures(cx: &mut TestAppContext) {
    let (view, cx) = open_wall(cx);
    let before = view.update(cx, |v, _| v.icons.size);
    let width = cells(&view, cx)[1].w;
    let list = view.update(cx, |v, _| v.list_bounds_for_test());
    cx.simulate_event(ScrollEvent {
        position: list.origin + point(px(80.), px(120.)),
        // Six notches: from large icons' 176 px columns to 448 px ones.
        delta: ScrollDelta::Lines(point(0., 6.)),
        modifiers: Modifiers::control(),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
    redraw(cx);
    assert_eq!(view.update(cx, |v, _| v.view_mode), ViewMode::Photos);
    assert!(view.update(cx, |v, _| v.icons.size) > before);
    assert!(cells(&view, cx)[1].w > width, "wider columns");
}

/// The pictures run through December: the timeline bar shows, its period opens the jump list,
/// and Esc closes it without touching the selection.
#[gpui::test]
fn the_timeline_opens_its_jump_list(cx: &mut TestAppContext) {
    let (view, cx) = open_wall(cx);
    assert!(
        cx.debug_bounds("photo-timeline").is_some(),
        "a timeline over the wall"
    );
    cx.simulate_keystrokes("home");
    let period = cx.debug_bounds("photo-period").expect("the period");
    cx.simulate_click(period.center(), Modifiers::none());
    redraw(cx);
    assert!(cx.debug_bounds("photo-jump").is_some(), "the jump list");
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 1, "kept");
    let december = cx
        .debug_bounds("photo-month-2026-12")
        .expect("December has pictures");
    cx.simulate_click(december.center(), Modifiers::none());
    redraw(cx);
    assert!(
        cx.debug_bounds("photo-jump").is_none(),
        "closed by the jump"
    );
    cx.simulate_click(period.center(), Modifiers::none());
    redraw(cx);
    cx.simulate_keystrokes("escape");
    redraw(cx);
    assert!(cx.debug_bounds("photo-jump").is_none(), "closed by Esc");
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 1, "still kept");
}
