//! Native commands that edit the window's ordered workspace roots.
//!
//! Every edit is a replacement of the whole root set computed from the live
//! state on the foreground, so retained roots keep their identity.

use super::*;
use crate::app::resource::ResourceUri;

impl KnotWindow {
    /// Choose a directory in the window's transient slot and append it.
    pub(super) fn start_add_folder(&mut self, cx: &mut Context<Self>) {
        let Ok(receiver) = self.begin_folder_picker(None, cx) else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let path = match receiver.await {
                Ok(TransientOutcome::Folder(path)) => path,
                Ok(TransientOutcome::Failed(message)) => {
                    Self::notice(
                        &this,
                        Severity::Error,
                        "Cannot add folder",
                        Some(message),
                        cx,
                    );
                    return;
                }
                _ => return,
            };
            let (sender, resolved) = tokio::sync::oneshot::channel();
            cx.update(|cx| {
                operations::resolve_directory(
                    path,
                    move |result| {
                        let _ = sender.send(result);
                    },
                    cx,
                )
            });
            let Ok(result) = resolved.await else {
                return;
            };
            let _ = this.update(cx, |window, cx| match result {
                Ok(uri) => window.add_workspace_root(uri, cx),
                Err(error) => {
                    use knot_protocol::declarations::HostError;
                    window.raise_notice(
                        Severity::Error,
                        "Cannot add folder",
                        Some(error.code().to_string()),
                        Vec::new(),
                        cx,
                    );
                }
            });
        });
        self.tasks.push(task);
    }

    /// Choose one of the window's roots and drop it.
    pub(super) fn start_remove_folder(&mut self, cx: &mut Context<Self>) {
        self.start_root_edit(
            "Remove Folder from Workspace",
            knot_model::workspace::roots_without,
            cx,
        );
    }

    /// Choose one of the window's roots and move it to the front.
    pub(super) fn start_make_first_folder(&mut self, cx: &mut Context<Self>) {
        self.start_root_edit(
            "Make Folder the First Root",
            knot_model::workspace::roots_with_first,
            cx,
        );
    }

    /// Offer the roots in the transient slot and replace the root set with
    /// what `edit` makes of the choice, computed from the live roots.
    fn start_root_edit(
        &mut self,
        title: &'static str,
        edit: fn(&[ResourceUri], &ResourceUri) -> Option<Vec<ResourceUri>>,
        cx: &mut Context<Self>,
    ) {
        let roots = self.root_uris();
        if roots.len() < 2 {
            self.raise_notice(
                Severity::Info,
                title,
                Some("The workspace has fewer than two folders.".into()),
                Vec::new(),
                cx,
            );
            return;
        }
        let items = roots
            .iter()
            .map(|root| knot_protocol::PickerItem {
                tabs: Vec::new(),
                section: None,
                badge: None,
                actions: Vec::new(),
                opens: false,
                disabled: false,
                hint: None,
                icon: None,
                selected: false,
                id: root.as_url().to_string(),
                label: root.file_name(),
                description: None,
                detail: Some(root.display_path()),
            })
            .collect();
        let Ok(receiver) = self.begin_owned_picker(None, title.into(), items, None, cx) else {
            cx.notify();
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let Ok(TransientOutcome::Picker(choice, _)) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |window, cx| {
                let roots = window.root_uris();
                let Some(chosen) = roots.iter().find(|root| root.as_url().as_str() == choice)
                else {
                    return;
                };
                if let Some(edited) = edit(&roots, chosen) {
                    window.replace_workspace_roots(edited, cx);
                }
            });
        });
        self.tasks.push(task);
    }

    pub(super) fn add_workspace_root(&mut self, uri: ResourceUri, cx: &mut Context<Self>) {
        let mut roots = self.root_uris();
        if roots.contains(&uri) {
            cx.notify();
            return;
        }
        roots.push(uri);
        self.replace_workspace_roots(roots, cx);
    }

    pub(crate) fn root_uris(&self) -> Vec<ResourceUri> {
        self.workspace
            .snapshot()
            .roots()
            .iter()
            .map(|root| root.uri.clone())
            .collect()
    }
}
