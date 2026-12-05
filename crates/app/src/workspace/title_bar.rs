//! The window's title row when the tab strip is placed in the title bar (tabs on top), and the
//! navigation group when it is placed there (`Settings::tab_strip_place`, `Settings::nav_place`).
//!
//! Tabs in the title bar, the row reads, left to right: the navigation group (when placed here),
//! the Workspaces button, the tabs, "All tabs" once they don't fit, "+" right after them, the
//! empty drag area (never narrower than [`tabstrip::drag_min`]), the operations button and the
//! window buttons. The tab strip's own row goes away, and the search moves into each pane's path
//! box (`explorer/top_bar.rs`). The command palette (Ctrl+Shift+P) and moving the tabs to the
//! sidebar are in a tab's menu instead of on the row.
//!
//! - Too narrow for the tabs: they shrink to their icon ([`tabstrip::TITLE_TAB_MIN_W`]), then
//!   the "All tabs" button lists them all. Narrower still, the Workspaces button and then "+"
//!   go into that list too ([`tabstrip::title_fold`]), so the drag area keeps its room.
//! - Every empty part of the row drags the window, and a double click there maximizes it (the
//!   system's title bar, through the drag areas); right click opens the window menu.
//!
//! The navigation group (back, forward, refresh) is the sidebar header's (`workspace/rail.rs`),
//! drawn here at the row's start when it is placed in the title bar, with the tabs on top or in
//! the sidebar.

use gpui::{
    AnyElement, App, ClickEvent, Context, MouseButton, MouseDownEvent, Window, div, prelude::*,
};
use rust_i18n::t;

use super::sidebar::SidebarAction;
use super::{OpenPalette, Workspace, drag_area, tabstrip};
use crate::assets::Icon;
use crate::theme;
use crate::workspace::TooltipBelowExt as _;

/// A mouse-down listener, boxed so it borrows nothing from the context that made it.
type MouseListener = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;
impl Workspace {
    /// The tab strip is in the title bar (tabs on top, placed there).
    pub(super) fn tabs_in_title(cx: &App) -> bool {
        crate::explorer::tabs_in_title_bar(cx)
    }

    /// The tabs are on top in a row of their own, under the title row: the default with tabs on
    /// top.
    pub(super) fn strip_own_row(cx: &App) -> bool {
        Self::horizontal_tabs(cx) && !Self::tabs_in_title(cx)
    }

    /// How tall the rows above the panes (or the page) are: the title row, and the tab strip's
    /// own row under it.
    pub(super) fn top_rows_height(cx: &App) -> gpui::Pixels {
        if Self::strip_own_row(cx) {
            theme::h_bar() * 2.
        } else {
            theme::h_bar()
        }
    }

    /// The navigation group for the title row's start, when it is placed in the title bar: back,
    /// forward and refresh for the active pane, as the sidebar's header has them (`rail.rs`).
    pub(super) fn render_title_nav(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::explorer::{GoBack, GoForward, Refresh, ghost_button, ghost_button_signal};
        if !crate::explorer::nav_in_title_bar(cx) {
            return None;
        }
        let view = self.active_view().clone();
        let (can_back, can_forward, can_refresh) = view.read(cx).nav_state();
        // With animations off, a refresh that just landed tints the button instead (#612).
        let refreshed = view.read(cx).refresh_tinted();
        // What the window told the sidebar this frame (`Workspace::sidebar_props`).
        let (closes_page, back_tip, forward_tip) = {
            let props = &self.sidebar.read(cx).props;
            // With Settings open, or a page with nothing before it, back closes the page and
            // shows the folder under it, as the sidebar's back does.
            let closes_page = props.settings_open
                || props.whats_new_open
                || props.welcome_open
                || ((props.recycle_open || props.home_open) && !can_back);
            let (back, forward) = props.nav_tips.clone();
            (closes_page, back, forward)
        };
        let back = if closes_page {
            ghost_button(
                "title-back",
                Icon::ArrowLeft,
                true,
                t!("nav.back"),
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    // The welcome page alone: the tab it was opened from comes back and stays.
                    if this.welcome_open() {
                        this.close_welcome(window, cx);
                        return;
                    }
                    this.close_settings(&super::settings_panel::CloseSettings, window, cx);
                    this.close_recycle(window, cx);
                    this.close_home(window, cx);
                    this.close_whats_new(window, cx);
                }),
            )
            .into_any_element()
        } else {
            let pane = view.clone();
            div()
                .on_mouse_down(MouseButton::Right, Self::title_history_menu(true, cx))
                .child(crate::spring::back_target(
                    "title",
                    crate::spring::Target::Workspace(cx.entity().downgrade()),
                    can_back,
                    ghost_button(
                        "title-back",
                        Icon::ArrowLeft,
                        can_back,
                        back_tip,
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            pane.update(cx, |e, cx| e.go_back(&GoBack, window, cx));
                        },
                    ),
                    cx,
                ))
                .into_any_element()
        };
        let pane = view.clone();
        let forward = div()
            .on_mouse_down(MouseButton::Right, Self::title_history_menu(false, cx))
            .child(ghost_button(
                "title-forward",
                Icon::ArrowRight,
                can_forward,
                forward_tip,
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    pane.update(cx, |e, cx| e.go_forward(&GoForward, window, cx));
                },
            ));
        // Refresh and the pen unless hidden, as in the pane bar and the sidebar.
        let bar = view.read(cx).display.bar.clone();
        let refresh = bar.shows(crate::layout::Item::Refresh).then(|| {
            ghost_button_signal(
                "title-refresh",
                Icon::Refresh,
                refreshed,
                can_refresh,
                t!("nav.refresh"),
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    view.update(cx, |e, cx| e.refresh(&Refresh, window, cx));
                },
            )
        });
        let pen = bar
            .shows(crate::layout::Item::EditLayout)
            .then(crate::explorer::edit_layout_button);
        Some(
            div()
                .id("title-nav")
                .debug_selector(|| "title-nav".to_owned())
                .flex()
                .flex_none()
                .items_center()
                .gap(theme::s_2())
                .child(back)
                .child(forward)
                .children(refresh)
                .children(pen)
                .into_any_element(),
        )
    }

    /// The navigation group at the start of the panes' or a page's own title row (the tabs not
    /// in the title bar, whose row has it then), set off from the sidebar's edge. None unless it
    /// is placed in the title bar.
    pub(super) fn title_lead(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if Self::tabs_in_title(cx) {
            return None;
        }
        let nav = self.render_title_nav(cx)?;
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .pl(theme::s_8())
                .child(nav)
                .into_any_element(),
        )
    }

    /// How wide [`Self::title_lead`] is, for the Settings page's title row, which leaves it room
    /// (the window draws it over the page): back and forward, and refresh and the pen unless
    /// hidden.
    pub(super) fn title_lead_width(s: &crate::settings::Settings) -> gpui::Pixels {
        use crate::layout::Item;
        let bar = crate::layout::Bar::of(s);
        let buttons = 2.
            + [Item::Refresh, Item::EditLayout]
                .into_iter()
                .filter(|item| bar.shows(*item))
                .count() as f32;
        theme::s_8() + theme::h_ctl() * buttons + theme::s_2() * (buttons - 1.)
    }

    /// The window buttons at the end of a page's own title row; none with the tabs in the title
    /// bar, whose row has them.
    pub(super) fn page_caption(window: &Window, cx: &App) -> Option<AnyElement> {
        (!Self::tabs_in_title(cx))
            .then(|| crate::explorer::caption_buttons(window).into_any_element())
    }

    /// Right press on the title row's back or forward button: the active pane's folders.
    fn title_history_menu(back: bool, cx: &mut Context<Self>) -> MouseListener {
        Box::new(cx.listener(move |this, e: &MouseDownEvent, _, cx| {
            let view = this.active_view().clone();
            this.open_history_menu(&view, back, e.position, cx);
        }))
    }

    /// The window's title row with the tab strip in it (see the module docs), over the panes or
    /// the page the active tab shows.
    pub(super) fn render_title_tabs(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let cells = self.strip.title.clone();
        let nav = self.render_title_nav(cx);
        if nav.is_none() {
            cells.nav.set(gpui::px(0.));
        }
        let fold = tabstrip::title_fold(
            cells.row.get(),
            cells.nav.get() + cells.tail.get() + tabstrip::title_chrome(),
            theme::h_ctl_xs(),
            theme::h_ctl(),
            theme::h_ctl(),
            tabstrip::drag_min(),
        );
        let edges = tabstrip::StripEdges::of(&self.strip.scroll);
        // The list shows the tabs that don't fit, and what the row had no room for.
        let list = edges.overflow || !fold.workspaces || !fold.new_tab;
        let ops = self
            .active_view()
            .clone()
            .update(cx, |e, cx| e.render_title_ops(window, cx));
        // The window buttons and the space after them, which the bands above and below the
        // controls leave alone (maximized, the buttons reach up to the screen edge).
        let caption_w = theme::h_ctl() * 3. + theme::s_2() * 2. + theme::s_8() * 2.;
        div()
            .id("title-row")
            .debug_selector(|| "title-row".to_owned())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(theme::h_bar())
            .child(tabstrip::measure_width(&cells.row))
            .children(Self::title_bands(caption_w, cx))
            // Dropping a tab on the row past the tabs moves it to the end, as on the strip.
            .on_drop(cx.listener(Self::drop_tab_at_end))
            .child(drag_area("title-start", cx).flex_none().w(theme::s_8()).h_full())
            .children(nav.map(|nav| {
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .child(tabstrip::measure_width(&cells.nav))
                    .child(nav)
                    .child(drag_area("title-nav-end", cx).w(theme::s_4()).h_full())
                    .into_any_element()
            }))
            .when(fold.workspaces, |d| {
                d.child(Self::workspaces_button(cx.entity().downgrade()))
                    .child(drag_area("title-ws-end", cx).flex_none().w(theme::s_4()).h_full())
            })
            .child(self.render_tab_strip(true, window, cx))
            .when(list, |d| d.child(Self::all_tabs_list(fold, cx)))
            .when(fold.new_tab, |d| d.child(Self::title_new_tab(cx)))
            // The empty title bar: the window's drag area, never narrower than its minimum.
            .child(
                drag_area("title-drag", cx)
                    .debug_selector(|| "title-drag".to_owned())
                    .flex_1()
                    .min_w(tabstrip::drag_min())
                    .h_full(),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h_full()
                    .child(tabstrip::measure_width(&cells.tail))
                    .children(ops)
                    .child(crate::explorer::caption_buttons(window))
                    .child(
                        drag_area("title-end", cx)
                            .debug_selector(|| "title-end".to_owned())
                            .w(theme::s_8())
                            .h_full(),
                    ),
            )
            .into_any_element()
    }

    /// Empty title bar above and below the controls (they're shorter than the row), as drag
    /// areas, stopping `right` short of the row's end where the window buttons sit. First in the
    /// row, so the controls are on top of them.
    fn title_bands(right: gpui::Pixels, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let band = (theme::h_bar() - theme::h_ctl()) / 2.;
        [
            drag_area("title-band-top", cx)
                .absolute()
                .top_0()
                .left_0()
                .right(right)
                .h(band)
                .into_any_element(),
            drag_area("title-band-bottom", cx)
                .absolute()
                .bottom_0()
                .left_0()
                .right(right)
                .h(band)
                .into_any_element(),
        ]
    }

    /// "+" right after the last tab: a new tab, as Ctrl+T.
    fn title_new_tab(cx: &mut Context<Self>) -> AnyElement {
        crate::components::IconButton::new("strip-new-tab", Icon::Plus, t!("sidebar.new_tab"))
            .into_div()
            .aria_keyshortcuts("Ctrl+T")
            .tooltip_below(t!("sidebar.new_tab").into_owned())
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.open_palette(&OpenPalette, window, cx);
            }))
            .into_any_element()
    }

    /// "All tabs": lists every tab to switch to, with what the row had no room for (`fold`).
    fn all_tabs_list(fold: tabstrip::TitleFold, cx: &mut Context<Self>) -> AnyElement {
        crate::components::IconButton::new("all-tabs", Icon::ChevronRight, t!("tabs.all"))
            .turn(std::f32::consts::FRAC_PI_2)
            .into_div()
            .tooltip_below(t!("tabs.all").into_owned())
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                let items = this.all_tabs_menu(fold, cx);
                this.open_sidebar_menu(e.position(), items, cx);
            }))
            .into_any_element()
    }

    /// The rows of the "All tabs" list: each tab by its title, then a new tab and the workspaces
    /// when the row had no room for their buttons.
    fn all_tabs_menu(
        &self,
        fold: tabstrip::TitleFold,
        cx: &App,
    ) -> Vec<(gpui::SharedString, SidebarAction)> {
        let rows = &self.sidebar.read(cx).props.tabs.rows;
        let mut items: Vec<(gpui::SharedString, SidebarAction)> = rows
            .iter()
            .enumerate()
            .map(|(ix, row)| {
                // Both sides of a split tab, as its drag card names them.
                let titles: Vec<&str> = row.titles.iter().map(gpui::SharedString::as_ref).collect();
                (titles.join(" | ").into(), SidebarAction::SwitchToTab(ix))
            })
            .collect();
        if !fold.new_tab {
            items.push((
                t!("sidebar.new_tab").into_owned().into(),
                SidebarAction::NewTab,
            ));
        }
        if !fold.workspaces {
            items.push((
                t!("workspaces.title").into_owned().into(),
                SidebarAction::OpenWorkspaces,
            ));
        }
        items
    }
}
