//! Product startup and the personal configuration lifecycle.

use super::*;
use crate::app::app_directories::ApplicationDirectories;

impl ProductExtensionHost {
    pub(crate) fn start_product_startup(
        &mut self,
        config_root: Result<PathBuf, String>,
        extensions_root: Result<PathBuf, String>,
        cx: &mut Context<Self>,
    ) {
        let capture = cx.background_executor().spawn(async move {
            let root = config_root.map_err(|cause| {
                ConfigDiagnostic::new(None, &PathBuf::from("<user configuration>"), cause)
            })?;
            personal_config::capture(&root).map(|sources| (root, sources))
        });
        self._personal_startup_task = Some(cx.spawn(async move |this, cx| {
            let result: Result<(), ConfigDiagnostic> = async {
                let (config_root, captured) = capture.await?;
                let canonical_config_root = captured.canonical_directory().to_path_buf();
                let pre_init = captured.pre_init;
                let post_init = captured.post_init;
                let post_init_error = captured.post_init_error.clone();
                let config_key = if let Some(graph) = captured.into_graph() {
                    let key = ExtensionKey::new(ExtensionId::new(0), ExtensionLifecycleId::new(1));
                    let loaded = this
                        .update(cx, |host, _| host.load_personal_config(key, graph))
                        .map_err(|error| {
                            ConfigDiagnostic::new(None, &config_root, error.to_string())
                        })?;
                    loaded.map_err(|cause| ConfigDiagnostic::new(None, &config_root, cause))?;
                    Some(key)
                } else {
                    None
                };
                if pre_init {
                    let key = config_key.expect("pre-init has a loaded config graph");
                    Self::run_config_phase(
                        &this,
                        cx,
                        key,
                        ConfigPhase::PreInit,
                        &config_root,
                        &canonical_config_root,
                    )
                    .await?;
                }
                // Installed packages may spawn processes as soon as they
                // load, so the environment they inherit is ready by then.
                let environment = cx.update(|cx| {
                    cx.try_global::<crate::app::extensions::process::ApplicationProcessEnvironment>(
                    )
                    .map(|environment| environment.0.clone())
                });
                if let Some(environment) = environment {
                    environment.await;
                }
                match extensions_root {
                    Ok(root) => {
                        let done = this
                            .update(cx, |host, cx| {
                                host.start_installed_extensions_with_completion(root, cx)
                            })
                            .map_err(|error| {
                                ConfigDiagnostic::new(None, &config_root, error.to_string())
                            })?
                            .ok_or_else(|| {
                                ConfigDiagnostic::new(
                                    None,
                                    &config_root,
                                    "installed extension startup is already running",
                                )
                            })?;
                        done.await.map_err(|error| {
                            ConfigDiagnostic::new(None, &config_root, error.to_string())
                        })?;
                    }
                    Err(cause) => {
                        let _ = this
                            .update(cx, |host, cx| host.report_extensions_root_error(cause, cx));
                    }
                }
                if let Some(error) = post_init_error {
                    return Err(error);
                }
                if post_init {
                    let key = config_key.expect("post-init has a loaded config graph");
                    Self::run_config_phase(
                        &this,
                        cx,
                        key,
                        ConfigPhase::PostInit,
                        &config_root,
                        &canonical_config_root,
                    )
                    .await?;
                }
                Ok(())
            }
            .await;
            let _ = this.update(cx, |host, cx| match result {
                Ok(()) => host.start_folder_configs(cx),
                Err(_) => host.abort_product_startup(cx),
            });
            cx.update(|cx| product::finish_product_startup(result, cx));
        }));
    }

    /// Evaluates one phase of the loaded personal config; post-init first
    /// shares the packages' contract modules.
    pub(super) async fn run_config_phase(
        this: &gpui::WeakEntity<Self>,
        cx: &mut gpui::AsyncApp,
        key: ExtensionKey,
        phase: ConfigPhase,
        config_root: &std::path::Path,
        canonical_config_root: &std::path::Path,
    ) -> Result<(), ConfigDiagnostic> {
        let entry = config_root.join(phase.entry());
        let host_phase = match phase {
            ConfigPhase::PreInit => HostConfigPhase::PreInit,
            ConfigPhase::PostInit => HostConfigPhase::PostInit,
        };
        let execution = this
            .update(cx, |host, _| {
                if phase == ConfigPhase::PostInit {
                    host.share_contracts_with_personal_config(key)?;
                }
                host.evaluate_personal_config_phase(key, host_phase)
            })
            .map_err(|error| ConfigDiagnostic::new(Some(phase), &entry, error.to_string()))?
            .map_err(|cause| ConfigDiagnostic::new(Some(phase), &entry, cause))?;
        execution.await.map(|_| ()).map_err(|error| {
            ConfigDiagnostic::from_runtime(phase, config_root, canonical_config_root, &error)
        })
    }

    /// Unloads the personal config and runs its pre-init and post-init again
    /// from disk, leaving installed packages running. On failure the config
    /// stays unloaded.
    pub(in crate::app) fn reload_personal_config(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), ConfigDiagnostic>> {
        let complete = self
            .startup_report
            .as_ref()
            .is_some_and(|snapshot| snapshot.state == StartupState::Complete);
        if !complete {
            return Task::ready(Err(ConfigDiagnostic::new(
                None,
                std::path::Path::new("<user configuration>"),
                "extension startup is still running",
            )));
        }
        if let Some(key) = self.personal_config_key {
            let _ = self.pool.unload(key);
            self.remove_lifecycle(key, cx);
        }
        let next_extension_id = self.next_extension_id.clone();
        let root = cx.global::<ApplicationDirectories>().config.clone();
        let capture = cx.background_executor().spawn(async move {
            let root = root.map_err(|cause| {
                ConfigDiagnostic::new(None, std::path::Path::new("<user configuration>"), cause)
            })?;
            personal_config::capture(&root).map(|sources| (root, sources))
        });
        cx.spawn(async move |this, cx| {
            let (config_root, captured) = capture.await?;
            let canonical_config_root = captured.canonical_directory().to_path_buf();
            let pre_init = captured.pre_init;
            let post_init = captured.post_init;
            let post_init_error = captured.post_init_error.clone();
            let Some(graph) = captured.into_graph() else {
                return Ok(());
            };
            let id = next_extension_id.fetch_add(1, Ordering::Relaxed);
            assert_ne!(id, u64::MAX, "extension identity exhausted");
            let key = ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
            this.update(cx, |host, _| host.load_personal_config(key, graph))
                .map_err(|error| ConfigDiagnostic::new(None, &config_root, error.to_string()))?
                .map_err(|cause| ConfigDiagnostic::new(None, &config_root, cause))?;
            let result = async {
                if pre_init {
                    Self::run_config_phase(
                        &this,
                        cx,
                        key,
                        ConfigPhase::PreInit,
                        &config_root,
                        &canonical_config_root,
                    )
                    .await?;
                }
                if let Some(error) = post_init_error {
                    return Err(error);
                }
                if post_init {
                    Self::run_config_phase(
                        &this,
                        cx,
                        key,
                        ConfigPhase::PostInit,
                        &config_root,
                        &canonical_config_root,
                    )
                    .await?;
                }
                Ok(())
            }
            .await;
            if result.is_err() {
                let _ = this.update(cx, |host, cx| {
                    let _ = host.pool.unload(key);
                    host.remove_lifecycle(key, cx);
                });
            }
            result
        })
    }

    /// Lets the personal config import the contract module of every
    /// discovered package, which it may do from post-init on.
    pub(super) fn share_contracts_with_personal_config(
        &self,
        key: ExtensionKey,
    ) -> Result<(), String> {
        let dependencies = self
            .contract_packages
            .values()
            .filter_map(|package| {
                let contract = package.manifest.contract.as_deref()?;
                let main = package.manifest.main.as_deref()?;
                let modules = package.module_root().and_then(|root| {
                    ModuleGraph::dependency(
                        &self.personal_config_root,
                        &package.manifest.name,
                        &root,
                        main,
                        contract,
                        &package.sources,
                    )
                });
                Some(modules)
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.pool
            .add_personal_config_dependencies(key, dependencies)
            .map_err(|error| error.to_string())
    }

    pub(super) fn load_personal_config(
        &mut self,
        key: ExtensionKey,
        graph: ModuleGraph,
    ) -> Result<(), String> {
        self.personal_config_root = graph.root().to_owned();
        if let Some(directory) = url::Url::parse(graph.root())
            .ok()
            .and_then(|root| root.to_file_path().ok())
        {
            self.package_assets.insert(
                key,
                knot_model::extensions::package::PackageAssets::Directory(directory.join("assets")),
            );
        }
        self.pool
            .load_personal_config(
                key,
                ExtensionConfig::named("personal-config", "Personal configuration"),
                graph,
            )
            .map_err(|error| error.to_string())?;
        self.storage_owners.insert(
            key,
            crate::app::extensions::storage::StorageOwner::personal_config(),
        );
        self.personal_config_key = Some(key);
        self.admit_lifecycle(key);
        Ok(())
    }

    pub(super) fn evaluate_personal_config_phase(
        &self,
        key: ExtensionKey,
        phase: HostConfigPhase,
    ) -> Result<ExtensionExecution, String> {
        self.pool
            .evaluate_personal_config_phase(key, phase)
            .map_err(|error| error.to_string())
    }

    pub(super) fn abort_product_startup(&mut self, cx: &mut Context<Self>) {
        let keys = self
            .lifecycles
            .iter()
            .copied()
            .chain(self.package_keys.values().copied())
            .collect::<HashSet<_>>();
        for key in keys {
            self.unload_lifecycle(key, cx);
        }
        self.personal_config_key = None;
    }
}
