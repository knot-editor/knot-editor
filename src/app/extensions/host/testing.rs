//! Controls through which tests load packages and observe the host.

use super::*;

use super::observation::ApplicationLaunched;

#[cfg(test)]
pub(super) const PRIMARY_FIXTURE: &str = r#"
import * as knot from "knot"; const { commands, editor, workbench } = knot;

await commands.register("knot.fixture.primary", async ({ buffer }) => {
  const snapshot = await buffer.snapshot();
  await buffer.applyEdits([{
    range: { startByteOffset: 0, endByteOffset: 0 },
    text: "fixture ",
  }], { ifRevision: snapshot.revision });
});
await knot.completionContract.serve({
  provideCompletions(context) {
    return { items: [{ label: `${context.prefix}Primary`, insertText: `${context.prefix}Primary` }] };
  },
});
await workbench.registerView({
  id: "@fixture/primary.outline",
  title: "Outline",
  content: { kind: "tree", provider: { getChildren(parentId) {
    return parentId === null
      ? [{ id: "fixture", label: "Pooled fixture", collapsibleState: "none" }]
      : [];
  } } },
});
"#;

#[cfg(test)]
pub(super) const SECONDARY_FIXTURE: &str = r#"
import * as knot from "knot"; const { commands, editor } = knot;

await commands.register("knot.fixture.secondary", async () => ({ status: "handled" }));
await knot.completionContract.serve({
  provideCompletions(context) {
    return { items: [{ label: `${context.prefix}Secondary`, insertText: `${context.prefix}Secondary` }] };
  },
});
"#;

/// The extension pool, for tests that wait until it goes quiet.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn pool(cx: &App) -> Option<Arc<ExtensionPool>> {
    Some(entity(cx)?.read(cx).pool.clone())
}

impl ProductExtensionHost {
    /// How many spawned processes still hold a registry entry.
    #[cfg(test)]
    pub(crate) fn live_process_count_for_test(&self) -> usize {
        self.processes.len()
    }

    /// How many text searches still hold a registry entry.
    #[cfg(test)]
    pub(crate) fn live_text_search_count_for_test(&self) -> usize {
        self.text_searches.len()
    }

    #[cfg(test)]
    pub(crate) fn load_test_source(
        &mut self,
        key: ExtensionKey,
        source: &str,
    ) -> Result<ExtensionExecution, String> {
        let graph = ModuleGraph::new(
            "file:///fixtures/view-command/",
            "main.js",
            BTreeMap::from([("main.js".into(), Arc::from(source))]),
        )
        .map_err(|error| error.to_string())?;
        self.load_package(key, graph, None)
    }

    /// Loads the package `name` from `main`, publishing `contract` when given,
    /// that requires the package whose name and contract module are `required`.
    #[cfg(test)]
    pub(crate) fn load_test_contract_package(
        &mut self,
        key: ExtensionKey,
        name: &str,
        main: &str,
        contract: Option<&str>,
        required: Option<(&str, &str)>,
    ) -> Result<ExtensionExecution, String> {
        let root = |name: &str| format!("file:///fixtures/{}/", name.replace(['@', '/'], "-"));
        let mut files = BTreeMap::from([("main.js".to_owned(), Arc::from(main))]);
        if let Some(contract) = contract {
            files.insert("contract.js".into(), Arc::from(contract));
        }
        let mut graph = ModuleGraph::new(&root(name), "main.js", files)?
            .owned_by(name, contract.map(|_| "contract.js"))?;
        if let Some((required, contract)) = required {
            graph = graph.with_dependency(
                required,
                &root(required),
                "main.js",
                "contract.js",
                &BTreeMap::from([("contract.js".to_owned(), Arc::from(contract))]),
            )?;
        }
        self.load_package(key, graph, None)
    }

    /// Like [`Self::load_test_source`], with storage owned by `package`.
    #[cfg(test)]
    pub(crate) fn load_test_source_with_storage(
        &mut self,
        key: ExtensionKey,
        source: &str,
        package: &str,
    ) -> Result<ExtensionExecution, String> {
        let graph = ModuleGraph::new(
            "file:///fixtures/view-command/",
            "main.js",
            BTreeMap::from([("main.js".into(), Arc::from(source))]),
        )
        .map_err(|error| error.to_string())?;
        let owner = crate::app::extensions::storage::StorageOwner::package(package)?;
        self.load_package(key, graph, Some(owner))
    }

    #[cfg(test)]
    pub(crate) fn application_observer_count(&self) -> usize {
        self.application_observation.subscriptions().count()
    }

    #[cfg(test)]
    pub(crate) fn lifecycle_count(&self) -> usize {
        self.lifecycles.len()
    }

    #[cfg(test)]
    pub(crate) fn start_test_fixture(&mut self, name: &str, cx: &mut Context<Self>) {
        for (index, source) in [PRIMARY_FIXTURE, SECONDARY_FIXTURE].into_iter().enumerate() {
            let id = self.next_extension_id.fetch_add(1, Ordering::Relaxed);
            assert_ne!(id, u64::MAX, "extension identity exhausted");
            let key = ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
            let graph = ModuleGraph::new(
                &format!("file:///fixtures/product-{index}/"),
                "main.js",
                BTreeMap::from([("main.js".into(), Arc::from(source))]),
            )
            .expect("test fixture graph is valid");
            let execution = self.load_package(key, graph, None);
            match execution {
                Ok(execution) => {
                    let name = name.to_owned();
                    let pool = self.pool.clone();
                    cx.spawn(async move |this, cx| {
                        if let Err(error) = execution.await {
                            let _ = pool.unload(key);
                            let _ = this.update(cx, |host, cx| host.remove_lifecycle(key, cx));
                            tracing::error!(target: "knot::extensions", "fixture {name:?} extension {index} failed: {error}");
                        }
                    })
                    .detach();
                }
                Err(error) => {
                    tracing::error!(target: "knot::extensions", "cannot start fixture {name:?} extension {index}: {error}");
                }
            }
        }
    }

    /// Load a package whose entry module is empty.
    #[cfg(test)]
    pub(crate) fn load(&mut self, key: ExtensionKey) -> Result<(), String> {
        self.load_test_source(key, "").map(drop)
    }

    #[cfg(test)]
    pub(crate) fn unload(
        &mut self,
        key: ExtensionKey,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_host::pool::ExtensionPoolError> {
        self.pool.unload(key)?;
        self.remove_lifecycle(key, cx);
        Ok(())
    }

    /// Unload `key` and wait until the scheduler would admit a new lifecycle
    /// of its extension.
    #[cfg(test)]
    pub(crate) fn unload_and_wait(
        host: &Entity<Self>,
        key: ExtensionKey,
        cx: &mut gpui::TestAppContext,
    ) {
        host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        let pool = cx.read(|cx| host.read(cx).pool.clone());
        crate::test_support::wait_until(cx, |_| pool.is_released(key));
    }

    /// Handle the end of `key`'s lifecycle with `failure`, as the pool reports
    /// a package that failed while running.
    #[cfg(test)]
    pub(crate) fn fail_package_for_test(
        &mut self,
        name: &str,
        failure: Failure,
        cx: &mut Context<Self>,
    ) {
        let key = self.package_keys[name];
        self.handle_event(
            ExtensionEvent::LifecycleEnded {
                key,
                reason: ExtensionExit::Failed(failure),
            },
            cx,
        );
    }

    #[cfg(test)]
    pub(crate) fn cancel_active_test_commands(&mut self, cx: &mut Context<Self>) {
        for invocation in self.command_targets.keys().copied().collect::<Vec<_>>() {
            self.commands.cancel(invocation);
        }
        self.drain_command_events(cx);
    }
}

impl ProductExtensionHost {
    pub(crate) fn start_installed_extensions(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let _ = self.start_installed_extensions_with_completion(root, cx);
    }

    /// Stop one package with a terminating unload, as quitting would.
    pub(crate) fn unload_package_for_test(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(key) = self.package_keys.get(name).copied() {
            self.unload_lifecycle(key, cx);
        }
    }
}

#[cfg(test)]
impl ProductExtensionHost {
    pub(crate) fn open_recording_count(&self) -> usize {
        self.recordings.len()
    }

    pub(crate) fn open_undo_group_count(&self) -> usize {
        self.undo_groups.len()
    }

    pub(crate) fn storage_stopping(&self) -> bool {
        self.storage_stopping
    }
}

pub(crate) fn reset_launched_for_test(cx: &mut App) {
    if cx.has_global::<ApplicationLaunched>() {
        cx.remove_global::<ApplicationLaunched>();
    }
}

#[cfg(test)]
pub(crate) fn completion_provider_count(cx: &App) -> usize {
    entity(cx)
        .map(|host| host.read(cx).completion_providers().len())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn file_watch_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).file_watches.len())
}

#[cfg(test)]
pub(crate) fn symbol_watch_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).symbol_watches.len())
}

#[cfg(test)]
pub(crate) fn setting_observer_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).setting_observers.len())
}
