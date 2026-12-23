//! Served contracts: registrations in registration order, owned by the
//! lifecycle that registered them. A contract may have several registrations;
//! lookups return the latest one or all of them, oldest first. A contract
//! client binds one consumer to one registration and lives as long as both.
//! A callback a package sends in a call is a registration of the contract
//! `knot callback`, whose one method `call` is the function; the packages it
//! was sent to are granted calls to it. A disposable ends with its receivers:
//! removing the last lifecycle granted one reports it for disposal.

use std::sync::Arc;

use knot_protocol::{ContractClientId, ExtensionId, ExtensionLifecycleId, ProviderRegistrationId};

use crate::contracts::{CallbackHandle, ContractBinding, ContractSchema};

/// The owner and name of the contract a callback registers as.
pub const CALLBACK_OWNER: &str = "knot";
pub const CALLBACK_NAME: &str = "callback";

/// The contract a registration serves: the package whose contract module
/// defines it, its name there, and the provider's schema.
#[derive(Clone, Debug, PartialEq)]
pub struct ServedContract {
    pub owner: String,
    pub name: String,
    pub schema: Arc<ContractSchema>,
}

impl ServedContract {
    /// The contract as violations and failures name it.
    pub fn label(&self) -> String {
        format!("{} {}", self.owner, self.name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderRegistration {
    pub id: ProviderRegistrationId,
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub contract: ServedContract,
    /// The characters that open a completion from this provider alone, for a
    /// `completion` provider; empty for others.
    pub trigger_characters: Vec<char>,
}

/// One consumer's binding to a contract registration, with the schemas its
/// calls validate against.
#[derive(Clone, Debug)]
pub struct ContractClient {
    pub id: ContractClientId,
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub registration: ProviderRegistrationId,
    consumer: Arc<ContractSchema>,
    pub binding: ContractBinding,
}

/// A lifecycle's permission to call a callback whose handle it received.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grant {
    callback: ProviderRegistrationId,
    disposable: bool,
    extension: ExtensionId,
    lifecycle: ExtensionLifecycleId,
}

#[derive(Debug, Default)]
pub struct ProviderRegistry {
    next_registration: u64,
    next_client: u64,
    /// Kept in registration order, which identities also follow.
    registrations: Vec<ProviderRegistration>,
    clients: Vec<ContractClient>,
    /// The callbacks each lifecycle may call: it received their handles.
    grants: Vec<Grant>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn serve(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        contract: ServedContract,
        trigger_characters: Vec<char>,
    ) -> ProviderRegistrationId {
        self.next_registration += 1;
        let id = ProviderRegistrationId::new(self.next_registration);
        self.registrations.push(ProviderRegistration {
            id,
            extension,
            lifecycle,
            contract,
            trigger_characters,
        });
        id
    }

    /// Removes a registration the lifecycle owns, with the clients bound to
    /// it; false when it owns none under that identity.
    pub fn unregister(
        &mut self,
        id: ProviderRegistrationId,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> bool {
        let before = self.registrations.len();
        self.registrations.retain(|registration| {
            !(registration.id == id
                && registration.extension == extension
                && registration.lifecycle == lifecycle)
        });
        self.clients.retain(|client| client.registration != id);
        self.grants.retain(|grant| grant.callback != id);
        self.registrations.len() != before
    }

    pub fn registration(&self, id: ProviderRegistrationId) -> Option<&ProviderRegistration> {
        self.registrations
            .iter()
            .find(|registration| registration.id == id)
    }

    /// The most recent registration serving `owner`'s contract `name`.
    pub fn latest_contract(&self, owner: &str, name: &str) -> Option<&ProviderRegistration> {
        self.registrations.iter().rev().find(|registration| {
            registration.contract.owner == owner && registration.contract.name == name
        })
    }

    /// Every registration serving `owner`'s contract `name`, oldest first.
    pub fn contracts<'a>(
        &'a self,
        owner: &'a str,
        name: &'a str,
    ) -> impl Iterator<Item = &'a ProviderRegistration> {
        self.registrations.iter().filter(move |registration| {
            registration.contract.owner == owner && registration.contract.name == name
        })
    }

    /// Binds a consumer with schema `consumer` to a contract registration,
    /// reusing its binding with the same schema. None when the registration
    /// is gone.
    pub fn bind(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        registration: ProviderRegistrationId,
        consumer: ContractSchema,
    ) -> Option<ContractClientId> {
        let provider = &self.registration(registration)?.contract;
        if let Some(existing) = self.clients.iter().find(|client| {
            (client.extension, client.lifecycle, client.registration)
                == (extension, lifecycle, registration)
                && *client.consumer == consumer
        }) {
            return Some(existing.id);
        }
        let consumer = Arc::new(consumer);
        let binding = ContractBinding::new(provider.schema.clone(), Some(consumer.clone()));
        self.next_client += 1;
        let id = ContractClientId::new(self.next_client);
        self.clients.push(ContractClient {
            id,
            extension,
            lifecycle,
            registration,
            consumer,
            binding,
        });
        Some(id)
    }

    /// A client of `extension`'s and the registration it is bound to, while
    /// both are live.
    pub fn client(
        &self,
        id: ContractClientId,
        extension: ExtensionId,
    ) -> Option<(&ContractClient, &ProviderRegistration)> {
        let client = self
            .clients
            .iter()
            .find(|client| client.id == id && client.extension == extension)?;
        Some((client, self.registration(client.registration)?))
    }

    /// Lets a lifecycle call the callbacks whose handles it received.
    pub fn grant(
        &mut self,
        handles: &[CallbackHandle],
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) {
        for handle in handles {
            let grant = Grant {
                callback: ProviderRegistrationId::new(handle.id),
                disposable: handle.disposable,
                extension,
                lifecycle,
            };
            if !self.grants.contains(&grant) {
                self.grants.push(grant);
            }
        }
    }

    /// The callback a lifecycle may call under `handle`, while it is live.
    pub fn callback(
        &self,
        handle: u64,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> Option<&ProviderRegistration> {
        let id = ProviderRegistrationId::new(handle);
        if !self.grants.iter().any(|grant| {
            (grant.callback, grant.extension, grant.lifecycle) == (id, extension, lifecycle)
        }) {
            return None;
        }
        self.registration(id).filter(|registration| {
            registration.contract.owner == CALLBACK_OWNER
                && registration.contract.name == CALLBACK_NAME
        })
    }

    /// The live disposables among `handles` that no lifecycle holds, so
    /// nobody is left to dispose them.
    pub fn unheld_disposables(&self, handles: &[CallbackHandle]) -> Vec<ProviderRegistration> {
        handles
            .iter()
            .filter(|handle| handle.disposable)
            .map(|handle| ProviderRegistrationId::new(handle.id))
            .filter(|id| !self.grants.iter().any(|grant| grant.callback == *id))
            .filter_map(|id| self.registration(id).cloned())
            .collect()
    }

    /// Drops what a lifecycle registered and was granted, and returns the
    /// disposables of other lifecycles that it was the last to hold.
    #[must_use]
    pub fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> Vec<ProviderRegistration> {
        self.registrations.retain(|registration| {
            (registration.extension, registration.lifecycle) != (extension, lifecycle)
        });
        let registrations = &self.registrations;
        let mut held = Vec::new();
        self.grants.retain(|grant| {
            if (grant.extension, grant.lifecycle) == (extension, lifecycle) {
                held.push(CallbackHandle {
                    id: grant.callback.value(),
                    disposable: grant.disposable,
                });
                return false;
            }
            registrations
                .iter()
                .any(|registration| registration.id == grant.callback)
        });
        self.clients.retain(|client| {
            (client.extension, client.lifecycle) != (extension, lifecycle)
                && registrations
                    .iter()
                    .any(|registration| registration.id == client.registration)
        });
        self.unheld_disposables(&held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(value: u64) -> (ExtensionId, ExtensionLifecycleId) {
        (ExtensionId::new(value), ExtensionLifecycleId::new(1))
    }

    fn schema(result: &str) -> ContractSchema {
        ContractSchema::parse(&format!(
            r#"{{"rows":{{"kind":"fn","argument":{{"kind":"void"}},"result":{{"kind":"{result}"}}}}}}"#
        ))
        .unwrap()
    }

    fn serve(
        registry: &mut ProviderRegistry,
        owner: (ExtensionId, ExtensionLifecycleId),
        name: &str,
    ) -> ProviderRegistrationId {
        registry.serve(
            owner.0,
            owner.1,
            ServedContract {
                owner: "@example/provider".into(),
                name: name.into(),
                schema: Arc::new(schema("string")),
            },
            Vec::new(),
        )
    }

    #[test]
    fn disposing_the_latest_registration_uncovers_the_previous_one() {
        let mut registry = ProviderRegistry::new();
        let first = serve(&mut registry, owner(1), "rows");
        let second = serve(&mut registry, owner(2), "rows");

        let (extension, lifecycle) = owner(1);
        assert!(
            !registry.unregister(second, extension, lifecycle),
            "only the owner unregisters"
        );
        let (extension, lifecycle) = owner(2);
        assert!(registry.unregister(second, extension, lifecycle));
        assert!(!registry.unregister(second, extension, lifecycle));

        assert_eq!(
            registry
                .latest_contract("@example/provider", "rows")
                .map(|found| found.id),
            Some(first)
        );
        assert!(registry.registration(second).is_none());
    }

    #[test]
    fn removing_a_lifecycle_drops_only_its_registrations() {
        let mut registry = ProviderRegistry::new();
        let kept = serve(&mut registry, owner(1), "rows");
        serve(&mut registry, owner(2), "rows");
        serve(&mut registry, owner(2), "other");

        let (extension, lifecycle) = owner(2);
        assert!(registry.remove_lifecycle(extension, lifecycle).is_empty());

        assert_eq!(
            registry
                .latest_contract("@example/provider", "rows")
                .map(|found| found.id),
            Some(kept)
        );
        assert!(
            registry
                .latest_contract("@example/provider", "other")
                .is_none()
        );
        let restarted = registry.serve(
            extension,
            ExtensionLifecycleId::new(2),
            ServedContract {
                owner: "@example/provider".into(),
                name: "rows".into(),
                schema: Arc::new(schema("string")),
            },
            Vec::new(),
        );
        assert!(
            restarted.value() > kept.value(),
            "identities are never reused"
        );
    }

    #[test]
    fn a_callback_is_called_only_by_a_lifecycle_it_was_sent_to() {
        let mut registry = ProviderRegistry::new();
        let (sender, sender_lifecycle) = owner(1);
        let (receiver, receiver_lifecycle) = owner(2);
        let callback = registry.serve(
            sender,
            sender_lifecycle,
            ServedContract {
                owner: CALLBACK_OWNER.into(),
                name: CALLBACK_NAME.into(),
                schema: Arc::new(schema("string")),
            },
            Vec::new(),
        );
        let plain = serve(&mut registry, owner(1), "rows");
        let handle = callback.value();

        assert!(
            registry
                .callback(handle, receiver, receiver_lifecycle)
                .is_none()
        );
        registry.grant(
            &[function(callback), function(plain)],
            receiver,
            receiver_lifecycle,
        );
        assert_eq!(
            registry
                .callback(handle, receiver, receiver_lifecycle)
                .map(|found| found.id),
            Some(callback)
        );
        assert!(
            registry
                .callback(handle, ExtensionId::new(3), receiver_lifecycle)
                .is_none(),
            "another package may not call it"
        );
        assert!(
            registry
                .callback(plain.value(), receiver, receiver_lifecycle)
                .is_none(),
            "only callbacks are called through handles"
        );

        registry.unregister(callback, sender, sender_lifecycle);
        assert!(
            registry
                .callback(handle, receiver, receiver_lifecycle)
                .is_none()
        );
        let again = registry.serve(
            sender,
            sender_lifecycle,
            ServedContract {
                owner: CALLBACK_OWNER.into(),
                name: CALLBACK_NAME.into(),
                schema: Arc::new(schema("string")),
            },
            Vec::new(),
        );
        registry.grant(&[function(again)], receiver, receiver_lifecycle);
        assert!(
            registry
                .remove_lifecycle(receiver, receiver_lifecycle)
                .is_empty(),
            "a plain callback is not disposed"
        );
        assert!(
            registry
                .callback(again.value(), receiver, receiver_lifecycle)
                .is_none()
        );
    }

    fn function(callback: ProviderRegistrationId) -> CallbackHandle {
        CallbackHandle {
            id: callback.value(),
            disposable: false,
        }
    }

    fn disposable(callback: ProviderRegistrationId) -> CallbackHandle {
        CallbackHandle {
            id: callback.value(),
            disposable: true,
        }
    }

    #[test]
    fn a_disposable_is_reported_when_its_last_holder_ends() {
        let mut registry = ProviderRegistry::new();
        let shared = serve(&mut registry, owner(1), "shared");
        let disposed = serve(&mut registry, owner(1), "disposed");
        for holder in [owner(2), owner(3)] {
            registry.grant(&[disposable(shared)], holder.0, holder.1);
        }
        registry.grant(&[disposable(disposed)], owner(2).0, owner(2).1);
        registry.unregister(disposed, owner(1).0, owner(1).1);

        assert!(
            registry.remove_lifecycle(owner(2).0, owner(2).1).is_empty(),
            "one is held elsewhere and the other is already disposed"
        );
        assert!(
            registry
                .unheld_disposables(&[disposable(shared)])
                .is_empty()
        );
        let last = registry.remove_lifecycle(owner(3).0, owner(3).1);
        assert_eq!(
            last.iter().map(|found| found.id).collect::<Vec<_>>(),
            [shared]
        );
        assert_eq!(registry.unheld_disposables(&[disposable(shared)]).len(), 1);
        assert!(registry.unheld_disposables(&[function(shared)]).is_empty());
    }

    #[test]
    fn a_disposable_whose_sender_ended_is_not_reported() {
        let mut registry = ProviderRegistry::new();
        let callback = serve(&mut registry, owner(1), "rows");
        registry.grant(&[disposable(callback)], owner(2).0, owner(2).1);
        assert!(registry.remove_lifecycle(owner(1).0, owner(1).1).is_empty());
        assert!(registry.remove_lifecycle(owner(2).0, owner(2).1).is_empty());
    }

    #[test]
    fn contracts_are_found_by_owner_and_name() {
        let mut registry = ProviderRegistry::new();
        let first = serve(&mut registry, owner(1), "rows");
        let second = serve(&mut registry, owner(2), "rows");

        assert_eq!(
            registry
                .latest_contract("@example/provider", "rows")
                .map(|found| found.id),
            Some(second)
        );
        assert!(registry.latest_contract("@example/other", "rows").is_none());
        assert_eq!(
            registry
                .contracts("@example/provider", "rows")
                .map(|found| found.id)
                .collect::<Vec<_>>(),
            vec![first, second]
        );
        let (extension, lifecycle) = owner(2);
        registry.unregister(second, extension, lifecycle);
        assert_eq!(
            registry
                .latest_contract("@example/provider", "rows")
                .map(|found| found.id),
            Some(first)
        );
    }

    #[test]
    fn a_client_lives_as_long_as_its_consumer_and_its_registration() {
        let mut registry = ProviderRegistry::new();
        let (provider, provider_lifecycle) = owner(1);
        let (consumer, consumer_lifecycle) = owner(2);
        let served = serve(&mut registry, owner(1), "rows");
        assert!(
            registry
                .bind(
                    consumer,
                    consumer_lifecycle,
                    ProviderRegistrationId::new(99),
                    schema("string")
                )
                .is_none(),
            "a registration that is gone binds no client"
        );

        let client = registry
            .bind(consumer, consumer_lifecycle, served, schema("string"))
            .unwrap();
        assert_eq!(
            registry.bind(consumer, consumer_lifecycle, served, schema("string")),
            Some(client),
            "the same consumer schema reuses its binding"
        );
        let stale = registry
            .bind(consumer, consumer_lifecycle, served, schema("int"))
            .unwrap();
        assert_ne!(stale, client);
        let (found, registration) = registry.client(client, consumer).unwrap();
        assert!(!found.binding.checks_both());
        assert_eq!(registration.id, served);
        assert!(
            registry
                .client(stale, consumer)
                .unwrap()
                .0
                .binding
                .checks_both()
        );
        assert!(
            registry.client(client, provider).is_none(),
            "a client belongs to its consumer"
        );

        registry.unregister(served, provider, provider_lifecycle);
        assert!(registry.client(client, consumer).is_none());

        let served = serve(&mut registry, owner(1), "rows");
        let client = registry
            .bind(consumer, consumer_lifecycle, served, schema("string"))
            .unwrap();
        let _ = registry.remove_lifecycle(consumer, consumer_lifecycle);
        assert!(registry.client(client, consumer).is_none());
        let client = registry
            .bind(
                consumer,
                ExtensionLifecycleId::new(2),
                served,
                schema("string"),
            )
            .unwrap();
        let _ = registry.remove_lifecycle(provider, provider_lifecycle);
        assert!(registry.client(client, consumer).is_none());
    }
}
