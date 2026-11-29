//! The search box's search below the folder shown (subfolders) or across the PC (the index):
//! whether one is on, the walk it runs, its results and their order.
//!
//! The scopes and the search panel are in `scope.rs`, what is selected in the results in
//! `search_select.rs`, and the similar results in `similar.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use arke_core::{SearchHit, SearchResults, SearchService, SearchSort};
use gpui::UniformListScrollHandle;

/// A pane's search: its mode, the walk and what it found. The search ends with
/// [`Search::end`], which drops all of it at once.
pub(crate) struct Search {
    /// Walks the folders below the root and reports results.
    pub(super) service: SearchService,
    /// The filter box is in search mode (subfolders or this PC).
    pub(crate) mode: bool,
    /// Search scope is the whole PC (`mode` is also true; results come from the index).
    pub(super) global: bool,
    /// Root and include-hidden flag of the running walk. If neither changes, only the query is
    /// updated.
    pub(super) root: Option<(PathBuf, bool)>,
    /// "Search in this folder": the subfolder search walks this folder (below the one shown)
    /// instead of the folder shown. Cleared when search mode ends.
    pub(super) within: Option<PathBuf>,
    /// What the search found, in the order shown.
    pub(crate) results: Option<SearchResults>,
    /// The order a header click chose for the results (#55); `None` keeps the relevance order.
    /// Ends with search mode.
    pub(crate) sort: Option<SearchSort>,
    /// The hits of `results` in relevance order, kept while `sort` reorders them (a click back
    /// to relevance doesn't search again).
    pub(super) relevance: Option<Arc<Vec<Arc<SearchHit>>>>,
    /// Deleted or moved away since the walk started: the walk doesn't watch for changes, so
    /// hits at or below these are left out of every result until the next fresh walk.
    pub(super) gone: Vec<PathBuf>,
    /// The keyboard cursor in the results.
    pub(crate) cursor: Option<usize>,
    /// The results list's scroll position.
    pub(super) scroll: UniformListScrollHandle,
}

impl Search {
    pub(super) fn new(service: SearchService) -> Self {
        Self {
            service,
            mode: false,
            global: false,
            root: None,
            within: None,
            results: None,
            sort: None,
            relevance: None,
            gone: Vec::new(),
            cursor: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Search mode ended: the walk stops and its root, results and order go; the next search
    /// starts with subfolders again.
    pub(super) fn end(&mut self) {
        self.service.stop();
        self.root = None;
        self.within = None;
        self.results = None;
        self.sort = None;
        self.relevance = None;
        self.gone.clear();
        self.cursor = None;
        self.global = false;
    }
}
