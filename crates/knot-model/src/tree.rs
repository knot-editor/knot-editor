//! The state of an extension tree: the provider it asks, the children loaded
//! under each parent, what is expanded and selected, and a reveal waiting for
//! rows to load. [`Rows`] are the flat rows it shows, and `keyboard` is what
//! keys and clicks do: speed search, navigation, actions, and activation.
//!
//! Each request for children carries a generation, and only the answer to a
//! parent's latest request applies. Methods return the effects for the view
//! to apply in order.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use knot_protocol::{
    CommandArgumentValue, ExtensionId, ExtensionLifecycleId, IconRef, TreeAction,
    TreeChildrenRequest, TreeChildrenResponse, TreeCollapsibleState, TreeItem, TreeItemKind,
    TreeProviderRegistrationId, TreeResource, ViewId,
};

mod keyboard;
pub use keyboard::{ActionFocus, SpeedSearch, TreeGesture, typed_character};
mod rows;
pub use rows::{Rows, VisibleRow};

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TreeProviderIdentity {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub registration: TreeProviderRegistrationId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TreeRegistrationError {
    WrongView,
    ProviderInUse,
    ProviderNotFound,
}

/// What the view of a tree does after a transition.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeEffect {
    /// Ask the provider for children.
    RequestChildren {
        provider: TreeProviderIdentity,
        request: TreeChildrenRequest,
    },
    /// Tell the provider that another row is selected, or none.
    SelectionChanged {
        provider: TreeProviderIdentity,
        selected: Option<String>,
    },
    /// A reveal selected the row at this index, which may be new: bring it
    /// into view.
    Revealed(usize),
    /// Scroll just far enough to show the row at this index.
    Scroll(usize),
    /// Run a command of the provider on behalf of the tree.
    Invoke {
        provider: TreeProviderIdentity,
        command: String,
        arguments: CommandArgumentValue,
        /// The resource of the row the command was invoked on.
        resource: Option<TreeResource>,
        /// The row to show running the command until it completes.
        row: Option<String>,
    },
}

/// What an inline edit changes.
#[derive(Clone, Debug, PartialEq)]
pub enum EditTarget {
    /// The label of the row with this ID.
    Label(String),
    /// A new row, shown first among the children of `parent`.
    New {
        parent: String,
        icon: Option<IconRef>,
    },
}

/// The inline edit as the rows show it.
#[derive(Clone, Debug, PartialEq)]
struct RowEdit {
    target: EditTarget,
    /// What is wrong with the typed text, shown under the field.
    message: Option<String>,
}

/// The loaded children of one parent.
#[derive(Clone, Debug, Default)]
struct ChildrenState {
    items: Vec<Rc<TreeItem>>,
    generation: u64,
    loading: bool,
    /// Whether the last request, still running or failed, was for the rows
    /// after the loaded ones rather than for all of them.
    paging: bool,
    /// Whether the provider has rows after the loaded ones.
    more: bool,
    error: Option<String>,
}

/// The loaded children, expansion, and selection of one tree instance.
pub struct TreeState {
    kind: String,
    window: String,
    view: ViewId,
    /// The key of the layout member that shows the tree, if it has one.
    member: Option<String>,
    provider: Option<TreeProviderIdentity>,
    children: HashMap<Option<String>, ChildrenState>,
    expanded: HashSet<String>,
    /// The selected row, kept while a refresh leaves it out so that it is
    /// selected again when it comes back.
    selected: Option<String>,
    /// The selection last reported: none while its row is missing.
    reported_selection: Option<String>,
    /// The ID path of a reveal waiting for rows to load.
    pending_reveal: Option<Vec<String>>,
    edit: Option<RowEdit>,
    frame_actions: Vec<TreeAction>,
    search: Option<SpeedSearch>,
    action_focus: Option<ActionFocus>,
    /// The command each row is running, by row ID.
    running: HashMap<String, String>,
    /// The rows as flattened last; none once something they show changed.
    rows: RefCell<Option<Rc<Rows>>>,
}

impl TreeState {
    /// An empty tree of the contributed view `kind`, shown in `window` as the
    /// instance `view`.
    pub fn new(kind: String, window: String, view: ViewId) -> Self {
        Self {
            kind,
            window,
            view,
            member: None,
            provider: None,
            children: HashMap::new(),
            expanded: HashSet::new(),
            selected: None,
            reported_selection: None,
            pending_reveal: None,
            edit: None,
            frame_actions: Vec::new(),
            search: None,
            action_focus: None,
            running: HashMap::new(),
            rows: RefCell::default(),
        }
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn window(&self) -> &str {
        &self.window
    }

    pub fn view(&self) -> ViewId {
        self.view
    }

    /// The key of the layout member that shows the tree, if it has one.
    pub fn member(&self) -> Option<&str> {
        self.member.as_deref()
    }

    pub fn set_member(&mut self, member: Option<String>) {
        self.member = member;
    }

    pub fn provider(&self) -> Option<TreeProviderIdentity> {
        self.provider
    }

    /// Take `provider` for the tree if it is of the kind `kind` and has none,
    /// and ask for the root's children.
    pub fn register_provider(
        &mut self,
        kind: &str,
        provider: TreeProviderIdentity,
    ) -> Result<TreeEffect, TreeRegistrationError> {
        if kind != self.kind {
            return Err(TreeRegistrationError::WrongView);
        }
        if self.provider.is_some() {
            return Err(TreeRegistrationError::ProviderInUse);
        }
        self.provider = Some(provider);
        Ok(self.request_children(provider, None, false))
    }

    /// Drop the provider with everything it loaded.
    pub fn unregister_provider(
        &mut self,
        registration: TreeProviderRegistrationId,
    ) -> Result<(), TreeRegistrationError> {
        self.registered(registration)?;
        self.clear();
        Ok(())
    }

    /// Drop the provider if `lifecycle` of `extension` owns it; false when it
    /// does not.
    pub fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> bool {
        let owned = self.provider.is_some_and(|provider| {
            provider.extension == extension && provider.lifecycle == lifecycle
        });
        if owned {
            self.clear();
        }
        owned
    }

    fn clear(&mut self) {
        self.provider = None;
        self.children.clear();
        self.expanded.clear();
        self.selected = None;
        self.reported_selection = None;
        self.pending_reveal = None;
        self.edit = None;
        self.frame_actions.clear();
        self.search = None;
        self.action_focus = None;
        self.rows_changed();
    }

    fn registered(
        &self,
        registration: TreeProviderRegistrationId,
    ) -> Result<TreeProviderIdentity, TreeRegistrationError> {
        self.provider
            .filter(|provider| provider.registration == registration)
            .ok_or(TreeRegistrationError::ProviderNotFound)
    }

    /// Load the children of `parent_id` again. The loaded ones stay until the
    /// answer arrives, so selection and navigation stay usable.
    pub fn invalidate(
        &mut self,
        registration: TreeProviderRegistrationId,
        parent_id: Option<String>,
    ) -> Result<TreeEffect, TreeRegistrationError> {
        let provider = self.registered(registration)?;
        if parent_id.is_none() {
            self.action_focus = None;
        }
        Ok(self.request_children(provider, parent_id, false))
    }

    /// Ask the provider for the children of `parent_id`: for the rows after
    /// the loaded ones when `paging`, otherwise for all of them, at least as
    /// many as are loaded. The answer to an earlier request is dropped.
    fn request_children(
        &mut self,
        provider: TreeProviderIdentity,
        parent_id: Option<String>,
        paging: bool,
    ) -> TreeEffect {
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        let state = self.children.entry(parent_id.clone()).or_default();
        state.generation = generation;
        state.loading = true;
        state.paging = paging;
        state.error = None;
        let (after, count) = if paging {
            (state.items.last().map(|item| item.id.clone()), 0)
        } else {
            (None, state.items.len())
        };
        self.rows_changed();
        TreeEffect::RequestChildren {
            provider,
            request: TreeChildrenRequest {
                registration: provider.registration,
                window: self.window.clone(),
                view: self.view,
                key: self.member.clone(),
                parent_id,
                after,
                count,
                generation,
            },
        }
    }

    /// Ask for the rows after the loaded children of `parent_id`, unless a
    /// request is running, the last one failed, or there are none.
    pub fn load_more(&mut self, parent_id: &Option<String>) -> Option<TreeEffect> {
        let provider = self.provider?;
        let state = self.children.get(parent_id)?;
        (state.more && !state.loading && state.error.is_none())
            .then(|| self.request_children(provider, parent_id.clone(), true))
    }

    /// Repeat the failed request for children of `parent_id`.
    pub fn retry(&mut self, parent_id: &Option<String>) -> Option<TreeEffect> {
        let provider = self.provider?;
        let state = self.children.get(parent_id)?;
        let paging = state.paging;
        state
            .error
            .is_some()
            .then(|| self.request_children(provider, parent_id.clone(), paging))
    }

    /// Take the provider's answer; none when it is not for the latest request
    /// of its parent, and nothing changed.
    pub fn apply_response(&mut self, response: TreeChildrenResponse) -> Option<Vec<TreeEffect>> {
        let provider = self.registered(response.registration).ok()?;
        if response.window != self.window || response.view != self.view {
            return None;
        }
        let state = self.children.get(&response.parent_id)?;
        if state.generation != response.generation {
            return None;
        }
        let loaded = response.result.map(|page| {
            // A page's rows follow the loaded ones, which it may repeat when
            // the provider's rows moved meanwhile.
            let known = if state.paging {
                state.items.iter().map(|item| item.id.as_str()).collect()
            } else {
                HashSet::new()
            };
            let items = page
                .items
                .into_iter()
                .filter(|item| !known.contains(item.id.as_str()))
                .map(Rc::new)
                .collect::<Vec<_>>();
            (items, page.more)
        });
        // Groups always reload so a refreshed tree reflects their current
        // children; expanded items load once.
        let children_to_load = loaded
            .iter()
            .flat_map(|(items, _)| items)
            .filter(|item| {
                item.kind == TreeItemKind::Group
                    || (item.collapsible_state == TreeCollapsibleState::Expanded
                        && !self.children.contains_key(&Some(item.id.clone())))
            })
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let state = self
            .children
            .get_mut(&response.parent_id)
            .expect("the parent was just found");
        state.loading = false;
        match loaded {
            Ok((items, more)) => {
                for item in &items {
                    if item.collapsible_state != TreeCollapsibleState::Expanded {
                        continue;
                    }
                    // A section title opens only when it first appears, so a
                    // refresh keeps the user's choice.
                    if item.kind != TreeItemKind::Group
                        || !state.items.iter().any(|old| old.id == item.id)
                    {
                        self.expanded.insert(item.id.clone());
                    }
                }
                // An answer without a new row leaves nothing to ask after.
                state.more = more && !items.is_empty();
                if state.paging {
                    state.items.extend(items);
                } else {
                    state.items = items;
                }
            }
            Err(error) => state.error = Some(error.message),
        }
        self.rows_changed();
        let mut effects = children_to_load
            .into_iter()
            .map(|id| self.request_children(provider, Some(id), false))
            .collect::<Vec<_>>();
        effects.extend(self.advance_reveal());
        let present = self.selected.clone().filter(|id| self.is_loaded(id));
        effects.extend(self.report_selection(present));
        self.refresh_search(true);
        Some(effects)
    }

    /// The loaded row `id`.
    pub fn item(&self, id: &str) -> Option<&TreeItem> {
        self.children
            .values()
            .flat_map(|state| &state.items)
            .find(|item| item.id == id)
            .map(|item| &**item)
    }

    /// The loaded children of `parent_id`.
    pub fn children(&self, parent_id: &Option<String>) -> &[Rc<TreeItem>] {
        self.children
            .get(parent_id)
            .map_or(&[], |state| &state.items)
    }

    /// Whether the provider has children of `parent_id` after the loaded
    /// ones.
    pub fn has_more(&self, parent_id: &Option<String>) -> bool {
        self.children.get(parent_id).is_some_and(|state| state.more)
    }

    /// Whether row `id` is loaded and so are all its ancestors, expanded or
    /// not.
    fn is_loaded(&self, id: &str) -> bool {
        let mut parents = vec![None];
        while let Some(parent) = parents.pop() {
            for item in self.children(&parent) {
                if item.id == id {
                    return true;
                }
                if item.kind == TreeItemKind::Group
                    || item.collapsible_state != TreeCollapsibleState::None
                {
                    parents.push(Some(item.id.clone()));
                }
            }
        }
        false
    }

    pub fn is_expanded(&self, id: &str) -> bool {
        self.expanded.contains(id)
    }

    /// Expand row `id`, loading its children when they are not yet.
    pub fn expand(&mut self, id: &str) -> Option<TreeEffect> {
        self.expanded.insert(id.to_owned());
        self.rows_changed();
        let parent = Some(id.to_owned());
        if self.children.contains_key(&parent) {
            return None;
        }
        let provider = self.provider?;
        Some(self.request_children(provider, parent, false))
    }

    /// Collapse row `id`; false when it was not expanded.
    pub fn collapse(&mut self, id: &str) -> bool {
        let collapsed = self.expanded.remove(id);
        if collapsed {
            self.rows_changed();
        }
        collapsed
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Select row `id`, which is loaded, or none.
    pub fn select(&mut self, id: Option<String>) -> Option<TreeEffect> {
        self.selected = id.clone();
        self.report_selection(id)
    }

    /// Tell the provider that `selected` is the selected row, unless it was
    /// told already.
    fn report_selection(&mut self, selected: Option<String>) -> Option<TreeEffect> {
        if self.reported_selection == selected {
            return None;
        }
        self.reported_selection = selected.clone();
        Some(TreeEffect::SelectionChanged {
            provider: self.provider?,
            selected,
        })
    }

    /// Expand each ancestor named by `path`, wait for its children, then
    /// select the last ID. A path that names a missing row stops where it
    /// breaks.
    pub fn reveal(&mut self, path: Vec<String>) -> Vec<TreeEffect> {
        self.pending_reveal = (!path.is_empty()).then_some(path);
        self.advance_reveal()
    }

    /// Continue the pending reveal as far as the loaded rows allow.
    fn advance_reveal(&mut self) -> Vec<TreeEffect> {
        // Taken here, and put back only while it waits for rows.
        let Some(path) = self.pending_reveal.take() else {
            return Vec::new();
        };
        let Some(provider) = self.provider else {
            return Vec::new();
        };
        let mut parent: Option<String> = None;
        for (index, id) in path.iter().enumerate() {
            let Some(state) = self.children.get(&parent) else {
                // An ancestor that was never loaded: load it and resume when
                // its children arrive.
                if parent.is_none() {
                    return Vec::new();
                }
                self.pending_reveal = Some(path);
                return vec![self.request_children(provider, parent, false)];
            };
            // Loading or failing to load more leaves the loaded rows good.
            let found = state.items.iter().any(|item| &item.id == id);
            if state.loading && !(state.paging && found) {
                self.pending_reveal = Some(path);
                return Vec::new();
            }
            if !found || (state.error.is_some() && !state.paging) {
                return Vec::new();
            }
            if index + 1 == path.len() {
                let mut effects = Vec::from_iter(self.select(Some(id.clone())));
                if let Some(flat) = self.rows().position(id) {
                    self.action_focus = None;
                    effects.push(TreeEffect::Revealed(flat));
                }
                return effects;
            }
            self.expanded.insert(id.clone());
            self.rows_changed();
            parent = Some(id.clone());
        }
        Vec::new()
    }

    /// Show an inline edit of `target` among the rows, or none.
    pub fn set_edit(&mut self, target: Option<EditTarget>) {
        self.edit = target.map(|target| RowEdit {
            target,
            message: None,
        });
        self.rows_changed();
    }

    /// Show what is wrong with the text of the inline edit, or nothing.
    pub fn set_edit_message(&mut self, message: Option<String>) {
        if let Some(edit) = &mut self.edit {
            edit.message = message;
            self.rows_changed();
        }
    }

    pub fn edit_target(&self) -> Option<&EditTarget> {
        self.edit.as_ref().map(|edit| &edit.target)
    }

    pub fn edit_message(&self) -> Option<&str> {
        self.edit.as_ref()?.message.as_deref()
    }

    /// Forget the flattened rows, after a change to something they show: the
    /// loaded children, the expanded rows, or the edit.
    fn rows_changed(&mut self) {
        *self.rows.get_mut() = None;
    }

    /// The rows the tree shows, before scrolling; the same `Rc` until they
    /// change.
    pub fn rows(&self) -> Rc<Rows> {
        self.rows
            .borrow_mut()
            .get_or_insert_with(|| Rc::new(Rows::flatten(self)))
            .clone()
    }

    /// The generation of the latest request for the children of `parent_id`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn generation(&self, parent_id: Option<&str>) -> u64 {
        self.children[&parent_id.map(str::to_owned)].generation
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_loading(&self) -> bool {
        self.children.values().any(|state| state.loading)
    }

    /// How many parents were asked for children, and how many of them failed
    /// to load.
    #[cfg(any(test, feature = "test-support"))]
    pub fn parent_counts(&self) -> (usize, usize) {
        let failed = self
            .children
            .values()
            .filter(|state| state.error.is_some())
            .count();
        (self.children.len(), failed)
    }
}

#[cfg(test)]
mod tests;
