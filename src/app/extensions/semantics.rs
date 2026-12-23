//! Foreground ownership for extension view and named providers and served
//! contracts.
//!
//! A contributed view definition and its native instances share one
//! lifecycle-owned registration. Definitions exist independently of windows;
//! each window owns at most one native instance per definition.

use std::collections::{HashMap, HashSet};

use gpui::{App, Entity, WeakEntity};

use knot_model::contracts::ContractSchema;
use knot_model::providers::{ProviderRegistry, ServedContract};
use knot_protocol::{ContractClientId, ExtensionKey, ProviderRegistrationId};
use knot_protocol::{
    ExtensionId, ExtensionLifecycleId, RequestContext, TreeAction, TreeChildrenResponse,
    TreeProviderRegistrationId, ViewContentKind, ViewId,
};

use crate::app::extensions::host::handlers::{
    AccessError, TreeArguments, TreeInvalidationArguments, TreeRegistrationArguments,
    TreeRevealArguments,
};
use crate::app::workbench::Slot;
use knot_protocol::declarations::HostError;

use crate::app::{
    layout_view::LayoutView,
    tree_view::{TreeProviderIdentity, TreeView, TreeViewRegistrationError},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, HostError)]
pub(crate) enum SemanticError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "InvalidViewId", message = "InvalidViewId")]
    InvalidViewId,
    #[error(code = "ViewIdInUse", message = "ViewIdInUse")]
    ViewIdInUse,
    #[error(code = "EmptyCenterInUse", message = "EmptyCenterInUse")]
    EmptyCenterInUse,
    #[error(code = "ViewNotFound", message = "ViewNotFound")]
    ViewNotFound,
    #[error(
        code = "ViewRegistrationNotFound",
        message = "ViewRegistrationNotFound"
    )]
    ViewRegistrationNotFound,
    #[error(
        code = "ProviderRegistrationNotFound",
        message = "ProviderRegistrationNotFound"
    )]
    ProviderRegistrationNotFound,
    #[error(code = "ContentKindMismatch", message = "ContentKindMismatch")]
    ContentKindMismatch,
}
impl From<AccessError> for SemanticError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

type Lifecycle = (ExtensionId, ExtensionLifecycleId);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ViewPresentation {
    Show,
    Hide,
    Focus,
    /// Show and focus a hidden or unfocused view; hide a focused one.
    Toggle,
}

/// One lifecycle-owned contributed view definition visible to a window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewDefinition {
    pub(crate) id: String,
    /// The lifecycle that registered the view.
    pub(crate) owner: ExtensionKey,
    pub(crate) title: String,
    pub(crate) content: ViewContentKind,
    pub(crate) actions: Vec<TreeAction>,
    pub(crate) location: Slot,
    pub(crate) order: usize,
    pub(crate) visible: bool,
    /// A container's command that opens a tab in it.
    pub(crate) new_tab: Option<String>,
    /// The dot on its stripe button.
    pub(crate) badge: Option<crate::app::workbench::ToolBadge>,
    /// Composites host the view; it has no tool window.
    pub(crate) embedded: bool,
    /// A layout view shown in the empty center; it has no tool window.
    pub(crate) empty_center: bool,
}

struct TreeRegistration {
    definition: ViewDefinition,
    identity: TreeProviderIdentity,
    /// A tree's command that runs when a row is dropped onto another.
    drop: Option<String>,
    /// How much room the tree's rows take.
    density: crate::app::tree_view::TreeDensity,
    /// The widths of the tree's columns for its rows' cells.
    columns: Vec<f32>,
    /// Whether the tree's row menus end with the `resource` menu items.
    resource_menu: bool,
    /// What the last update to every window set on a layout, which windows
    /// created later start with.
    layout: RetainedLayout,
    /// Present once the owner listens to a tree's selection.
    selection: Option<SelectionWatch>,
    /// Present once the owner listens to where a tool window is shown.
    shown: Option<ShownWatch>,
}

/// What the owner of a tool window knows of the windows showing it.
#[derive(Default)]
struct ShownWatch {
    /// The windows showing it when a notification last took them.
    seen: HashSet<String>,
    /// A notification is queued, which will take the windows then.
    pending: bool,
}

/// Whether a window shows a tool window.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ViewShown {
    pub(crate) window: String,
    pub(crate) shown: bool,
}

/// Whether each open window shows the tool window `kind`.
fn shown_windows(kind: &str, cx: &App) -> Vec<ViewShown> {
    crate::app::product::windows(cx)
        .into_iter()
        .map(|window| ViewShown {
            window: crate::app::product::window_id(window.entity_id()),
            shown: window.read(cx).shows_tool(kind, cx),
        })
        .collect()
}

/// The windows among `windows` that show the tool window.
fn showing(windows: &[ViewShown]) -> HashSet<String> {
    windows
        .iter()
        .filter(|window| window.shown)
        .map(|window| window.window.clone())
        .collect()
}

/// The selection changes of a tree's instances that its owner has yet to see.
#[derive(Default)]
struct SelectionWatch {
    /// The latest change of each instance, oldest instance first.
    changes: Vec<TreeSelection>,
    /// A notification is queued, which will take the changes.
    pending: bool,
}

/// The selected row of one instance of a tree.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct TreeSelection {
    pub(crate) window: String,
    #[serde(serialize_with = "serialize_view")]
    pub(crate) instance: ViewId,
    pub(crate) key: Option<String>,
    pub(crate) id: Option<String>,
}

/// View IDs reach packages as opaque text.
fn serialize_view<S: serde::Serializer>(view: &ViewId, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&view.value())
}

/// The layout and toolbar of a layout view that windows created later show.
#[derive(Clone, Default)]
pub(crate) struct RetainedLayout {
    pub(crate) layout: Option<crate::app::extensions::host::composites::LayoutWire>,
    pub(crate) toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
}

/// Foreground registries and native view surfaces exposed to extension requests.
pub(crate) struct ExtensionSemanticBridge {
    lifecycles: HashSet<Lifecycle>,
    tree_views: HashMap<String, Vec<(String, WeakEntity<TreeView>)>>,
    layout_views: HashMap<String, Vec<(String, WeakEntity<LayoutView>)>>,
    tree_registrations: HashMap<TreeProviderRegistrationId, TreeRegistration>,
    next_tree_registration: u64,
    next_default_order: usize,
    providers: ProviderRegistry,
}

impl ExtensionSemanticBridge {
    pub(crate) fn new() -> Self {
        Self {
            lifecycles: HashSet::new(),
            tree_views: HashMap::new(),
            layout_views: HashMap::new(),
            tree_registrations: HashMap::new(),
            next_tree_registration: 1,
            next_default_order: 1_000,
            providers: ProviderRegistry::new(),
        }
    }

    pub(crate) fn admit_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) {
        self.lifecycles.insert((extension, lifecycle));
    }

    /// Attach a native view instance to its definition's provider. A definition
    /// can exist before any window; a window can therefore attach immediately.
    pub(crate) fn add_tree_view(
        &mut self,
        kind: impl Into<String>,
        window: impl Into<String>,
        view: Entity<TreeView>,
        cx: &mut App,
    ) -> Result<(), TreeViewRegistrationError> {
        let kind = kind.into();
        if let Some(registration) = self
            .tree_registrations
            .values()
            .find(|entry| entry.definition.id == kind)
        {
            let actions = registration.definition.actions.clone();
            let drop = registration.drop.clone();
            let density = registration.density;
            let columns = registration.columns.clone();
            let resource_menu = registration.resource_menu;
            view.update(cx, |tree, cx| {
                tree.register_provider(&kind, registration.identity, actions, cx)?;
                tree.set_drop_command(drop);
                tree.set_density(density, cx);
                tree.set_columns(columns, cx);
                tree.set_resource_menu(resource_menu);
                Ok(())
            })?;
        }
        self.tree_views
            .entry(kind)
            .or_default()
            .push((window.into(), view.downgrade()));
        Ok(())
    }

    /// Attach a native layout instance of the definition `kind`.
    pub(crate) fn add_layout_view(
        &mut self,
        kind: impl Into<String>,
        window: impl Into<String>,
        view: Entity<LayoutView>,
    ) {
        self.layout_views
            .entry(kind.into())
            .or_default()
            .push((window.into(), view.downgrade()));
    }

    pub(crate) fn remove_tree_view(&mut self, view: ViewId, cx: &App) {
        for views in self.layout_views.values_mut() {
            views.retain(|(_, candidate)| {
                candidate
                    .upgrade()
                    .is_some_and(|entity| entity.read(cx).instance_id() != view)
            });
        }
        for views in self.tree_views.values_mut() {
            views.retain(|(_, candidate)| {
                candidate
                    .upgrade()
                    .is_some_and(|entity| entity.read(cx).instance_id() != view)
            });
        }
        for entry in self.tree_registrations.values_mut() {
            if let Some(watch) = &mut entry.selection {
                watch.changes.retain(|change| change.instance != view);
            }
        }
    }

    fn validate(&self, request: &RequestContext) -> Result<(), SemanticError> {
        if self
            .lifecycles
            .contains(&(request.extension, request.lifecycle))
        {
            Ok(())
        } else {
            Err(AccessError::Cancelled.into())
        }
    }

    pub(crate) fn register_tree_provider(
        &mut self,
        request: &RequestContext,
        arguments: TreeArguments,
        cx: &mut App,
    ) -> Result<TreeProviderRegistrationId, SemanticError> {
        self.validate(request)?;
        let TreeArguments {
            id,
            title,
            content,
            actions,
            location,
            order,
            visible,
            new_tab,
            drop,
            embedded,
            empty_center,
            density,
            columns,
            resource_menu,
        } = arguments;

        if id.is_empty() || id.starts_with("knot.") {
            return Err(SemanticError::InvalidViewId);
        }
        if self
            .tree_registrations
            .values()
            .any(|entry| entry.definition.id == id)
        {
            return Err(SemanticError::ViewIdInUse);
        }
        if empty_center && content != ViewContentKind::Layout {
            return Err(SemanticError::ContentKindMismatch);
        }
        if empty_center && self.empty_center_definition().is_some() {
            return Err(SemanticError::EmptyCenterInUse);
        }
        let registration = TreeProviderRegistrationId::new(self.next_tree_registration);
        let identity = TreeProviderIdentity {
            extension: request.extension,
            lifecycle: request.lifecycle,
            registration,
        };
        let order = order.unwrap_or_else(|| {
            let order = self.next_default_order;
            self.next_default_order = self
                .next_default_order
                .checked_add(1)
                .expect("view default order exhausted");
            order as u64
        });
        let definition = ViewDefinition {
            id: id.clone(),
            owner: ExtensionKey::new(request.extension, request.lifecycle),
            title,
            content,
            actions: actions.clone(),
            location,
            order: order.try_into().expect("view order fits usize"),
            visible,
            new_tab,
            badge: None,
            embedded,
            empty_center,
        };
        if content == ViewContentKind::Tree {
            for view in self.live_tree_views(&id, None) {
                view.update(cx, |tree, cx| {
                    tree.register_provider(&id, identity, actions.clone(), cx)?;
                    tree.set_drop_command(drop.clone());
                    tree.set_density(density, cx);
                    tree.set_columns(columns.clone(), cx);
                    tree.set_resource_menu(resource_menu);
                    Ok(())
                })
                .map_err(map_tree_error)?;
            }
        }
        self.next_tree_registration = self
            .next_tree_registration
            .checked_add(1)
            .expect("tree registration space exhausted");
        self.tree_registrations.insert(
            registration,
            TreeRegistration {
                definition,
                identity,
                drop,
                density,
                columns,
                resource_menu,
                layout: RetainedLayout::default(),
                selection: None,
                shown: None,
            },
        );
        Ok(registration)
    }

    /// The ID of the layout view `registration` that the requester owns.
    pub(crate) fn owned_layout_kind(
        &self,
        registration: TreeProviderRegistrationId,
        request: &RequestContext,
    ) -> Result<String, SemanticError> {
        self.validate(request)?;
        let kind = self.owned_tree_kind(registration, request)?;
        match self.tree_registrations.get(&registration) {
            Some(entry) if entry.definition.content == ViewContentKind::Layout => Ok(kind),
            _ => Err(SemanticError::ContentKindMismatch),
        }
    }

    /// The layout views of `kind` in the window `window`, or in every window,
    /// each with its window.
    pub(crate) fn live_layout_views(
        &self,
        kind: &str,
        window: Option<&str>,
    ) -> Vec<(String, Entity<LayoutView>)> {
        self.layout_views
            .get(kind)
            .into_iter()
            .flatten()
            .filter(|(candidate, _)| window.is_none_or(|window| candidate == window))
            .filter_map(|(window, view)| Some((window.clone(), view.upgrade()?)))
            .collect()
    }

    /// Remember what an update to every window set, for windows created
    /// later.
    pub(crate) fn retain_layout(
        &mut self,
        registration: TreeProviderRegistrationId,
        layout: Option<crate::app::extensions::host::composites::LayoutWire>,
        toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
    ) {
        if let Some(entry) = self.tree_registrations.get_mut(&registration) {
            if layout.is_some() {
                entry.layout.layout = layout;
            }
            if toolbar.is_some() {
                entry.layout.toolbar = toolbar;
            }
        }
    }

    /// The owner of the layout view `kind` and what windows created later
    /// start with.
    pub(crate) fn retained_layout(&self, kind: &str) -> Option<(ExtensionKey, RetainedLayout)> {
        let entry = self
            .tree_registrations
            .values()
            .find(|entry| entry.definition.id == kind)
            .filter(|entry| entry.definition.content == ViewContentKind::Layout)?;
        Some((
            ExtensionKey::new(entry.identity.extension, entry.identity.lifecycle),
            entry.layout.clone(),
        ))
    }

    /// Set the dot on a view's stripe button in every window.
    pub(crate) fn set_view_badge(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
        badge: Option<crate::app::workbench::ToolBadge>,
    ) -> Result<String, SemanticError> {
        self.validate(request)?;
        let id = self.owned_tree_kind(registration, request)?;
        self.tree_registrations
            .get_mut(&registration)
            .expect("owned registration exists")
            .definition
            .badge = badge;
        Ok(id)
    }

    /// Start collecting the selection changes of a tree's instances.
    /// Idempotent.
    pub(crate) fn watch_tree_selection(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        self.owned_tree_kind(registration, request)?;
        let entry = self
            .tree_registrations
            .get_mut(&registration)
            .expect("owned registration exists");
        if entry.definition.content != ViewContentKind::Tree {
            return Err(SemanticError::ContentKindMismatch);
        }
        entry.selection.get_or_insert_default();
        Ok(())
    }

    /// Record an instance's selection for the owner, if it listens; whether
    /// to notify it.
    pub(crate) fn tree_selection_changed(
        &mut self,
        registration: TreeProviderRegistrationId,
        change: TreeSelection,
    ) -> bool {
        let Some(watch) = self
            .tree_registrations
            .get_mut(&registration)
            .and_then(|entry| entry.selection.as_mut())
        else {
            return false;
        };
        match watch
            .changes
            .iter_mut()
            .find(|known| known.instance == change.instance)
        {
            Some(known) => *known = change,
            None => watch.changes.push(change),
        }
        !std::mem::replace(&mut watch.pending, true)
    }

    /// A notification's listener turn has started: takes the changes since
    /// the last one, and later changes queue the next notification.
    pub(crate) fn acknowledge_tree_selection(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
    ) -> Vec<TreeSelection> {
        if self.owned_kind(registration, request).is_err() {
            return Vec::new();
        }
        let Some(watch) = self
            .tree_registrations
            .get_mut(&registration)
            .and_then(|entry| entry.selection.as_mut())
        else {
            return Vec::new();
        };
        watch.pending = false;
        std::mem::take(&mut watch.changes)
    }

    /// Start following the windows that show a tool window, for a listener to
    /// be told of those that show it now; whether to notify it.
    pub(crate) fn watch_view_shown(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
    ) -> Result<bool, SemanticError> {
        self.validate(request)?;
        self.owned_tree_kind(registration, request)?;
        let entry = self
            .tree_registrations
            .get_mut(&registration)
            .expect("owned registration exists");
        if entry.definition.embedded || entry.definition.empty_center {
            return Err(SemanticError::ContentKindMismatch);
        }
        let watch = entry.shown.get_or_insert_default();
        Ok(!std::mem::replace(&mut watch.pending, true))
    }

    /// The tool windows whose owners listen and that were shown or hidden in
    /// a window since the owner last looked, each to be notified.
    pub(crate) fn views_shown_changed(
        &mut self,
        cx: &App,
    ) -> Vec<(ExtensionKey, TreeProviderRegistrationId)> {
        let mut changed = Vec::new();
        for (registration, entry) in &mut self.tree_registrations {
            let Some(watch) = entry.shown.as_mut().filter(|watch| !watch.pending) else {
                continue;
            };
            if showing(&shown_windows(&entry.definition.id, cx)) != watch.seen {
                watch.pending = true;
                changed.push((entry.definition.owner, *registration));
            }
        }
        changed
    }

    /// A notification's listener turn has started: whether each window shows
    /// the tool window now, and later changes queue the next notification.
    pub(crate) fn acknowledge_view_shown(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
        cx: &App,
    ) -> Vec<ViewShown> {
        let Ok(kind) = self.owned_kind(registration, request) else {
            return Vec::new();
        };
        let Some(watch) = self
            .tree_registrations
            .get_mut(&registration)
            .and_then(|entry| entry.shown.as_mut())
        else {
            return Vec::new();
        };
        let windows = shown_windows(&kind, cx);
        watch.pending = false;
        watch.seen = showing(&windows);
        windows
    }

    /// Replace a tree view's toolbar actions in its definition, so windows
    /// opened later start with them, and in every live instance.
    pub(crate) fn set_view_actions(
        &mut self,
        request: &RequestContext,
        registration: TreeProviderRegistrationId,
        actions: Vec<TreeAction>,
        cx: &mut App,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        let kind = self.owned_tree_kind(registration, request)?;
        let entry = self
            .tree_registrations
            .get_mut(&registration)
            .expect("owned registration exists");
        if entry.definition.content != ViewContentKind::Tree {
            return Err(SemanticError::ContentKindMismatch);
        }
        entry.definition.actions = actions.clone();
        for view in self.live_tree_views(&kind, None) {
            view.update(cx, |tree, cx| tree.set_frame_actions(actions.clone(), cx));
        }
        Ok(())
    }

    pub(crate) fn invalidate_tree_provider(
        &mut self,
        request: &RequestContext,
        arguments: TreeInvalidationArguments,
        cx: &mut App,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        let TreeInvalidationArguments {
            registration,
            parent_id,
            window,
            key,
        } = &arguments;

        let kind = self.owned_tree_kind(*registration, request)?;
        if self
            .tree_registrations
            .get(registration)
            .is_some_and(|entry| entry.definition.content != ViewContentKind::Tree)
        {
            return Err(SemanticError::ContentKindMismatch);
        }
        let views = self.chosen_tree_views(&kind, window.as_deref(), key.as_deref(), cx)?;
        for view in views {
            view.update(cx, |tree, cx| {
                tree.invalidate(*registration, parent_id.clone(), cx)
            })
            .map_err(map_tree_error)?;
        }
        Ok(())
    }

    pub(crate) fn reveal_tree_item(
        &mut self,
        request: &RequestContext,
        arguments: TreeRevealArguments,
        cx: &mut App,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        let TreeRevealArguments {
            registration,
            id_path,
            window,
            key,
        } = arguments;

        let kind = self.owned_tree_kind(registration, request)?;
        if self
            .tree_registrations
            .get(&registration)
            .is_some_and(|entry| entry.definition.content != ViewContentKind::Tree)
        {
            return Err(SemanticError::ContentKindMismatch);
        }
        let views = self.chosen_tree_views(&kind, window.as_deref(), key.as_deref(), cx)?;
        for view in views {
            view.update(cx, |tree, cx| tree.reveal(id_path.clone(), cx));
        }
        Ok(())
    }

    pub(crate) fn unregister_tree_provider(
        &mut self,
        request: &RequestContext,
        arguments: TreeRegistrationArguments,
        cx: &mut App,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        let TreeRegistrationArguments { registration } = &arguments;

        let kind = self.owned_tree_kind(*registration, request)?;
        for view in self.live_tree_views(&kind, None) {
            view.update(cx, |tree, cx| tree.unregister_provider(*registration, cx))
                .map_err(map_tree_error)?;
        }
        for (_, view) in self.live_layout_views(&kind, None) {
            view.update(cx, |view, cx| view.clear(cx));
        }
        self.tree_registrations.remove(registration);
        Ok(())
    }

    pub(crate) fn definitions(&self) -> Vec<ViewDefinition> {
        let mut definitions = self
            .tree_registrations
            .values()
            .map(|entry| entry.definition.clone())
            .collect::<Vec<_>>();
        definitions.sort_by(|left, right| (left.order, &left.id).cmp(&(right.order, &right.id)));
        definitions
    }

    /// The view shown in the empty center, when one is registered.
    pub(crate) fn empty_center_definition(&self) -> Option<&ViewDefinition> {
        self.tree_registrations
            .values()
            .map(|entry| &entry.definition)
            .find(|definition| definition.empty_center)
    }

    /// The content of the embedded view `id` that `owner` registered.
    pub(crate) fn embedded_content(
        &self,
        id: &str,
        owner: ExtensionKey,
    ) -> Option<ViewContentKind> {
        self.tree_registrations
            .values()
            .find(|entry| entry.definition.id == id)
            .filter(|entry| {
                entry.definition.embedded
                    && (entry.identity.extension, entry.identity.lifecycle)
                        == (owner.extension, owner.lifecycle)
            })
            .map(|entry| entry.definition.content)
    }

    pub(crate) fn has_definition(&self, id: &str) -> bool {
        self.tree_registrations
            .values()
            .any(|entry| entry.definition.id == id)
    }

    pub(crate) fn owned_kind(
        &self,
        registration: TreeProviderRegistrationId,
        request: &RequestContext,
    ) -> Result<String, SemanticError> {
        let entry = self
            .tree_registrations
            .get(&registration)
            .ok_or(SemanticError::ViewRegistrationNotFound)?;
        if (entry.identity.extension, entry.identity.lifecycle)
            != (request.extension, request.lifecycle)
        {
            return Err(SemanticError::ViewRegistrationNotFound);
        }
        Ok(entry.definition.id.clone())
    }

    pub(crate) fn serve_contract(
        &mut self,
        request: &RequestContext,
        contract: ServedContract,
        trigger_characters: Vec<char>,
    ) -> Result<ProviderRegistrationId, SemanticError> {
        self.validate(request)?;
        Ok(self.providers.serve(
            request.extension,
            request.lifecycle,
            contract,
            trigger_characters,
        ))
    }

    /// Binds the requesting lifecycle to the latest registration serving
    /// `owner`'s contract `name`; None when nothing serves it.
    pub(crate) fn bind_contract_client(
        &mut self,
        request: &RequestContext,
        owner: &str,
        name: &str,
        consumer: ContractSchema,
    ) -> Result<Option<ContractClientId>, SemanticError> {
        self.validate(request)?;
        let Some(registration) = self
            .providers
            .latest_contract(owner, name)
            .map(|registration| registration.id)
        else {
            return Ok(None);
        };
        Ok(self
            .providers
            .bind(request.extension, request.lifecycle, registration, consumer))
    }

    pub(crate) fn unregister_provider(
        &mut self,
        request: &RequestContext,
        registration: ProviderRegistrationId,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        if !self
            .providers
            .unregister(registration, request.extension, request.lifecycle)
        {
            return Err(SemanticError::ProviderRegistrationNotFound);
        }
        Ok(())
    }

    /// Lets a lifecycle call the callbacks whose handles it received.
    pub(crate) fn grant_callbacks(
        &mut self,
        handles: &[knot_model::contracts::CallbackHandle],
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) {
        self.providers.grant(handles, extension, lifecycle);
    }

    pub(crate) fn providers(&self) -> &ProviderRegistry {
        &self.providers
    }

    fn owned_tree_kind(
        &self,
        registration: TreeProviderRegistrationId,
        request: &RequestContext,
    ) -> Result<String, SemanticError> {
        self.owned_kind(registration, request)
    }

    pub(crate) fn apply_tree_response(&self, response: TreeChildrenResponse, cx: &mut App) -> bool {
        let Some(entry) = self.tree_registrations.get(&response.registration) else {
            return false;
        };
        self.live_tree_views(&entry.definition.id, Some(&response.window))
            .into_iter()
            .find(|view| view.read(cx).instance_id() == response.view)
            .is_some_and(|view| view.update(cx, |tree, cx| tree.apply_response(response, cx)))
    }

    fn live_tree_views(&self, kind: &str, window: Option<&str>) -> Vec<Entity<TreeView>> {
        self.tree_views
            .get(kind)
            .into_iter()
            .flatten()
            .filter(|(candidate, _)| window.is_none_or(|window| candidate == window))
            .filter_map(|(_, view)| view.upgrade())
            .collect()
    }

    /// The live trees of `kind` a request names: those of one window, of
    /// layout members with one key, or all; one named must exist.
    fn chosen_tree_views(
        &self,
        kind: &str,
        window: Option<&str>,
        key: Option<&str>,
        cx: &App,
    ) -> Result<Vec<Entity<TreeView>>, SemanticError> {
        let mut views = self.live_tree_views(kind, window);
        views.retain(|view| key.is_none() || view.read(cx).member() == key);
        if (window.is_some() || key.is_some()) && views.is_empty() {
            return Err(SemanticError::ViewNotFound);
        }
        Ok(views)
    }

    pub(crate) fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        cx: &mut App,
    ) -> RemovedLifecycle {
        self.lifecycles.remove(&(extension, lifecycle));
        let removed = self
            .tree_registrations
            .iter()
            .filter_map(|(registration, entry)| {
                ((entry.identity.extension, entry.identity.lifecycle) == (extension, lifecycle))
                    .then_some((*registration, entry.definition.id.clone()))
            })
            .collect::<Vec<_>>();
        let mut ids = Vec::new();
        for (registration, kind) in removed {
            for view in self.live_tree_views(&kind, None) {
                view.update(cx, |tree, cx| {
                    tree.remove_lifecycle(extension, lifecycle, cx)
                });
            }
            for (_, view) in self.live_layout_views(&kind, None) {
                view.update(cx, |view, cx| view.clear(cx));
            }
            self.tree_registrations.remove(&registration);
            ids.push(kind);
        }
        RemovedLifecycle {
            view_kinds: ids,
            unheld_disposables: self.providers.remove_lifecycle(extension, lifecycle),
        }
    }
}

/// What ending a lifecycle leaves for the host to clean up.
pub(crate) struct RemovedLifecycle {
    /// The view kinds it registered.
    pub(crate) view_kinds: Vec<String>,
    /// The disposables of other lifecycles that it was the last to hold.
    pub(crate) unheld_disposables: Vec<knot_model::providers::ProviderRegistration>,
}

impl Default for ExtensionSemanticBridge {
    fn default() -> Self {
        Self::new()
    }
}

fn map_tree_error(error: TreeViewRegistrationError) -> SemanticError {
    match error {
        TreeViewRegistrationError::WrongView => SemanticError::ViewNotFound,
        TreeViewRegistrationError::ProviderInUse => SemanticError::ViewIdInUse,
        TreeViewRegistrationError::ProviderNotFound => SemanticError::ViewRegistrationNotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, TestAppContext};
    use knot_protocol::{RequestId, TreeCollapsibleState, TreeItem, TreeProviderError};

    fn request(extension: ExtensionId, lifecycle: ExtensionLifecycleId, id: u64) -> RequestContext {
        RequestContext {
            extension,
            lifecycle,
            id: RequestId::new(id),
            invocation: None,
        }
    }

    fn arguments(id: &str) -> TreeArguments {
        TreeArguments {
            id: id.into(),
            title: "Outline".into(),
            content: ViewContentKind::Tree,
            actions: Vec::new(),
            location: Slot::LeftTop,
            order: None,
            visible: true,
            new_tab: None,
            drop: None,
            embedded: false,
            empty_center: false,
            density: crate::app::tree_view::TreeDensity::Standard,
            columns: Vec::new(),
            resource_menu: true,
        }
    }

    #[gpui::test]
    fn registrations_route_to_native_owners_and_cleanup_with_the_lifecycle(
        cx: &mut TestAppContext,
    ) {
        let extension = ExtensionId::new(7);
        let lifecycle = ExtensionLifecycleId::new(3);
        let tree = cx.new(|cx| TreeView::new("example.outline", "1", cx));
        cx.update(|cx| {
            let mut bridge = ExtensionSemanticBridge::new();
            bridge
                .add_tree_view("example.outline", "1", tree.clone(), cx)
                .unwrap();
            bridge.admit_lifecycle(extension, lifecycle);

            let registration = bridge
                .register_tree_provider(
                    &request(extension, lifecycle, 1),
                    arguments("example.outline"),
                    cx,
                )
                .unwrap();
            assert!(
                tree.read(cx)
                    .owns_provider(registration, extension, lifecycle)
            );
            assert_eq!(bridge.definitions()[0].id, "example.outline");
            let generation = tree.read(cx).root_generation();
            assert!(bridge.apply_tree_response(
                TreeChildrenResponse {
                    registration,
                    window: "1".into(),
                    view: tree.read(cx).instance_id(),
                    parent_id: None,
                    generation,
                    result: Ok(vec![TreeItem {
                        id: "root".into(),
                        label: "Root".into(),
                        label_styles: Vec::new(),
                        description: None,
                        tooltip: None,
                        detail: None,
                        detail_max_lines: None,
                        bold: false,
                        loading: false,
                        icon: None,
                        collapsible_state: TreeCollapsibleState::None,
                        command: None,
                        arguments: knot_protocol::CommandArgumentValue::Null,
                        kind: knot_protocol::TreeItemKind::Item,
                        selectable: true,
                        header: false,
                        muted: false,
                        status_text: None,
                        keys: None,
                        icon_color: None,
                        badge: None,
                        actions: Vec::new(),
                        draggable: false,
                        drop_target: false,
                        resource: None,
                        pills: Vec::new(),
                        graph: None,
                        cells: Vec::new(),
                        decoration: None,
                        decoration_color: Default::default(),
                        group_style: Default::default(),
                    }]
                    .into()),
                },
                cx,
            ));

            let provider = bridge
                .serve_contract(
                    &request(extension, lifecycle, 2),
                    ServedContract {
                        owner: "knot".into(),
                        name: "completion".into(),
                        schema: std::sync::Arc::new(
                            knot_model::contracts::ContractSchema::parse(
                                r#"{"provideCompletions":{"kind":"fn","argument":{"kind":"void"},"result":{"kind":"void"}}}"#,
                            )
                            .unwrap(),
                        ),
                    },
                    Vec::new(),
                )
                .unwrap();
            assert!(bridge.providers().registration(provider).is_some());

            bridge.remove_lifecycle(extension, lifecycle, cx);
            assert_eq!(tree.read(cx).lifecycle_state(), (false, 0, false, 0));
            assert!(bridge.providers().registration(provider).is_none());
            assert!(bridge.definitions().is_empty());
            assert!(!bridge.apply_tree_response(
                TreeChildrenResponse {
                    registration,
                    window: "1".into(),
                    view: tree.read(cx).instance_id(),
                    parent_id: None,
                    generation,
                    result: Err(TreeProviderError {
                        message: "late".into(),
                    }),
                },
                cx,
            ));
        });
    }

    #[gpui::test]
    fn targeted_invalidation_touches_only_the_requested_window(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(11);
        let lifecycle = ExtensionLifecycleId::new(5);
        cx.update(|cx| {
            let mut bridge = ExtensionSemanticBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let registration = bridge
                .register_tree_provider(
                    &request(extension, lifecycle, 1),
                    arguments("example.outline"),
                    cx,
                )
                .unwrap();
            let first = cx.new(|cx| TreeView::new("example.outline", "1", cx));
            let second = cx.new(|cx| TreeView::new("example.outline", "2", cx));
            bridge
                .add_tree_view("example.outline", "1", first.clone(), cx)
                .unwrap();
            bridge
                .add_tree_view("example.outline", "2", second.clone(), cx)
                .unwrap();

            let arguments = |window: Option<&str>| TreeInvalidationArguments {
                registration,
                parent_id: None,
                window: window.map(str::to_owned),
                key: None,
            };
            let first_before = first.read(cx).root_generation();
            let second_before = second.read(cx).root_generation();
            bridge
                .invalidate_tree_provider(
                    &request(extension, lifecycle, 2),
                    arguments(Some("1")),
                    cx,
                )
                .unwrap();
            assert!(first.read(cx).root_generation() > first_before);
            assert_eq!(second.read(cx).root_generation(), second_before);

            bridge
                .invalidate_tree_provider(&request(extension, lifecycle, 3), arguments(None), cx)
                .unwrap();
            assert!(second.read(cx).root_generation() > second_before);
            assert_eq!(
                bridge.invalidate_tree_provider(
                    &request(extension, lifecycle, 4),
                    arguments(Some("missing")),
                    cx
                ),
                Err(SemanticError::ViewNotFound)
            );
        });
    }

    #[gpui::test]
    fn duplicate_ids_and_reserved_names_are_rejected(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(9);
        let lifecycle = ExtensionLifecycleId::new(4);
        cx.update(|cx| {
            let mut bridge = ExtensionSemanticBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            assert_eq!(
                bridge.register_tree_provider(
                    &request(extension, lifecycle, 1),
                    arguments("knot.explorer"),
                    cx
                ),
                Err(SemanticError::InvalidViewId)
            );
            bridge
                .register_tree_provider(
                    &request(extension, lifecycle, 2),
                    arguments("example.outline"),
                    cx,
                )
                .unwrap();
            assert_eq!(
                bridge.register_tree_provider(
                    &request(extension, lifecycle, 3),
                    arguments("example.outline"),
                    cx
                ),
                Err(SemanticError::ViewIdInUse)
            );
            assert_eq!(
                bridge.unregister_provider(
                    &request(extension, lifecycle, 4),
                    ProviderRegistrationId::new(99),
                ),
                Err(SemanticError::ProviderRegistrationNotFound)
            );
        });
    }
}
