//! The layout editor (R-1 D), on the real window: the window stays as it is drawn (the sidebar,
//! the pane bar, the file list, the title row), and over it every region the user arranges gets
//! an accent outline and every item a handle right where the window draws it (`layout/marks.rs`
//! says where). It is a view on the model in `layout.rs`, not a second one: every move, hide
//! and show is a change to the settings through the model's functions, saved and drawn at once
//! by the window itself, and Done keeps them; Cancel or Esc put back the arrangement the editor
//! found ([`Snapshot`]), in one step.
//!
//! Opened by the navigation group's pen, "Edit layout…" in the pane bar's menus and the command
//! palette ([`crate::layout::EditLayout`]). While it is open its layer takes the pointer and the
//! keys, so the window under it shows but doesn't act; a split tab shows its active pane alone
//! (both share one pane bar); with the tabs in the title bar, the tab strip's own row is kept
//! empty as the place it can go back to. Nothing of it is built or noted while it is closed. It
//! has no width preview: the window is resized as usual.
//!
//! - Dragging an item moves it among the others of its region: the window draws it in its new
//!   place at once, the others making room, and an insertion line marks it. The navigation
//!   group moves as a whole between the sidebar's top row and the pane bar (never the title
//!   bar); the tab strip, with the tabs on top, between its own row and the title bar.
//! - What can be arranged reads at a glance: the window has an accent edge, the content the
//!   editor doesn't arrange (the file list) is faded, each region has a faint accent wash and
//!   edge with its name on a label at its corner (the places a piece can go are dashed), and
//!   each item rises under the pointer (a wash, the accent edge, a card's shadow); the one
//!   dragged stays lit. As the editor opens the regions fade in lit and settle (not with
//!   animations off). Tooltips stay hidden meanwhile.
//! - One dock, under the window's content (which it pushes up, so it covers nothing): "Edit
//!   layout" with a one-line hint (the tip, with the accent and a close button, the first
//!   time), Cancel and Done; then a palette of tiles (a large icon over the name) of what the
//!   pane bar doesn't draw now (folded into "⋯", or a context button out of its state: the
//!   selection's, the split view's, Paste; a small accent badge says which, its words read with
//!   its name) and of the hidden items, which drag like the rest; and at its end a red bin,
//!   the tray. It wraps at a narrow width and scrolls when short.
//! - Region labels don't overlap: one that would run into an earlier one, or off the window,
//!   goes to its outline's right corner instead, then to its bottom edge, then inside it. An
//!   outline running past the window's edge is drawn inside it.
//! - An item dragged to the bin is hidden and listed in the palette's hidden group (one that
//!   can't be, Back, Forward and the tabs, isn't taken: the bin fades under it); one dragged
//!   from that group to its region shows again.
//! - From the keyboard (the editor takes every key while open but the system's Alt+F4 and
//!   Alt+Space): Tab and Shift+Tab walk the items, the tray and the buttons; Shift+Alt with the
//!   arrows, Home or End moves an item as outside the editor (#836, R-2); Delete hides it into
//!   the tray, Enter on one in the tray puts it back; Esc cancels. Screen readers hear the item
//!   the keyboard is on, and what moved, in the words the region menus use. The tip shows the
//!   first time only (`Settings::layout_tip_seen`).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, DragMoveEvent, FocusHandle, Keystroke,
    MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, WeakEntity, Window, div, point,
    prelude::*, px, size, svg,
};
use rust_i18n::t;

use super::Workspace;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::key_reorder::KeyMove;
use crate::layout::marks::{self, Mark, Marks};
use crate::layout::{self, Area, Item, Region, Snapshot};
use crate::reorder::Reorder;
use crate::settings::{NavPlace, Settings, SettingsStore, TabLayout, TabStripPlace};
use crate::theme::{self, UiFont as _};

/// Something the editor draws that the pointer drags and the keyboard stops at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Piece {
    /// One of the items the user arranges.
    Item(Item),
    /// The navigation group as a whole, taken by its Back and Forward.
    Nav,
    /// The tab strip, with the tabs on top.
    Strip,
}

impl Piece {
    /// Its name, as screen readers and the piece itself say it.
    fn name(self) -> SharedString {
        match self {
            Self::Item(item) => item.name().into(),
            Self::Nav => t!("layout.nav_group").into(),
            Self::Strip => t!("sidebar.tabs").into(),
        }
    }

    /// Its stable key, for the elements' ids.
    const fn key(self) -> &'static str {
        match self {
            Self::Item(item) => item.key(),
            Self::Nav => "nav",
            Self::Strip => "strip",
        }
    }

    /// Whether it is (in) the navigation group, which moves as a whole.
    fn in_nav(self) -> bool {
        match self {
            Self::Nav => true,
            Self::Item(item) => item.region() == Region::Nav,
            Self::Strip => false,
        }
    }
}

/// The icon an item's button or section has in the window.
const fn item_icon(item: Item) -> Icon {
    match item {
        Item::Back => Icon::ArrowLeft,
        Item::Forward => Icon::ArrowRight,
        Item::Refresh => Icon::Refresh,
        Item::EditLayout | Item::Rename => Icon::Rename,
        Item::Paste => Icon::Paste,
        Item::NewFolder => Icon::FolderPlus,
        Item::Peer | Item::Copy => Icon::Copy,
        Item::Open => Icon::Open,
        Item::Cut => Icon::Cut,
        Item::Delete => Icon::Trash,
        Item::Sort => Icon::Sort,
        Item::View => Icon::ViewList,
        Item::Sync => Icon::Link,
        Item::Compare => Icon::Compare,
        Item::Preview => Icon::Preview,
        Item::Split => Icon::Split,
        Item::Home => Icon::KfHome,
        Item::Favorites => Icon::Pin,
        Item::Shelf => Icon::Shelf,
        Item::ThisPc => Icon::Drive,
        Item::Network => Icon::NetDrive,
        Item::Tabs => Icon::TabsSide,
    }
}

/// Where the keyboard is in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// A piece where it is drawn.
    Piece(Piece),
    /// A hidden item, in the tray.
    Tray(Item),
    Cancel,
    Done,
}

/// Where a dragged piece is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// On an item drawn in its region.
    Item(Item),
    /// On a region, beside its items.
    Region(Region),
    /// On a place of the navigation group.
    Nav(NavPlace),
    /// On a place of the tab strip.
    Strip(TabStripPlace),
    /// On the tray of hidden items.
    Tray,
}

/// A piece being dragged, and whether it was taken from the tray.
#[derive(Clone, Copy, Debug)]
struct DraggedPiece {
    piece: Piece,
    from_tray: bool,
}

/// What follows the pointer: the piece, lifted.
struct PieceGhost {
    piece: Piece,
}

impl Render for PieceGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        look(self.piece, false)
            .bg(theme::overlay())
            .shadow(theme::elev_float())
            .ui_font()
    }
}

/// The open editor's state; the arrangement itself is in the settings.
pub(super) struct Editor {
    /// The arrangement as the editor found it: Cancel and Esc put it back.
    before: Snapshot,
    /// The editor's keyboard focus: one stop for the whole editor, the piece it is on being the
    /// cursor.
    focus: FocusHandle,
    /// Where the keyboard is.
    cursor: Option<Stop>,
    /// What screen readers were last told.
    said: Option<String>,
    /// The drag to reorder: the piece taken leaves its place empty and the others slide.
    reorder: Rc<Reorder<Piece>>,
    /// The arrangement as it was when the drag going on started: Esc during it puts it back.
    drag_origin: Option<Snapshot>,
    /// The tip on how the editor works shows (the first time it opens, until closed).
    tip: bool,
    /// Where the window draws what is arranged (`layout/marks.rs`).
    marks: Rc<Marks>,
}

impl Drop for Editor {
    /// Closed with its window too: the controls stop noting where they are.
    fn drop(&mut self) {
        marks::stop(&self.marks);
    }
}

/// What the editor draws, worked out from the settings.
struct Arrangement {
    nav: NavPlace,
    /// Where the tab strip is, with the tabs on top.
    strip: Option<TabStripPlace>,
    /// Refresh and the pen, unless hidden (Back and Forward are the group's own piece).
    nav_items: Vec<Item>,
    /// The sidebar's sections drawn, the Shelf after the favorites.
    sections: Vec<Item>,
    actions: Vec<Item>,
    tools: Vec<Item>,
    /// The hidden items of every area.
    tray: Vec<Item>,
}

/// The items of `region` drawn, in their order: all but the hidden ones, the tabs only while
/// they are in the sidebar. What an item moves among.
fn shown(region: Region, s: &Settings) -> Vec<Item> {
    let vertical = s.tab_layout == TabLayout::Vertical;
    layout::order(region, s)
        .into_iter()
        .filter(|item| !layout::is_hidden(*item, s) && (*item != Item::Tabs || vertical))
        .collect()
}

impl Arrangement {
    fn of(s: &Settings) -> Self {
        let horizontal = s.tab_layout == TabLayout::Horizontal;
        let mut sections = Vec::new();
        for item in layout::order(Region::Sidebar, s) {
            if item == Item::Tabs && horizontal {
                continue;
            }
            if !layout::is_hidden(item, s) {
                sections.push(item);
            }
            // The Shelf moves with the favorites (R-7).
            if item == Item::Favorites && !layout::is_hidden(Item::Shelf, s) {
                sections.push(Item::Shelf);
            }
        }
        Self {
            nav: s.nav_place,
            strip: horizontal.then_some(s.tab_strip_place),
            nav_items: [Item::Refresh, Item::EditLayout]
                .into_iter()
                .filter(|item| !layout::is_hidden(*item, s))
                .collect(),
            sections,
            actions: shown(Region::PaneActions, s),
            tools: shown(Region::PaneTools, s),
            tray: [Area::Nav, Area::PaneBar, Area::Sidebar]
                .into_iter()
                .flat_map(|area| layout::hidden_items(area, s))
                .collect(),
        }
    }

    /// Where Tab takes the keyboard, in order: the sidebar's column (its top row, its sections),
    /// then the top rows and the pane bar, the tray, Cancel and Done.
    fn stops(&self) -> Vec<Stop> {
        let item = |item: &Item| Stop::Piece(Piece::Item(*item));
        let nav: Vec<Stop> = std::iter::once(Stop::Piece(Piece::Nav))
            .chain(self.nav_items.iter().map(item))
            .collect();
        let mut stops = Vec::new();
        if self.nav == NavPlace::SidebarTop {
            stops.extend_from_slice(&nav);
        }
        stops.extend(self.sections.iter().map(item));
        if self.strip.is_some() {
            stops.push(Stop::Piece(Piece::Strip));
        }
        if self.nav == NavPlace::PaneBar {
            stops.extend_from_slice(&nav);
        }
        stops.extend(self.actions.iter().chain(&self.tools).map(item));
        stops.extend(self.tray.iter().map(|item| Stop::Tray(*item)));
        stops.extend([Stop::Cancel, Stop::Done]);
        stops
    }

    /// Every piece the editor arranges (the hidden ones aside).
    fn pieces(&self) -> impl Iterator<Item = Piece> + '_ {
        let item = |item: &Item| Piece::Item(*item);
        std::iter::once(Piece::Nav)
            .chain(self.nav_items.iter().map(item))
            .chain(self.sections.iter().map(item))
            .chain(self.strip.map(|_| Piece::Strip))
            .chain(self.actions.iter().map(item))
            .chain(self.tools.iter().map(item))
    }
}

/// The arrangement in the settings now.
fn arrangement(cx: &App) -> Arrangement {
    SettingsStore::try_global(cx).map_or_else(
        || Arrangement::of(&Settings::default()),
        |store| Arrangement::of(&store.read(cx).settings),
    )
}

/// Changes the settings with `f` (saved, and drawn in every window), and returns what it did.
fn change<R>(cx: &mut App, f: impl FnOnce(&mut Settings) -> R) -> Option<R> {
    let mut out = None;
    SettingsStore::global(cx).update(cx, |store, cx| store.update(|s| out = Some(f(s)), cx));
    out
}

/// What screen readers are told once `name` went to `place`: "Navigation buttons, Pane bar",
/// in the words of an item moved in its region.
fn placed_text(name: &str, place: Cow<'static, str>) -> String {
    t!("layout.moved", name = name, position = place).into_owned()
}

/// The locale key of a place of the navigation group's name.
const fn nav_place_name(place: NavPlace) -> &'static str {
    match place {
        NavPlace::SidebarTop => "layout.place_sidebar_top",
        NavPlace::PaneBar => "layout.place_pane_bar",
    }
}

/// The locale key of a place of the tab strip's name.
const fn strip_place_name(place: TabStripPlace) -> &'static str {
    match place {
        TabStripPlace::TitleBar => "layout.place_title_bar",
        TabStripPlace::OwnRow => "layout.place_own_row",
    }
}

/// The navigation group goes to `place`; what screen readers are told, or `None` when it is
/// there already.
fn place_nav(s: &mut Settings, place: NavPlace) -> Option<String> {
    if s.nav_place == place {
        return None;
    }
    s.nav_place = place;
    Some(placed_text(&Piece::Nav.name(), t!(nav_place_name(place))))
}

/// The tab strip goes to `place`, as [`place_nav`] does.
fn place_strip(s: &mut Settings, place: TabStripPlace) -> Option<String> {
    if s.tab_layout != TabLayout::Horizontal || s.tab_strip_place == place {
        return None;
    }
    s.tab_strip_place = place;
    Some(placed_text(
        &Piece::Strip.name(),
        t!(strip_place_name(place)),
    ))
}

/// Shift+Alt with an arrow, Home or End on `piece`: an item moves among the ones drawn in its
/// region; the navigation group (any of its pieces) and the tab strip go to their other place,
/// Left or Up to the first (the sidebar's top row, the title bar). What screen readers are told.
fn shift(s: &mut Settings, piece: Piece, to: KeyMove) -> Option<String> {
    let earlier = matches!(to, KeyMove::Earlier | KeyMove::Above | KeyMove::First);
    if piece.in_nav() {
        let place = if earlier {
            NavPlace::SidebarTop
        } else {
            NavPlace::PaneBar
        };
        return place_nav(s, place);
    }
    match piece {
        Piece::Strip => {
            let place = if earlier {
                TabStripPlace::TitleBar
            } else {
                TabStripPlace::OwnRow
            };
            place_strip(s, place)
        }
        Piece::Item(item) => {
            let shown = shown(item.region(), s);
            let (place, count) = layout::move_among(s, item, &shown, to)?;
            Some(layout::moved_text(item, place, count))
        }
        Piece::Nav => None,
    }
}

/// Whether `target` is on the pane bar (one of its buttons, or a segment): the navigation group
/// let go there goes to the pane bar.
fn on_pane_bar(target: Target) -> bool {
    let region = match target {
        Target::Item(item) => item.region(),
        Target::Region(region) => region,
        _ => return false,
    };
    matches!(region, Region::PaneActions | Region::PaneTools)
}

/// Whether `target` takes `dragged`: what a drag over it lights up for.
fn takes(target: Target, dragged: DraggedPiece) -> bool {
    if dragged.piece.in_nav() && !dragged.from_tray && on_pane_bar(target) {
        return true;
    }
    match (dragged.piece, target) {
        (Piece::Nav, Target::Nav(_)) | (Piece::Strip, Target::Strip(_)) => true,
        (Piece::Item(item), Target::Tray) => !dragged.from_tray && item.hideable(),
        (Piece::Item(item), Target::Nav(_)) => item.region() == Region::Nav,
        (Piece::Item(item), Target::Region(region)) => dragged.from_tray && item.region() == region,
        (Piece::Item(item), Target::Item(other)) => item.region() == other.region(),
        _ => false,
    }
}

/// `dragged` is let go on `target`: to the tray it is hidden, out of the tray into its region it
/// shows again (where it was let go, when that was on an item), the navigation group and the
/// tab strip go to the place they were let go on; an item dragged in its region is where the
/// drag left it. What screen readers are told, or `None` when nothing changed.
fn land(s: &mut Settings, target: Target, dragged: DraggedPiece) -> Option<String> {
    // The navigation group let go anywhere on the pane bar goes there: its place is the bar's
    // start, under the buttons the editor draws over.
    if dragged.piece.in_nav() && !dragged.from_tray && on_pane_bar(target) {
        return place_nav(s, NavPlace::PaneBar);
    }
    let Piece::Item(item) = dragged.piece else {
        return match (dragged.piece, target) {
            (Piece::Nav, Target::Nav(place)) => place_nav(s, place),
            (Piece::Strip, Target::Strip(place)) => place_strip(s, place),
            _ => None,
        };
    };
    if dragged.from_tray {
        return show_from_tray(s, item, target);
    }
    match target {
        Target::Tray => {
            if !item.hideable() {
                return None;
            }
            layout::set_hidden(s, item, true);
            Some(layout::hidden_text(item, true))
        }
        // Refresh and the pen take their group along.
        Target::Nav(place) if item.region() == Region::Nav => place_nav(s, place),
        Target::Item(_) | Target::Region(_) if item.orderable() => {
            // Moved as it was dragged: say where it is now.
            let shown = shown(item.region(), s);
            let at = shown.iter().position(|i| *i == item)?;
            Some(layout::moved_text(item, at, shown.len()))
        }
        _ => None,
    }
}

/// `item`, taken from the tray, is let go on `target`: in its region it shows again, where it was
/// let go when that was on an item (a button of the navigation group, at the place it was let
/// go on, the group going there too). Anywhere else it stays in the tray.
fn show_from_tray(s: &mut Settings, item: Item, target: Target) -> Option<String> {
    let at = match target {
        Target::Item(other) if other.region() == item.region() => Some(other),
        Target::Region(region) if region == item.region() => None,
        Target::Nav(place) if item.region() == Region::Nav => {
            s.nav_place = place;
            None
        }
        _ => return None,
    };
    layout::set_hidden(s, item, false);
    if let Some(other) = at {
        let shown = shown(item.region(), s);
        if let Some(place) = shown.iter().position(|i| *i == other) {
            layout::move_to(s, item, &shown, place);
        }
    }
    Some(layout::hidden_text(item, false))
}

/// A piece dragged over the slot of `target`, an item of the same region: it takes the item's
/// place once the pointer is past the item's middle in the direction it moves, the others
/// making room (as the context menu's rows do in Settings).
fn over_slot(
    target: Item,
    e: &DragMoveEvent<DraggedPiece>,
    reorder: &Reorder<Piece>,
    cx: &mut App,
) {
    let dragged = *e.drag(cx);
    let Piece::Item(item) = dragged.piece else {
        return;
    };
    if dragged.from_tray
        || item == target
        || item.region() != target.region()
        || !item.orderable()
        || !target.orderable()
        || !e.bounds.contains(&e.event.position)
    {
        return;
    }
    let Some(store) = SettingsStore::try_global(cx) else {
        return;
    };
    let shown = shown(item.region(), &store.read(cx).settings);
    let (Some(from), Some(to)) = (
        shown.iter().position(|i| *i == item),
        shown.iter().position(|i| *i == target),
    ) else {
        return;
    };
    let (pointer, middle) = if item.region().across() {
        (e.event.position.x, e.bounds.center().x)
    } else {
        (e.event.position.y, e.bounds.center().y)
    };
    if !((to > from && pointer >= middle) || (to < from && pointer <= middle)) {
        return;
    }
    // The pieces that move slide from where they are.
    reorder.moving();
    store.update(cx, |store, cx| {
        store.update(
            |s| {
                layout::move_to(s, item, &shown, to);
            },
            cx,
        );
    });
}

/// How a piece looks: its icon (Back and Forward for the navigation group) and, unless
/// `compact`, its name, in a small outlined box.
fn look(piece: Piece, compact: bool) -> Div {
    let (icon, also) = match piece {
        Piece::Nav => (Icon::ArrowLeft, Some(Icon::ArrowRight)),
        Piece::Strip => (Icon::TabsTop, None),
        Piece::Item(item) => (item_icon(item), None),
    };
    let glyph = |icon: Icon| {
        svg()
            .path(icon.path())
            .flex_none()
            .size(theme::icon())
            .text_color(theme::text_muted())
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::s_6())
        .h(theme::h_ctl_sm())
        .px(theme::s_8())
        .rounded(theme::r_4())
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::surface())
        .text_size(theme::fs_12())
        .text_color(theme::text())
        .child(glyph(icon))
        .children(also.map(glyph))
        .when(!compact, |d| {
            d.child(
                div()
                    .min_w_0()
                    .max_w(theme::scaled_px(160.))
                    .truncate()
                    .child(piece.name()),
            )
        })
}

/// A piece as a tile in the dock's palette: its icon, large, over its name, on a card.
fn tile(piece: Piece) -> Div {
    let (icon, also) = match piece {
        Piece::Nav => (Icon::ArrowLeft, Some(Icon::ArrowRight)),
        Piece::Strip => (Icon::TabsTop, None),
        Piece::Item(item) => (item_icon(item), None),
    };
    let glyph = |icon: Icon| {
        svg()
            .path(icon.path())
            .flex_none()
            .size(theme::scaled_px(20.))
            .text_color(theme::text())
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(theme::s_6())
        .w(theme::scaled_px(88.))
        .h(theme::scaled_px(62.))
        .px(theme::s_4())
        .rounded(theme::r_8())
        .border_1()
        .border_color(theme::line())
        .bg(theme::card())
        .child(
            div()
                .flex()
                .gap(theme::s_2())
                .child(glyph(icon))
                .children(also.map(glyph)),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(theme::fs_11())
                .text_color(theme::text_muted())
                .child(piece.name()),
        )
}

/// The state a tile's button shows in (`tag`), at its corner: a small accent dot with the
/// state's icon.
fn tile_badge(tag: &str) -> Div {
    div()
        .absolute()
        .top(theme::s_4())
        .right(theme::s_4())
        .size(theme::s_16())
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::R_FULL)
        .bg(theme::signal_tint())
        .child(
            svg()
                .path(tag_icon(tag).path())
                .size(theme::scaled_px(10.))
                .text_color(theme::signal()),
        )
}

/// Where a dragged piece would land: a line across the empty place it left, upright where the
/// pieces sit side by side (`across`).
fn insertion(across: bool) -> Div {
    let line = div().flex_none().rounded(theme::R_FULL).bg(theme::signal());
    let line = if across {
        line.w(theme::scaled_px(2.)).h_full()
    } else {
        line.h(theme::scaled_px(2.)).w_full()
    };
    div()
        .debug_selector(|| "layout-insertion".to_owned())
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(line)
}

/// `el` laid over `bounds` of the window (the editor's layer covers it all).
fn over<E: Styled>(el: E, bounds: Bounds<Pixels>) -> E {
    el.absolute()
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .w(bounds.size.width)
        .h(bounds.size.height)
}

/// The state a pane bar button shows in, when it shows only in some (a context button): the
/// locale key saying which.
const fn context(item: Item) -> Option<&'static str> {
    Some(match item {
        Item::Open | Item::Cut | Item::Copy | Item::Rename | Item::Delete => "layout.tag_selection",
        Item::Peer | Item::Sync | Item::Compare => "layout.tag_split",
        Item::Paste => "layout.tag_paste",
        _ => return None,
    })
}

/// The small icon that says which state a context button shows in (`tag`, from [`context`],
/// or folded into "⋯"): its words are in the button's name for screen readers.
fn tag_icon(tag: &str) -> Icon {
    match tag {
        "layout.tag_selection" => Icon::Check,
        "layout.tag_split" => Icon::Split,
        "layout.tag_paste" => Icon::Paste,
        _ => Icon::More,
    }
}

/// Which edge of its outline a region's or a place's label sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagEdge {
    /// Across the top edge.
    Top,
    /// Across the bottom edge.
    Bottom,
    /// Inside, at the top: both edges are taken or off the window.
    InsideTop,
    /// Inside, at the bottom: the top inside is taken too.
    InsideBottom,
}

/// Where a region's or a place's label sits on its outline: an edge, at its left corner or
/// its right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TagAt {
    edge: TagEdge,
    right: bool,
}

/// About how wide a label for `label` is drawn (it isn't laid out yet): CJK characters a full
/// em, the rest about half, and its padding.
fn tag_width(label: &str) -> Pixels {
    let ems: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1.0 })
        .sum();
    theme::fs_11() * ems + theme::s_6() * 2.
}

/// Where the label of an outline at `bounds` goes so it stays in the window (`viewport`) and
/// clear of the labels placed before it (`taken`, which it joins): its top edge, else its
/// bottom edge, else inside; at each, its left corner, else its right one.
fn tag_spot(
    label: &str,
    bounds: Bounds<Pixels>,
    viewport: gpui::Size<Pixels>,
    taken: &mut Vec<Bounds<Pixels>>,
) -> TagAt {
    let width = tag_width(label);
    let half = theme::s_8();
    let top_of = |edge| match edge {
        TagEdge::Top => bounds.top() - half,
        TagEdge::Bottom => bounds.bottom() - half,
        TagEdge::InsideTop => bounds.top() + theme::s_4(),
        TagEdge::InsideBottom => bounds.bottom() - theme::s_4() - theme::s_16(),
    };
    let spot = |at: TagAt| {
        let left = if at.right {
            bounds.right() - theme::s_8() - width
        } else {
            bounds.left() + theme::s_8()
        };
        Bounds {
            origin: point(left, top_of(at.edge)),
            size: size(width, theme::s_16()),
        }
    };
    let fits = |spot: &Bounds<Pixels>, taken: &[Bounds<Pixels>]| {
        spot.top() >= px(0.)
            && spot.bottom() <= viewport.height
            && !taken.iter().any(|other| other.intersects(spot))
    };
    let fallback = TagAt {
        edge: TagEdge::InsideTop,
        right: false,
    };
    let at = [
        TagEdge::Top,
        TagEdge::Bottom,
        TagEdge::InsideTop,
        TagEdge::InsideBottom,
    ]
    .into_iter()
    .flat_map(|edge| [false, true].map(|right| TagAt { edge, right }))
    .find(|at| fits(&spot(*at), taken))
    .unwrap_or(fallback);
    taken.push(spot(at));
    at
}

/// A region's or a place's name, on a small accent label at its outline's corner (`at`); the
/// outline's `id` with "-tag" names it in tests.
fn region_tag(id: &'static str, label: SharedString, at: TagAt) -> Div {
    let tag = div()
        .debug_selector(move || format!("{id}-tag"))
        .absolute()
        .map(|d| {
            if at.right {
                d.right(theme::s_8())
            } else {
                d.left(theme::s_8())
            }
        })
        .h(theme::s_16())
        .px(theme::s_6())
        .flex()
        .items_center()
        .rounded(theme::R_FULL)
        .bg(theme::signal())
        .text_color(theme::on_signal())
        .text_size(theme::fs_11())
        .font_weight(theme::FW_STRONG)
        .whitespace_nowrap()
        .child(label);
    match at.edge {
        TagEdge::Top => tag.top(-theme::s_8()),
        TagEdge::Bottom => tag.bottom(-theme::s_8()),
        TagEdge::InsideTop => tag.top(theme::s_4()),
        TagEdge::InsideBottom => tag.bottom(theme::s_4()),
    }
}

/// A piece in the dock, which rises under the pointer: a wash, the accent edge and a card's
/// shadow.
fn grabbable(el: Stateful<Div>) -> Stateful<Div> {
    el.hover(|s| {
        s.bg(theme::wash_strong())
            .border_color(theme::signal_line())
            .shadow(theme::elev_1())
    })
}

/// A group of the dock's palette: its name (`label`) over its tiles (`tiles`), which wrap.
fn palette_group(label: SharedString, tiles: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme::s_6())
        .child(theme::type_panel_label(div()).child(label))
        .child(tiles)
}

/// The bin at the dock's end, in the danger color: an item dragged to it is hidden (it shows
/// again from the palette). It lights while an item it takes is over it, and fades for one
/// it doesn't (Back and Forward, the tabs).
fn layout_bin(cx: &Context<Workspace>) -> Stateful<Div> {
    div()
        .id("layout-tray")
        .debug_selector(|| "layout-tray".to_owned())
        .a11y(gpui::Role::Group, t!("layout.tray_empty"))
        .flex_none()
        .w(theme::scaled_px(132.))
        // As tall as a palette group (its name and a row of tiles), however many rows the
        // palette wraps to.
        .h(theme::scaled_px(86.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme::s_6())
        .p(theme::s_8())
        .rounded(theme::r_8())
        .border_1()
        .border_dashed()
        .border_color(theme::danger_line())
        .bg(theme::danger_wash(false))
        .child(
            svg()
                .path(Icon::Trash.path())
                .flex_none()
                .size(theme::scaled_px(24.))
                .text_color(theme::danger()),
        )
        .child(
            div()
                .text_size(theme::fs_11())
                .text_color(theme::danger())
                .text_center()
                .child(t!("layout.bin")),
        )
        .drag_over::<DraggedPiece>(|style, dragged, _, _| {
            if takes(Target::Tray, *dragged) {
                style
                    .border_color(theme::danger())
                    .bg(theme::danger_wash(true))
            } else {
                style.opacity(0.4)
            }
        })
        .on_drop(cx.listener(|this, dragged: &DraggedPiece, window, cx| {
            this.drop_layout_piece(Target::Tray, *dragged, window, cx);
        }))
}

/// What `piece` is let go on as, where it is drawn.
fn own_target(piece: Piece, arrangement: &Arrangement) -> Target {
    match piece {
        Piece::Item(item) => Target::Item(item),
        Piece::Nav => Target::Nav(arrangement.nav),
        Piece::Strip => Target::Strip(arrangement.strip.unwrap_or_default()),
    }
}

/// A place a dragged piece is let go on (`target`): lit while a piece it takes is dragged over
/// it, and named for screen readers.
fn target_box(
    id: &'static str,
    label: SharedString,
    target: Target,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .a11y(gpui::Role::Group, label)
        .rounded(theme::r_8())
        .drag_over::<DraggedPiece>(move |style, dragged, _, _| {
            if takes(target, *dragged) {
                style.border_color(theme::signal()).bg(theme::signal_wash())
            } else {
                style
            }
        })
        .on_drop(
            cx.listener(move |this, dragged: &DraggedPiece, window, cx| {
                this.drop_layout_piece(target, *dragged, window, cx);
            }),
        )
}

/// A dashed outline in the accent on `el`: a place a piece can go to.
fn dashed<E: Styled>(el: E) -> E {
    el.border_1().border_dashed().border_color(theme::signal())
}

/// A region's look: a faint accent wash with a solid accent edge, so it reads as arranged
/// (the places a piece can go are dashed instead).
fn region<E: Styled>(el: E) -> E {
    el.border_1()
        .border_color(theme::signal_line())
        .bg(theme::signal_tint())
}

/// How long a region takes to appear as the editor opens.
const APPEAR: std::time::Duration = std::time::Duration::from_millis(520);

/// A region (`el`, named `id`) as the editor opens: it fades in lit and settles to its faint
/// wash, so what can be arranged catches the eye once. Drawn as it is with animations off.
fn appear(el: Stateful<Div>, id: &'static str) -> AnyElement {
    if !crate::motion::enabled() {
        return el.into_any_element();
    }
    gpui::AnimationExt::with_animation(
        el,
        SharedString::from(format!("{id}-appear")),
        gpui::Animation::new(APPEAR).with_easing(crate::motion::ease_out),
        |el, t| {
            el.bg(theme::blend(theme::signal_wash(), theme::signal_tint(), t))
                .opacity((t * 2.5).min(1.))
        },
    )
    .into_any_element()
}

/// What the editor's parts are drawn with: where the keyboard is, the drag, the window, and
/// where the window drew what is arranged (in the last frame, `layout/marks.rs`).
struct Paint {
    cursor: Option<Stop>,
    /// The keyboard ring shows on the cursor's stop (the editor has the keys, from the keyboard).
    ring: bool,
    reorder: Rc<Reorder<Piece>>,
    ws: WeakEntity<Workspace>,
    drawn: HashMap<Mark, Bounds<Pixels>>,
    /// The window's size: outlines and labels stay in it.
    viewport: gpui::Size<Pixels>,
    /// Where the labels placed so far this frame are ([`tag_spot`]).
    tags: RefCell<Vec<Bounds<Pixels>>>,
}

impl Paint {
    /// Where the label `label` of an outline at `bounds` goes ([`tag_spot`]).
    fn tag_at(&self, label: &str, bounds: Bounds<Pixels>) -> TagAt {
        tag_spot(label, bounds, self.viewport, &mut self.tags.borrow_mut())
    }

    /// `bounds`, kept a hair inside the window, so a region running past its edge (a tall
    /// sidebar in a short window) still shows its whole outline.
    fn in_window(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let window = Bounds {
            origin: point(px(0.), px(0.)),
            size: self.viewport,
        }
        .inset(px(1.));
        bounds.intersect(&window)
    }

    /// `el` as stop `stop`: read by screen readers as focused while the keyboard is on it, with
    /// the ring when it came there by the keyboard.
    fn mark(&self, el: Stateful<Div>, stop: Stop) -> Stateful<Div> {
        let here = self.cursor == Some(stop);
        // An override rather than an active descendant: the dock is drawn outside the layer
        // that has the keys.
        el.when(here, gpui::StatefulInteractiveElement::a11y_focus_override)
            .when(here && self.ring, |d| d.shadow(theme::focus_ring()))
    }

    /// Where the window drew `piece` in the last frame: the navigation group where its Back and
    /// Forward are.
    fn bounds(&self, piece: Piece) -> Option<Bounds<Pixels>> {
        match piece {
            Piece::Item(item) => self.drawn.get(&Mark::Item(item)).copied(),
            Piece::Nav => {
                let back = self.drawn.get(&Mark::Item(Item::Back));
                let forward = self.drawn.get(&Mark::Item(Item::Forward));
                match (back, forward) {
                    (Some(back), Some(forward)) => Some(back.union(forward)),
                    (one, other) => one.or(other).copied(),
                }
            }
            Piece::Strip => self.drawn.get(&Mark::Strip).copied(),
        }
    }

    /// Where the window drew `pieces` together, a little wider: their region's outline.
    fn around(&self, pieces: impl IntoIterator<Item = Piece>) -> Option<Bounds<Pixels>> {
        pieces
            .into_iter()
            .filter_map(|piece| self.bounds(piece))
            .reduce(|all, one| all.union(&one))
            .map(|all| all.dilate(theme::s_4()))
    }

    /// `piece` drawn as `base`: dragged by the pointer, a stop of the keyboard (in the tray,
    /// `from_tray`), read by screen readers as `label`.
    fn handle(
        &self,
        base: Div,
        piece: Piece,
        from_tray: bool,
        label: SharedString,
        cx: &Context<Workspace>,
    ) -> Stateful<Div> {
        let stop = match (piece, from_tray) {
            (Piece::Item(item), true) => Stop::Tray(item),
            _ => Stop::Piece(piece),
        };
        let place = if from_tray { "tray" } else { "piece" };
        let selector = format!("layout-{place}-{}", piece.key());
        let reorder = Rc::clone(&self.reorder);
        let ws = self.ws.clone();
        let el = base
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .a11y(gpui::Role::Button, label)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.point_layout_cursor(stop, cx);
                }),
            )
            .on_drag(
                DraggedPiece { piece, from_tray },
                move |dragged: &DraggedPiece, grab, _, cx| {
                    reorder.lift(dragged.piece, grab);
                    let origin = SettingsStore::try_global(cx)
                        .map(|store| Snapshot::of(&store.read(cx).settings));
                    let _ = ws.update(cx, |this, cx| {
                        if let Some(editor) = this.edit.as_mut() {
                            editor.drag_origin = origin;
                            editor.cursor = Some(stop);
                        }
                        cx.notify();
                    });
                    let piece = dragged.piece;
                    cx.new(|_| PieceGhost { piece })
                },
            );
        self.mark(el, stop)
    }

    /// `el`, a piece, takes the drop as `target`; one in a region (`moves`) takes the place of
    /// a piece of its region dragged over it.
    fn drops(
        &self,
        el: Stateful<Div>,
        piece: Piece,
        target: Target,
        moves: bool,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let el = el.on_drop(
            cx.listener(move |this, dragged: &DraggedPiece, window, cx| {
                this.drop_layout_piece(target, *dragged, window, cx);
            }),
        );
        match piece {
            Piece::Item(item) if moves => {
                let reorder = Rc::clone(&self.reorder);
                el.on_drag_move(move |e: &DragMoveEvent<DraggedPiece>, _, cx| {
                    over_slot(item, e, &reorder, cx);
                })
                .into_any_element()
            }
            _ => el.into_any_element(),
        }
    }

    /// `piece` over where the window draws it (`bounds`): the window's own control shows
    /// through. Under the pointer it rises (a wash, the accent edge and a card's shadow), the
    /// keyboard's ring shows where the keys are, and while it is dragged it stays lit with the
    /// insertion line where it lands. A context button the bar draws now shows no state: its
    /// state holds, and the dock names the states of those it doesn't draw.
    fn real(
        &self,
        piece: Piece,
        bounds: Bounds<Pixels>,
        target: Target,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let lifted = self.reorder.is_lifted(&piece);
        let across = !matches!(piece, Piece::Item(item) if item.region() == Region::Sidebar);
        let el = over(self.handle(div(), piece, false, piece.name(), cx), bounds)
            .rounded(theme::r_4())
            .border_1()
            .border_color(theme::clear())
            .hover(|s| {
                s.bg(theme::wash_strong())
                    .border_color(theme::signal_line())
                    .shadow(theme::elev_1())
            })
            .when(lifted, |d| {
                d.bg(theme::signal_wash())
                    .border_color(theme::signal())
                    .child(insertion(across))
            });
        self.drops(el, piece, target, true, cx)
    }

    /// `piece`, which the window doesn't draw now (a button folded into "⋯", a context button
    /// out of its state, a section the sidebar doesn't show), as a tile in the dock's palette: a
    /// pane bar button's state is a badge at its corner, and its words are read with the name.
    fn unshown(&self, piece: Piece, target: Target, cx: &Context<Workspace>) -> AnyElement {
        let lifted = self.reorder.is_lifted(&piece);
        let tag = match piece {
            Piece::Item(item) if on_pane_bar(Target::Item(item)) => {
                Some(context(item).unwrap_or("layout.tag_more"))
            }
            _ => None,
        };
        // Read with the state it shows in: "Cut, With a selection".
        let label: SharedString = match tag {
            Some(tag) => placed_text(&piece.name(), t!(tag)).into(),
            None => piece.name(),
        };
        let el = grabbable(self.handle(tile(piece), piece, false, label, cx))
            .when_some(tag, |d, tag| d.child(tile_badge(tag)))
            .when(lifted, |d| {
                d.bg(theme::signal_wash())
                    .border_color(theme::signal())
                    .child(insertion(true))
            });
        self.drops(el, piece, target, true, cx)
    }

    /// A hidden item, as a tile in the palette's hidden group (dashed, with no card under it):
    /// dragged out to its region, it shows again.
    fn hidden(&self, item: Item, cx: &Context<Workspace>) -> AnyElement {
        let piece = Piece::Item(item);
        let lifted = self.reorder.is_lifted(&piece);
        let base = tile(piece).border_dashed().bg(theme::clear());
        let el = grabbable(self.handle(base, piece, true, piece.name(), cx)).when(lifted, |d| {
            d.bg(theme::signal_wash()).border_color(theme::signal())
        });
        self.drops(el, piece, Target::Tray, false, cx)
    }

    /// The places the navigation group and the tab strip aren't in, which they can go to: the
    /// whole row takes the drop, lit while one is dragged over it. Where the group would go, at
    /// the row's start, a dashed slot; the strip's place is outlined whole.
    fn places(&self, arrangement: &Arrangement, cx: &Context<Workspace>) -> Vec<AnyElement> {
        let mut places = Vec::new();
        let (nav, mark, id, lead) = match arrangement.nav {
            NavPlace::SidebarTop => (
                NavPlace::PaneBar,
                Mark::PaneBar,
                "layout-place-pane-bar",
                theme::s_8(),
            ),
            // After the sidebar's mark.
            NavPlace::PaneBar => (
                NavPlace::SidebarTop,
                Mark::SidebarTop,
                "layout-place-sidebar-top",
                theme::s_12() + theme::s_32(),
            ),
        };
        if let Some(row) = self.drawn.get(&mark) {
            let label: SharedString = t!(nav_place_name(nav)).into();
            let width = theme::h_ctl() * 3.;
            let at = self.tag_at(
                &label,
                Bounds {
                    origin: point(row.left() + lead, row.top() + theme::s_4()),
                    size: size(width, row.size.height - theme::s_8()),
                },
            );
            let slot = dashed(div())
                .absolute()
                .left(lead)
                .top(theme::s_4())
                .bottom(theme::s_4())
                .w(width)
                .rounded(theme::r_8())
                .bg(theme::signal_wash())
                .child(region_tag(id, label.clone(), at));
            places.push(
                over(target_box(id, label, Target::Nav(nav), cx), *row)
                    .child(slot)
                    .into_any_element(),
            );
        }
        let strip = arrangement.strip.map(|here| match here {
            TabStripPlace::OwnRow => (
                TabStripPlace::TitleBar,
                Mark::TitleRow,
                "layout-place-title",
            ),
            TabStripPlace::TitleBar => (TabStripPlace::OwnRow, Mark::StripRow, "layout-place-row"),
        });
        if let Some((place, mark, id)) = strip
            && let Some(row) = self.drawn.get(&mark)
        {
            let label: SharedString = t!(strip_place_name(place)).into();
            let bounds = row.inset(theme::s_2());
            let at = self.tag_at(&label, bounds);
            places.push(
                dashed(over(
                    target_box(id, label.clone(), Target::Strip(place), cx),
                    bounds,
                ))
                .child(region_tag(id, label, at))
                .into_any_element(),
            );
        }
        places
    }

    /// Each region's dashed outline, around its items where the window draws them: what a piece
    /// let go between its items lands on.
    fn outlines(&self, arrangement: &Arrangement, cx: &Context<Workspace>) -> Vec<AnyElement> {
        let item = |item: &Item| Piece::Item(*item);
        let nav = std::iter::once(Piece::Nav).chain(arrangement.nav_items.iter().map(item));
        let strip = Target::Strip(arrangement.strip.unwrap_or_default());
        [
            (
                "layout-region-nav",
                t!("layout.nav_group"),
                Target::Nav(arrangement.nav),
                self.around(nav),
            ),
            (
                "layout-region-sidebar",
                t!("layout.region_sidebar"),
                Target::Region(Region::Sidebar),
                // Down to the rows under its last heading.
                self.around(arrangement.sections.iter().map(item))
                    .map(|headings| match self.drawn.get(&Mark::SidebarPlaces) {
                        Some(rows) => headings.union(&rows.dilate(theme::s_4())),
                        None => headings,
                    }),
            ),
            (
                "layout-region-actions",
                t!("layout.region_actions"),
                Target::Region(Region::PaneActions),
                self.around(arrangement.actions.iter().map(item)),
            ),
            (
                "layout-region-tools",
                t!("layout.region_tools"),
                Target::Region(Region::PaneTools),
                self.around(arrangement.tools.iter().map(item)),
            ),
            (
                "layout-region-strip",
                t!("sidebar.tabs"),
                strip,
                self.around(arrangement.strip.map(|_| Piece::Strip)),
            ),
        ]
        .into_iter()
        .filter_map(|(id, label, target, bounds)| {
            let bounds = self.in_window(bounds?);
            let label: SharedString = label.into();
            // Named at a corner clear of the other names.
            let at = self.tag_at(&label, bounds);
            let el = region(over(target_box(id, label.clone(), target, cx), bounds))
                .child(region_tag(id, label, at));
            Some(appear(el, id))
        })
        .collect()
    }

    /// The window's content the editor doesn't arrange (the file list, the status row), dimmed:
    /// from under the pane bar down to the dock, so what can be arranged stands out.
    fn scrim(&self) -> Option<AnyElement> {
        let bar = self.drawn.get(&Mark::PaneBar)?;
        let dock = self.drawn.get(&Mark::Dock)?;
        let top = bar.bottom();
        let height = dock.top() - top;
        if height <= px(0.) {
            return None;
        }
        let area = Bounds {
            origin: point(bar.left(), top),
            size: size(bar.size.width, height),
        };
        Some(
            over(div(), area)
                .debug_selector(|| "layout-scrim".to_owned())
                .rounded(theme::r_paper())
                .bg(theme::fade())
                .into_any_element(),
        )
    }

    /// The pieces the window doesn't draw now, in their order: the dock lists them.
    fn unshown_pieces(&self, arrangement: &Arrangement) -> Vec<Piece> {
        arrangement
            .pieces()
            .filter(|piece| self.bounds(*piece).is_none())
            .collect()
    }

    /// The handles over the window's own controls.
    fn pieces(&self, arrangement: &Arrangement, cx: &Context<Workspace>) -> Vec<AnyElement> {
        arrangement
            .pieces()
            .filter_map(|piece| {
                let bounds = self.bounds(piece)?;
                let target = own_target(piece, arrangement);
                Some(self.real(piece, bounds, target, cx))
            })
            .collect()
    }
}

impl Workspace {
    /// Opens the layout editor (see the module docs), the keyboard on its first item.
    pub(super) fn open_layout_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() {
            return;
        }
        let Some(store) = SettingsStore::try_global(cx) else {
            return;
        };
        let (before, tip, first) = {
            let s = &store.read(cx).settings;
            (
                Snapshot::of(s),
                !s.layout_tip_seen,
                Arrangement::of(s).stops().first().copied(),
            )
        };
        if tip {
            store.update(cx, |store, cx| {
                store.update(|s| s.layout_tip_seen = true, cx);
            });
        }
        self.menu = None;
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.edit = Some(Editor {
            before,
            focus,
            cursor: first,
            said: None,
            reorder: Rc::default(),
            drag_origin: None,
            tip,
            marks: marks::start(window.window_handle()),
        });
        self.redraw_marked(cx);
    }

    /// The views that draw what the editor arranges draw again, noting where it is (or no
    /// longer, once the editor closed).
    fn redraw_marked(&self, cx: &mut Context<Self>) {
        self.active_view().update(cx, |_, cx| cx.notify());
        self.sidebar.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Closes the layout editor: Done keeps what changed (`keep`), Cancel and Esc put the
    /// arrangement back as the editor found it. The keyboard goes back to the tab.
    pub(super) fn end_layout_edit(
        &mut self,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.edit.take() else {
            return;
        };
        marks::stop(&editor.marks);
        if !keep {
            change(cx, |s| editor.before.restore(s));
        }
        self.focus_active(window, cx);
        self.redraw_marked(cx);
    }

    /// Esc during a drag in the editor: the arrangement goes back to how it was when the drag
    /// started.
    pub(super) fn cancel_layout_drag(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.edit.as_mut() else {
            return;
        };
        let Some(origin) = editor.drag_origin.take() else {
            return;
        };
        editor.reorder.moving();
        change(cx, |s| origin.restore(s));
    }

    /// A key while the editor is open: it takes them all but the system's own (Alt+F4,
    /// Alt+Space), so nothing of the window under it runs. Whether it took `keys`.
    pub(super) fn layout_editor_key(
        &mut self,
        keys: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.edit.is_none() {
            return false;
        }
        let m = &keys.modifiers;
        let key = keys.key.as_str();
        if m.alt && !m.shift && !m.control && matches!(key, "f4" | "space") {
            return false;
        }
        if m.alt && m.shift && !m.control && !m.platform {
            let to = match key {
                "left" | "up" => Some(KeyMove::Earlier),
                "right" | "down" => Some(KeyMove::Later),
                "home" => Some(KeyMove::First),
                "end" => Some(KeyMove::Last),
                _ => None,
            };
            if let Some(to) = to {
                self.shift_layout_cursor(to, cx);
            }
        } else if !m.alt && !m.control && !m.platform {
            match (key, m.shift) {
                ("escape", false) => self.end_layout_edit(false, window, cx),
                ("tab", back) => self.step_layout_cursor(back, cx),
                ("delete", false) => self.hide_layout_cursor(cx),
                ("enter" | "space", false) => self.press_layout_cursor(window, cx),
                _ => {}
            }
        }
        true
    }

    /// The pointer pressed on a piece: the keyboard goes there too.
    fn point_layout_cursor(&mut self, stop: Stop, cx: &mut Context<Self>) {
        if let Some(editor) = self.edit.as_mut() {
            editor.cursor = Some(stop);
            cx.notify();
        }
    }

    /// Tab (or Shift+Tab, `back`): the next stop, round from the last to the first.
    fn step_layout_cursor(&mut self, back: bool, cx: &mut Context<Self>) {
        let stops = arrangement(cx).stops();
        let Some(editor) = self.edit.as_mut() else {
            return;
        };
        let count = stops.len();
        let at = editor
            .cursor
            .and_then(|cursor| stops.iter().position(|s| *s == cursor));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => count.saturating_sub(1),
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
        };
        editor.cursor = stops.get(next).copied();
        cx.notify();
    }

    /// Shift+Alt with an arrow, Home or End: the piece the keyboard is on moves, the keyboard
    /// staying on it.
    fn shift_layout_cursor(&mut self, to: KeyMove, cx: &mut Context<Self>) {
        let Some(Stop::Piece(piece)) = self.edit.as_ref().and_then(|e| e.cursor) else {
            return;
        };
        let said = change(cx, |s| shift(s, piece, to)).flatten();
        self.layout_said(said, cx);
    }

    /// Delete: the item the keyboard is on goes to the tray (if it can be hidden), the keyboard
    /// on to what came after it.
    fn hide_layout_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(Stop::Piece(Piece::Item(item))) = self.edit.as_ref().and_then(|e| e.cursor) else {
            return;
        };
        if !item.hideable() {
            return;
        }
        let at = arrangement(cx)
            .stops()
            .iter()
            .position(|s| *s == Stop::Piece(Piece::Item(item)));
        change(cx, |s| layout::set_hidden(s, item, true));
        let after = arrangement(cx).stops();
        let last = after.len().saturating_sub(1);
        if let Some(editor) = self.edit.as_mut() {
            editor.cursor = at.and_then(|at| after.get(at.min(last)).copied());
        }
        self.layout_said(Some(layout::hidden_text(item, true)), cx);
    }

    /// Enter or Space: an item in the tray shows again (the keyboard going with it to its
    /// region), Cancel and Done close the editor.
    fn press_layout_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.edit.as_ref().and_then(|e| e.cursor) {
            Some(Stop::Tray(item)) => {
                change(cx, |s| layout::set_hidden(s, item, false));
                if let Some(editor) = self.edit.as_mut() {
                    editor.cursor = Some(Stop::Piece(Piece::Item(item)));
                }
                self.layout_said(Some(layout::hidden_text(item, false)), cx);
            }
            Some(Stop::Cancel) => self.end_layout_edit(false, window, cx),
            Some(Stop::Done) => self.end_layout_edit(true, window, cx),
            _ => {}
        }
    }

    /// `target` took the dragged piece (see [`land`]); the keyboard goes to the piece where it
    /// is now.
    fn drop_layout_piece(
        &mut self,
        target: Target,
        dragged: DraggedPiece,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.edit.as_mut() {
            editor
                .reorder
                .settle(dragged.piece, window.mouse_position(), 1.);
            editor.drag_origin = None;
        }
        let said = change(cx, |s| land(s, target, dragged)).flatten();
        if said.is_some()
            && let Some(editor) = self.edit.as_mut()
        {
            editor.cursor = Some(match (dragged.piece, target) {
                (Piece::Item(item), Target::Tray) => Stop::Tray(item),
                (piece, _) => Stop::Piece(piece),
            });
        }
        self.layout_said(said, cx);
    }

    /// Screen readers are told `said`, when something changed.
    fn layout_said(&mut self, said: Option<String>, cx: &mut Context<Self>) {
        if let Some(editor) = self.edit.as_mut()
            && said.is_some()
        {
            editor.said = said;
        }
        cx.notify();
    }

    /// Once a frame, before the window is built: the editor draws from where the window drew
    /// what it arranges in the last frame (`layout/marks.rs`), and its drag follows the
    /// window's. Nothing while it is closed.
    pub(super) fn begin_layout_frame(&self, cx: &App) {
        if let Some(editor) = self.edit.as_ref() {
            editor.marks.begin();
            editor.reorder.frame(cx.has_active_drag());
        }
    }

    /// What the editor's layer and its dock are drawn with this frame.
    fn layout_paint(&self, window: &Window, cx: &Context<Self>) -> Option<(Paint, Arrangement)> {
        let editor = self.edit.as_ref()?;
        let paint = Paint {
            cursor: editor.cursor,
            ring: editor.focus.is_focused(window) && window.last_input_was_keyboard(),
            reorder: Rc::clone(&editor.reorder),
            ws: cx.entity().downgrade(),
            drawn: editor.marks.seen(),
            viewport: window.viewport_size(),
            tags: RefCell::default(),
        };
        Some((paint, arrangement(cx)))
    }

    /// The editor, while it is open, as a layer over the window drawn as it is (the window's own
    /// controls take no pointer and no keys meanwhile): the content it doesn't arrange dimmed,
    /// the places the navigation group and the tab strip can go to, each region's accent
    /// outline with its name, and a handle over each item where the window draws it. The dock
    /// is drawn apart, under the content ([`Self::render_layout_dock`]).
    pub(super) fn render_layout_editor(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.edit.as_ref()?;
        let (paint, arrangement) = self.layout_paint(window, cx)?;
        let said = editor.said.clone();
        let scrim = paint.scrim();
        // The regions' names first: the places' go where those leave room.
        let outlines = paint.outlines(&arrangement, cx);
        let places = paint.places(&arrangement, cx);
        let real = paint.pieces(&arrangement, cx);
        Some(
            div()
                .id("layout-editor")
                .debug_selector(|| "layout-editor".to_owned())
                .track_focus(&editor.focus)
                .key_context("LayoutEditor")
                .a11y(gpui::Role::Group, t!("layout.edit"))
                .a11y_announce(move || said)
                .absolute()
                .inset_0()
                // The window under it shows, but takes no pointer.
                .occlude()
                .children(scrim)
                .children(places)
                .children(outlines)
                .children(real)
                // The whole window says it is being edited: an accent edge along its border.
                .child(
                    div()
                        .debug_selector(|| "layout-edge".to_owned())
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(theme::signal_line())
                        .when(!window.is_maximized(), |d| d.rounded(theme::r_8())),
                )
                .into_any_element(),
        )
    }

    /// The dock, while the editor is open: under the window's content, which it pushes up
    /// rather than covers, and drawn over the editor's layer (deferred) so it takes the
    /// pointer. Its head has what the editor is, the hint (the tip the first time, with the
    /// accent and a close button) and Cancel and Done; under it the palette, tiles of what the
    /// window doesn't draw now and of the hidden items, and the bin at its end that hides what
    /// is dragged to it. It wraps at a narrow width and scrolls in a short window.
    pub(super) fn render_layout_dock(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.edit.as_ref()?;
        let (paint, arrangement) = self.layout_paint(window, cx)?;
        let tiles = |id: &'static str, label: SharedString| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .a11y(gpui::Role::Group, label)
                .flex()
                .flex_wrap()
                .gap(theme::s_6())
        };
        let unshown = paint.unshown_pieces(&arrangement);
        let unshown = (!unshown.is_empty()).then(|| {
            let label: SharedString = t!("layout.unshown").into();
            palette_group(
                label.clone(),
                tiles("layout-unshown", label).children(
                    unshown
                        .iter()
                        .map(|piece| paint.unshown(*piece, own_target(*piece, &arrangement), cx)),
                ),
            )
        });
        let hidden = (!arrangement.tray.is_empty()).then(|| {
            let label: SharedString = t!("layout.tray").into();
            palette_group(
                label.clone(),
                tiles("layout-hidden", label)
                    .children(arrangement.tray.iter().map(|item| paint.hidden(*item, cx))),
            )
        });
        // The palette of what can be dragged in, and the bin at its end.
        let body = div()
            .flex()
            .items_start()
            .gap(theme::s_12())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_12())
                    .children(unshown)
                    .children(hidden),
            )
            .child(layout_bin(cx));
        let dock = div()
            .id("layout-dock")
            .debug_selector(|| "layout-dock".to_owned())
            .flex_none()
            .mt(theme::paper_gap())
            .mr(theme::paper_gap())
            .mb(theme::paper_gap())
            // A short window keeps most of its height for the content.
            .max_h(theme::scaled_px(260.).min(window.viewport_size().height * 0.36))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .px(theme::s_16())
            .py(theme::s_12())
            .rounded(theme::r_paper())
            .bg(theme::surface())
            .shadow(theme::elev_2())
            .text_size(theme::fs_13())
            .text_color(theme::text())
            .child(Self::layout_head(&paint, editor.tip, cx))
            .child(body);
        Some(gpui::deferred(marks::mark(dock, Mark::Dock)).into_any_element())
    }

    /// The dock's head: the pen and "Edit layout", the hint (the tip the first time, `tip`), and
    /// Cancel and Done on the right; it wraps when narrow.
    fn layout_head(paint: &Paint, tip: bool, cx: &Context<Self>) -> Div {
        let hint = if tip {
            Self::layout_tip(cx)
        } else {
            // One line: where the row has no room it moves under the title whole, and cut
            // short only when the dock is narrower than it.
            div()
                .id("layout-hint")
                .debug_selector(|| "layout-hint".to_owned())
                .text_color(theme::text_muted())
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(t!("layout.tip"))
        };
        let cancel = crate::components::Button::new("layout-cancel", t!("confirm.cancel"))
            .size(crate::components::ButtonSize::Regular)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.end_layout_edit(false, window, cx);
            }))
            .into_div();
        let done = crate::components::Button::new("layout-done", t!("layout.done"))
            .variant(crate::components::ButtonVariant::Primary)
            .size(crate::components::ButtonSize::Regular)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.end_layout_edit(true, window, cx);
            }))
            .into_div();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme::s_8())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        svg()
                            .path(Icon::Rename.path())
                            .flex_none()
                            .size(theme::icon())
                            .text_color(theme::signal()),
                    )
                    .child(theme::type_dialog_title(div()).child(t!("layout.edit"))),
            )
            .child(hint.flex_1().min_w(theme::scaled_px(160.)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(theme::s_8())
                    .child(paint.mark(cancel, Stop::Cancel))
                    .child(paint.mark(done, Stop::Done)),
            )
    }

    /// The hint the first time the editor opens, until closed: with the accent and a close
    /// button; then it reads as the plain hint.
    fn layout_tip(cx: &Context<Self>) -> Stateful<Div> {
        let close = crate::components::IconButton::new(
            "layout-tip-close",
            Icon::Close,
            t!("palette.hint_close"),
        )
        .size(crate::components::IconButtonSize::Small)
        .quiet()
        .into_div()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            if let Some(editor) = this.edit.as_mut() {
                editor.tip = false;
            }
            cx.notify();
        }));
        div()
            .id("layout-tip")
            .debug_selector(|| "layout-tip".to_owned())
            .a11y_live(gpui::Role::Status, t!("layout.tip"))
            .flex()
            .items_center()
            .gap(theme::s_6())
            .pl(theme::s_8())
            .pr(theme::s_2())
            .py(theme::s_2())
            .rounded(theme::r_4())
            .bg(theme::signal_wash())
            .child(
                svg()
                    .path(Icon::Info.path())
                    .flex_none()
                    .size(theme::icon())
                    .text_color(theme::signal()),
            )
            .child(div().flex_1().min_w_0().child(t!("layout.tip")))
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dragged(piece: Piece, from_tray: bool) -> DraggedPiece {
        DraggedPiece { piece, from_tray }
    }

    /// Let go on the tray an item is hidden, unless it can't be; out of the tray onto its region
    /// it shows again, onto another region nothing happens; the navigation group and the tab
    /// strip go to the place they are let go on.
    #[test]
    fn pieces_land_where_the_model_allows() {
        let mut s = Settings::default();
        let cut = Piece::Item(Item::Cut);
        assert_eq!(
            land(&mut s, Target::Tray, dragged(cut, false)),
            Some(layout::hidden_text(Item::Cut, true))
        );
        assert_eq!(s.pane_bar_hidden, ["cut"]);
        let back = Piece::Item(Item::Back);
        assert_eq!(land(&mut s, Target::Tray, dragged(back, false)), None);
        assert_eq!(land(&mut s, Target::Tray, dragged(Piece::Nav, false)), None);
        assert!(s.nav_hidden.is_empty());
        // Into another region: it stays in the tray.
        assert_eq!(
            land(
                &mut s,
                Target::Region(Region::PaneTools),
                dragged(cut, true)
            ),
            None
        );
        assert_eq!(s.pane_bar_hidden, ["cut"]);
        // Onto Open: shown, where Open was.
        assert_eq!(
            land(&mut s, Target::Item(Item::Open), dragged(cut, true)),
            Some(layout::hidden_text(Item::Cut, false))
        );
        assert!(s.pane_bar_hidden.is_empty());
        let actions = shown(Region::PaneActions, &s);
        assert!(
            actions.iter().position(|i| *i == Item::Cut)
                < actions.iter().position(|i| *i == Item::Open),
            "{actions:?}"
        );
        // The navigation group moves as a whole; Refresh taken there takes it along.
        assert!(
            land(
                &mut s,
                Target::Nav(NavPlace::PaneBar),
                dragged(Piece::Nav, false)
            )
            .is_some()
        );
        assert_eq!(s.nav_place, NavPlace::PaneBar);
        let refresh = Piece::Item(Item::Refresh);
        assert!(
            land(
                &mut s,
                Target::Nav(NavPlace::SidebarTop),
                dragged(refresh, false)
            )
            .is_some()
        );
        assert_eq!(s.nav_place, NavPlace::SidebarTop);
        // Let go anywhere on the pane bar (over one of its buttons), the group goes there.
        assert!(land(&mut s, Target::Item(Item::Sort), dragged(Piece::Nav, false)).is_some());
        assert_eq!(s.nav_place, NavPlace::PaneBar);
        assert_eq!(
            land(&mut s, Target::Item(Item::Home), dragged(Piece::Nav, false)),
            None
        );
        // The tab strip only with the tabs on top.
        assert_eq!(
            land(
                &mut s,
                Target::Strip(TabStripPlace::TitleBar),
                dragged(Piece::Strip, false)
            ),
            None
        );
        s.tab_layout = TabLayout::Horizontal;
        assert!(
            land(
                &mut s,
                Target::Strip(TabStripPlace::TitleBar),
                dragged(Piece::Strip, false)
            )
            .is_some()
        );
        assert_eq!(s.tab_strip_place, TabStripPlace::TitleBar);
    }

    /// Shift+Alt moves an item among its region's, and the navigation group and the tab strip
    /// between their places, Left or Up to the first.
    #[test]
    fn shift_alt_moves_items_and_places() {
        let mut s = Settings {
            tab_layout: TabLayout::Horizontal,
            ..Settings::default()
        };
        assert_eq!(
            shift(&mut s, Piece::Item(Item::Cut), KeyMove::Earlier),
            Some(layout::moved_text(Item::Cut, 3, 8))
        );
        assert_eq!(
            shift(&mut s, Piece::Item(Item::Paste), KeyMove::Earlier),
            None
        );
        assert!(shift(&mut s, Piece::Item(Item::Refresh), KeyMove::Later).is_some());
        assert_eq!(s.nav_place, NavPlace::PaneBar);
        assert_eq!(
            shift(&mut s, Piece::Nav, KeyMove::Last),
            None,
            "already there"
        );
        assert!(shift(&mut s, Piece::Strip, KeyMove::Earlier).is_some());
        assert_eq!(s.tab_strip_place, TabStripPlace::TitleBar);
        assert!(shift(&mut s, Piece::Strip, KeyMove::Later).is_some());
        assert_eq!(s.tab_strip_place, TabStripPlace::OwnRow);
    }

    /// Tab walks the sidebar's column first (where the navigation group is drawn decides where
    /// it comes), the tab strip with the tabs on top, the pane bar, the tray and the buttons.
    #[test]
    fn the_keyboard_walks_the_window_in_reading_order() {
        let mut s = Settings::default();
        layout::set_hidden(&mut s, Item::Network, true);
        let stops = Arrangement::of(&s).stops();
        assert_eq!(stops[0], Stop::Piece(Piece::Nav));
        assert_eq!(stops[3], Stop::Piece(Piece::Item(Item::Home)));
        assert!(stops.contains(&Stop::Piece(Piece::Item(Item::Shelf))));
        assert!(!stops.contains(&Stop::Piece(Piece::Strip)));
        assert!(!stops.contains(&Stop::Piece(Piece::Item(Item::Network))));
        assert_eq!(
            stops[stops.len() - 3..],
            [Stop::Tray(Item::Network), Stop::Cancel, Stop::Done]
        );
        s.nav_place = NavPlace::PaneBar;
        s.tab_layout = TabLayout::Horizontal;
        let stops = Arrangement::of(&s).stops();
        assert_eq!(stops[0], Stop::Piece(Piece::Item(Item::Home)));
        assert!(!stops.contains(&Stop::Piece(Piece::Item(Item::Tabs))));
        let strip = stops.iter().position(|s| *s == Stop::Piece(Piece::Strip));
        let nav = stops.iter().position(|s| *s == Stop::Piece(Piece::Nav));
        let paste = stops
            .iter()
            .position(|s| *s == Stop::Piece(Piece::Item(Item::Paste)));
        assert!(strip < nav && nav < paste, "{stops:?}");
    }
}
