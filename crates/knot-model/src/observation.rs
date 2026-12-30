//! Application metadata comparison and lifecycle-owned observation: the
//! events a new snapshot implies over the last one, and the subscriptions
//! that receive them.

use std::collections::HashMap;

use knot_protocol::ExtensionKey;
use knot_protocol::{
    ApplicationChange, ApplicationEvent, ApplicationSnapshot, WorkbenchObservation,
    WorkbenchSubscriptionId,
};

#[derive(Default)]
pub struct ApplicationObservation {
    snapshot: ApplicationSnapshot,
    sequence: u64,
    next_subscription: u64,
    subscriptions: HashMap<WorkbenchSubscriptionId, ExtensionKey>,
}

impl ApplicationObservation {
    pub fn commit(&mut self, snapshot: ApplicationSnapshot) -> Vec<ApplicationEvent> {
        let mut changes = Vec::new();
        for document in &snapshot.documents {
            match self
                .snapshot
                .documents
                .iter()
                .find(|old| old.id == document.id)
            {
                None => changes.push(ApplicationChange::DocumentOpened {
                    document: document.clone(),
                }),
                Some(old) if old != document => {
                    changes.push(ApplicationChange::DocumentChanged {
                        document: document.clone(),
                    });
                    if old.resource_uri != document.resource_uri {
                        changes.push(ApplicationChange::DocumentMoved {
                            document: document.clone(),
                            from: old.resource_uri.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
        for window in &snapshot.windows {
            match self
                .snapshot
                .windows
                .iter()
                .find(|old| old.target == window.target)
            {
                None => changes.push(ApplicationChange::WindowOpened {
                    window: window.clone(),
                }),
                Some(old) => {
                    if old.panes != window.panes
                        || old.current_target != window.current_target
                        || old.status_target != window.status_target
                        || old.focused_view != window.focused_view
                        || old.status_view != window.status_view
                    {
                        changes.push(ApplicationChange::PresentationsChanged {
                            window: window.clone(),
                        });
                    }
                    if old.workspace != window.workspace {
                        changes.push(ApplicationChange::WorkspaceChanged {
                            workspace: window.workspace.clone(),
                        });
                    }
                }
            }
        }
        for window in &self.snapshot.windows {
            if !snapshot
                .windows
                .iter()
                .any(|new| new.target == window.target)
            {
                changes.push(ApplicationChange::WindowClosed {
                    window: window.target.clone(),
                });
            }
        }
        for document in &self.snapshot.documents {
            if !snapshot.documents.iter().any(|new| new.id == document.id) {
                changes.push(ApplicationChange::DocumentClosed {
                    document: document.id.clone(),
                });
            }
        }
        if snapshot.active_window != self.snapshot.active_window
            || snapshot.active_target != self.snapshot.active_target
        {
            changes.push(ApplicationChange::ActiveTargetChanged {
                active_window: snapshot.active_window.clone(),
                active_target: snapshot.active_target.clone(),
            });
        }
        if snapshot.notifications != self.snapshot.notifications {
            changes.push(ApplicationChange::NotificationsChanged {
                notifications: snapshot.notifications.clone(),
            });
        }
        if snapshot.launched && !self.snapshot.launched {
            changes.push(ApplicationChange::Launched);
        }
        self.snapshot = snapshot;
        changes
            .into_iter()
            .map(|change| self.push(change))
            .collect()
    }

    /// Sequence a change that snapshot comparison cannot derive.
    pub fn push(&mut self, change: ApplicationChange) -> ApplicationEvent {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("application event sequence exhausted");
        ApplicationEvent {
            sequence: self.sequence,
            change,
        }
    }

    pub fn subscribe(&mut self, key: ExtensionKey) -> WorkbenchObservation {
        self.next_subscription = self
            .next_subscription
            .checked_add(1)
            .expect("application subscription identity exhausted");
        let subscription = WorkbenchSubscriptionId::new(self.next_subscription);
        self.subscriptions.insert(subscription, key);
        WorkbenchObservation {
            subscription,
            snapshot: self.snapshot.clone(),
            watermark: self.sequence,
        }
    }

    pub fn subscriptions(
        &self,
    ) -> impl Iterator<Item = (WorkbenchSubscriptionId, ExtensionKey)> + '_ {
        self.subscriptions
            .iter()
            .map(|(subscription, key)| (*subscription, *key))
    }

    pub fn unsubscribe(
        &mut self,
        subscription: WorkbenchSubscriptionId,
        key: ExtensionKey,
    ) -> bool {
        if self.subscriptions.get(&subscription) != Some(&key) {
            return false;
        }
        self.subscriptions.remove(&subscription);
        true
    }

    pub fn remove_lifecycle(&mut self, key: ExtensionKey) {
        self.subscriptions.retain(|_, owner| *owner != key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knot_protocol::*;

    fn document(revision: u64, dirty: bool) -> DocumentInfo {
        DocumentInfo {
            id: "document".into(),
            title: "Untitled".into(),
            kind: DocumentKind::Untitled,
            resource_uri: None,
            dirty,
            revision,
            buffer: BufferHandle::new(1),
            language: "plaintext".into(),
            indentation: IndentationInfo {
                style: IndentationStyle::Spaces,
                indent_size: 4,
                tab_size: 4,
            },
        }
    }

    #[test]
    fn baseline_watermark_and_ordered_changes_have_no_duplicate_initial_event() {
        let mut owner = ApplicationObservation::default();
        let first = ApplicationSnapshot {
            documents: vec![document(0, false)],
            ..Default::default()
        };
        let opened = owner.commit(first.clone());
        assert!(matches!(
            opened[0].change,
            ApplicationChange::DocumentOpened { .. }
        ));
        let key = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        let observation = owner.subscribe(key);
        assert_eq!(observation.snapshot, first);
        assert_eq!(observation.watermark, opened[0].sequence);
        assert!(owner.commit(first).is_empty());
        let changed = owner.commit(ApplicationSnapshot {
            documents: vec![document(1, true)],
            ..Default::default()
        });
        assert_eq!(changed[0].sequence, observation.watermark + 1);
        assert!(
            matches!(&changed[0].change, ApplicationChange::DocumentChanged { document } if document.dirty && document.revision == 1)
        );
        let clean = owner.commit(ApplicationSnapshot {
            documents: vec![document(2, false)],
            ..Default::default()
        });
        assert!(
            matches!(&clean[0].change, ApplicationChange::DocumentChanged { document } if !document.dirty && document.revision == 2)
        );
        let mut moved = document(2, false);
        moved.resource_uri = Some("file:///a.txt".into());
        let moves = owner.commit(ApplicationSnapshot {
            documents: vec![moved],
            ..Default::default()
        });
        assert!(matches!(
            &moves[0].change,
            ApplicationChange::DocumentChanged { .. }
        ));
        assert!(
            matches!(&moves[1].change, ApplicationChange::DocumentMoved { document, from: None } if document.resource_uri.as_deref() == Some("file:///a.txt"))
        );
        let closed = owner.commit(ApplicationSnapshot::default());
        assert!(
            matches!(&closed[0].change, ApplicationChange::DocumentClosed { document } if document == "document")
        );
        assert_eq!(closed[0].sequence, changed[0].sequence + 4);
    }

    #[test]
    fn workspace_focus_and_presentation_changes_use_their_own_taxonomy() {
        let mut owner = ApplicationObservation::default();
        let target = WindowTarget {
            window: "window".into(),
        };
        let pane = PaneTarget {
            window: target.clone(),
            workbench: "workbench".into(),
            pane: "pane".into(),
        };
        let view = PresentationTarget {
            window: target.clone(),
            workbench: "workbench".into(),
            tab: "tab".into(),
            presentation: "view".into(),
        };
        let window = WindowInfo {
            target: target.clone(),
            current_target: Some(view.clone()),
            status_target: None,
            focused_view: None,
            status_view: None,
            last_focused_document: None,
            modal: None,
            panes: vec![PaneInfo {
                target: pane,
                selected: view.clone(),
                tabs: vec![PresentationInfo {
                    target: view.clone(),
                    kind: SurfaceKind::Document,
                    root: ViewNodeInfo {
                        target: ViewNodeTarget {
                            window: target.clone(),
                            view: "1".into(),
                        },
                        kind: "editor".into(),
                        children: vec![],
                        document: Some("document".into()),
                        buffer: Some(BufferHandle::new(1)),
                        language: Some("plaintext".into()),
                        read_only: Some(false),
                    },
                    document: Some("document".into()),
                    buffer: Some(BufferHandle::new(1)),
                    tool: None,
                    directory: None,
                }],
            }],
            workspace: WorkspaceInfo {
                window: target.clone(),
                roots: vec![],
                generation: 0,
            },
        };
        let mut snapshot = ApplicationSnapshot {
            documents: vec![document(0, false)],
            windows: vec![window],
            active_window: Some(target.clone()),
            active_target: Some(view.clone()),
            launched: false,
            notifications: vec![],
        };
        let opened = owner.commit(snapshot.clone());
        assert!(matches!(
            opened[0].change,
            ApplicationChange::DocumentOpened { .. }
        ));
        assert!(matches!(
            opened[1].change,
            ApplicationChange::WindowOpened { .. }
        ));
        assert!(matches!(
            opened[2].change,
            ApplicationChange::ActiveTargetChanged { .. }
        ));
        snapshot.windows[0].workspace.roots.push(WorkspaceRootInfo {
            id: "root".into(),
            uri: "mem://root/".into(),
        });
        snapshot.windows[0].workspace.generation = 1;
        let roots = owner.commit(snapshot.clone());
        assert_eq!(roots.len(), 1);
        assert!(matches!(
            roots[0].change,
            ApplicationChange::WorkspaceChanged { .. }
        ));
        snapshot.windows[0].current_target = None;
        snapshot.active_target = None;
        let focus = owner.commit(snapshot.clone());
        assert!(matches!(
            focus[0].change,
            ApplicationChange::PresentationsChanged { .. }
        ));
        assert!(matches!(
            focus[1].change,
            ApplicationChange::ActiveTargetChanged {
                active_target: None,
                ..
            }
        ));
        snapshot.windows[0].status_target = snapshot.windows[0].panes[0]
            .tabs
            .first()
            .map(|tab| tab.target.clone());
        let status = owner.commit(snapshot.clone());
        assert_eq!(status.len(), 1);
        assert!(matches!(
            status[0].change,
            ApplicationChange::PresentationsChanged { .. }
        ));
        let mut split = snapshot.windows[0].panes[0].clone();
        split.target.pane = "split".into();
        snapshot.windows[0].panes.push(split);
        let presentations = owner.commit(snapshot);
        assert!(matches!(
            presentations[0].change,
            ApplicationChange::PresentationsChanged { .. }
        ));
        let closed = owner.commit(ApplicationSnapshot::default());
        assert!(matches!(
            closed[0].change,
            ApplicationChange::WindowClosed { .. }
        ));
        assert!(matches!(
            closed[1].change,
            ApplicationChange::DocumentClosed { .. }
        ));
        assert!(matches!(
            closed[2].change,
            ApplicationChange::ActiveTargetChanged {
                active_window: None,
                ..
            }
        ));
    }

    #[test]
    fn notice_history_changes_report_the_whole_history_once() {
        let mut owner = ApplicationObservation::default();
        let notice = |read| NoticeInfo {
            id: 1,
            message: "Saved".into(),
            title: None,
            severity: "info",
            auto_dismiss: true,
            actions: vec![],
            target: None,
            source: "Knot".into(),
            time: 0,
            read,
        };
        let mut snapshot = ApplicationSnapshot::default();
        assert!(owner.commit(snapshot.clone()).is_empty());
        snapshot.notifications = vec![notice(false)];
        let raised = owner.commit(snapshot.clone());
        assert_eq!(raised.len(), 1);
        assert!(
            matches!(&raised[0].change, ApplicationChange::NotificationsChanged { notifications } if notifications.len() == 1)
        );
        assert!(owner.commit(snapshot.clone()).is_empty());
        snapshot.notifications = vec![notice(true)];
        assert_eq!(owner.commit(snapshot.clone()).len(), 1);
        snapshot.notifications.clear();
        let cleared = owner.commit(snapshot);
        assert!(
            matches!(&cleared[0].change, ApplicationChange::NotificationsChanged { notifications } if notifications.is_empty())
        );
    }

    #[test]
    fn launch_is_reported_once_after_the_startup_windows() {
        let mut owner = ApplicationObservation::default();
        let launched = ApplicationSnapshot {
            documents: vec![document(0, false)],
            launched: true,
            ..Default::default()
        };
        let events = owner.commit(launched.clone());
        assert!(matches!(
            events[0].change,
            ApplicationChange::DocumentOpened { .. }
        ));
        assert_eq!(events[1].change, ApplicationChange::Launched);
        assert!(owner.commit(launched).is_empty());
        let key = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        assert!(owner.subscribe(key).snapshot.launched);
    }

    #[test]
    fn disposal_and_unload_remove_only_the_owning_lifecycle() {
        let mut owner = ApplicationObservation::default();
        let first = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        let second = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(2));
        let a = owner.subscribe(first);
        let b = owner.subscribe(second);
        assert!(!owner.unsubscribe(a.subscription, second));
        assert!(owner.unsubscribe(a.subscription, first));
        assert!(!owner.unsubscribe(a.subscription, first));
        assert_eq!(
            owner.subscriptions().collect::<Vec<_>>(),
            vec![(b.subscription, second)]
        );
        owner.remove_lifecycle(first);
        assert_eq!(owner.subscriptions().count(), 1);
        owner.remove_lifecycle(second);
        assert_eq!(owner.subscriptions().count(), 0);
    }
}
