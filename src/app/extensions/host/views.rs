//! Contributed views: tool windows, trees, layouts, and their presentation.

use super::*;

/// The definitions that get a tool window, which excludes embedded and
/// empty-center views.
pub(crate) fn view_definitions(cx: &App) -> Vec<crate::app::extensions::semantics::ViewDefinition> {
    entity(cx)
        .map(|host| {
            let mut definitions = host.read(cx).semantics.definitions();
            definitions.retain(|definition| !definition.embedded && !definition.empty_center);
            definitions
        })
        .unwrap_or_default()
}

/// The definitions that get a tool window in a window holding `roots`.
pub(crate) fn view_definitions_in(
    roots: &[knot_model::resource::ResourceUri],
    cx: &App,
) -> Vec<crate::app::extensions::semantics::ViewDefinition> {
    let owners = crate::app::folder_config::owner_scope(cx);
    let mut definitions = view_definitions(cx);
    definitions.retain(|definition| owners.visible_in(definition.owner, roots));
    definitions
}

/// Close the composite tabs of folder configurations that `window`, now
/// holding `roots`, no longer shows.
pub(crate) fn close_hidden_composites(
    window: &str,
    roots: &[knot_model::resource::ResourceUri],
    cx: &mut App,
) {
    let Some(host) = entity(cx) else { return };
    let owners = crate::app::folder_config::owner_scope(cx);
    host.update(cx, |host, cx| {
        host.close_composites_hidden_in(window, roots, &owners, cx)
    });
}

/// The ID of the view registered for the empty center, when there is one.
pub(crate) fn empty_center_view(cx: &App) -> Option<String> {
    let host = entity(cx)?;
    let definition = host.read(cx).semantics.empty_center_definition()?;
    Some(definition.id.clone())
}

/// Attach one native view instance to its definition and command catalog.
/// Returns false when the definition disappeared before attachment.
pub(crate) fn attach_view_instance(
    stable_id: String,
    window_id: String,
    view: ExtensionView,
    cx: &mut App,
) -> bool {
    let Some(host) = entity(cx) else { return false };
    host.update(cx, |host, cx| {
        host.attach_view(stable_id, window_id, view, cx)
    })
}

impl ProductExtensionHost {
    /// Replace the layout and toolbar of a layout view in the window the
    /// arguments name, or in every window, and remember them for windows
    /// created later when they name none.
    pub(crate) fn update_layout_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::UpdateViewArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::LayoutViewError> {
        let handlers::UpdateViewArguments {
            registration,
            layout,
            toolbar,
            window,
        } = arguments;
        let kind = self.semantics.owned_layout_kind(registration, request)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let views = self.semantics.live_layout_views(&kind, window.as_deref());
        if window.is_some() && views.is_empty() {
            return Err(crate::app::extensions::semantics::SemanticError::ViewNotFound.into());
        }
        // A layout that cannot be built changes nothing, whatever windows
        // are open.
        // A web view shows in one place, so a layout holding one names its
        // window.
        if let Some(layout) = &layout
            && self
                .composite_spec(owner, Some(&kind), layout.clone(), &*cx)?
                .has_web_views()
            && window.is_none()
        {
            return Err(handlers::AccessError::InvalidTarget.into());
        }
        for (window, view) in views {
            self.push_layout(
                owner,
                &kind,
                &window,
                &view,
                layout.as_ref(),
                toolbar.clone(),
                cx,
            )?;
        }
        if window.is_none() {
            self.semantics.retain_layout(registration, layout, toolbar);
        }
        Ok(())
    }

    /// Show a layout view in `window` what the package last set in every
    /// window.
    pub(super) fn apply_retained_layout(
        &mut self,
        kind: &str,
        window: &str,
        cx: &mut Context<Self>,
    ) {
        let Some((owner, retained)) = self.semantics.retained_layout(kind) else {
            return;
        };
        if retained.layout.is_none() && retained.toolbar.is_none() {
            return;
        }
        for (window, view) in self.semantics.live_layout_views(kind, Some(window)) {
            let _ = self.push_layout(
                owner,
                kind,
                &window,
                &view,
                retained.layout.as_ref(),
                retained.toolbar.clone(),
                cx,
            );
        }
    }
}

/// Give a layout view attached to a window what the package last set in every
/// window.
pub(crate) fn apply_retained_layout(kind: String, window: String, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| {
        host.apply_retained_layout(&kind, &window, cx)
    });
}

impl ProductExtensionHost {
    /// Replace what one layout view shows, and bind the contributed views its
    /// new layout added.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_layout(
        &mut self,
        owner: ExtensionKey,
        kind: &str,
        window: &str,
        view: &Entity<crate::app::layout_view::LayoutView>,
        layout: Option<&composites::LayoutWire>,
        toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::LayoutViewError> {
        let spec = layout
            .map(|layout| self.composite_spec(owner, Some(kind), layout.clone(), &*cx))
            .transpose()?;
        if spec
            .as_ref()
            .is_some_and(|spec| !view.read(cx).places_web_views(spec, cx))
        {
            return Err(handlers::OpenError::WebViewInUse.into());
        }
        let attached = product::operations::update_layout_view(window, view, spec, toolbar, cx);
        for hosted in attached {
            let hosted_kind = hosted.kind(cx);
            self.attach_view(hosted_kind, window.to_owned(), hosted, cx);
        }
        Ok(())
    }

    /// Attach a native view instance to the definition `stable_id` names.
    pub(crate) fn attach_view(
        &mut self,
        stable_id: String,
        window_id: String,
        view: ExtensionView,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.semantics.has_definition(&stable_id) {
            return false;
        }
        let view_id = view.instance_id(cx);
        if self
            .commands
            .catalog()
            .borrow_mut()
            .bind_view(&stable_id, view_id)
            .is_err()
        {
            return false;
        }
        let attached = match &view {
            ExtensionView::Tree(tree) => self
                .semantics
                .add_tree_view(stable_id, window_id, tree.clone(), cx)
                .is_ok(),
            ExtensionView::Layout(layout, _) => {
                self.semantics
                    .add_layout_view(stable_id, window_id, layout.clone());
                true
            }
        };
        if !attached {
            self.commands.catalog().borrow_mut().remove_view(view_id);
            return false;
        }
        true
    }
}

pub(crate) fn detach_view_instance(view: ViewId, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| {
        host.semantics.remove_tree_view(view, cx);
        host.commands.catalog().borrow_mut().remove_view(view);
    });
}

pub(crate) fn route_tree_event(event: &TreeViewEvent, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| host.handle_tree_event(event, cx));
}

impl ProductExtensionHost {
    pub(super) fn handle_tree_event(&mut self, event: &TreeViewEvent, cx: &mut Context<Self>) {
        match event {
            TreeViewEvent::RequestChildren { provider, request } => {
                let key = ExtensionKey::new(provider.extension, provider.lifecycle);
                let fallback = request.clone();
                match self.pool.request_tree_children(key, request.clone()) {
                    Ok(execution) => {
                        cx.spawn(async move |this, cx| {
                            let response = execution.await.unwrap_or_else(|error| {
                                knot_protocol::TreeChildrenResponse {
                                    registration: fallback.registration,
                                    window: fallback.window.clone(),
                                    view: fallback.view,
                                    parent_id: fallback.parent_id.clone(),
                                    generation: fallback.generation,
                                    result: Err(knot_protocol::TreeProviderError {
                                        message: error.to_string(),
                                    }),
                                }
                            });
                            let _ = this.update(cx, |this, cx| {
                                this.semantics.apply_tree_response(response, cx);
                            });
                        })
                        .detach();
                    }
                    Err(error) => {
                        self.semantics.apply_tree_response(
                            knot_protocol::TreeChildrenResponse {
                                registration: fallback.registration,
                                window: fallback.window.clone(),
                                view: fallback.view,
                                parent_id: fallback.parent_id.clone(),
                                generation: fallback.generation,
                                result: Err(knot_protocol::TreeProviderError {
                                    message: error.to_string(),
                                }),
                            },
                            cx,
                        );
                    }
                }
            }
            TreeViewEvent::InvokeCommand {
                provider,
                command,
                arguments,
                window,
                view,
                resource,
                started,
            } => {
                if !self
                    .lifecycles
                    .contains(&ExtensionKey::new(provider.extension, provider.lifecycle))
                {
                    return;
                }
                // The tree must still have focus in its session.
                let Some(target) = product::find_window(window, cx).map(|window| {
                    window.update(cx, |window, cx| {
                        window.capture_row_target(resource.clone(), cx)
                    })
                }) else {
                    return;
                };
                if target.view != Some(*view) {
                    return;
                }
                let dispatcher = cx.global::<ApplicationProductCommands>().0.clone();
                let execution = dispatcher.update(cx, |dispatcher, cx| {
                    dispatcher.dispatch(
                        Command {
                            name: command.clone().into(),
                            arguments: arguments.clone(),
                        },
                        target,
                        cx,
                    )
                });
                if let Some(started) = started {
                    started(execution.completion, cx);
                }
            }
            TreeViewEvent::SelectionChanged {
                provider,
                window,
                view,
                key,
                selected,
            } => {
                let change = crate::app::extensions::semantics::TreeSelection {
                    window: window.clone(),
                    instance: *view,
                    key: key.clone(),
                    id: selected.clone(),
                };
                if self
                    .semantics
                    .tree_selection_changed(provider.registration, change)
                {
                    let _ = self.pool.dispatch_editor_event(
                        ExtensionKey::new(provider.extension, provider.lifecycle),
                        provider.registration.value(),
                        knot_protocol::EditorEvent::TreeSelectionChanged,
                    );
                }
            }
            // The window owning the tree handles its menu's focus.
            TreeViewEvent::ContextMenuOpened | TreeViewEvent::ContextMenuClosed => {}
        }
    }

    pub(crate) fn register_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::ViewArguments,
        cx: &mut Context<Self>,
    ) -> Result<
        knot_protocol::TreeProviderRegistrationId,
        crate::app::extensions::semantics::SemanticError,
    > {
        let id = arguments.id.clone();
        let title = arguments.title.clone();
        let tool_window = arguments.placement.location != handlers::ViewLocation::EmptyCenter;
        let registration = self
            .semantics
            .register_tree_provider(request, arguments, cx)?;
        {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            catalog.declare_view_kind(&id);
        }
        if tool_window {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            let _ = catalog.register_native(
                crate::app::commands::dispatch::tool_toggle_command(&id).into(),
                crate::app::commands::catalog::CommandMetadata {
                    title: format!("Toggle {title}"),
                    description: Some(format!("Show and focus {title}, or hide it when focused.")),
                    palette: true,
                    keywords: Vec::new(),
                    icon: None,
                    when: Default::default(),
                    opens: false,
                },
            );
        }
        if cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>() {
            let _ = cx
                .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .declare_extension_kind(&id);
        }
        cx.notify();
        Ok(registration)
    }

    pub(crate) fn unregister_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::TreeRegistrationArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        let id = self.semantics.owned_kind(arguments.registration, request)?;
        self.semantics
            .unregister_tree_provider(request, arguments, cx)?;
        self.remove_view_kind(&id, cx);
        cx.notify();
        Ok(())
    }

    pub(super) fn remove_view_kind(&mut self, id: &str, cx: &mut App) {
        {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            catalog.remove_view_kind(id);
            catalog.unregister_native(&crate::app::commands::dispatch::tool_toggle_command(id));
        }
        if cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>()
            && cx
                .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .remove_extension_kind(id)
        {
            crate::app::commands::keymaps::rebuild(cx);
        }
    }

    /// Start an inline edit in the tree view `arguments.registration`
    /// contributes to the window the command runs in.
    pub(crate) fn begin_tree_edit(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::TreeEditArguments,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            crate::app::tree_view::EditSession,
            gpui::WeakEntity<crate::app::tree_view::TreeView>,
        ),
        handlers::TreeEditError,
    > {
        use handlers::{AccessError, TreeEditError};
        use knot_model::tree::EditTarget;
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(request.extension, request.lifecycle))
        {
            return Err(AccessError::Cancelled.into());
        }
        let handlers::TreeEditArguments {
            registration,
            new_row,
            id,
            value,
            selection,
            icon,
            session,
        } = arguments;
        let kind = self.semantics.owned_kind(registration, request)?;
        let knot_window = self.transient_session(request, None, cx)?;
        let (tree, handle) = knot_window
            .read(cx)
            .contributed_tree(&kind)
            .ok_or(crate::app::extensions::semantics::SemanticError::ViewNotFound)?;
        let selection = selection.and_then(|range| {
            let range = range.map(|unit| unit.saturating_size());
            knot_model::matching::byte_ranges(&value, &[range]).pop()
        });
        let target = if new_row {
            EditTarget::New { parent: id, icon }
        } else {
            EditTarget::Label(id)
        };
        let weak = tree.downgrade();
        let session = handle
            .update(cx, |_, window, cx| {
                tree.update(cx, |tree, cx| {
                    tree.begin_edit(target, value, selection, session.is_some(), window, cx)
                })
            })
            .map_err(|_| AccessError::InvalidTarget)?
            .ok_or(TreeEditError::ItemNotFound)?;
        // The command that started the edit waits for it, so the keys typed
        // meanwhile belong to the field.
        knot_window.update(cx, |knot_window, cx| knot_window.release_key_hold_now(cx));
        Ok((session, weak))
    }

    /// Show, hide, or focus a live registration in all windows or in
    /// one explicit window. Programmatic presentation never publishes defaults.
    pub(crate) fn set_view_badge(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::ViewBadgeArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        let id = self
            .semantics
            .set_view_badge(request, arguments.registration, arguments.badge)?;
        for window in product::windows(cx) {
            window.update(cx, |window, cx| {
                window.set_contributed_view_badge(&id, arguments.badge, cx)
            });
        }
        Ok(())
    }

    pub(crate) fn present_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        registration: knot_protocol::TreeProviderRegistrationId,
        window: Option<&str>,
        action: crate::app::extensions::semantics::ViewPresentation,
        member: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        use handlers::AccessError;
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(request.extension, request.lifecycle))
        {
            return Err(AccessError::Cancelled.into());
        }
        let id = self.semantics.owned_kind(registration, request)?;
        let windows = match window {
            Some(window) => {
                vec![product::find_window(window, cx).ok_or(AccessError::InvalidTarget)?]
            }
            None => product::windows(cx),
        };
        for window in windows {
            window.update(cx, |window, cx| match action {
                crate::app::extensions::semantics::ViewPresentation::Show => {
                    window.set_contributed_view_visible(&id, true, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Hide => {
                    window.set_contributed_view_visible(&id, false, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Focus => {
                    window.focus_contributed_view(&id, member, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Toggle => {
                    window.toggle_tool(&id, cx);
                }
            });
        }
        // A command-invoked presentation change is an explicit user arrangement,
        // so it becomes the fresh-window default. Activation and callbacks never
        // publish.
        if request.invocation.is_some() {
            self.publish_command_layout(request, cx);
        }
        Ok(())
    }

    /// Publish the invoking window's arrangement after a command-invoked show,
    /// hide, or focus.
    pub(super) fn publish_command_layout(
        &self,
        request: &knot_protocol::RequestContext,
        cx: &mut Context<Self>,
    ) {
        let Ok(target) = self.operation_window(request, cx) else {
            return;
        };
        let Some(window) = product::find_window(&target.window, cx) else {
            return;
        };
        window.update(cx, |window, cx| window.publish_tool_layout(cx));
    }
}
