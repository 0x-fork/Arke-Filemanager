//! The layout editor (R-1 D): the whole window shown as the regions the user arranges, each in a
//! dashed outline, with what is hidden in a tray below. It is a view on the model in
//! `layout.rs`, not a second one: every move, hide and show is a change to the settings through
//! the model's functions, saved and drawn at once, and Done keeps them; Cancel or Esc put back
//! the arrangement the editor found ([`Snapshot`]), in one step.
//!
//! Opened by the navigation group's pen, "Edit layout…" in the pane bar's menus and the command
//! palette ([`crate::layout::EditLayout`]). While it is open it stands in for the sidebar and the
//! content (`render.rs`): one pane bar stands for every pane (a split tab shows one until the
//! editor closes), and nothing of it is built while it is closed. It has no width preview: the
//! window is resized as usual.
//!
//! - Dragging an item moves it among the others of its region, which make room as it passes
//!   them, its place marked by an insertion line ([`crate::reorder`], as the favorites drag).
//!   The navigation group moves as a whole between the sidebar's top row and the pane bar
//!   (never the title bar); the tab strip, with the tabs on top, between its own row and the
//!   title bar.
//! - An item dragged to the tray is hidden (one that can't be, Back, Forward and the tabs, isn't
//!   taken); one dragged out of it, to its region, shows again.
//! - From the keyboard (the editor takes every key while open but the system's Alt+F4 and
//!   Alt+Space): Tab and Shift+Tab walk the items, the tray and the buttons; Shift+Alt with the
//!   arrows, Home or End moves an item as outside the editor (#836, R-2); Delete hides it into
//!   the tray, Enter on one in the tray puts it back; Esc cancels. Screen readers hear the item
//!   the keyboard is on, and what moved, in the words the region menus use.
//! - The first time it opens, a tip says how it works (`Settings::layout_tip_seen`).

use std::borrow::Cow;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, DragMoveEvent, FocusHandle, Keystroke, MouseButton,
    MouseDownEvent, SharedString, Stateful, WeakEntity, Window, div, prelude::*, svg,
};
use rust_i18n::t;

use super::Workspace;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::key_reorder::KeyMove;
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

/// Whether `target` takes `dragged`: what a drag over it lights up for.
fn takes(target: Target, dragged: DraggedPiece) -> bool {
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

/// Something of the window that stays where it is (Up, the path bar, Settings): drawn muted,
/// neither dragged nor a stop.
fn fixed(icon: Icon, label: Option<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::s_6())
        .h(theme::h_ctl_sm())
        .px(theme::s_8())
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(
            svg()
                .path(icon.path())
                .flex_none()
                .size(theme::icon())
                .text_color(theme::text_disabled()),
        )
        .children(label.map(|label| div().min_w_0().truncate().child(label)))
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

/// What the editor's parts are drawn with: where the keyboard is, the drag, the window.
struct Paint {
    cursor: Option<Stop>,
    /// The keyboard ring shows on the cursor's stop (the editor has the keys, from the keyboard).
    ring: bool,
    reorder: Rc<Reorder<Piece>>,
    ws: WeakEntity<Workspace>,
}

impl Paint {
    /// `el` as stop `stop`: read by screen readers as focused while the keyboard is on it, with
    /// the ring when it came there by the keyboard.
    fn mark(&self, el: Stateful<Div>, stop: Stop) -> Stateful<Div> {
        let here = self.cursor == Some(stop);
        el.when(
            here,
            gpui::StatefulInteractiveElement::aria_active_descendant,
        )
        .when(here && self.ring, |d| d.shadow(theme::focus_ring()))
    }

    /// A region (or a place, or the tray): a dashed outline, lit while a piece it takes is
    /// dragged over it, which takes the drop on it (`target`). Its pieces side by side
    /// (`across`) or one above another.
    fn region(
        id: &'static str,
        label: SharedString,
        target: Target,
        across: bool,
        cx: &Context<Workspace>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .a11y(gpui::Role::Group, label)
            .flex()
            .when(across, |d| d.flex_row().flex_wrap().items_center())
            .when(!across, gpui::Styled::flex_col)
            .gap(theme::s_4())
            .p(theme::s_4())
            .rounded(theme::r_8())
            .border_1()
            .border_dashed()
            .border_color(theme::line_strong())
            .drag_over::<DraggedPiece>(move |style, dragged, _, _| {
                if takes(target, *dragged) {
                    style
                        .border_color(theme::signal_line())
                        .bg(theme::signal_wash())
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

    /// `piece`, in its region or (`from_tray`) in the tray: dragged by the pointer, a stop of the
    /// keyboard. Let go on, it is `target`.
    fn piece(
        &self,
        piece: Piece,
        from_tray: bool,
        target: Target,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let stop = match (piece, from_tray) {
            (Piece::Item(item), true) => Stop::Tray(item),
            _ => Stop::Piece(piece),
        };
        let lifted = self.reorder.is_lifted(&piece);
        // The sidebar's sections are rows; the navigation group's pieces only their icons.
        let row =
            !from_tray && matches!(piece, Piece::Item(item) if item.region() == Region::Sidebar);
        let compact = !from_tray && piece.in_nav();
        let place = if from_tray { "tray" } else { "piece" };
        let selector = format!("layout-{place}-{}", piece.key());
        let reorder = Rc::clone(&self.reorder);
        let ws = self.ws.clone();
        let body = look(piece, compact)
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .a11y(gpui::Role::Button, piece.name())
            .when(row, gpui::Styled::w_full)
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
        let body = crate::reorder::draggable(self.mark(body, stop), lifted);
        let slot = div()
            .id(SharedString::from(format!("layout-slot-{place}-{}", piece.key())))
            .relative()
            .flex()
            .flex_none()
            .when(row, gpui::Styled::w_full)
            // The Shelf, under the favorites it moves with.
            .when(!from_tray && piece == Piece::Item(Item::Shelf), |d| {
                d.pl(theme::s_16())
            })
            .child(self.reorder.item(piece, body.into_any_element()))
            .when(lifted && !from_tray, |d| d.child(insertion(!row)))
            .on_drop(cx.listener(move |this, dragged: &DraggedPiece, window, cx| {
                this.drop_layout_piece(target, *dragged, window, cx);
            }));
        match piece {
            Piece::Item(item) if !from_tray => {
                let reorder = Rc::clone(&self.reorder);
                slot.on_drag_move(move |e: &DragMoveEvent<DraggedPiece>, _, cx| {
                    over_slot(item, e, &reorder, cx);
                })
                .into_any_element()
            }
            _ => slot.into_any_element(),
        }
    }

    /// A place of the navigation group (`id`): the group, when it is there, or the empty place
    /// it can go to.
    fn nav_place(
        &self,
        id: &'static str,
        place: NavPlace,
        arrangement: &Arrangement,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let target = Target::Nav(place);
        let el = Self::region(id, t!(nav_place_name(place)).into(), target, true, cx)
            .flex_none()
            .min_w(theme::s_32() * 2.)
            .min_h(theme::h_ctl_sm() + theme::s_8() + theme::s_2());
        if arrangement.nav != place {
            return el.into_any_element();
        }
        el.child(self.piece(Piece::Nav, false, target, cx))
            .children(
                arrangement
                    .nav_items
                    .iter()
                    .map(|item| self.piece(Piece::Item(*item), false, Target::Item(*item), cx)),
            )
            .into_any_element()
    }

    /// A place of the tab strip (`id`), as [`Self::nav_place`].
    fn strip_place(
        &self,
        id: &'static str,
        place: TabStripPlace,
        here: TabStripPlace,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let target = Target::Strip(place);
        let el = Self::region(id, t!(strip_place_name(place)).into(), target, true, cx)
            .flex_none()
            .min_w(theme::scaled_px(96.))
            .min_h(theme::h_ctl_sm() + theme::s_8() + theme::s_2());
        if here == place {
            el.child(self.piece(Piece::Strip, false, target, cx))
                .into_any_element()
        } else {
            el.into_any_element()
        }
    }

    /// A region's pieces, each let go on as itself.
    fn items(&self, items: &[Item], cx: &Context<Workspace>) -> Vec<AnyElement> {
        items
            .iter()
            .map(|item| self.piece(Piece::Item(*item), false, Target::Item(*item), cx))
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
        });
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
        if !keep {
            change(cx, |s| editor.before.restore(s));
        }
        self.focus_active(window, cx);
        cx.notify();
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

    /// The editor, in place of the sidebar and the content, while it is open: the sidebar's
    /// column (the navigation group's place in its top row, the sections), the title row and
    /// the tab strip's row (with the tabs on top), the pane bar, and below them the tray, the
    /// tip and the buttons.
    pub(super) fn render_layout_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.edit.as_ref()?;
        editor.reorder.frame(cx.has_active_drag());
        let paint = Paint {
            cursor: editor.cursor,
            ring: editor.focus.is_focused(window) && window.last_input_was_keyboard(),
            reorder: Rc::clone(&editor.reorder),
            ws: cx.entity().downgrade(),
        };
        let focus = editor.focus.clone();
        let said = editor.said.clone();
        let tip = editor.tip;
        let arrangement = arrangement(cx);
        // The window's drag areas, where the window's own are.
        let side_drag = super::drag_area("layout-side-drag", cx).flex_1().h_full();
        let title_drag = super::drag_area("layout-title-drag", cx)
            .flex_1()
            .min_w(theme::s_32())
            .h_full();
        let cx: &Context<Self> = cx;
        let left = Self::layout_side(&paint, &arrangement, side_drag, cx);
        let strip_here = arrangement.strip;
        let right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(theme::s_8())
                    .h(theme::h_bar())
                    .pl(theme::s_8())
                    .children(strip_here.map(|here| {
                        paint.strip_place("layout-place-title", TabStripPlace::TitleBar, here, cx)
                    }))
                    .child(title_drag)
                    .child(crate::explorer::caption_buttons(window)),
            )
            .children(strip_here.map(|here| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(theme::h_bar())
                    .px(theme::s_8())
                    .child(paint.strip_place("layout-place-row", TabStripPlace::OwnRow, here, cx))
            }))
            .child(Self::layout_pane_bar(&paint, &arrangement, cx))
            .child(Self::layout_sheet(&paint, &arrangement, tip, cx));
        Some(
            div()
                .id("layout-editor")
                .debug_selector(|| "layout-editor".to_owned())
                .track_focus(&focus)
                .key_context("LayoutEditor")
                .a11y(gpui::Role::Group, t!("layout.edit"))
                .a11y_announce(move || said)
                .flex()
                .flex_1()
                .min_h_0()
                .child(left)
                .child(right)
                .into_any_element(),
        )
    }

    /// The sidebar's column: its top row, with the navigation group's place and the window's
    /// drag area (`drag`), and the sections, Settings fixed at the bottom.
    fn layout_side(
        paint: &Paint,
        arrangement: &Arrangement,
        drag: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_8())
            .h(theme::h_bar())
            .pl(theme::s_8())
            .child(paint.nav_place(
                "layout-place-sidebar-top",
                NavPlace::SidebarTop,
                arrangement,
                cx,
            ))
            .child(drag);
        let sections = Paint::region(
            "layout-region-sidebar",
            t!("layout.region_sidebar").into(),
            Target::Region(Region::Sidebar),
            false,
            cx,
        )
        .flex_1()
        .min_h_0()
        .mx(theme::s_8())
        .mb(theme::s_8())
        .children(paint.items(&arrangement.sections, cx))
        .child(div().flex_1())
        // Settings stays at the bottom.
        .child(fixed(Icon::Settings, Some(t!("settings.title").into())));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(theme::sidebar_full_width())
            .h_full()
            .child(top)
            .child(sections)
    }

    /// The pane bar, for every pane: the navigation group's place, Up and the path bar (which
    /// stay), the actions and, after the divider, the view tools. It wraps onto more lines
    /// rather than fold into "⋯".
    fn layout_pane_bar(paint: &Paint, arrangement: &Arrangement, cx: &Context<Self>) -> AnyElement {
        let path = div()
            .flex()
            .flex_1()
            .items_center()
            .min_w(theme::scaled_px(120.))
            .h(theme::h_ctl_sm())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(theme::wash())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .child(t!("layout.path_bar"));
        let divider = div()
            .flex_none()
            .w(theme::scaled_px(1.))
            .h(theme::h_ctl_sm())
            .bg(theme::line());
        div()
            .id("layout-pane-bar")
            .debug_selector(|| "layout-pane-bar".to_owned())
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(theme::s_8())
            .min_h(theme::h_bar())
            .px(theme::s_8())
            .py(theme::s_4())
            .child(paint.nav_place("layout-place-pane-bar", NavPlace::PaneBar, arrangement, cx))
            .child(fixed(Icon::ArrowUp, None))
            .child(path)
            .child(
                Paint::region(
                    "layout-region-actions",
                    t!("layout.region_actions").into(),
                    Target::Region(Region::PaneActions),
                    true,
                    cx,
                )
                .children(paint.items(&arrangement.actions, cx)),
            )
            .child(divider)
            .child(
                Paint::region(
                    "layout-region-tools",
                    t!("layout.region_tools").into(),
                    Target::Region(Region::PaneTools),
                    true,
                    cx,
                )
                .children(paint.items(&arrangement.tools, cx)),
            )
            .into_any_element()
    }

    /// Under the pane bar, where the tab's content is: what the editor is, the tip (`tip`), the
    /// tray of hidden items, and Cancel and Done.
    fn layout_sheet(
        paint: &Paint,
        arrangement: &Arrangement,
        tip: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let heading = div()
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .child(theme::type_dialog_title(div()).child(t!("layout.edit")))
            .child(
                div()
                    .text_size(theme::fs_13())
                    .text_color(theme::text_muted())
                    .child(t!("layout.hint")),
            );
        let tip = tip.then(|| Self::layout_tip(cx));
        let tray = Self::layout_tray(paint, arrangement, cx);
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
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(theme::s_16())
            .mr(theme::paper_gap())
            .mb(theme::paper_gap())
            .p(theme::s_24())
            .rounded(theme::r_paper())
            .bg(theme::paper())
            .child(heading)
            .children(tip)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_8())
                    .child(theme::type_panel_label(div()).child(t!("layout.tray")))
                    .child(tray),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(theme::s_8())
                    .child(paint.mark(cancel, Stop::Cancel))
                    .child(paint.mark(done, Stop::Done)),
            )
            .into_any_element()
    }

    /// The tip the first time the editor opens, until closed.
    fn layout_tip(cx: &Context<Self>) -> Stateful<Div> {
        let close = crate::components::IconButton::new(
            "layout-tip-close",
            Icon::Close,
            t!("palette.hint_close"),
        )
        .size(crate::components::IconButtonSize::Medium)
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
            .items_start()
            .gap(theme::s_12())
            .p(theme::s_12())
            .rounded(theme::r_8())
            .border_1()
            .border_color(theme::signal_line())
            .bg(theme::signal_wash())
            .text_size(theme::fs_13())
            .child(
                svg()
                    .path(Icon::Info.path())
                    .flex_none()
                    .mt(theme::s_2())
                    .size(theme::icon())
                    .text_color(theme::signal()),
            )
            .child(div().flex_1().min_w_0().child(t!("layout.tip")))
            .child(close)
    }

    /// The tray: the hidden items of every area, which drag back out of it, and where an item
    /// dragged to is hidden.
    fn layout_tray(paint: &Paint, arrangement: &Arrangement, cx: &Context<Self>) -> Stateful<Div> {
        Paint::region(
            "layout-tray",
            t!("layout.tray").into(),
            Target::Tray,
            true,
            cx,
        )
        .min_h(theme::h_ctl_sm() + theme::s_8() + theme::s_2())
        .children(
            arrangement
                .tray
                .iter()
                .map(|item| paint.piece(Piece::Item(*item), true, Target::Tray, cx)),
        )
        .when(arrangement.tray.is_empty(), |d| {
            d.child(
                div()
                    .px(theme::s_8())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(t!("layout.tray_empty")),
            )
        })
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
