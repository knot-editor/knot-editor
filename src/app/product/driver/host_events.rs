//! The extension host as tests install it: observed from outside.

use std::mem;

use gpui::{App, Entity, Global, Subscription, TestAppContext};
use knot_protocol::ApplicationEvent;

use crate::app::extensions::{
    host::{self, ProductExtensionHost},
    storage::ExtensionStorage,
};

/// What the driver keeps about the installed extension host.
struct HostObservation {
    /// The application events the host published and no test took.
    application_events: Vec<ApplicationEvent>,
    _application_events: Subscription,
}

impl Global for HostObservation {}

/// Install the extension host over `storage`, recording its events.
pub(super) fn install(storage: ExtensionStorage, cx: &mut App) -> Entity<ProductExtensionHost> {
    let host = host::install(Ok(storage), cx);
    let subscription = cx.subscribe(&host, |_, event: &ApplicationEvent, cx| {
        cx.global_mut::<HostObservation>()
            .application_events
            .push(event.clone());
    });
    cx.set_global(HostObservation {
        application_events: Vec::new(),
        _application_events: subscription,
    });
    host
}

/// The application events published since the last call.
pub(crate) fn take_application_events(cx: &mut TestAppContext) -> Vec<ApplicationEvent> {
    cx.update(|cx| mem::take(&mut cx.global_mut::<HostObservation>().application_events))
}
