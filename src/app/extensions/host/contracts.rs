//! Calls to providers of the contracts Knot defines: completion and paste.

use super::*;

/// The package that defines the contracts Knot itself asks.
pub(super) const KNOT_CONTRACTS: &str = "knot";

/// The name of the completion contract.
pub(super) const COMPLETION_CONTRACT: &str = "completion";

/// The name of a language's paste contract.
pub(super) fn paste_contract(language: &str) -> String {
    format!("paste.{language}")
}

/// A call to a provider of a Knot-defined contract. Knot is the consumer and
/// trusts its own descriptor, so `settle` checks the provider's result only.
pub(crate) struct NativeContractCall {
    execution: knot_host::pool::ExtensionProviderExecution<knot_protocol::ProviderCallResponse>,
    binding: knot_model::contracts::ContractBinding,
    label: String,
    method: &'static str,
}

impl NativeContractCall {
    /// The provider's JSON result, or why the call failed: it threw, stopped,
    /// or answered what the contract does not allow.
    pub(crate) async fn settle(self) -> Result<String, String> {
        let result = self
            .execution
            .await
            .unwrap_or_else(|error| Err(error.to_string()))?;
        self.binding
            .check_result_text(self.method, &result)
            .map_err(|message| format!("{}: {message}", self.label))?;
        Ok(result)
    }
}

#[cfg(test)]
pub(crate) fn completion_provider_count(cx: &App) -> usize {
    entity(cx)
        .map(|host| host.read(cx).completion_providers().len())
        .unwrap_or_default()
}

/// The `completion` providers a completion of `resource` asks, oldest first;
/// none without an extension host.
pub(crate) fn completion_providers(
    resource: Option<&knot_model::resource::ResourceUri>,
    cx: &App,
) -> Vec<crate::app::completion::CompletionProviderRegistration> {
    cx.try_global::<ApplicationExtensionHost>()
        .map(|host| host._host.read(cx).completion_providers_for(resource, cx))
        .unwrap_or_default()
}

impl ProductExtensionHost {
    /// Every `completion` contract provider, oldest first, each labelled with
    /// its package.
    pub(super) fn completion_providers(
        &self,
    ) -> Vec<crate::app::completion::CompletionProviderRegistration> {
        self.semantics
            .providers()
            .contracts(KNOT_CONTRACTS, COMPLETION_CONTRACT)
            .map(
                |provider| crate::app::completion::CompletionProviderRegistration {
                    id: provider.id,
                    extension: provider.extension,
                    lifecycle: provider.lifecycle,
                    label: self
                        .lifecycle_label(ExtensionKey::new(provider.extension, provider.lifecycle))
                        .unwrap_or_else(|| provider.contract.name.clone()),
                    trigger_characters: provider.trigger_characters.clone(),
                },
            )
            .collect()
    }
}

/// Open a completion in the editor `target` captured, asking `providers`, or
/// every completion provider when none are given.
pub(crate) fn start_completion(
    target: ProductCommandTarget,
    providers: Option<Vec<crate::app::completion::CompletionProviderRegistration>>,
    trigger: crate::app::completion::CompletionTrigger,
    cx: &mut App,
) -> knot_protocol::CommandOutcome {
    let host = cx.global::<ApplicationExtensionHost>()._host.clone();
    host.update(cx, |host, cx| {
        host.start_completion(target, providers, trigger, cx)
    })
}

impl ProductExtensionHost {
    pub(super) fn start_completion(
        &mut self,
        target: ProductCommandTarget,
        providers: Option<Vec<crate::app::completion::CompletionProviderRegistration>>,
        trigger: crate::app::completion::CompletionTrigger,
        cx: &mut Context<Self>,
    ) -> knot_protocol::CommandOutcome {
        let document = match target.document_id(cx) {
            Ok(document) => document,
            Err(outcome) => return outcome,
        };
        let Some((document, resource)) = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()
            .and_then(|documents| {
                let document = documents.0.read(cx).get(document)?;
                Some((
                    document.identity().to_string(),
                    document.resource_uri().cloned(),
                ))
            })
        else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let Some(workbench) = target.workbench.upgrade() else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let workbench = workbench.read(cx);
        let Some(editor) = target
            .tab
            .and_then(|captured| workbench.tab(captured.pane, captured.tab))
            .filter(|tab| Some(tab.surface_id()) == target.surface())
            .and_then(|tab| workbench.editor(tab))
            .map(|view| view.read(cx).editor().clone())
        else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let window = product::window_id(target.window.entity_id());
        self.completion_editors
            .retain(|editor| editor.upgrade().is_some());
        if !self
            .completion_editors
            .iter()
            .any(|candidate| candidate.upgrade().as_ref() == Some(&editor))
        {
            self.completion_editors.push(editor.downgrade());
        }
        let providers =
            providers.unwrap_or_else(|| self.completion_providers_for(resource.as_ref(), cx));
        let requests = editor.update(cx, |editor, cx| {
            editor.start_completion(providers, trigger, (document.clone(), window.clone()), cx)
        });
        self.send_completion_requests(editor, requests, &document, &window, cx);
        knot_protocol::CommandOutcome::Completed
    }
}

/// Send the provider `requests` an open completion of `editor` owes, for the
/// document and window it opened in.
pub(crate) fn send_completion_requests(
    editor: Entity<crate::app::editor::Editor>,
    requests: Vec<(
        crate::app::completion::CompletionProviderRegistration,
        crate::app::completion::CompletionRequest,
    )>,
    document: String,
    window: String,
    cx: &mut App,
) {
    let host = cx.global::<ApplicationExtensionHost>()._host.clone();
    host.update(cx, |host, cx| {
        host.send_completion_requests(editor, requests, &document, &window, cx)
    });
}

impl ProductExtensionHost {
    /// Ask each provider of `requests` for `editor`'s completion, for
    /// `document` in `window`. A request cancels the provider's earlier one, and
    /// its answer settles back into the editor.
    pub(super) fn send_completion_requests(
        &mut self,
        editor: Entity<crate::app::editor::Editor>,
        requests: Vec<(
            crate::app::completion::CompletionProviderRegistration,
            crate::app::completion::CompletionRequest,
        )>,
        document: &str,
        window: &str,
        cx: &mut Context<Self>,
    ) {
        for (provider, request) in requests {
            editor.update(cx, |editor, _| {
                editor.cancel_completion_request(provider.id)
            });
            let method = "provideCompletions";
            let execution = self
                .semantics
                .providers()
                .registration(provider.id)
                .map(|registration| &registration.contract)
                .ok_or_else(|| "the completion provider is no longer served".to_owned())
                .and_then(|contract| {
                    let execution = self
                        .pool
                        .call_provider(
                            ExtensionKey::new(provider.extension, provider.lifecycle),
                            knot_protocol::ProviderCallRequest {
                                registration: request.registration,
                                method: method.into(),
                                argument: request.argument(document),
                                window: Some(window.to_owned()),
                            },
                        )
                        .map_err(|error| error.to_string())?;
                    Ok(NativeContractCall {
                        execution,
                        binding: knot_model::contracts::ContractBinding::new(
                            contract.schema.clone(),
                            None,
                        ),
                        label: contract.label(),
                        method,
                    })
                });
            let generation = request.generation;
            let editor_for_task = editor.clone();
            let label = provider.label.clone();
            let started = std::time::Instant::now();
            let task = cx.spawn(async move |_, cx| {
                let result = match execution {
                    Ok(call) => call.settle().await,
                    Err(error) => Err(error),
                };
                tracing::debug!(
                    target: "knot::completion",
                    "{label} answered a request for {:?} in {:?}",
                    request.prefix,
                    started.elapsed(),
                );
                editor_for_task.update(cx, |editor, cx| {
                    editor.apply_completion_response(request.response(result), cx);
                });
            });
            editor.update(cx, |editor, _| {
                editor.retain_completion_task(generation, provider.id, task)
            });
        }
    }
}

/// Start the paste provider of `request`'s language, when one is served;
/// `None` when the paste needs no provider.
pub(crate) fn call_paste_provider(
    target: &ProductCommandTarget,
    request: &knot_model::editor::PasteRequest,
    cx: &mut App,
) -> Option<NativeContractCall> {
    let document = target.document_id(cx).ok()?;
    let window = product::window_id(target.window.entity_id());
    entity(cx)?.update(cx, |host, cx| {
        let document = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()?
            .0
            .read(cx)
            .get(document)?;
        host.paste_provider_call(document, Some(window), request, cx)
    })
}

impl ProductExtensionHost {
    /// Start the latest paste provider registered for `request`'s language
    /// that applies to `document`.
    pub(super) fn paste_provider_call(
        &mut self,
        document: &crate::app::documents::Document,
        window: Option<String>,
        request: &knot_model::editor::PasteRequest,
        cx: &App,
    ) -> Option<NativeContractCall> {
        let name = paste_contract(&request.language);
        let owners = crate::app::folder_config::owner_scope(cx);
        let provider = self
            .semantics
            .providers()
            .contracts(KNOT_CONTRACTS, &name)
            .filter(|provider| {
                let owner = ExtensionKey::new(provider.extension, provider.lifecycle);
                owners.applies_to(owner, document.resource_uri())
            })
            .last()?;
        let contract = &provider.contract;
        let method = "providePaste";
        let execution = self
            .pool
            .call_provider(
                ExtensionKey::new(provider.extension, provider.lifecycle),
                knot_protocol::ProviderCallRequest {
                    registration: provider.id,
                    method: method.into(),
                    argument: request.argument(&document.identity().to_string()),
                    window,
                },
            )
            .ok()?;
        Some(NativeContractCall {
            execution,
            binding: knot_model::contracts::ContractBinding::new(contract.schema.clone(), None),
            label: contract.label(),
            method,
        })
    }

    /// The `completion` providers that apply to `resource`, oldest first.
    pub(super) fn completion_providers_for(
        &self,
        resource: Option<&knot_model::resource::ResourceUri>,
        cx: &App,
    ) -> Vec<crate::app::completion::CompletionProviderRegistration> {
        let owners = crate::app::folder_config::owner_scope(cx);
        let mut providers = self.completion_providers();
        providers.retain(|provider| {
            let owner = ExtensionKey::new(provider.extension, provider.lifecycle);
            owners.applies_to(owner, resource)
        });
        providers
    }

    pub(super) fn cancel_completion_provider(
        &mut self,
        registration: knot_protocol::ProviderRegistrationId,
        cx: &mut App,
    ) {
        self.completion_editors.retain(|editor| {
            let Some(editor) = editor.upgrade() else {
                return false;
            };
            editor.update(cx, |editor, cx| {
                editor.cancel_completion_provider(registration, cx)
            });
            true
        });
    }
}
