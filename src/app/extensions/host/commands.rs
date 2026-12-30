//! Command routing: captured targets, invocation outcomes, and the context a
//! command grants its handler.

use super::*;

/// The wire name of the view `view` in the window `window`.
pub(super) fn node_target(
    window: gpui::EntityId,
    view: gpui::EntityId,
) -> knot_protocol::ViewNodeTarget {
    knot_protocol::ViewNodeTarget {
        window: knot_protocol::WindowTarget {
            window: product::window_id(window),
        },
        view: view.as_u64().to_string(),
    }
}

pub(crate) fn start_view_command(
    command: Command,
    target: ProductCommandTarget,
    handler: CommandTarget,
    completion: crate::app::CommandCompletion,
    cx: &mut App,
) -> Result<(), knot_protocol::CommandOutcome> {
    target.validate(cx)?;
    let host = entity(cx).ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
    host.update(cx, |host, cx| {
        host.start_view_command(command, target, handler, completion, cx)
    })
}

impl ProductExtensionHost {
    pub(super) fn start_view_command(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        handler: CommandTarget,
        completion: crate::app::CommandCompletion,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        let view = target
            .view
            .ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
        let active = self
            .commands
            .catalog()
            .borrow()
            .resolve_view(view, command.name.as_ref());
        if active != Some(handler)
            || !self
                .lifecycles
                .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
        {
            return Err(knot_protocol::CommandOutcome::InvalidTarget);
        }
        let buffer = self.open_target_buffer(&target, cx);
        let name = command.name.clone();
        let execution = self
            .commands
            .enqueue_extension_root(command, handler, buffer);
        self.command_targets.insert(execution.id, target.clone());
        self.view_command_handlers
            .insert(execution.id, (handler, name.clone()));
        self.drain_command_events(cx);
        cx.spawn(async move |this, cx| {
            let outcome = execution
                .completion
                .await
                .unwrap_or(knot_protocol::CommandOutcome::Cancelled);
            let outcome = cx.update(|cx| {
                let Some(host) = this.upgrade() else {
                    return knot_protocol::CommandOutcome::Cancelled;
                };
                // A dead lifecycle cancels the command even when its frame
                // was detached first; a live lifecycle with an invalid
                // target is a distinct InvalidTarget result.
                let host = host.read(cx);
                if !host
                    .lifecycles
                    .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
                {
                    return knot_protocol::CommandOutcome::Cancelled;
                }
                if let Err(invalid) = target.validate_view(cx) {
                    return invalid;
                }
                if target.view.is_none_or(|view| {
                    host.commands
                        .catalog()
                        .borrow()
                        .resolve_view(view, name.as_ref())
                        != Some(handler)
                }) {
                    return knot_protocol::CommandOutcome::Cancelled;
                }
                outcome
            });
            completion.complete(outcome);
        })
        .detach();
        Ok(())
    }
}

pub(crate) fn start_global_command(
    command: Command,
    target: ProductCommandTarget,
    handler: CommandTarget,
    completion: crate::app::CommandCompletion,
    cx: &mut App,
) -> Result<(), knot_protocol::CommandOutcome> {
    let host = entity(cx).ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
    host.update(cx, |host, cx| {
        host.start_global_command(command, target, handler, completion, cx)
    })
}

impl ProductExtensionHost {
    pub(super) fn start_global_command(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        handler: CommandTarget,
        completion: crate::app::CommandCompletion,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        use knot_protocol::CommandOutcome;

        target.validate(cx)?;
        if target.window(cx).is_none() {
            return Err(CommandOutcome::InvalidTarget);
        }
        let name = command.name.clone();
        if self.commands.catalog().borrow().resolve(name.as_ref())
            != Ok(CommandTargetKind::Extension(handler))
            || !self
                .lifecycles
                .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
        {
            return Err(CommandOutcome::Cancelled);
        }
        let buffer = self.open_target_buffer(&target, cx);
        let execution = self
            .commands
            .enqueue_extension_root(command, handler, buffer);
        self.command_targets.insert(execution.id, target.clone());
        self.drain_command_events(cx);
        cx.spawn(async move |this, cx| {
            let outcome = execution
                .completion
                .await
                .unwrap_or(CommandOutcome::Cancelled);
            // The handler's own failure is logged even when a target that
            // closed meanwhile replaces it below.
            completion.log_user_outcome(&outcome);
            let outcome = cx.update(|cx| {
                if target.window(cx).is_none() {
                    return CommandOutcome::InvalidTarget;
                }
                if let Err(invalid) = target.validate(cx) {
                    return invalid;
                }
                let Some(host) = this.upgrade() else {
                    return CommandOutcome::Cancelled;
                };
                let host = host.read(cx);
                if !host
                    .lifecycles
                    .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
                    || host.commands.catalog().borrow().resolve(name.as_ref())
                        != Ok(CommandTargetKind::Extension(handler))
                {
                    CommandOutcome::Cancelled
                } else {
                    outcome
                }
            });
            completion.complete(outcome);
        })
        .detach();
        Ok(())
    }
}

pub(super) fn complete_nested_command(
    host: &Entity<ProductExtensionHost>,
    child: CommandInvocationId,
    outcome: knot_protocol::CommandOutcome,
    cx: &mut App,
) {
    host.update(cx, |host, cx| {
        host.commands.complete(child, outcome);
        host.drain_command_events(cx);
    });
}

pub(super) fn route_nested_command(
    request: knot_protocol::RequestContext,
    command: Command,
    sender: crate::app::commands::extension::CommandReply,
    cx: &mut App,
) {
    use knot_protocol::{CommandInvokeDispatch, CommandOutcome};
    let mut reply = Some(sender);

    let Some(host) = entity(cx) else { return };
    let parent = request.invocation.expect("nested invocation");
    if let Err(outcome) = host
        .read(cx)
        .commands
        .admit_child(parent, (request.extension, request.lifecycle))
    {
        let _ = reply
            .take()
            .unwrap()
            .send(Ok(CommandInvokeDispatch::Outcome { outcome }));
        return;
    }
    let target = host
        .read(cx)
        .commands
        .root_of(parent)
        .and_then(|root| host.read(cx).command_targets.get(&root).cloned());
    let Some(target) = target else {
        let _ = reply
            .take()
            .unwrap()
            .send(Ok(CommandInvokeDispatch::Outcome {
                outcome: CommandOutcome::Cancelled,
            }));
        return;
    };
    let (completion, receiver) = crate::app::CommandCompletion::new();
    let claim = dispatch_to_captured_target(&command, &target, completion, cx);
    let (response, child) = host.update(cx, |host, cx| {
        let routed = match &claim {
            CommandClaim::Extension { handler, .. } => RoutedCommandTarget::Extension(*handler),
            _ => RoutedCommandTarget::Window,
        };
        let (response, child) =
            host.commands
                .handle_routed_child(&request, command.clone(), routed, &mut reply);
        if let (
            CommandClaim::Extension {
                handler,
                view: Some(_),
            },
            Some(child),
        ) = (&claim, child)
        {
            host.view_command_handlers
                .insert(child, (*handler, command.name.clone()));
        }
        host.drain_command_events(cx);
        (response, child)
    });
    if let Some(response) = response {
        let _ = reply.take().unwrap().send(response);
    }
    let Some(child) = child else { return };
    match claim {
        CommandClaim::Declined => {
            complete_nested_command(&host, child, CommandOutcome::Unavailable, cx)
        }
        CommandClaim::Finished(outcome) => complete_nested_command(&host, child, outcome, cx),
        CommandClaim::Pending(start) => match start(cx) {
            Err(outcome) => complete_nested_command(&host, child, outcome, cx),
            Ok(()) => {
                cx.spawn(async move |cx| {
                    let outcome = receiver.await.unwrap_or(CommandOutcome::Cancelled);
                    host.update(cx, |host, cx| {
                        host.commands.complete(child, outcome);
                        host.drain_command_events(cx);
                    });
                })
                .detach();
            }
        },
        CommandClaim::Extension { .. } => {}
    }
}

impl ProductExtensionHost {
    pub(super) fn context_target(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<&ProductCommandTarget, handlers::AccessError> {
        use handlers::AccessError;
        let root = self.commands.authorize_context(request, explicit)?;
        let target = self
            .command_targets
            .get(&root)
            .ok_or(AccessError::InvalidTarget)?;
        target
            .validate(cx)
            .map_err(|_| AccessError::InvalidTarget)?;
        Ok(target)
    }

    pub(super) fn contextual_buffer(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<Option<knot_protocol::BufferHandle>, handlers::AccessError> {
        self.context_target(request, explicit, cx)?;
        Ok(self.commands.captured_buffer(request.invocation.unwrap()))
    }

    pub(super) fn contextual_selected_tree_item(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<Option<String>, handlers::ContextError> {
        use crate::app::workbench::ExtensionView;
        let view = self.contextual_extension_view(request, explicit, cx)?;
        match view {
            ExtensionView::Tree(_) => Ok(view.selected_tree_item(cx)),
            ExtensionView::Layout(..) => Err(handlers::ContextError::UnsupportedOperation),
        }
    }

    /// The contributed view a view-scoped command handler was admitted for.
    pub(super) fn contextual_extension_view(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<ExtensionView, handlers::ContextError> {
        use handlers::{AccessError, ContextError};
        let target = self.context_target(request, explicit, cx)?;
        let (handler, name) = self
            .view_command_handlers
            .get(&request.invocation.unwrap())
            .ok_or(ContextError::UnsupportedOperation)?;
        let view = target.view.ok_or(ContextError::UnsupportedOperation)?;
        if self
            .commands
            .catalog()
            .borrow()
            .resolve_view(view, name.as_ref())
            != Some(*handler)
        {
            return Err(AccessError::InvalidTarget.into());
        }
        let Some(crate::app::workbench::CommandView::Extension(extension)) =
            target.command_view(cx)
        else {
            return Err(AccessError::InvalidTarget.into());
        };
        if extension.instance_id(cx) != view {
            return Err(AccessError::InvalidTarget.into());
        }
        Ok(extension)
    }

    pub(super) fn drain_command_events(&mut self, cx: &mut Context<Self>) {
        loop {
            let events = self.commands.drain_events().collect::<Vec<_>>();
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    ExtensionCommandEvent::CancelExtension {
                        extension,
                        lifecycle,
                        invocation,
                    } => {
                        self.cancel_transients(extension, lifecycle, Some(invocation), cx);
                        let _ = self
                            .pool
                            .cancel_command(ExtensionKey::new(extension, lifecycle), invocation);
                    }
                    ExtensionCommandEvent::DispatchExtension {
                        root,
                        mut invocation,
                        buffer,
                    } => {
                        invocation.capture = self.command_targets.get(&root).map(|target| {
                            Box::new(knot_protocol::CommandCapture {
                                authority: root,
                                window: product::window_id(target.window.entity_id()),
                                view: target.view.map(|view| format!("{view:?}")),
                                view_target: target.tab.map(|tab| {
                                    Box::new(knot_protocol::PresentationTarget {
                                        pane: knot_protocol::PaneTarget {
                                            window: knot_protocol::WindowTarget {
                                                window: product::window_id(
                                                    target.window.entity_id(),
                                                ),
                                            },
                                            workbench: target
                                                .workbench
                                                .entity_id()
                                                .as_u64()
                                                .to_string(),
                                            pane: tab.pane.value().to_string(),
                                        },
                                        tab: tab.tab.value().to_string(),
                                        presentation: tab.presentation.value().to_string(),
                                    })
                                }),
                                tool: target.extension_tool_id(cx),
                                resource: target.resource.clone(),
                                editor: matches!(
                                    target.command_view(cx),
                                    Some(crate::app::workbench::CommandView::Editor(_))
                                ),
                                focused_view: target.leaf.map(|leaf| {
                                    Box::new(node_target(target.window.entity_id(), leaf))
                                }),
                                view_chain: target
                                    .view_chain(cx)
                                    .into_iter()
                                    .skip(1)
                                    .map(|view| node_target(target.window.entity_id(), view))
                                    .collect(),
                                active_editor: target
                                    .active_editor
                                    .as_ref()
                                    .and_then(gpui::WeakEntity::upgrade)
                                    .map(|editor| {
                                        Box::new(node_target(
                                            target.window.entity_id(),
                                            editor.entity_id(),
                                        ))
                                    }),
                            })
                        });
                        let id = invocation.id;
                        let key = ExtensionKey::new(invocation.extension, invocation.lifecycle);
                        let Ok(execution) = self.pool.invoke_command(key, invocation, buffer)
                        else {
                            self.commands
                                .complete(id, knot_protocol::CommandOutcome::Unavailable);
                            continue;
                        };
                        cx.spawn(async move |this, cx| {
                            let outcome = execution
                                .await
                                .unwrap_or(knot_protocol::CommandOutcome::Cancelled);
                            let _ = this.update(cx, |this, cx| {
                                let outcome =
                                    this.validate_view_command_outcome(id, root, outcome, cx);
                                this.commands.complete(id, outcome);
                                if id == root {
                                    this.command_targets.remove(&root);
                                    this.view_command_handlers.remove(&root);
                                }
                                this.drain_command_events(cx);
                            });
                        })
                        .detach();
                    }
                }
            }
        }
        self.view_command_handlers
            .retain(|invocation, _| self.commands.contains_invocation(*invocation));
        self.refresh_storage_callers();
    }

    pub(super) fn validate_view_command_outcome(
        &self,
        invocation: CommandInvocationId,
        root: CommandInvocationId,
        outcome: knot_protocol::CommandOutcome,
        cx: &App,
    ) -> knot_protocol::CommandOutcome {
        use knot_protocol::CommandOutcome;

        if invocation == root {
            return outcome;
        }
        let Some((handler, name)) = self.view_command_handlers.get(&invocation) else {
            return outcome;
        };
        let Some(target) = self.command_targets.get(&root) else {
            return CommandOutcome::InvalidTarget;
        };
        if let Err(invalid) = target.validate(cx) {
            return invalid;
        }
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
            || target.view.is_none_or(|view| {
                self.commands
                    .catalog()
                    .borrow()
                    .resolve_view(view, name.as_ref())
                    != Some(*handler)
            })
        {
            CommandOutcome::Cancelled
        } else {
            outcome
        }
    }

    pub(super) fn open_target_buffer(
        &mut self,
        target: &ProductCommandTarget,
        cx: &mut Context<Self>,
    ) -> Option<knot_protocol::BufferHandle> {
        if target.view.is_some() {
            return None;
        }
        let crate::app::workbench::CommandView::Editor(editor) = target.command_view(cx)? else {
            return None;
        };
        let model = editor.read(cx).model().clone();
        Some(self.track_buffer(&model, cx))
    }

    /// Wait for the command tree `invocation` belongs to to settle; `None`
    /// when it already has.
    pub(crate) fn watch_command_settle(
        &mut self,
        invocation: CommandInvocationId,
    ) -> Option<tokio::sync::oneshot::Receiver<knot_protocol::CommandOutcome>> {
        self.commands.watch_root_settle(invocation)
    }
}
