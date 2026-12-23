//! Foreground coordination of exact tab and destination identities.

use super::*;
use crate::app::workbench::{TabMoveCapture, TabMoveDestination};
use knot_protocol::CommandOutcome;

#[derive(Clone)]
pub(super) struct TabRelocationSource {
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) tab: TabMoveCapture,
    /// The stable ID of a terminal's home container.
    pub(super) home: Option<String>,
}

#[derive(Clone)]
pub(super) struct TabRelocationDestination {
    pub(super) window: WeakEntity<KnotWindow>,
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) tab: TabMoveDestination,
}

impl KnotWindow {
    pub(super) fn capture_tab_relocation(
        &self,
        pane: PaneId,
        tab: TabId,
        cx: &App,
    ) -> Option<TabRelocationSource> {
        let workbench = self.workbench.read(cx);
        Some(TabRelocationSource {
            workbench: self.workbench.downgrade(),
            tab: workbench.capture_tab_move(pane, tab)?,
            home: workbench.tab(pane, tab)?.home().map(str::to_owned),
        })
    }

    fn relocation_is_live(&self, source: &TabRelocationSource, cx: &App) -> bool {
        if source.workbench.upgrade() != Some(self.workbench.clone())
            || !self.workbench.read(cx).contains_tab_move(source.tab)
        {
            return false;
        }
        match source.tab.tab.surface {
            TabSurfaceId::Tool(_) => true,
            TabSurfaceId::Composite(_) => {
                let workbench = self.workbench.read(cx);
                workbench
                    .tab(source.tab.tab.pane_id, source.tab.tab.tab_id)
                    .is_some_and(|tab| workbench.composite_view(tab).is_some())
            }
            TabSurfaceId::Document(document) => {
                Self::documents(cx).read(cx).get(document).is_some()
            }
            TabSurfaceId::Terminal(id) => {
                let session = cx
                    .global::<ApplicationTerminalSessions>()
                    .0
                    .borrow()
                    .sessions
                    .get(&id)
                    .cloned();
                let workbench = self.workbench.read(cx);
                let view = workbench
                    .tab(source.tab.tab.pane_id, source.tab.tab.tab_id)
                    .and_then(|tab| workbench.terminal_view(tab));
                session
                    .zip(view)
                    .is_some_and(|(session, view)| view.read(cx).is_attached_to(&session))
            }
        }
    }

    fn focus_relocated_surface(&mut self, cx: &mut Context<Self>) {
        let editor = self.workbench.read(cx).focused_editor().cloned();
        if let Some(editor) = editor {
            editor.read(cx).editor().clone().update(cx, |editor, cx| {
                editor.preserve_scroll_for_relocation();
                cx.notify();
            });
        }
        self.focus_active_surface(cx);
    }

    pub(super) fn relocate_tab_to(
        &mut self,
        source: &TabRelocationSource,
        destination: &TabRelocationDestination,
        cx: &mut Context<Self>,
    ) -> CommandOutcome {
        if !self.relocation_is_live(source, cx) {
            return CommandOutcome::InvalidTarget;
        }
        let this = cx.weak_entity();
        if destination.window == this {
            if destination.workbench.upgrade() != Some(self.workbench.clone()) {
                return CommandOutcome::InvalidTarget;
            }
            let moved = self.workbench.update(cx, |workbench, cx| {
                let transition = workbench.relocate_tab(source.tab, destination.tab);
                if transition.is_some() {
                    cx.notify();
                }
                transition
            });
            let Some(moved) = moved else {
                return CommandOutcome::InvalidTarget;
            };
            let _ = moved;
            self.focus_relocated_surface(cx);
            cx.notify();
            return CommandOutcome::Completed;
        }
        if matches!(source.tab.tab.surface, TabSurfaceId::Tool(_)) {
            return CommandOutcome::Unavailable;
        }
        if destination.workbench.upgrade() == Some(self.workbench.clone()) {
            return CommandOutcome::InvalidTarget;
        }
        let Some(destination_window) = destination.window.upgrade().filter(|window| {
            cx.global::<ApplicationWindows>()
                .is_open(window.entity_id())
        }) else {
            return CommandOutcome::InvalidTarget;
        };
        let result = {
            destination_window.update(cx, |window, cx| {
                if destination.workbench.upgrade() != Some(window.workbench.clone())
                    || !self.relocation_is_live(source, cx)
                {
                    return CommandOutcome::InvalidTarget;
                }
                let source_workbench = self.workbench.clone();
                let destination_workbench = window.workbench.clone();
                let target = destination.tab;
                let session = match source.tab.tab.surface {
                    TabSurfaceId::Terminal(id) => cx
                        .global::<ApplicationTerminalSessions>()
                        .0
                        .borrow()
                        .sessions
                        .get(&id)
                        .cloned(),
                    TabSurfaceId::Document(_)
                    | TabSurfaceId::Composite(_)
                    | TabSurfaceId::Tool(_) => None,
                };
                let moved = source_workbench.update(cx, |workbench, cx| {
                    let moved = destination_workbench.update(cx, |destination, cx| {
                        let moved =
                            workbench.transfer_tab_to(destination, source.tab, target, |view| {
                                view.update(cx, |view, cx| view.detach(cx));
                                cx.new(|cx| {
                                    TerminalView::new(
                                        session.expect("validated terminal registry entry"),
                                        cx,
                                    )
                                })
                            });
                        if moved.is_some() {
                            cx.notify();
                        }
                        moved
                    });
                    if moved.is_some() {
                        cx.notify();
                    }
                    moved
                });
                if moved.is_none() {
                    return CommandOutcome::InvalidTarget;
                }
                window.focus_relocated_surface(cx);
                if !matches!(destination.tab, TabMoveDestination::Empty) {
                    window.activate_window(cx);
                }
                cx.notify();
                CommandOutcome::Completed
            })
        };
        if result != CommandOutcome::Completed {
            return CommandOutcome::InvalidTarget;
        }
        self.focus_active_surface(cx);
        cx.notify();
        CommandOutcome::Completed
    }

    /// Move a tab into a window that `create_destination` opens. The native
    /// window opens on a later foreground turn, so the relocation completes
    /// once it has, revalidating the source.
    pub(super) fn relocate_tab_to_new_window_with(
        &mut self,
        source: &TabRelocationSource,
        cx: &mut Context<Self>,
        create_destination: impl FnOnce(&mut App) -> Task<anyhow::Result<WindowHandle<KnotWindow>>>,
    ) -> Task<CommandOutcome> {
        if !self.relocation_is_live(source, cx) {
            return Task::ready(CommandOutcome::InvalidTarget);
        }
        if matches!(source.tab.tab.surface, TabSurfaceId::Tool(_)) {
            return Task::ready(CommandOutcome::Unavailable);
        }
        let existing = cx.windows();
        let opening = create_destination(cx);
        let source = source.clone();
        cx.spawn(async move |this, cx| {
            let destination = opening.await;
            this.update(cx, |this, cx| {
                this.relocate_tab_to_opened_window(&source, &existing, destination, cx)
            })
            .unwrap_or(CommandOutcome::InvalidTarget)
        })
    }

    fn relocate_tab_to_opened_window(
        &mut self,
        source: &TabRelocationSource,
        existing: &[AnyWindowHandle],
        destination: anyhow::Result<WindowHandle<KnotWindow>>,
        cx: &mut Context<Self>,
    ) -> CommandOutcome {
        let Ok(destination) = destination else {
            self.raise_notice(
                Severity::Error,
                "Could not create destination window",
                None,
                Vec::new(),
                cx,
            );
            return CommandOutcome::HandlerFailure {
                message: "could not create destination window".into(),
            };
        };
        let destination_window = destination.into();
        if existing.contains(&destination_window) {
            return CommandOutcome::InvalidTarget;
        }
        let window = destination
            .entity(cx)
            .ok()
            .filter(|_| self.relocation_is_live(source, cx));
        let outcome = if let Some(window) = window {
            let workbench = window.read(cx).workbench.downgrade();
            self.relocate_tab_to(
                source,
                &TabRelocationDestination {
                    window: window.downgrade(),
                    workbench,
                    tab: TabMoveDestination::Empty,
                },
                cx,
            )
        } else {
            CommandOutcome::InvalidTarget
        };
        if outcome != CommandOutcome::Completed {
            let _ = cx.update_window(destination_window, |_, native_window, _| {
                native_window.remove_window()
            });
        } else {
            #[cfg(target_os = "macos")]
            let _ = cx.update_window(destination_window, |_, native_window, cx| {
                native_window.draw(cx).clear(cx);
                native_window.activate_window();
            });
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
