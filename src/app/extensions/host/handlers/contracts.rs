//! Contracts between packages and calls of their callbacks.

use super::*;

/// A contract as a package's `serve` describes it: the package whose contract
/// module defines it, its name, and the provider's schema.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = ServeArguments::check)]
pub(crate) struct ServeArguments {
    pub owner: String,
    pub name: String,
    pub schema: knot_model::contracts::ContractSchema,
    pub options: Option<ServeOptions>,
}

impl ServeArguments {
    fn check(&self) -> Result<(), DecodeError> {
        if self.options.is_some() && (self.owner != "knot" || self.name != "completion") {
            return Err(
                DecodeError::invalid("are only for the completion contract").within("options")
            );
        }
        Ok(())
    }
}

/// What a completion provider declares when it serves.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(strict)]
pub(crate) struct ServeOptions {
    #[argument(default)]
    pub trigger_characters: Vec<char>,
}

/// A contract as a package's `client` describes it, with the consumer's schema.
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ClientArguments {
    pub owner: String,
    pub name: String,
    pub schema: knot_model::contracts::ContractSchema,
}

/// The argument travels as JSON text, which goes to the provider unchanged.
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct CallContractArguments {
    pub client: knot_protocol::ContractClientId,
    pub method: String,
    pub argument: String,
    pub window: Option<String>,
}

#[derive(Debug, HostError)]
pub(crate) enum ContractClientError {
    #[error(transparent)]
    Semantic(SemanticError),
    #[error(
        code = "ContractNotFound",
        message = "no package serves {owner} {name}"
    )]
    NotFound { owner: String, name: String },
}
impl From<AccessError> for ContractClientError {
    fn from(error: AccessError) -> Self {
        Self::Semantic(error.into())
    }
}
impl From<SemanticError> for ContractClientError {
    fn from(error: SemanticError) -> Self {
        Self::Semantic(error)
    }
}

/// Failures of a call through a contract client.
#[derive(Debug, HostError)]
pub(crate) enum ContractCallError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "ContractNotFound",
        message = "the contract registration is no longer served"
    )]
    NotFound,
    #[error(
        code = "UnsupportedOperation",
        message = "a package calls the contracts it serves directly, not through a client"
    )]
    OwnContract,
    #[error(code = "ContractViolation", message = "{message}")]
    Violation { message: String },
    #[error(code = "ProviderFailure", message = "{message}")]
    Failure { message: String },
}
impl From<AccessError> for ContractCallError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[host_operation("serveContract")]
pub(crate) async fn serve_contract(
    context: HostContext,
    arguments: ServeArguments,
) -> Result<knot_protocol::ProviderRegistrationId, SemanticError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.semantics.serve_contract(
            &request,
            knot_model::providers::ServedContract {
                owner: arguments.owner,
                name: arguments.name,
                schema: Arc::new(arguments.schema),
            },
            arguments
                .options
                .map(|options| options.trigger_characters)
                .unwrap_or_default(),
        )
    })?
}

/// Binds the caller to the latest registration serving the contract, which
/// its calls then address.
#[host_operation("contractClient")]
pub(crate) async fn contract_client(
    context: HostContext,
    arguments: ClientArguments,
) -> Result<knot_protocol::ContractClientId, ContractClientError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.semantics
            .bind_contract_client(
                &request,
                &arguments.owner,
                &arguments.name,
                arguments.schema,
            )?
            .ok_or(ContractClientError::NotFound {
                owner: arguments.owner,
                name: arguments.name,
            })
    })?
}

/// Runs a method of the registration a client is bound to and answers with
/// its JSON result as text, checking the argument and the result against the
/// consumer's and the provider's schemas. The callbacks the argument carries
/// become callable by the provider, and those of the result by the caller.
#[host_operation("callContract")]
pub(crate) async fn call_contract(
    context: HostContext,
    arguments: CallContractArguments,
) -> Result<String, ContractCallError> {
    let caller = context.request.extension;
    let caller_lifecycle = context.request.lifecycle;
    let method = arguments.method.clone();
    let (execution, binding, label) = context.foreground(move |host, _| {
        let (client, provider) = host
            .semantics
            .providers()
            .client(arguments.client, caller)
            .ok_or(ContractCallError::NotFound)?;
        if provider.extension == caller {
            return Err(ContractCallError::OwnContract);
        }
        let label = provider.contract.label();
        let binding = client.binding.clone();
        let (registration, extension, lifecycle) =
            (provider.id, provider.extension, provider.lifecycle);
        let argument = serde_json::from_str(&arguments.argument).map_err(|error| {
            ContractCallError::Failure {
                message: error.to_string(),
            }
        })?;
        let handles = binding
            .validate_argument(&arguments.method, &argument)
            .map_err(|violation| ContractCallError::Violation {
                message: format!("{label}: {violation}"),
            })?;
        let execution = host
            .pool
            .call_provider(
                ExtensionKey::new(extension, lifecycle),
                knot_protocol::ProviderCallRequest {
                    registration,
                    method: arguments.method,
                    argument: arguments.argument,
                    window: arguments.window,
                },
            )
            .map_err(|_| ContractCallError::NotFound)?;
        host.semantics
            .grant_callbacks(&handles, extension, lifecycle);
        Ok((execution, binding, label))
    })??;
    settle_call(
        &context,
        execution,
        &binding,
        &method,
        &label,
        caller,
        caller_lifecycle,
    )
    .await
}

/// Awaits a provider's answer, checks it against `binding`, and lets the
/// caller call the callbacks it carries. When the caller stopped waiting, the
/// disposables it would have received are disposed.
async fn settle_call(
    context: &HostContext,
    execution: knot_host::pool::ExtensionProviderExecution<knot_protocol::ProviderCallResponse>,
    binding: &knot_model::contracts::ContractBinding,
    method: &str,
    label: &str,
    caller: ExtensionId,
    caller_lifecycle: ExtensionLifecycleId,
) -> Result<String, ContractCallError> {
    let result = match execution.await {
        Ok(Ok(result)) => result,
        Ok(Err(message)) => return Err(ContractCallError::Failure { message }),
        Err(error) => {
            return Err(ContractCallError::Failure {
                message: error.to_string(),
            });
        }
    };
    let value = serde_json::from_str(&result).map_err(|error| ContractCallError::Failure {
        message: error.to_string(),
    })?;
    let handles = binding
        .validate_result(method, &value)
        .map_err(|violation| ContractCallError::Violation {
            message: format!("{label}: {violation}"),
        })?;
    let granted = context.foreground(|host, _| {
        host.semantics
            .grant_callbacks(&handles, caller, caller_lifecycle);
    });
    if let Err(error) = granted {
        let _ = context
            .host
            .update(&mut context.application.clone(), |host, cx| {
                let unheld = host.semantics.providers().unheld_disposables(&handles);
                host.dispose_unheld(unheld, cx);
            });
        return Err(error.into());
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct CallCallbackArguments {
    pub handle: u64,
    pub argument: String,
    pub window: Option<String>,
}

/// Runs a callback a package received in a call or its result, in the
/// package that sent it, with the same checks and grants as a contract call.
#[host_operation("callCallback")]
pub(crate) async fn call_callback(
    context: HostContext,
    arguments: CallCallbackArguments,
) -> Result<String, ContractCallError> {
    let caller = context.request.extension;
    let caller_lifecycle = context.request.lifecycle;
    let (execution, binding) = context.foreground(move |host, _| {
        let registration = host
            .semantics
            .providers()
            .callback(arguments.handle, caller, caller_lifecycle)
            .ok_or(ContractCallError::NotFound)?;
        let binding =
            knot_model::contracts::ContractBinding::new(registration.contract.schema.clone(), None);
        let (id, extension, lifecycle) = (
            registration.id,
            registration.extension,
            registration.lifecycle,
        );
        let argument = serde_json::from_str(&arguments.argument).map_err(|error| {
            ContractCallError::Failure {
                message: error.to_string(),
            }
        })?;
        let handles = binding
            .validate_argument(CALLBACK_METHOD, &argument)
            .map_err(|violation| ContractCallError::Violation {
                message: format!("callback: {violation}"),
            })?;
        let execution = host
            .pool
            .call_provider(
                ExtensionKey::new(extension, lifecycle),
                knot_protocol::ProviderCallRequest {
                    registration: id,
                    method: CALLBACK_METHOD.into(),
                    argument: arguments.argument,
                    window: arguments.window,
                },
            )
            .map_err(|_| ContractCallError::NotFound)?;
        host.semantics
            .grant_callbacks(&handles, extension, lifecycle);
        Ok::<_, ContractCallError>((execution, binding))
    })??;
    settle_call(
        &context,
        execution,
        &binding,
        CALLBACK_METHOD,
        "callback",
        caller,
        caller_lifecycle,
    )
    .await
}

/// The one method of a callback's contract.
pub(crate) const CALLBACK_METHOD: &str = "call";

#[cfg(test)]
mod tests {
    use super::*;
    use knot_protocol::arguments::decode_test_value;

    #[test]
    fn only_the_completion_contract_takes_options() {
        let serve = |owner: &str, name: &str| {
            decode_test_value::<ServeArguments>(&serde_json::json!({
                "owner": owner,
                "name": name,
                "schema": r#"{"run":{"kind":"fn","argument":{"kind":"void"},"result":{"kind":"void"}}}"#,
                "options": { "triggerCharacters": [".", ":"] },
            }))
        };
        let served = serve("knot", "completion").unwrap();
        assert_eq!(served.options.unwrap().trigger_characters, ['.', ':']);
        for (owner, name) in [("knot", "paste.rust"), ("@example/a", "completion")] {
            let Err(DecodeError::Field(error)) = serve(owner, name) else {
                panic!("{owner} {name} takes options");
            };
            assert_eq!(
                error.to_string(),
                "options are only for the completion contract"
            );
        }
    }
}
