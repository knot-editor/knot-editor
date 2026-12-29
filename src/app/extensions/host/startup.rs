//! Discovery, activation, and restart of packages, and the startup report.

use super::*;

/// The durable storage and recovery owner of a discovered package.
pub(super) fn package_owner(
    package: &InstalledPackage,
) -> Result<crate::app::extensions::storage::StorageOwner, String> {
    match package.origin {
        crate::app::extensions::package::PackageOrigin::Installed => {
            crate::app::extensions::storage::StorageOwner::package(&package.manifest.name)
        }
        crate::app::extensions::package::PackageOrigin::Bundled => {
            crate::app::extensions::storage::StorageOwner::bundled(&package.manifest.name)
        }
    }
}

/// The module graph of `package`, with the contract modules of the packages
/// it requires among `contracts`, the discovered packages that publish one.
pub(super) fn graph_for_package(
    package: &InstalledPackage,
    contracts: &BTreeMap<String, InstalledPackage>,
) -> Result<ModuleGraph, String> {
    crate::app::extensions::package::validate_package_api(&package.manifest)?;
    let main = package
        .manifest
        .main
        .as_deref()
        .ok_or_else(|| format!("package {} has no main module", package.manifest.name))?;
    let mut graph = ModuleGraph::new(&package.module_root()?, main, package.sources.clone())?
        .owned_by(&package.manifest.name, package.manifest.contract.as_deref())?;
    for dependency in &package.manifest.requires {
        let Some(provider) = contracts.get(dependency) else {
            graph = graph.with_contractless_dependency(dependency);
            continue;
        };
        if let Some(contract) = &provider.manifest.contract {
            let provider_main = provider
                .manifest
                .main
                .as_deref()
                .expect("contract packages declare main");
            graph = graph.with_dependency(
                dependency,
                &provider.module_root()?,
                provider_main,
                contract,
                &provider.sources,
            )?;
        }
    }
    for dependency in &package.manifest.optional {
        if let Some(provider) = contracts.get(dependency) {
            let provider_main = provider
                .manifest
                .main
                .as_deref()
                .expect("contract packages declare main");
            graph = graph.with_optional_dependency(
                dependency,
                &provider.module_root()?,
                provider_main,
                provider
                    .manifest
                    .contract
                    .as_deref()
                    .expect("contract packages publish a contract"),
                &provider.sources,
            )?;
        } else {
            graph = graph.with_absent_optional_dependency(dependency);
        }
    }
    Ok(graph)
}

/// The discovered packages that publish a contract module, by name.
pub(super) fn contract_packages(
    packages: &[InstalledPackage],
) -> BTreeMap<String, InstalledPackage> {
    packages
        .iter()
        .filter(|package| package.manifest.contract.is_some())
        .map(|package| (package.manifest.name.clone(), package.clone()))
        .collect()
}

pub(super) fn compile_declarative_language(
    language: crate::app::languages::LanguageDefinition,
) -> Result<crate::app::languages::CompiledLanguage, String> {
    let id = language.info.id.clone();
    let grammar = language.info.grammar.clone();
    language.compile().map_err(|error| match error {
        knot_model::syntax::SyntaxLanguageError::UnknownGrammar => {
            format!("language {id}: no compiled-in grammar is named {grammar}")
        }
        knot_model::syntax::SyntaxLanguageError::InvalidQuery {
            query,
            message,
            row,
            column,
        } => {
            let query = match query {
                knot_model::syntax::SyntaxQuery::Highlights => "highlights",
                knot_model::syntax::SyntaxQuery::Injections => "injections",
                knot_model::syntax::SyntaxQuery::Indents => "indents",
                knot_model::syntax::SyntaxQuery::Folds => "folds",
                knot_model::syntax::SyntaxQuery::Symbols => "symbols",
                knot_model::syntax::SyntaxQuery::TextObjects => "textobjects",
            };
            format!("language {id}: invalid {query} query at {row}:{column}: {message}")
        }
    })
}

pub(super) async fn compile_package_languages(
    languages: Vec<crate::app::languages::LanguageDefinition>,
    executor: &gpui::BackgroundExecutor,
) -> Result<Vec<crate::app::languages::CompiledLanguage>, String> {
    let tasks = languages
        .into_iter()
        .map(|language| executor.spawn(async move { compile_declarative_language(language) }))
        .collect::<Vec<_>>();
    futures::future::join_all(tasks).await.into_iter().collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StartupState {
    Scanning,
    Loading,
    Complete,
}

#[derive(Clone)]
pub(crate) struct StartupReportSnapshot {
    pub(crate) root: PathBuf,
    pub(crate) state: StartupState,
    pub(crate) report: LoadReport,
}

/// Setting values dropped by a definition, in the order they were reported.
pub(crate) fn setting_warnings(cx: &App) -> Vec<String> {
    entity(cx)
        .map(|host| host.read(cx).setting_warnings.clone())
        .unwrap_or_default()
}

pub(crate) fn startup_report(cx: &App) -> Option<StartupReportSnapshot> {
    let host = entity(cx)?;
    host.read(cx).startup_report.clone()
}

/// The startup report and setting warnings as Markdown, for Show Extension
/// Startup Report.
pub(crate) fn startup_report_text(cx: &App) -> String {
    render_startup_report(startup_report(cx).as_ref(), &setting_warnings(cx))
}

/// The report group of `result` and its cause.
pub(super) fn classify(result: &LoadResult) -> (&'static str, Option<&String>) {
    match result {
        LoadResult::Failed(cause) => ("Failed", Some(cause)),
        LoadResult::NotLoaded(cause) => ("Not loaded", Some(cause)),
        LoadResult::Loaded => ("Loaded", None),
    }
}

/// Failures first, then packages not loaded, then loaded ones, each group in
/// report order.
pub(super) fn render_startup_report(
    snapshot: Option<&StartupReportSnapshot>,
    warnings: &[String],
) -> String {
    let mut text = "# Extension startup report\n\n".to_owned();
    match snapshot {
        None => text.push_str("No installed extension scan\n"),
        Some(snapshot) => {
            text.push_str(&format!(
                "Installed extensions: `{}`\n",
                snapshot.root.display()
            ));
            match snapshot.state {
                StartupState::Scanning => text.push_str("Status: scanning\n"),
                StartupState::Loading => text.push_str("Status: loading — later entries pending\n"),
                StartupState::Complete => {}
            }
            let entries = &snapshot.report.entries;
            if entries.is_empty() && snapshot.state == StartupState::Complete {
                text.push_str("\nNo installed extensions\n");
            }
            for heading in ["Failed", "Not loaded", "Loaded"] {
                let group = entries
                    .iter()
                    .filter_map(|entry| {
                        let (group, cause) = classify(&entry.result);
                        (group == heading).then_some((entry, cause))
                    })
                    .collect::<Vec<_>>();
                if group.is_empty() {
                    continue;
                }
                text.push_str(&format!("\n## {heading}\n\n"));
                for (entry, cause) in group {
                    let name = entry.name.as_deref().unwrap_or("<invalid package>");
                    text.push_str(&format!("- `{name}`, `{}`\n", entry.directory.display()));
                    for line in cause.into_iter().flat_map(|cause| cause.lines()) {
                        text.push_str(&format!("  {line}\n"));
                    }
                }
            }
        }
    }
    if !warnings.is_empty() {
        text.push_str("\n## Setting warnings\n\n");
        for warning in warnings {
            text.push_str(&format!("- {warning}\n"));
        }
    }
    text
}

impl ProductExtensionHost {
    pub(crate) fn set_bundled_packages(
        &mut self,
        packages: &'static [knot_bundled::BundledSource],
    ) {
        self.bundled = packages;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn start_installed_extensions(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        let _ = self.start_installed_extensions_with_completion(root, cx);
    }

    pub(super) fn start_installed_extensions_with_completion(
        &mut self,
        root: PathBuf,
        cx: &mut Context<Self>,
    ) -> Option<tokio::sync::oneshot::Receiver<()>> {
        if self
            .startup_report
            .as_ref()
            .is_some_and(|snapshot| snapshot.state != StartupState::Complete)
        {
            return None;
        }
        let (done_sender, done_receiver) = tokio::sync::oneshot::channel();
        self._startup_task.take();
        let previous = self
            .lifecycles
            .iter()
            .copied()
            .chain(self.package_keys.values().copied())
            .filter(|key| {
                Some(*key) != self.personal_config_key && self.folder_config_root(*key).is_none()
            })
            .collect::<HashSet<_>>();
        for key in previous {
            self.unload_lifecycle(key, cx);
        }
        self.startup_report = Some(StartupReportSnapshot {
            root: root.clone(),
            state: StartupState::Scanning,
            report: LoadReport::default(),
        });
        cx.notify();
        let bundled = self.bundled;
        let discovery = cx.background_executor().spawn(async move {
            crate::app::extensions::package::discover_all(
                &root,
                crate::app::extensions::bundled::report(bundled),
            )
        });
        let pool = self.pool.clone();
        let next_extension_id = self.next_extension_id.clone();
        self._startup_task = Some(cx.spawn(async move |this, cx| {
            let discovered = discovery.await;
            let disabled = cx.update(|cx| {
                crate::app::settings::strings(crate::app::settings::EXTENSIONS_DISABLED, cx)
            });
            let mut not_loaded =
                knot_model::extensions::disabled::not_loaded(&discovered.packages, &disabled);
            let enabled = discovered
                .packages
                .iter()
                .filter(|package| !not_loaded.contains_key(&package.manifest.name))
                .collect::<Vec<_>>();
            not_loaded.extend(Self::consent_to_entitlements(&enabled, cx).await);
            let _ = this.update(cx, |host, cx| {
                if let Some(snapshot) = &mut host.startup_report {
                    snapshot.state = StartupState::Loading;
                }
                cx.notify();
            });
            let executor = cx.background_executor().clone();
            let compile_jobs = discovered
                .packages
                .iter()
                .filter(|package| {
                    !not_loaded.contains_key(&package.manifest.name)
                        && !package.contributions.languages.is_empty()
                })
                .map(|package| {
                    let name = package.manifest.name.clone();
                    let tasks = package
                        .contributions
                        .languages
                        .iter()
                        .cloned()
                        .map(|language| {
                            executor.spawn(async move { compile_declarative_language(language) })
                        })
                        .collect::<Vec<_>>();
                    async move {
                        let compiled = futures::future::join_all(tasks)
                            .await
                            .into_iter()
                            .collect::<Result<Vec<_>, String>>();
                        (name, compiled)
                    }
                })
                .collect::<Vec<_>>();
            let mut compiled_languages = futures::future::join_all(compile_jobs)
                .await
                .into_iter()
                .collect::<HashMap<_, _>>();
            let report_host = this.clone();
            let mut report_cx = cx.clone();
            let contracts = contract_packages(&discovered.packages);
            let _ = this.update(cx, |host, _| host.contract_packages = contracts.clone());
            let report = DependencyPlan::new(discovered)
                .with_not_loaded(not_loaded)
                .execute_with_progress(
                    |package| {
                        let id = next_extension_id.fetch_add(1, Ordering::Relaxed);
                        assert_ne!(id, u64::MAX, "extension identity exhausted");
                        let key =
                            ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
                        let has_main = package.manifest.main.is_some();
                        let languages = compiled_languages
                            .remove(&package.manifest.name)
                            .unwrap_or_else(|| Ok(Vec::new()));
                        let activation = this
                            .update(cx, |host, cx| {
                                host.activate_package(key, package, &contracts, languages, cx)
                            })
                            .map_err(|error| error.to_string())
                            .and_then(|loaded| loaded);
                        let rollback_pool = pool.clone();
                        let rollback_host = this.clone();
                        let mut rollback_cx = cx.clone();
                        StartupAttempt::new(
                            async move {
                                match activation? {
                                    Some(execution) => execution
                                        .await
                                        .map(|_| ())
                                        .map_err(|error| error.to_string()),
                                    None => Ok(()),
                                }
                            },
                            move || {
                                if has_main {
                                    let _ = rollback_pool.unload(key);
                                }
                                let _ = rollback_host.update(&mut rollback_cx, |host, cx| {
                                    host.remove_lifecycle(key, cx);
                                });
                            },
                        )
                    },
                    |entry| {
                        let name = entry.name.as_deref().unwrap_or("<invalid package>");
                        match &entry.result {
                            LoadResult::Loaded => tracing::info!(target: "knot::extensions", "extension loaded: {name}"),
                            LoadResult::NotLoaded(cause) => {
                                tracing::info!(target: "knot::extensions", "extension {name}: {cause}")
                            }
                            LoadResult::Failed(cause) => tracing::error!(
                                target: "knot::extensions",
                                "extension failed: {name} ({}): {cause}",
                                entry.directory.display()
                            ),
                        }
                        let _ = report_host.update(&mut report_cx, |host, cx| {
                            if let Some(snapshot) = &mut host.startup_report {
                                snapshot.report.entries.push(entry.clone());
                            }
                            cx.notify();
                        });
                    },
                )
                .await;
            let _ = this.update(cx, |host, cx| {
                if let Some(snapshot) = &mut host.startup_report {
                    snapshot.state = StartupState::Complete;
                    snapshot.report = report;
                }
                cx.notify();
            });
            let _ = done_sender.send(());
        }));
        Some(done_receiver)
    }

    /// Ask the user about every undecided entitlement of the discovered
    /// installed packages, record the answers, and return the packages that
    /// may not load with their report causes. Without anything undecided, no
    /// window opens.
    pub(super) async fn consent_to_entitlements(
        packages: &[&InstalledPackage],
        cx: &mut gpui::AsyncApp,
    ) -> BTreeMap<String, String> {
        let undecided = cx.update(|cx| {
            entitlement_policy::undecided(packages.iter().copied(), &entitlements::grants(cx))
        });
        if !undecided.is_empty() {
            let answer = cx.update(|cx| consent::open(undecided, cx));
            // A window closed without an answer decides nothing.
            let decisions = answer.await.unwrap_or_default();
            cx.update(|cx| {
                for (package, decision) in decisions {
                    entitlements::decide(&package.name, &package.entitlements, decision, cx);
                }
            });
        }
        cx.update(|cx| {
            entitlement_policy::not_loaded(packages.iter().copied(), &entitlements::grants(cx))
        })
    }

    /// Why a restarted `package` may not load, after asking about an entitlement
    /// the user has not decided on.
    pub(super) async fn restart_block(
        package: &InstalledPackage,
        window: Option<gpui::WeakEntity<KnotWindow>>,
        cx: &mut gpui::AsyncApp,
    ) -> Option<String> {
        let grants = cx.update(|cx| entitlements::grants(cx));
        if let Some(undecided) = entitlement_policy::undecided_package(package, &grants) {
            let wanted = undecided
                .entitlements
                .iter()
                .map(|entitlement| format!("{}: {}", entitlement.name(), entitlement.summary()))
                .collect::<Vec<_>>()
                .join("\n");
            let receiver = match window {
                Some(window) => window
                    .update(cx, |window, cx| {
                        window.begin_confirmation(
                            None,
                            crate::app::transient::PromptText {
                                title: format!("Allow {} to load?", undecided.display_name),
                                message: Some(format!(
                                    "{} {} asks for:\n{wanted}",
                                    undecided.name, undecided.version
                                )),
                            },
                            "Allow".into(),
                            "Dismiss".into(),
                            cx,
                        )
                    })
                    .ok()
                    .and_then(Result::ok),
                None => None,
            };
            let allowed = match receiver {
                Some(receiver) => matches!(
                    receiver.await,
                    Ok(crate::app::transient::TransientOutcome::Confirmed)
                ),
                None => false,
            };
            if allowed {
                cx.update(|cx| {
                    entitlements::decide(
                        &undecided.name,
                        &undecided.entitlements,
                        entitlement_policy::Decision::Granted,
                        cx,
                    )
                });
            }
        }
        let grants = cx.update(|cx| entitlements::grants(cx));
        entitlement_policy::not_loaded_cause(package, &grants)
    }

    /// Stop one package with a terminating unload, as quitting would.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn unload_package_for_test(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(key) = self.package_keys.get(name).copied() {
            self.unload_lifecycle(key, cx);
        }
    }

    /// Stop one package with a terminating unload, rediscover it (bundled
    /// sources, or its installed directory re-read from disk), and load a fresh
    /// lifecycle. The outcome replaces the package's startup report entry.
    /// Dependents keep running; they share only the global command namespace.
    ///
    /// An entitlement the user has not decided on is asked about in `window`
    /// with the native confirmation; without a window, or when it is
    /// dismissed, the package stays unloaded and nothing is stored. A denial
    /// is never overridden here.
    pub(in crate::app) fn restart_package(
        &mut self,
        name: String,
        window: Option<gpui::WeakEntity<KnotWindow>>,
        cx: &mut Context<Self>,
    ) -> Task<LoadEntry> {
        let root = self
            .startup_report
            .as_ref()
            .filter(|snapshot| snapshot.state == StartupState::Complete)
            .map(|snapshot| snapshot.root.clone());
        let Some(root) = root else {
            return Task::ready(LoadEntry {
                directory: PathBuf::new(),
                name: Some(name),
                result: LoadResult::Failed("extension startup is still running".into()),
            });
        };
        if let Some(key) = self.package_keys.get(&name).copied() {
            self.unload_lifecycle(key, cx);
        }
        let bundled = self.bundled;
        let discovery = cx.background_executor().spawn(async move {
            crate::app::extensions::package::discover_all(
                &root,
                crate::app::extensions::bundled::report(bundled),
            )
        });
        let pool = self.pool.clone();
        let next_extension_id = self.next_extension_id.clone();
        cx.spawn(async move |this, cx| {
            let discovered = discovery.await;
            let contracts = contract_packages(&discovered.packages);
            let found = discovered
                .packages
                .into_iter()
                .find(|package| package.manifest.name == name);
            let disabled = cx.update(|cx| {
                crate::app::settings::strings(crate::app::settings::EXTENSIONS_DISABLED, cx)
            });
            let blocked = match &found {
                Some(package) => match knot_model::extensions::disabled::cause(&name, &disabled) {
                    Some(cause) => Some(cause),
                    None => Self::restart_block(package, window, cx).await,
                },
                None => None,
            };
            let entry = match found {
                Some(package) if blocked.is_some() => LoadEntry {
                    directory: package.directory,
                    name: Some(name),
                    result: LoadResult::NotLoaded(blocked.unwrap()),
                },
                Some(package) => {
                    let languages = compile_package_languages(
                        package.contributions.languages.clone(),
                        cx.background_executor(),
                    )
                    .await;
                    let id = next_extension_id.fetch_add(1, Ordering::Relaxed);
                    assert_ne!(id, u64::MAX, "extension identity exhausted");
                    let key = ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
                    let has_main = package.manifest.main.is_some();
                    let activation = this
                        .update(cx, |host, cx| {
                            if let Some(missing) = package
                                .manifest
                                .requires
                                .iter()
                                .find(|dependency| !host.package_keys.contains_key(*dependency))
                            {
                                return Err(format!("missing required extension {missing}"));
                            }
                            host.activate_package(key, &package, &contracts, languages, cx)
                        })
                        .map_err(|error| error.to_string())
                        .and_then(|loaded| loaded);
                    let result = match activation {
                        Ok(Some(execution)) => execution
                            .await
                            .map(|_| ())
                            .map_err(|error| error.to_string()),
                        Ok(None) => Ok(()),
                        Err(cause) => Err(cause),
                    };
                    match &result {
                        Ok(()) => {
                            let _ = this.update(cx, |_, cx| {
                                crate::app::themes::reapply(cx);
                                crate::app::commands::keymaps::reapply(cx);
                            });
                        }
                        Err(_) => {
                            if has_main {
                                let _ = pool.unload(key);
                            }
                            let _ = this.update(cx, |host, cx| host.remove_lifecycle(key, cx));
                        }
                    }
                    LoadEntry {
                        directory: package.directory,
                        name: Some(name),
                        result: match result {
                            Ok(()) => LoadResult::Loaded,
                            Err(cause) => LoadResult::Failed(cause),
                        },
                    }
                }
                None => {
                    let rejected = discovered
                        .diagnostics
                        .into_iter()
                        .find(|diagnostic| diagnostic.name.as_deref() == Some(name.as_str()));
                    LoadEntry {
                        directory: rejected
                            .as_ref()
                            .map(|diagnostic| diagnostic.directory.clone())
                            .unwrap_or_default(),
                        name: Some(name),
                        result: LoadResult::Failed(
                            rejected
                                .map(|diagnostic| diagnostic.cause)
                                .unwrap_or_else(|| "the package is no longer installed".into()),
                        ),
                    }
                }
            };
            match &entry.result {
                LoadResult::Loaded => {
                    tracing::info!(
                        target: "knot::extensions",
                        "extension restarted: {}",
                        entry.name.as_deref().unwrap_or_default()
                    )
                }
                LoadResult::NotLoaded(cause) => tracing::info!(
                    target: "knot::extensions",
                    "extension not restarted: {}: {cause}",
                    entry.name.as_deref().unwrap_or_default()
                ),
                LoadResult::Failed(cause) => tracing::error!(
                    target: "knot::extensions",
                    "extension restart failed: {}: {cause}",
                    entry.name.as_deref().unwrap_or_default()
                ),
            }
            let _ = this.update(cx, |host, cx| {
                host.replace_report_entry(entry.clone(), cx);
            });
            entry
        })
    }

    /// Replace the startup report entry of `entry.name`, or push it when the
    /// report has none, so a later restart or toggle shows what last happened.
    pub(super) fn replace_report_entry(&mut self, entry: LoadEntry, cx: &mut Context<Self>) {
        if let Some(snapshot) = &mut self.startup_report {
            match snapshot
                .report
                .entries
                .iter_mut()
                .find(|existing| existing.name == entry.name)
            {
                Some(existing) => *existing = entry,
                None => snapshot.report.entries.push(entry),
            }
        }
        cx.notify();
    }

    pub(crate) fn report_extensions_root_error(&mut self, cause: String, cx: &mut Context<Self>) {
        self.startup_report = Some(StartupReportSnapshot {
            root: PathBuf::from("<user extensions>"),
            state: StartupState::Complete,
            report: LoadReport {
                entries: vec![LoadEntry {
                    directory: PathBuf::from("<user extensions>"),
                    name: None,
                    result: LoadResult::Failed(cause.clone()),
                }],
            },
        });
        tracing::error!(target: "knot::extensions", "cannot locate installed extensions: {cause}");
        cx.notify();
    }

    /// Records `package` as the live package of `key`, with what it declared.
    pub(super) fn admit_package(&mut self, key: ExtensionKey, package: &InstalledPackage) {
        self.package_keys.insert(package.manifest.name.clone(), key);
        self.package_display_names.insert(
            key,
            package
                .manifest
                .display_name
                .clone()
                .unwrap_or_else(|| package.manifest.name.clone()),
        );
        self.declared_entitlements
            .insert(key, package.manifest.entitlements.clone());
        self.package_assets.insert(key, package.assets.clone());
    }

    /// Admit `package` under `key`, commit its declarative contributions on
    /// the foreground, and — when `manifest.main` is present — start its
    /// runtime lifecycle. Callers unload `key` (when it started an isolate)
    /// and call `remove_lifecycle(key, cx)` on failure.
    pub(super) fn activate_package(
        &mut self,
        key: ExtensionKey,
        package: &InstalledPackage,
        contracts: &BTreeMap<String, InstalledPackage>,
        compiled_languages: Result<Vec<crate::app::languages::CompiledLanguage>, String>,
        cx: &mut Context<Self>,
    ) -> Result<Option<ExtensionExecution>, String> {
        crate::app::extensions::package::validate_package_api(&package.manifest)?;
        let compiled_languages = compiled_languages?;
        let main_bundle = if package.manifest.main.is_some() {
            let graph = graph_for_package(package, contracts)?;
            let owner = package_owner(package)?;
            Some((graph, owner))
        } else {
            None
        };
        self.admit_package(key, package);
        self.register_package_contributions(key, &package.contributions, compiled_languages, cx)?;
        match main_bundle {
            Some((graph, owner)) => self.load_package(key, graph, Some(owner)).map(Some),
            None => Ok(None),
        }
    }

    pub(super) fn register_package_contributions(
        &mut self,
        key: ExtensionKey,
        contributions: &crate::app::extensions::package::PackageContributions,
        compiled_languages: Vec<crate::app::languages::CompiledLanguage>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let theme_owner = crate::app::themes::ThemeOwner {
            extension: key.extension,
            lifecycle: key.lifecycle,
        };
        for color in &contributions.colors {
            let color_key = color.key.clone();
            cx.default_global::<crate::app::themes::ApplicationThemes>()
                .0
                .define_color(theme_owner, color.clone())
                .map_err(|_| format!("color {color_key} is already defined"))?;
        }

        if !contributions.icons.is_empty() {
            let icon_owner = knot_model::icons::IconOwner {
                extension: key.extension,
                lifecycle: key.lifecycle,
            };
            for (name, definition) in &contributions.icons {
                if let knot_model::icons::IconSource::Lucide(glyph) = &definition.source
                    && !crate::app::icons::glyph_exists(glyph)
                {
                    return Err(format!("icon {name}: unknown Lucide icon {glyph}"));
                }
                cx.default_global::<crate::app::icons::ApplicationIcons>()
                    .0
                    .define(icon_owner, name, definition.clone())
                    .map_err(|_| format!("icon {name} already has a default icon"))?;
            }
            crate::app::icons::refresh_icons(cx);
        }

        let language_owner = crate::app::languages::LanguageOwner {
            extension: key.extension,
            lifecycle: key.lifecycle,
        };
        for language in compiled_languages {
            let definition = language.definition();
            let id = definition.info.id.clone();
            let settings: Vec<_> = definition.settings.clone().into_iter().collect();
            cx.default_global::<crate::app::settings::ApplicationSettings>()
                .0
                .check_language_defaults(&settings)
                .map_err(|(setting_key, error)| match error {
                    knot_model::settings::SettingsError::TypeMismatch { expected } => format!(
                        "language {id}: language setting {setting_key} requires a value of type {}",
                        expected.name()
                    ),
                    _ => format!(
                        "language {id}: language settings name {setting_key}, which no package or native code defines"
                    ),
                })?;
            crate::app::languages::register(language_owner, language, cx);
        }

        for theme in &contributions.themes {
            cx.default_global::<crate::app::themes::ApplicationThemes>()
                .0
                .register(theme_owner, theme.clone());
        }

        if !contributions.keymap_presets.is_empty() {
            let preset_owner = crate::app::commands::keymaps::PresetOwner {
                extension: key.extension,
                lifecycle: key.lifecycle,
            };
            let presets = &mut cx
                .default_global::<crate::app::commands::keymaps::ApplicationKeymapPresets>()
                .0;
            for spec in &contributions.keymap_presets {
                presets.register_spec(preset_owner, spec);
            }
        }

        Ok(())
    }
}
