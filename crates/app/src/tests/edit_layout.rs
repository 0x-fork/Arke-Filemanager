//! The layout editor (`workspace/edit_layout.rs`, R-1 D): it opens from the pen, the pane bar's
//! menu and the command palette; Done keeps what changed and Esc puts it all back; a drag moves
//! an item live, the others making room and a line marking where it lands; the tab strip goes to
//! the title bar and back; the tray hides and shows; everything works from the keyboard, and
//! screen readers hear what moved; a split tab shows one pane bar while editing; and the tip
//! shows the first time only.

use std::sync::Arc;

use gpui::{Bounds, Modifiers, MouseButton, Pixels, point, px, size};

use super::*;
use crate::layout::{EditLayout, Item};
use crate::settings::{
    NavPlace, Settings, SettingsStore, SidebarSection, TabLayout, TabStripPlace,
};

const HERE: &str = r"C:\w";

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn change(cx: &mut VisualTestContext, f: impl FnOnce(&mut Settings) + 'static) {
    cx.update(|_, cx| SettingsStore::global(cx).update(cx, |s, cx| s.update(f, cx)));
    settle(cx);
}

fn current(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.clone())
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    let id: &'static str = selector.to_owned().leak();
    cx.debug_bounds(id).is_some()
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    let id: &'static str = selector.to_owned().leak();
    cx.debug_bounds(id)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = bounds(cx, selector).center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

/// Whether a screen reader was told `text` (a status line read as it changes).
fn told(cx: &mut VisualTestContext, text: &str) -> bool {
    screen::connect(cx);
    settle(cx);
    screen::Screen::read(cx)
        .with_role("Status")
        .any(|n| n.label() == text)
}

/// What a screen reader reads as focused.
fn focused(cx: &mut VisualTestContext) -> Option<String> {
    screen::connect(cx);
    screen::Screen::read(cx)
        .focused()
        .map(|n| n.label().to_owned())
}

/// Tab until a screen reader reads `label` as focused.
fn tab_to(cx: &mut VisualTestContext, label: &str) {
    for _ in 0..60 {
        if focused(cx).as_deref() == Some(label) {
            return;
        }
        cx.simulate_keystrokes("tab");
        settle(cx);
    }
    panic!("Tab never reached {label}: on {:?}", focused(cx));
}

/// Drags what is drawn at `from` to the middle of `to` and lets it go there, as the mouse does.
fn drag(cx: &mut VisualTestContext, from: &str, to: &str) {
    let (from, to) = (bounds(cx, from), bounds(cx, to));
    cx.simulate_mouse_down(from.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from.center() + point(px(8.), px(-2.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    settle(cx);
    cx.simulate_mouse_move(to.center(), Some(MouseButton::Left), Modifiers::none());
    settle(cx);
    cx.simulate_mouse_up(to.center(), MouseButton::Left, Modifiers::none());
    settle(cx);
}

/// A wide window on [`HERE`], the editor's tip already seen.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        HERE,
        (0..3).map(|i| file(&format!("f{i}.txt"), 1)).collect(),
    );
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::new(FakeShell::default()), HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(HERE));
    cx.simulate_resize(size(px(1600.), px(900.)));
    change(cx, |st| st.layout_tip_seen = true);
    (ws, view, cx)
}

/// The pen in the navigation group opens the editor.
fn edit(cx: &mut VisualTestContext) {
    click(cx, "edit-layout");
    assert!(drawn(cx, "layout-editor"), "the editor is open");
}

/// The pane bar's actions as stored.
fn actions(cx: &mut VisualTestContext) -> Vec<String> {
    current(cx).pane_bar_order.into_iter().take(8).collect()
}

/// Opened from a button's "Edit layout…", the editor stands in for the panes; Shift+Alt moves
/// a button there as outside it, and Esc puts the arrangement back as it found it. Opened again
/// from the pen, Done keeps the move.
#[gpui::test]
fn done_keeps_the_changes_and_esc_puts_them_back(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    side_menus::right_click(cx, "toggle-preview");
    side_menus::pick(cx, &t!("layout.edit_menu"));
    settle(cx);
    assert!(drawn(cx, "layout-editor"));
    assert!(!drawn(cx, "pane-row"), "the editor stands in for the panes");
    let cut = t!("sel.cut").into_owned();
    tab_to(cx, &cut);
    cx.simulate_keystrokes("alt-shift-left");
    settle(cx);
    assert_eq!(
        actions(cx),
        [
            "paste",
            "new_folder",
            "peer",
            "cut",
            "open",
            "copy",
            "rename",
            "delete"
        ]
    );
    assert!(told(cx, &crate::layout::moved_text(Item::Cut, 3, 8)));
    assert_eq!(focused(cx), Some(cut.clone()), "the keyboard stays on it");

    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!drawn(cx, "layout-editor") && drawn(cx, "pane-row"));
    assert!(current(cx).pane_bar_order.is_empty(), "put back");

    edit(cx);
    tab_to(cx, &cut);
    cx.simulate_keystrokes("alt-shift-left");
    settle(cx);
    click(cx, "layout-done");
    assert!(!drawn(cx, "layout-editor") && drawn(cx, "pane-row"));
    assert_eq!(actions(cx)[3], "cut", "kept");
}

/// Held over another button, a dragged one takes its place at once (the others make room) and a
/// line marks where it lands; let go, it stays there and screen readers hear where.
#[gpui::test]
fn a_drag_moves_a_button_live_with_an_insertion_line(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert!(!drawn(cx, "layout-insertion"));
    let (from, to) = (
        bounds(cx, "layout-piece-delete"),
        bounds(cx, "layout-piece-open"),
    );
    cx.simulate_mouse_down(from.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from.center() + point(px(8.), px(-2.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    settle(cx);
    cx.simulate_mouse_move(to.center(), Some(MouseButton::Left), Modifiers::none());
    settle(cx);
    let moved = [
        "paste",
        "new_folder",
        "peer",
        "delete",
        "open",
        "cut",
        "copy",
        "rename",
    ];
    assert_eq!(actions(cx), moved, "in its new place while held");
    assert!(drawn(cx, "layout-insertion"), "a line marks where it lands");
    cx.simulate_mouse_up(to.center(), MouseButton::Left, Modifiers::none());
    settle(cx);
    assert!(!drawn(cx, "layout-insertion"));
    assert_eq!(actions(cx), moved);
    assert!(told(cx, &crate::layout::moved_text(Item::Delete, 3, 8)));
}

/// With the tabs on top, the tab strip is dragged from its own row into the title bar, and goes
/// back with Shift+Alt+Down; screen readers hear where it went.
#[gpui::test]
fn the_tab_strip_goes_to_the_title_bar_and_back(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| st.tab_layout = TabLayout::Horizontal);
    edit(cx);
    let strip = bounds(cx, "layout-piece-strip").center();
    assert!(bounds(cx, "layout-place-row").contains(&strip));
    drag(cx, "layout-piece-strip", "layout-place-title");
    assert_eq!(current(cx).tab_strip_place, TabStripPlace::TitleBar);
    let strip = bounds(cx, "layout-piece-strip").center();
    assert!(bounds(cx, "layout-place-title").contains(&strip));
    let tabs = t!("sidebar.tabs").into_owned();
    let said =
        |place: &str| t!("layout.moved", name = tabs.clone(), position = t!(place)).into_owned();
    assert!(told(cx, &said("layout.place_title_bar")));

    tab_to(cx, &tabs);
    cx.simulate_keystrokes("alt-shift-down");
    settle(cx);
    assert_eq!(current(cx).tab_strip_place, TabStripPlace::OwnRow);
    assert!(told(cx, &said("layout.place_own_row")));
    click(cx, "layout-done");
    // The window's own title row (tabs in the title bar) has the drag area; it isn't drawn.
    assert!(!drawn(cx, "title-drag"), "the tabs stay in their own row");
    assert!(drawn(cx, "tab-strip"));
}

/// Dragged to the tray, a button or a section is hidden and shows there; Back and Forward can't
/// be. Dragged back out to its region, it shows again; Done keeps what is still hidden.
#[gpui::test]
fn the_tray_hides_and_shows_items(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert!(drawn(cx, "layout-tray"));
    drag(cx, "layout-piece-cut", "layout-tray");
    assert_eq!(current(cx).pane_bar_hidden, ["cut"]);
    assert!(!drawn(cx, "layout-piece-cut") && drawn(cx, "layout-tray-cut"));
    assert!(told(cx, &crate::layout::hidden_text(Item::Cut, true)));
    drag(cx, "layout-piece-network", "layout-tray");
    assert_eq!(current(cx).hidden_sections, [SidebarSection::Network]);
    assert!(drawn(cx, "layout-tray-cut") && drawn(cx, "layout-tray-network"));

    drag(cx, "layout-piece-nav", "layout-tray");
    assert!(current(cx).nav_hidden.is_empty(), "Back and Forward stay");
    assert!(drawn(cx, "layout-piece-nav"));

    drag(cx, "layout-tray-cut", "layout-region-actions");
    assert!(current(cx).pane_bar_hidden.is_empty());
    assert!(drawn(cx, "layout-piece-cut") && !drawn(cx, "layout-tray-cut"));
    assert!(told(cx, &crate::layout::hidden_text(Item::Cut, false)));
    click(cx, "layout-done");
    assert_eq!(current(cx).hidden_sections, [SidebarSection::Network]);
}

/// From the command palette's entry, without the mouse: Shift+Alt moves the navigation group to
/// the pane bar, Tab goes on to Refresh, Delete hides it into the tray, Enter there puts it back;
/// a screen reader hears each, the keyboard staying where the item is. Esc puts it all back, and
/// the keyboard goes back to the folder.
#[gpui::test]
fn the_editor_works_from_the_keyboard(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    assert!(
        crate::commands::find("edit_layout").is_some(),
        "in the palette"
    );
    cx.dispatch_action(EditLayout);
    settle(cx);
    assert!(drawn(cx, "layout-editor"));
    let group = t!("layout.nav_group").into_owned();
    let refresh = t!("layout.refresh").into_owned();
    assert_eq!(focused(cx), Some(group.clone()), "on the first item");

    cx.simulate_keystrokes("alt-shift-right");
    settle(cx);
    assert_eq!(current(cx).nav_place, NavPlace::PaneBar);
    let moved = t!(
        "layout.moved",
        name = group,
        position = t!("layout.place_pane_bar")
    )
    .into_owned();
    assert!(told(cx, &moved));
    assert_eq!(focused(cx), Some(group), "the keyboard stays on it");
    assert!(bounds(cx, "layout-place-pane-bar").contains(&bounds(cx, "layout-piece-nav").center()));

    cx.simulate_keystrokes("tab");
    settle(cx);
    assert_eq!(focused(cx), Some(refresh.clone()));
    cx.simulate_keystrokes("delete");
    settle(cx);
    assert_eq!(current(cx).nav_hidden, ["refresh"]);
    assert!(told(cx, &crate::layout::hidden_text(Item::Refresh, true)));
    assert_eq!(
        focused(cx),
        Some(t!("layout.edit").into_owned()),
        "on to the next"
    );
    assert!(drawn(cx, "layout-tray-refresh"));

    tab_to(cx, &refresh);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(current(cx).nav_hidden.is_empty());
    assert!(told(cx, &crate::layout::hidden_text(Item::Refresh, false)));
    assert_eq!(focused(cx), Some(refresh));
    assert!(drawn(cx, "layout-piece-refresh"));

    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!drawn(cx, "layout-editor"));
    assert_eq!(current(cx).nav_place, NavPlace::SidebarTop);
}

/// A split tab shows one pane bar while the editor is open, both panes again once it closes.
#[gpui::test]
fn a_split_tab_shows_one_pane_bar_while_editing(cx: &mut TestAppContext) {
    let (ws, view, cx) = open(cx);
    view.update(cx, |_, cx| cx.emit(ExplorerEvent::ToggleSplit));
    settle(cx);
    assert_eq!(ws.update(cx, |ws, _| ws.pane_views().len()), 2);
    assert!(drawn(cx, "pane-gutter"));
    edit(cx);
    assert!(drawn(cx, "layout-pane-bar"));
    assert!(!drawn(cx, "pane-gutter") && !drawn(cx, "pane-row"));
    click(cx, "layout-done");
    assert_eq!(ws.update(cx, |ws, _| ws.pane_views().len()), 2);
    assert!(drawn(cx, "pane-gutter") && drawn(cx, "pane-row"));
}

/// The first time the editor opens, a tip says how it works, recorded as shown at once; closed,
/// the editor stays open, and it doesn't show again (Esc doesn't bring it back).
#[gpui::test]
fn the_tip_shows_the_first_time_only(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| st.layout_tip_seen = false);
    edit(cx);
    assert!(drawn(cx, "layout-tip"));
    assert!(current(cx).layout_tip_seen, "recorded as shown");
    click(cx, "layout-tip-close");
    assert!(!drawn(cx, "layout-tip") && drawn(cx, "layout-editor"));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(current(cx).layout_tip_seen);
    edit(cx);
    assert!(!drawn(cx, "layout-tip"));
}
