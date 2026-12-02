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
    AccessError, ReplaceViewTextArguments, TreeArguments, TreeInvalidationArguments,
    TreeRegistrationArguments, TreeRevealArguments,
};
use crate::app::workbench::Slot;
use knot_protocol::declarations::HostError;

use crate::app::{
    layout_view::LayoutView,
    text_view::TextView,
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
}

struct TreeRegistration {
    definition: ViewDefinition,
    identity: TreeProviderIdentity,
    /// Last text pushed for a text frame, retained so windows created later
    /// still present current content without another JavaScript turn.
    text: Option<String>,
    /// The language a text frame's content is highlighted as.
    language: Option<String>,
    /// Whether a text frame shows the editor gutter.
    gutter: bool,
    /// Whether a text frame shows its end after each replacement.
    follow: bool,
    /// A tree's command that runs when a row is dropped onto another.
    drop: Option<String>,
    /// What the last update to every window set on a layout, which windows
    /// created later start with.
    layout: RetainedLayout,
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
    text_views: HashMap<String, Vec<(String, WeakEntity<TextView>)>>,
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
            text_views: HashMap::new(),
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
            view.update(cx, |tree, cx| {
                tree.register_provider(&kind, registration.identity, actions, cx)?;
                tree.set_drop_command(drop);
                Ok(())
            })?;
        }
        self.tree_views
            .entry(kind)
            .or_default()
            .push((window.into(), view.downgrade()));
        Ok(())
    }

    /// Attach a native text instance, seeding it with the last pushed content,
    /// the registration's language, and whether it shows the gutter.
    pub(crate) fn add_text_view(
        &mut self,
        kind: impl Into<String>,
        window: impl Into<String>,
        view: Entity<TextView>,
        cx: &mut App,
    ) {
        let kind = kind.into();
        if let Some(registration) = self
            .tree_registrations
            .values()
            .find(|entry| entry.definition.id == kind)
        {
            let (gutter, follow) = (registration.gutter, registration.follow);
            view.update(cx, |view, cx| {
                view.set_show_gutter(gutter, cx);
                view.set_follow(follow);
            });
            if let Some(text) = registration.text.clone() {
                view.update(cx, |view, cx| view.replace_text(&text, cx));
            }
            if let Some(language) = registration.language.clone() {
                let model = view.read(cx).model().clone();
                crate::app::languages::set_language(&model, language, cx);
            }
        }
        self.text_views
            .entry(kind)
            .or_default()
            .push((window.into(), view.downgrade()));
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
        for views in self.text_views.values_mut() {
            views.retain(|(_, candidate)| {
                candidate
                    .upgrade()
                    .is_some_and(|entity| entity.read(cx).instance_id() != view)
            });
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
            language,
            gutter,
            new_tab,
            drop,
            embedded,
            follow,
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
            title,
            content,
            actions: actions.clone(),
            location,
            order: order.try_into().expect("view order fits usize"),
            visible,
            new_tab,
            badge: None,
            embedded,
        };
        if content == ViewContentKind::Tree {
            for view in self.live_tree_views(&id, None) {
                view.update(cx, |tree, cx| {
                    tree.register_provider(&id, identity, actions.clone(), cx)?;
                    tree.set_drop_command(drop.clone());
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
                text: None,
                language,
                gutter,
                follow,
                drop,
                layout: RetainedLayout::default(),
            },
        );
        Ok(registration)
    }

    pub(crate) fn replace_view_text(
        &mut self,
        request: &RequestContext,
        arguments: ReplaceViewTextArguments,
        cx: &mut App,
    ) -> Result<(), SemanticError> {
        self.validate(request)?;
        let ReplaceViewTextArguments {
            registration,
            text,
            window,
        } = arguments;
        let kind = self.owned_tree_kind(registration, request)?;
        let entry = self
            .tree_registrations
            .get_mut(&registration)
            .expect("owned registration exists");
        if entry.definition.content != ViewContentKind::Text {
            return Err(SemanticError::ContentKindMismatch);
        }
        entry.text = Some(text.clone());
        let views = self.live_text_views(&kind, window.as_deref());
        if window.is_some() && views.is_empty() {
            return Err(SemanticError::ViewNotFound);
        }
        for view in views {
            view.update(cx, |view, cx| view.replace_text(&text, cx));
        }
        Ok(())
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
        } = &arguments;

        let kind = self.owned_tree_kind(*registration, request)?;
        if self
            .tree_registrations
            .get(registration)
            .is_some_and(|entry| entry.definition.content != ViewContentKind::Tree)
        {
            return Err(SemanticError::ContentKindMismatch);
        }
        let views = self.live_tree_views(&kind, window.as_deref());
        if window.is_some() && views.is_empty() {
            return Err(SemanticError::ViewNotFound);
        }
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
        } = arguments;

        let kind = self.owned_tree_kind(registration, request)?;
        if self
            .tree_registrations
            .get(&registration)
            .is_some_and(|entry| entry.definition.content != ViewContentKind::Tree)
        {
            return Err(SemanticError::ContentKindMismatch);
        }
        let views = self.live_tree_views(&kind, window.as_deref());
        if window.is_some() && views.is_empty() {
            return Err(SemanticError::ViewNotFound);
        }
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
        let mut applied = false;
        for view in self.live_tree_views(&entry.definition.id, Some(&response.window)) {
            applied |= view.update(cx, |tree, cx| tree.apply_response(response.clone(), cx));
        }
        applied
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

    fn live_text_views(&self, kind: &str, window: Option<&str>) -> Vec<Entity<TextView>> {
        self.text_views
            .get(kind)
            .into_iter()
            .flatten()
            .filter(|(candidate, _)| window.is_none_or(|window| candidate == window))
            .filter_map(|(_, view)| view.upgrade())
            .collect()
    }

    pub(crate) fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        cx: &mut App,
    ) -> Vec<String> {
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
            for view in self.live_text_views(&kind, None) {
                view.update(cx, |view, cx| view.replace_text("", cx));
            }
            for (_, view) in self.live_layout_views(&kind, None) {
                view.update(cx, |view, cx| view.clear(cx));
            }
            self.tree_registrations.remove(&registration);
            ids.push(kind);
        }
        self.providers.remove_lifecycle(extension, lifecycle);
        ids
    }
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
    use crate::app::text_view::TextView;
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
            language: None,
            gutter: false,
            new_tab: None,
            drop: None,
            embedded: false,
            follow: false,
        }
    }

    fn text_arguments(id: &str) -> TreeArguments {
        TreeArguments {
            id: id.into(),
            title: "Log".into(),
            content: ViewContentKind::Text,
            actions: Vec::new(),
            location: Slot::BottomLeft,
            order: None,
            visible: true,
            language: None,
            gutter: false,
            new_tab: None,
            drop: None,
            embedded: false,
            follow: false,
        }
    }

    fn replace(
        registration: TreeProviderRegistrationId,
        text: &str,
        window: Option<&str>,
    ) -> ReplaceViewTextArguments {
        ReplaceViewTextArguments {
            registration,
            text: text.into(),
            window: window.map(str::to_owned),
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
                        muted: false,
                        status_text: None,
                        badge: None,
                        actions: Vec::new(),
                        draggable: false,
                        drop_target: false,
                        resource: None,
                    }]),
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
    fn text_frames_retain_last_text_and_target_windows(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(12);
        let lifecycle = ExtensionLifecycleId::new(6);
        cx.update(|cx| {
            let mut bridge = ExtensionSemanticBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let registration = bridge
                .register_tree_provider(
                    &request(extension, lifecycle, 1),
                    text_arguments("example.log"),
                    cx,
                )
                .unwrap();
            let first = cx.new(|cx| TextView::new("example.log", "1", cx));
            bridge.add_text_view("example.log", "1", first.clone(), cx);
            bridge
                .replace_view_text(
                    &request(extension, lifecycle, 2),
                    replace(registration, "hello", None),
                    cx,
                )
                .unwrap();
            assert_eq!(first.read(cx).text(cx), "hello");

            // A window created after the push receives the retained text.
            let second = cx.new(|cx| TextView::new("example.log", "2", cx));
            bridge.add_text_view("example.log", "2", second.clone(), cx);
            assert_eq!(second.read(cx).text(cx), "hello");

            bridge
                .replace_view_text(
                    &request(extension, lifecycle, 3),
                    replace(registration, "only first", Some("1")),
                    cx,
                )
                .unwrap();
            assert_eq!(first.read(cx).text(cx), "only first");
            assert_eq!(second.read(cx).text(cx), "hello");
            assert_eq!(
                bridge.replace_view_text(
                    &request(extension, lifecycle, 4),
                    replace(registration, "missing", Some("missing")),
                    cx,
                ),
                Err(SemanticError::ViewNotFound)
            );

            let tree = bridge
                .register_tree_provider(
                    &request(extension, lifecycle, 5),
                    arguments("example.outline"),
                    cx,
                )
                .unwrap();
            assert_eq!(
                bridge.replace_view_text(
                    &request(extension, lifecycle, 6),
                    replace(tree, "wrong kind", None),
                    cx,
                ),
                Err(SemanticError::ContentKindMismatch)
            );
            assert_eq!(
                bridge.invalidate_tree_provider(
                    &request(extension, lifecycle, 7),
                    TreeInvalidationArguments {
                        registration,
                        parent_id: None,
                        window: None,
                    },
                    cx,
                ),
                Err(SemanticError::ContentKindMismatch)
            );

            bridge.remove_lifecycle(extension, lifecycle, cx);
            assert_eq!(first.read(cx).text(cx), "");
            assert_eq!(second.read(cx).text(cx), "");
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
