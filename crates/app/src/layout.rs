//! The user's arrangement of the window's regions (#521, #614, #646, #648, #707): which buttons
//! of the navigation group and the pane bar show, in what order the pane bar's buttons and the
//! sidebar's sections come, and where the navigation group goes.
//!
//! Each region has items with stable keys ([`Item::key`]). The order and what is hidden are kept
//! apart in the settings (`sidebar_order`, `pane_bar_order`, `pane_bar_hidden`, `nav_hidden`, and
//! the sidebar's `hidden_sections`, which 0.11 reads too): a button added in a later version shows
//! where it belongs, and one the user took off doesn't come back. The orders follow the rules of
//! the context menu's (`menu_order.rs`): keys this version doesn't know are skipped, an item a
//! stored order doesn't name keeps its built-in place after the item before it there, and an
//! empty list is the built-in order, drawn just as before.
//!
//! The pane bar has two segments that are ordered apart (R-3): its actions (the folder's and the
//! selection's, which take turns) and its view tools. Up, the path bar, View options and "⋯" stay
//! where they are; the pane bar folds into "⋯" by its own fixed ranks, whatever the order
//! (`explorer/fold.rs`). Both panes of a split tab share one arrangement. The Shelf moves with the
//! favorites (R-7). Back and Forward move together between the sidebar's top row and the panes'
//! bars (`Settings::nav_place`); Refresh and the pen go with them unless put apart, each on its
//! own (`Settings::nav_item_places`, [`set_nav_item_place`]).
//!
//! The editing itself is here as plain functions on [`Settings`], so the keyboard (Shift+Alt with
//! the arrows, #836), the right-click menus and the layout editor (`workspace/edit_layout.rs`)
//! share it: move one item among the items drawn now ([`move_among`], or to a place with
//! [`move_to`]), hide or show one ([`set_hidden`]), reset a whole area ([`reset`]) and put it back
//! ([`Saved::restore`]), or the whole arrangement ([`Snapshot`]).

use std::borrow::Cow;
use std::cell::RefCell;

use rust_i18n::t;

use crate::key_reorder::KeyMove;
use crate::settings::{NavPlace, Settings, SidebarSection, TabStripPlace};

pub(crate) mod marks;

gpui::actions!(
    workspace,
    [
        /// The pen in the navigation group, "Edit layout…" in the regions' menus and the command
        /// palette: the layout editor (`workspace/edit_layout.rs`).
        EditLayout
    ]
);

/// A part of the window the user arranges, as its right-click menu, "Reset" and "Show hidden
/// items" treat it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Area {
    /// Back, Forward, Refresh and Edit layout, wherever they are.
    Nav,
    /// Each pane's bar (both segments).
    PaneBar,
    /// The sidebar's sections.
    Sidebar,
}

/// A run of items ordered among themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Region {
    /// The navigation group: its order is fixed.
    Nav,
    /// The pane bar's actions, after the path bar.
    PaneActions,
    /// The pane bar's view tools, after the divider.
    PaneTools,
    /// The sidebar's sections, above Settings.
    Sidebar,
}

/// Something the user arranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Item {
    Back,
    Forward,
    Refresh,
    /// The pen that opens the layout editor.
    EditLayout,
    Paste,
    NewFolder,
    /// Copy to and Move to the other side, in split view (one item, as their divider ends them).
    Peer,
    Open,
    Cut,
    Copy,
    Rename,
    Delete,
    Sort,
    /// The view switcher (Details, Icons, Columns); hidden, View options stands in for it.
    View,
    /// Synchronized browsing, in split view.
    Sync,
    /// Compare folders, in split view.
    Compare,
    Preview,
    Split,
    Home,
    /// The favorites, with the Shelf under them.
    Favorites,
    /// Hidden apart from the favorites, but it moves with them (R-7).
    Shelf,
    ThisPc,
    Network,
    /// The vertical tabs (with the tabs on top, the sidebar has none).
    Tabs,
}

impl Region {
    /// Its items in their built-in order.
    pub(crate) const fn items(self) -> &'static [Item] {
        match self {
            Self::Nav => &[Item::Back, Item::Forward, Item::Refresh, Item::EditLayout],
            Self::PaneActions => &[
                Item::Paste,
                Item::NewFolder,
                Item::Peer,
                Item::Open,
                Item::Cut,
                Item::Copy,
                Item::Rename,
                Item::Delete,
            ],
            Self::PaneTools => &[
                Item::Sort,
                Item::View,
                Item::Sync,
                Item::Compare,
                Item::Preview,
                Item::Split,
            ],
            Self::Sidebar => &[
                Item::Home,
                Item::Favorites,
                Item::ThisPc,
                Item::Network,
                Item::Tabs,
            ],
        }
    }

    /// Whether its items sit side by side (moved left and right) rather than one above another.
    pub(crate) const fn across(self) -> bool {
        !matches!(self, Self::Sidebar)
    }
}

impl Area {
    /// Its regions.
    const fn regions(self) -> &'static [Region] {
        match self {
            Self::Nav => &[Region::Nav],
            Self::PaneBar => &[Region::PaneActions, Region::PaneTools],
            Self::Sidebar => &[Region::Sidebar],
        }
    }

    /// The items that can be hidden in it, in their built-in order (the Shelf after the
    /// favorites).
    fn hideable(self) -> impl Iterator<Item = Item> {
        let with_favorites = (self == Self::Sidebar).then_some(Item::Shelf);
        self.regions()
            .iter()
            .flat_map(|r| r.items().iter().copied())
            .flat_map(move |item| {
                let after = (item == Item::Favorites)
                    .then_some(with_favorites)
                    .flatten();
                std::iter::once(item).chain(after)
            })
            .filter(|item| item.hideable())
    }

    /// "Reset …" in its menu.
    pub(crate) fn reset_label(self) -> Cow<'static, str> {
        match self {
            Self::Nav => t!("layout.reset_nav"),
            Self::PaneBar => t!("layout.reset_pane_bar"),
            Self::Sidebar => t!("layout.reset_sidebar"),
        }
    }

    /// What the notice says once it was reset.
    pub(crate) fn reset_done(self) -> Cow<'static, str> {
        match self {
            Self::Nav => t!("layout.nav_reset"),
            Self::PaneBar => t!("layout.pane_bar_reset"),
            Self::Sidebar => t!("layout.sidebar_reset"),
        }
    }
}

impl Item {
    /// Every item.
    pub(crate) const ALL: [Self; 24] = [
        Self::Back,
        Self::Forward,
        Self::Refresh,
        Self::EditLayout,
        Self::Paste,
        Self::NewFolder,
        Self::Peer,
        Self::Open,
        Self::Cut,
        Self::Copy,
        Self::Rename,
        Self::Delete,
        Self::Sort,
        Self::View,
        Self::Sync,
        Self::Compare,
        Self::Preview,
        Self::Split,
        Self::Home,
        Self::Favorites,
        Self::Shelf,
        Self::ThisPc,
        Self::Network,
        Self::Tabs,
    ];

    /// Its stable key in the settings.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Refresh => "refresh",
            Self::EditLayout => "edit_layout",
            Self::Paste => "paste",
            Self::NewFolder => "new_folder",
            Self::Peer => "peer",
            Self::Open => "open",
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::Rename => "rename",
            Self::Delete => "delete",
            Self::Sort => "sort",
            Self::View => "view",
            Self::Sync => "sync",
            Self::Compare => "compare",
            Self::Preview => "preview",
            Self::Split => "split",
            Self::Home => "home",
            Self::Favorites => "favorites",
            Self::Shelf => "shelf",
            Self::ThisPc => "this_pc",
            Self::Network => "network",
            Self::Tabs => "tabs",
        }
    }

    /// The region it is in.
    pub(crate) const fn region(self) -> Region {
        match self {
            Self::Back | Self::Forward | Self::Refresh | Self::EditLayout => Region::Nav,
            Self::Paste
            | Self::NewFolder
            | Self::Peer
            | Self::Open
            | Self::Cut
            | Self::Copy
            | Self::Rename
            | Self::Delete => Region::PaneActions,
            Self::Sort | Self::View | Self::Sync | Self::Compare | Self::Preview | Self::Split => {
                Region::PaneTools
            }
            Self::Home
            | Self::Favorites
            | Self::Shelf
            | Self::ThisPc
            | Self::Network
            | Self::Tabs => Region::Sidebar,
        }
    }

    /// Whether it can be taken off. Back and Forward stay, as their right click is the only way
    /// to the history; so do the tabs, which are what is open (moving them on top is the tab
    /// strip's own button).
    pub(crate) const fn hideable(self) -> bool {
        !matches!(self, Self::Back | Self::Forward | Self::Tabs)
    }

    /// Whether it moves among the others of its region: the navigation group moves only as a
    /// whole, and the Shelf with the favorites.
    pub(crate) const fn orderable(self) -> bool {
        !matches!(self.region(), Region::Nav) && !matches!(self, Self::Shelf)
    }

    /// Its name in menus and in what screen readers are told.
    pub(crate) fn name(self) -> Cow<'static, str> {
        match self {
            Self::Back => t!("layout.back"),
            Self::Forward => t!("layout.forward"),
            Self::Refresh => t!("layout.refresh"),
            Self::EditLayout => t!("layout.edit"),
            Self::Paste => t!("ctx.paste"),
            Self::NewFolder => t!("ctx.new_folder"),
            Self::Peer => t!("layout.peer"),
            Self::Open => t!("sel.open"),
            Self::Cut => t!("sel.cut"),
            Self::Copy => t!("sel.copy"),
            Self::Rename => t!("sel.rename"),
            Self::Delete => t!("sel.delete"),
            Self::Sort => t!("view.sort"),
            Self::View => t!("layout.view"),
            Self::Sync => t!("compare.sync_tip"),
            Self::Compare => t!("compare.compare_tip"),
            Self::Preview => t!("layout.preview"),
            Self::Split => t!("layout.split"),
            Self::Home => t!("home.title"),
            Self::Favorites => t!("sidebar.favorites"),
            Self::Shelf => t!("shelf.title"),
            Self::ThisPc => t!("sidebar.this_pc"),
            Self::Network => t!("sidebar.network"),
            Self::Tabs => t!("sidebar.tabs"),
        }
    }

    /// The sidebar section it is, for the sections hidden in `hidden_sections`.
    pub(crate) const fn section(self) -> Option<SidebarSection> {
        Some(match self {
            Self::Home => SidebarSection::Home,
            Self::Favorites => SidebarSection::Favorites,
            Self::Shelf => SidebarSection::Shelf,
            Self::ThisPc => SidebarSection::ThisPc,
            Self::Network => SidebarSection::Network,
            _ => return None,
        })
    }

    /// The item of a sidebar section.
    pub(crate) const fn of_section(section: SidebarSection) -> Self {
        match section {
            SidebarSection::Home => Self::Home,
            SidebarSection::Favorites => Self::Favorites,
            SidebarSection::Shelf => Self::Shelf,
            SidebarSection::ThisPc => Self::ThisPc,
            SidebarSection::Network => Self::Network,
        }
    }

    /// The item a pane bar button is (its toolbar id, `explorer/toolbar.rs`); `None` for the ones
    /// that stay where they are (Up, "⋯").
    pub(crate) fn of_button(id: &str) -> Option<Self> {
        Some(match id {
            "back" => Self::Back,
            "forward" => Self::Forward,
            "refresh" => Self::Refresh,
            "edit-layout" => Self::EditLayout,
            "paste" => Self::Paste,
            "new-folder" => Self::NewFolder,
            "sel-copy-peer" | "sel-move-peer" => Self::Peer,
            "sel-open" => Self::Open,
            "sel-cut" => Self::Cut,
            "sel-copy" => Self::Copy,
            "sel-rename" => Self::Rename,
            "sel-delete" => Self::Delete,
            "sort-options" => Self::Sort,
            // View options is part of the switcher, and stands in for it when it is hidden.
            "view-details" | "view-icons" | "view-columns" | "view-options" => Self::View,
            "toggle-sync" => Self::Sync,
            "toggle-compare" => Self::Compare,
            "toggle-preview" => Self::Preview,
            "toggle-split" => Self::Split,
            _ => return None,
        })
    }
}

/// The stored order of `region`.
fn stored(region: Region, s: &Settings) -> &[String] {
    match region {
        Region::Nav => &[],
        Region::PaneActions | Region::PaneTools => &s.pane_bar_order,
        Region::Sidebar => &s.sidebar_order,
    }
}

/// `stored` as a whole order of `builtin`: its known keys in its order (each once), then each item
/// it doesn't name right after the one before it in the built-in order.
fn resolve(builtin: &[Item], stored: &[String]) -> Vec<Item> {
    let mut order: Vec<Item> = Vec::with_capacity(builtin.len());
    for key in stored {
        if let Some(item) = builtin.iter().copied().find(|i| i.key() == key.as_str())
            && !order.contains(&item)
        {
            order.push(item);
        }
    }
    for (ix, item) in builtin.iter().enumerate() {
        if order.contains(item) {
            continue;
        }
        let after = builtin[..ix]
            .iter()
            .rev()
            .find_map(|prev| order.iter().position(|k| k == prev));
        order.insert(after.map_or(0, |at| at + 1), *item);
    }
    order
}

thread_local! {
    /// The stored orders last asked about, with their items: worked out again only when the
    /// stored order changed, so drawing costs a comparison.
    static ORDERS: RefCell<Vec<KnownOrder>> = const { RefCell::new(Vec::new()) };
}

/// A region, its stored order and the items it works out to.
type KnownOrder = (Region, Vec<String>, Vec<Item>);

/// The items of `region` in the order arranged.
pub(crate) fn order(region: Region, s: &Settings) -> Vec<Item> {
    let stored = stored(region, s);
    if stored.is_empty() {
        return region.items().to_vec();
    }
    ORDERS.with_borrow_mut(|cache| {
        if let Some((_, _, items)) = cache
            .iter()
            .find(|(r, seen, _)| *r == region && seen.as_slice() == stored)
        {
            return items.clone();
        }
        let items = resolve(region.items(), stored);
        cache.retain(|(r, ..)| *r != region);
        cache.push((region, stored.to_vec(), items.clone()));
        items
    })
}

/// Saves `order` as the order of `region`, nothing while it is the built-in one.
fn store(s: &mut Settings, region: Region, order: &[Item]) {
    let keys =
        |items: &[Item]| -> Vec<String> { items.iter().map(|i| i.key().to_owned()).collect() };
    match region {
        Region::Nav => {}
        Region::Sidebar => {
            s.sidebar_order = if order == region.items() {
                Vec::new()
            } else {
                keys(order)
            };
        }
        Region::PaneActions | Region::PaneTools => {
            let (actions, tools) = if region == Region::PaneActions {
                (order.to_vec(), self::order(Region::PaneTools, s))
            } else {
                (self::order(Region::PaneActions, s), order.to_vec())
            };
            let builtin =
                actions == Region::PaneActions.items() && tools == Region::PaneTools.items();
            s.pane_bar_order = if builtin {
                Vec::new()
            } else {
                keys(&actions).into_iter().chain(keys(&tools)).collect()
            };
        }
    }
}

/// Whether `item` was taken off.
pub(crate) fn is_hidden(item: Item, s: &Settings) -> bool {
    match item.region() {
        Region::Nav => s.nav_hidden.iter().any(|k| k == item.key()),
        Region::PaneActions | Region::PaneTools => {
            s.pane_bar_hidden.iter().any(|k| k == item.key())
        }
        Region::Sidebar => item.section().is_some_and(|section| s.is_hidden(section)),
    }
}

/// A place's name in `Settings::nav_item_places`.
const fn place_key(place: NavPlace) -> &'static str {
    match place {
        NavPlace::SidebarTop => "sidebar_top",
        NavPlace::PaneBar => "pane_bar",
    }
}

/// Where `item` of the navigation group is drawn: Back and Forward where the group is
/// (`Settings::nav_place`), Refresh and the pen where they were put apart, or with them.
pub(crate) fn nav_item_place(item: Item, s: &Settings) -> NavPlace {
    if matches!(item, Item::Back | Item::Forward) {
        return s.nav_place;
    }
    s.nav_item_places
        .iter()
        .filter_map(|entry| entry.split_once('='))
        .find(|(key, _)| *key == item.key())
        .and_then(|(_, place)| {
            [NavPlace::SidebarTop, NavPlace::PaneBar]
                .into_iter()
                .find(|p| place_key(*p) == place)
        })
        .unwrap_or(s.nav_place)
}

/// Puts `item` of the navigation group at `place`: Back or Forward take the pair there, and
/// with it Refresh and the pen that weren't put apart; Refresh or the pen go alone (with the
/// pair again where it is). Returns whether anything moved.
pub(crate) fn set_nav_item_place(s: &mut Settings, item: Item, place: NavPlace) -> bool {
    if nav_item_place(item, s) == place {
        return false;
    }
    if matches!(item, Item::Back | Item::Forward) {
        // What was put apart stays where it is, and an entry the move made the same as the
        // pair's place goes: it is with the pair again. The rest follows the pair.
        let apart: Vec<(Item, NavPlace)> = [Item::Refresh, Item::EditLayout]
            .into_iter()
            .filter(|i| nav_item_place(*i, s) != s.nav_place)
            .map(|i| (i, nav_item_place(i, s)))
            .collect();
        s.nav_place = place;
        s.nav_item_places.clear();
        for (i, at) in apart {
            if at != place {
                s.nav_item_places
                    .push(format!("{}={}", i.key(), place_key(at)));
            }
        }
        return true;
    }
    let prefix = format!("{}=", item.key());
    s.nav_item_places
        .retain(|entry| !entry.starts_with(&prefix));
    if place != s.nav_place {
        s.nav_item_places
            .push(format!("{prefix}{}", place_key(place)));
    }
    true
}

/// The navigation group's buttons drawn at `place`, in their order (Back, Forward, Refresh, the
/// pen), hidden ones left out.
pub(crate) fn nav_at(place: NavPlace, s: &Settings) -> Vec<Item> {
    Region::Nav
        .items()
        .iter()
        .copied()
        .filter(|item| nav_item_place(*item, s) == place && !is_hidden(*item, s))
        .collect()
}

/// Takes `item` off (`true`) or puts it back. Items that can't be hidden stay.
pub(crate) fn set_hidden(s: &mut Settings, item: Item, hidden: bool) {
    if hidden && !item.hideable() {
        return;
    }
    let list = match item.region() {
        Region::Nav => &mut s.nav_hidden,
        Region::PaneActions | Region::PaneTools => &mut s.pane_bar_hidden,
        Region::Sidebar => {
            if let Some(section) = item.section() {
                s.set_hidden(section, hidden);
            }
            return;
        }
    };
    let at = list.iter().position(|k| k == item.key());
    match (hidden, at) {
        (true, None) => list.push(item.key().to_owned()),
        (false, Some(ix)) => {
            list.remove(ix);
        }
        _ => {}
    }
}

/// Moves `item` one place (or to an end, `to`) among `shown`, the items of its region drawn now
/// in their order: it lands just before or after the one it passes, wherever the items not
/// drawn now (the selection's buttons with nothing selected, a hidden one) are. Returns its new
/// place among `shown` and how many there are, for what screen readers are told; `None` when it
/// stays (already first or last, or not among them).
pub(crate) fn move_among(
    s: &mut Settings,
    item: Item,
    shown: &[Item],
    to: KeyMove,
) -> Option<(usize, usize)> {
    let at = shown.iter().position(|i| *i == item)?;
    let place = crate::key_reorder::target(at, shown.len(), to)?;
    move_to(s, item, shown, place)
}

/// Moves `item` to `place` among `shown`, as [`move_among`] does one step: the layout editor's
/// drag, which may pass several items at once. `None` when it stays.
pub(crate) fn move_to(
    s: &mut Settings,
    item: Item,
    shown: &[Item],
    place: usize,
) -> Option<(usize, usize)> {
    if !item.orderable() {
        return None;
    }
    let at = shown.iter().position(|i| *i == item)?;
    if place == at || place >= shown.len() {
        return None;
    }
    let passed = shown[place];
    let region = item.region();
    let mut order = order(region, s);
    order.retain(|i| *i != item);
    let beside = order.iter().position(|i| *i == passed)?;
    order.insert(if place > at { beside + 1 } else { beside }, item);
    store(s, region, &order);
    Some((place, shown.len()))
}

/// What screen readers are told once `item` moved to `place` of `count`: "Network, 3 of 5".
pub(crate) fn moved_text(item: Item, place: usize, count: usize) -> String {
    t!(
        "layout.moved",
        name = item.name(),
        position = crate::key_reorder::position_text(place, count)
    )
    .into_owned()
}

/// What screen readers are told once `item` was taken off or put back.
pub(crate) fn hidden_text(item: Item, hidden: bool) -> String {
    if hidden {
        t!("layout.hidden_done", name = item.name())
    } else {
        t!("layout.shown_done", name = item.name())
    }
    .into_owned()
}

/// The items of `area` taken off, in their order (the Shelf after the favorites).
pub(crate) fn hidden_items(area: Area, s: &Settings) -> Vec<Item> {
    area.hideable().filter(|item| is_hidden(*item, s)).collect()
}

/// Whether `area` is arranged as built in: nothing moved, nothing hidden.
pub(crate) fn is_builtin(area: Area, s: &Settings) -> bool {
    match area {
        Area::Nav => s.nav_hidden.is_empty() && s.nav_item_places.is_empty(),
        Area::PaneBar => s.pane_bar_order.is_empty() && s.pane_bar_hidden.is_empty(),
        Area::Sidebar => s.sidebar_order.is_empty() && s.hidden_sections.is_empty(),
    }
}

/// An area's arrangement as it was before a reset, for Undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    area: Area,
    /// The order; for the navigation group, where Refresh and the pen were put apart.
    order: Vec<String>,
    hidden: Vec<String>,
    sections: Vec<SidebarSection>,
}

impl Saved {
    /// Puts the area back as it was.
    pub(crate) fn restore(&self, s: &mut Settings) {
        match self.area {
            Area::Nav => {
                s.nav_hidden.clone_from(&self.hidden);
                s.nav_item_places.clone_from(&self.order);
            }
            Area::PaneBar => {
                s.pane_bar_order.clone_from(&self.order);
                s.pane_bar_hidden.clone_from(&self.hidden);
            }
            Area::Sidebar => {
                s.sidebar_order.clone_from(&self.order);
                s.hidden_sections.clone_from(&self.sections);
            }
        }
    }
}

/// Arranges `area` as built in again: every item back, in its built-in order. Where the
/// navigation group goes stays. Returns what it was, for Undo.
pub(crate) fn reset(s: &mut Settings, area: Area) -> Saved {
    let saved = save(s, area);
    // An empty arrangement of the area, put in its place, is the built-in one.
    Saved {
        area,
        order: Vec::new(),
        hidden: Vec::new(),
        sections: Vec::new(),
    }
    .restore(s);
    saved
}

/// `area`'s arrangement as it is now, to put back later.
fn save(s: &Settings, area: Area) -> Saved {
    Saved {
        area,
        order: match area {
            Area::Nav => s.nav_item_places.clone(),
            Area::PaneBar => s.pane_bar_order.clone(),
            Area::Sidebar => s.sidebar_order.clone(),
        },
        hidden: match area {
            Area::Nav => s.nav_hidden.clone(),
            Area::PaneBar => s.pane_bar_hidden.clone(),
            Area::Sidebar => Vec::new(),
        },
        sections: if area == Area::Sidebar {
            s.hidden_sections.clone()
        } else {
            Vec::new()
        },
    }
}

/// The whole arrangement (every area, and where the navigation group and the tab strip go), as
/// the layout editor found it when it opened: Cancel and Esc put it back in one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    areas: [Saved; 3],
    nav: NavPlace,
    strip: TabStripPlace,
}

impl Snapshot {
    /// The arrangement in `s`.
    pub(crate) fn of(s: &Settings) -> Self {
        Self {
            areas: [Area::Nav, Area::PaneBar, Area::Sidebar].map(|area| save(s, area)),
            nav: s.nav_place,
            strip: s.tab_strip_place,
        }
    }

    /// Puts the arrangement back as it was.
    pub(crate) fn restore(&self, s: &mut Settings) {
        for saved in &self.areas {
            saved.restore(s);
        }
        s.nav_place = self.nav;
        s.tab_strip_place = self.strip;
    }
}

/// Arranges the whole window as built in: every area, and where the navigation group and the
/// tab strip go ("Reset layout" in Settings and the layout editor's dock). Returns what it was,
/// for Undo.
pub(crate) fn reset_all(s: &mut Settings) -> Snapshot {
    let before = Snapshot::of(s);
    Snapshot::of(&Settings::default()).restore(s);
    before
}

/// Whether the whole window is arranged as built in.
pub(crate) fn is_all_builtin(s: &Settings) -> bool {
    Snapshot::of(s) == Snapshot::of(&Settings::default())
}

/// The pane bar's arrangement as a pane draws it, worked out when the settings change
/// (`Explorer::on_settings_changed`), not on every frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    /// The actions in their order.
    pub(crate) actions: Vec<Item>,
    /// The view tools in their order.
    pub(crate) tools: Vec<Item>,
    /// The pane bar's and the navigation group's items taken off.
    hidden: Vec<Item>,
    /// The navigation group's buttons drawn at the start of each pane's bar ([`nav_at`]).
    pub(crate) nav: Vec<Item>,
}

impl Bar {
    /// The arrangement in `s`.
    pub(crate) fn of(s: &Settings) -> Self {
        Self {
            actions: order(Region::PaneActions, s),
            tools: order(Region::PaneTools, s),
            hidden: Item::ALL
                .into_iter()
                .filter(|item| !matches!(item.region(), Region::Sidebar) && is_hidden(*item, s))
                .collect(),
            nav: nav_at(NavPlace::PaneBar, s),
        }
    }

    /// Whether `item` is drawn (when it has a reason to be).
    pub(crate) fn shows(&self, item: Item) -> bool {
        !self.hidden.contains(&item)
    }

    /// Some of the navigation group is drawn at the start of each pane's bar.
    pub(crate) fn nav_in_pane(&self) -> bool {
        !self.nav.is_empty()
    }

    /// `item` of the navigation group is drawn at the start of each pane's bar.
    pub(crate) fn nav_has(&self, item: Item) -> bool {
        self.nav.contains(&item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(items: &[Item]) -> Vec<&'static str> {
        items.iter().map(|i| i.key()).collect()
    }

    /// Every key names one item, and the buttons' ids name the item drawn there.
    #[test]
    fn keys_are_stable_and_unique() {
        for item in Item::ALL {
            assert_eq!(
                Item::ALL.iter().filter(|i| i.key() == item.key()).count(),
                1,
                "{item:?}"
            );
            if item.orderable() {
                assert!(item.region().items().contains(&item), "{item:?}");
            }
        }
        assert_eq!(Item::of_button("sel-move-peer"), Some(Item::Peer));
        assert_eq!(Item::of_button("view-options"), Some(Item::View));
        assert_eq!(Item::of_button("up"), None);
        assert_eq!(Item::of_button("row-more"), None);
    }

    /// An empty order is the built-in one; a stored one keeps its known keys in its order, skips
    /// the others, and an item it doesn't name keeps its place after the one before it.
    #[test]
    fn a_stored_order_resolves_like_the_context_menus() {
        let s = Settings::default();
        assert_eq!(order(Region::Sidebar, &s), Region::Sidebar.items());
        let s = Settings {
            sidebar_order: vec![
                "tabs".to_owned(),
                "someday".to_owned(),
                "network".to_owned(),
                "tabs".to_owned(),
            ],
            ..Settings::default()
        };
        // Home, Favorites and This PC weren't named: Home goes first (nothing before it), the
        // others after the one before them in the built-in order.
        assert_eq!(
            keys(&order(Region::Sidebar, &s)),
            ["home", "favorites", "this_pc", "tabs", "network"]
        );
        // The pane bar's two segments are one stored list, each ordered by its own keys.
        let s = Settings {
            pane_bar_order: vec![
                "split".to_owned(),
                "preview".to_owned(),
                "delete".to_owned(),
                "paste".to_owned(),
            ],
            ..Settings::default()
        };
        assert_eq!(
            keys(&order(Region::PaneActions, &s)),
            [
                "delete",
                "paste",
                "new_folder",
                "peer",
                "open",
                "cut",
                "copy",
                "rename"
            ]
        );
        assert_eq!(
            keys(&order(Region::PaneTools, &s)),
            ["sort", "view", "sync", "compare", "split", "preview"]
        );
    }

    /// Shift+Alt with an arrow moves an item past the next one drawn, skipping the ones not drawn
    /// now, and says where it went; the built-in order stores nothing.
    #[test]
    fn an_item_moves_among_the_ones_drawn() {
        let mut s = Settings::default();
        // A file selected: Open, Cut, Copy, Rename, Delete (paste and new folder aren't drawn).
        let shown = [
            Item::Open,
            Item::Cut,
            Item::Copy,
            Item::Rename,
            Item::Delete,
        ];
        assert_eq!(
            move_among(&mut s, Item::Delete, &shown, KeyMove::Earlier),
            Some((3, 5))
        );
        assert_eq!(
            keys(&order(Region::PaneActions, &s)),
            [
                "paste",
                "new_folder",
                "peer",
                "open",
                "cut",
                "copy",
                "delete",
                "rename"
            ]
        );
        let shown = [
            Item::Open,
            Item::Cut,
            Item::Copy,
            Item::Delete,
            Item::Rename,
        ];
        assert_eq!(
            move_among(&mut s, Item::Delete, &shown, KeyMove::First),
            Some((0, 5))
        );
        assert_eq!(
            keys(&order(Region::PaneActions, &s)),
            [
                "paste",
                "new_folder",
                "peer",
                "delete",
                "open",
                "cut",
                "copy",
                "rename"
            ]
        );
        // Already first: it stays.
        let shown = [
            Item::Delete,
            Item::Open,
            Item::Cut,
            Item::Copy,
            Item::Rename,
        ];
        assert_eq!(
            move_among(&mut s, Item::Delete, &shown, KeyMove::Earlier),
            None
        );
        // Back where it was built: nothing stored.
        assert_eq!(
            move_among(&mut s, Item::Delete, &shown, KeyMove::Last),
            Some((4, 5))
        );
        assert!(s.pane_bar_order.is_empty(), "{:?}", s.pane_bar_order);
        // The navigation group and the Shelf don't move on their own.
        assert_eq!(
            move_among(
                &mut s,
                Item::Refresh,
                &[Item::Back, Item::Refresh],
                KeyMove::Earlier
            ),
            None
        );
        // What screen readers are told.
        assert_eq!(
            moved_text(Item::Network, 2, 5),
            t!(
                "layout.moved",
                name = t!("sidebar.network"),
                position = t!("a11y.position", position = "3", count = "5")
            )
        );
    }

    /// A drag passes several items at once: the item lands before or after the one it was let go
    /// on, as steps one at a time would leave it; onto itself or past the end it stays.
    #[test]
    fn an_item_moves_to_a_place_among_the_ones_drawn() {
        let mut s = Settings::default();
        let shown = Region::PaneActions.items();
        assert_eq!(move_to(&mut s, Item::Delete, shown, 3), Some((3, 8)));
        assert_eq!(
            keys(&order(Region::PaneActions, &s)),
            [
                "paste",
                "new_folder",
                "peer",
                "delete",
                "open",
                "cut",
                "copy",
                "rename"
            ]
        );
        let shown = order(Region::PaneActions, &s);
        assert_eq!(move_to(&mut s, Item::Paste, &shown, 5), Some((5, 8)));
        assert_eq!(
            keys(&order(Region::PaneActions, &s))[..6],
            ["new_folder", "peer", "delete", "open", "cut", "paste"]
        );
        let shown = order(Region::PaneActions, &s);
        assert_eq!(move_to(&mut s, Item::Paste, &shown, 5), None);
        assert_eq!(move_to(&mut s, Item::Paste, &shown, 8), None);
        assert_eq!(move_to(&mut s, Item::Refresh, &[Item::Refresh], 0), None);
    }

    /// A snapshot puts back every area and both places in one step, whatever changed since.
    #[test]
    fn a_snapshot_puts_the_whole_arrangement_back() {
        let mut s = Settings {
            pane_bar_order: vec!["delete".to_owned()],
            nav_hidden: vec!["refresh".to_owned()],
            ..Settings::default()
        };
        let before = s.clone();
        let snapshot = Snapshot::of(&s);
        set_hidden(&mut s, Item::Cut, true);
        set_hidden(&mut s, Item::Network, true);
        set_hidden(&mut s, Item::Refresh, false);
        move_among(&mut s, Item::Tabs, Region::Sidebar.items(), KeyMove::First);
        s.nav_place = NavPlace::PaneBar;
        s.tab_strip_place = TabStripPlace::TitleBar;
        assert_ne!(s, before);
        snapshot.restore(&mut s);
        assert_eq!(s, before);
    }

    /// The tools segment keeps its order when an action moves, and the other way round.
    #[test]
    fn the_segments_are_ordered_apart() {
        let mut s = Settings::default();
        let tools = Region::PaneTools.items();
        move_among(&mut s, Item::Split, tools, KeyMove::First);
        let actions = [Item::Paste, Item::NewFolder];
        move_among(&mut s, Item::NewFolder, &actions, KeyMove::Earlier);
        assert_eq!(
            keys(&order(Region::PaneTools, &s)),
            ["split", "sort", "view", "sync", "compare", "preview"]
        );
        assert_eq!(
            keys(&order(Region::PaneActions, &s))[..2],
            ["new_folder", "paste"]
        );
    }

    /// Hiding keeps the sidebar's sections in `hidden_sections` (0.11 reads it), the rest in
    /// their own lists; Back, Forward and the tabs stay.
    #[test]
    fn hidden_items_come_back_from_their_area() {
        let mut s = Settings::default();
        set_hidden(&mut s, Item::Cut, true);
        set_hidden(&mut s, Item::Cut, true);
        set_hidden(&mut s, Item::Network, true);
        set_hidden(&mut s, Item::Shelf, true);
        set_hidden(&mut s, Item::Refresh, true);
        set_hidden(&mut s, Item::Back, true);
        set_hidden(&mut s, Item::Tabs, true);
        assert_eq!(s.pane_bar_hidden, ["cut"]);
        assert_eq!(s.nav_hidden, ["refresh"]);
        assert_eq!(
            s.hidden_sections,
            [SidebarSection::Network, SidebarSection::Shelf]
        );
        assert_eq!(hidden_items(Area::PaneBar, &s), [Item::Cut]);
        assert_eq!(hidden_items(Area::Nav, &s), [Item::Refresh]);
        assert_eq!(
            hidden_items(Area::Sidebar, &s),
            [Item::Shelf, Item::Network]
        );
        let bar = Bar::of(&s);
        assert!(!bar.shows(Item::Cut) && !bar.shows(Item::Refresh));
        assert!(bar.shows(Item::Copy) && bar.shows(Item::Back));
        set_hidden(&mut s, Item::Cut, false);
        set_hidden(&mut s, Item::Network, false);
        assert!(s.pane_bar_hidden.is_empty());
        assert_eq!(s.hidden_sections, [SidebarSection::Shelf]);
    }

    /// Refresh and the pen go with Back and Forward until put apart; put apart, each stays where
    /// it was put when the pair moves, and one put back with the pair follows it again. A reset
    /// of the group puts them with the pair; old files without the list read as before.
    #[test]
    fn refresh_and_the_pen_go_apart_from_the_pair() {
        let mut s = Settings::default();
        assert_eq!(
            nav_at(NavPlace::SidebarTop, &s),
            [Item::Back, Item::Forward, Item::Refresh, Item::EditLayout]
        );
        assert!(set_nav_item_place(&mut s, Item::Refresh, NavPlace::PaneBar));
        assert_eq!(s.nav_item_places, ["refresh=pane_bar"]);
        assert_eq!(nav_at(NavPlace::PaneBar, &s), [Item::Refresh]);
        assert!(!set_nav_item_place(
            &mut s,
            Item::Refresh,
            NavPlace::PaneBar
        ));
        // The pair moves: the pen (with it) follows, Refresh (put apart) stays, now with it.
        assert!(set_nav_item_place(&mut s, Item::Back, NavPlace::PaneBar));
        assert_eq!(
            nav_at(NavPlace::PaneBar, &s),
            [Item::Back, Item::Forward, Item::Refresh, Item::EditLayout]
        );
        assert!(s.nav_item_places.is_empty());
        // The pen put apart in the sidebar; hidden, it is drawn nowhere.
        set_nav_item_place(&mut s, Item::EditLayout, NavPlace::SidebarTop);
        assert_eq!(nav_at(NavPlace::SidebarTop, &s), [Item::EditLayout]);
        assert!(Bar::of(&s).nav_in_pane() && !Bar::of(&s).nav_has(Item::EditLayout));
        set_hidden(&mut s, Item::EditLayout, true);
        assert!(nav_at(NavPlace::SidebarTop, &s).is_empty());
        assert!(!is_builtin(Area::Nav, &s));
        let saved = reset(&mut s, Area::Nav);
        assert!(s.nav_item_places.is_empty() && s.nav_hidden.is_empty());
        assert_eq!(s.nav_place, NavPlace::PaneBar, "where the pair goes stays");
        saved.restore(&mut s);
        assert_eq!(s.nav_item_places, ["edit_layout=sidebar_top"]);
        // Unknown keys and places are skipped.
        s.nav_item_places = vec![
            "refresh=title_bar".to_owned(),
            "someday=pane_bar".to_owned(),
        ];
        assert_eq!(nav_item_place(Item::Refresh, &s), NavPlace::PaneBar);
    }

    /// "Reset layout" puts every area and both places back as built; what it returns puts the
    /// arrangement back as it was.
    #[test]
    fn a_whole_reset_is_undone_whole() {
        let mut s = Settings {
            pane_bar_hidden: vec!["cut".to_owned()],
            hidden_sections: vec![SidebarSection::Network],
            nav_hidden: vec!["edit_layout".to_owned()],
            nav_place: NavPlace::PaneBar,
            tab_strip_place: TabStripPlace::TitleBar,
            ..Settings::default()
        };
        let before = s.clone();
        assert!(!is_all_builtin(&s));
        let saved = reset_all(&mut s);
        assert!(is_all_builtin(&s));
        assert_eq!(s.nav_place, NavPlace::default());
        saved.restore(&mut s);
        assert_eq!(s, before);
    }

    /// A reset puts an area back as built and leaves the others; Undo puts it back as it was.
    #[test]
    fn a_reset_is_undone_whole() {
        let mut s = Settings {
            pane_bar_order: vec!["delete".to_owned()],
            pane_bar_hidden: vec!["cut".to_owned()],
            sidebar_order: vec!["tabs".to_owned()],
            hidden_sections: vec![SidebarSection::Network],
            nav_hidden: vec!["refresh".to_owned()],
            nav_place: NavPlace::PaneBar,
            ..Settings::default()
        };
        let before = s.clone();
        assert!(!is_builtin(Area::PaneBar, &s));
        let saved = reset(&mut s, Area::PaneBar);
        assert!(is_builtin(Area::PaneBar, &s));
        assert_eq!(s.sidebar_order, before.sidebar_order, "the sidebar stays");
        assert_eq!(
            s.nav_hidden, before.nav_hidden,
            "the navigation group stays"
        );
        let sidebar = reset(&mut s, Area::Sidebar);
        assert!(s.sidebar_order.is_empty() && s.hidden_sections.is_empty());
        let nav = reset(&mut s, Area::Nav);
        assert!(s.nav_hidden.is_empty());
        assert_eq!(s.nav_place, NavPlace::PaneBar, "where it goes stays");
        saved.restore(&mut s);
        sidebar.restore(&mut s);
        nav.restore(&mut s);
        assert_eq!(s, before);
    }
}
