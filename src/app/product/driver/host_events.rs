//! The extension host as tests install it: its requests held back, and its
//! application events recorded, from outside.

use std::{
    cell::RefCell,
    collections::VecDeque,
    mem,
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll, Waker},
};

use futures::{Stream, StreamExt};
use gpui::{App, Entity, Global, Subscription, TestAppContext};
use knot_host::pool::ExtensionEvent;
use knot_protocol::{ApplicationEvent, HostRequest};

use crate::app::extensions::{
    host::{self, ProductExtensionHost},
    storage::ExtensionStorage,
};

/// The requests a [`HoldingEvents`] keeps from the host.
#[derive(Default)]
struct HeldRequests {
    /// The operation whose requests are held.
    operation: Option<&'static str>,
    held: Vec<HostRequest>,
    /// Released requests the stream has yet to send.
    released: VecDeque<HostRequest>,
    /// Wakes the host's event task once requests are released.
    waker: Option<Waker>,
}

impl HeldRequests {
    fn release(&mut self) {
        self.operation = None;
        self.released.extend(self.held.drain(..));
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

/// The pool's events without the held requests. Every other event passes in
/// order, and released requests go before the events still to be read.
struct HoldingEvents<S> {
    events: Pin<Box<S>>,
    requests: Rc<RefCell<HeldRequests>>,
}

impl<S: Stream<Item = ExtensionEvent>> Stream for HoldingEvents<S> {
    type Item = ExtensionEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        let mut requests = this.requests.borrow_mut();
        if let Some(request) = requests.released.pop_front() {
            return Poll::Ready(Some(ExtensionEvent::Request(request)));
        }
        loop {
            match this.events.poll_next_unpin(cx) {
                Poll::Ready(Some(ExtensionEvent::Request(request)))
                    if requests.operation == Some(request.operation.descriptor.name) =>
                {
                    requests.held.push(request);
                }
                Poll::Ready(event) => return Poll::Ready(event),
                Poll::Pending => {
                    requests.waker = Some(cx.waker().clone());
                    return Poll::Pending;
                }
            }
        }
    }
}

/// What the driver keeps about the installed extension host.
struct HostObservation {
    /// Owned by the host's event stream, so held requests end with the host.
    requests: Weak<RefCell<HeldRequests>>,
    /// The application events the host published and no test took.
    application_events: Vec<ApplicationEvent>,
    _application_events: Subscription,
}

impl Global for HostObservation {}

/// Install the extension host over `storage`, with its requests open to
/// holding and its application events recorded.
pub(super) fn install(storage: ExtensionStorage, cx: &mut App) -> Entity<ProductExtensionHost> {
    let (pool, events) = host::start_pool(cx);
    let requests = Rc::new(RefCell::new(HeldRequests::default()));
    let held = Rc::downgrade(&requests);
    let events = HoldingEvents {
        events: Box::pin(events),
        requests,
    };
    let host = host::install(pool, events, Ok(storage), cx);
    let subscription = cx.subscribe(&host, |_, event: &ApplicationEvent, cx| {
        cx.global_mut::<HostObservation>()
            .application_events
            .push(event.clone());
    });
    cx.set_global(HostObservation {
        requests: held,
        application_events: Vec::new(),
        _application_events: subscription,
    });
    host
}

fn requests(cx: &App) -> Rc<RefCell<HeldRequests>> {
    cx.global::<HostObservation>()
        .requests
        .upgrade()
        .expect("the extension host is running")
}

/// Hold every package's requests of the host operation `operation` until
/// [`release_held_requests`].
pub(crate) fn hold_requests(operation: &'static str, cx: &mut TestAppContext) {
    cx.read(requests).borrow_mut().operation = Some(operation);
}

/// How many requests are held.
pub(crate) fn held_request_count(cx: &App) -> usize {
    requests(cx).borrow().held.len()
}

/// Send the host the held requests and stop holding new ones.
pub(crate) fn release_held_requests(cx: &mut TestAppContext) {
    cx.read(requests).borrow_mut().release();
}

/// The application events published since the last call.
pub(crate) fn take_application_events(cx: &mut TestAppContext) -> Vec<ApplicationEvent> {
    cx.update(|cx| mem::take(&mut cx.global_mut::<HostObservation>().application_events))
}

#[cfg(test)]
mod tests {
    use futures::{FutureExt, channel::mpsc};
    use knot_host::pool::ExtensionExit;
    use knot_protocol::{
        ExtensionId, ExtensionKey, ExtensionLifecycleId, RequestId, declarations::registry,
    };

    use super::*;

    fn key() -> ExtensionKey {
        ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1))
    }

    fn request(operation: &str, id: u64) -> ExtensionEvent {
        ExtensionEvent::Request(HostRequest {
            key: key(),
            id: RequestId::new(id),
            invocation: None,
            operation: registry().get(operation).unwrap().request(()),
        })
    }

    /// The events `stream` has ready: a request as its id, and the end of a
    /// lifecycle as `None`.
    fn ready(stream: &mut (impl Stream<Item = ExtensionEvent> + Unpin)) -> Vec<Option<RequestId>> {
        std::iter::from_fn(|| stream.next().now_or_never().flatten())
            .map(|event| match event {
                ExtensionEvent::Request(request) => Some(request.id),
                ExtensionEvent::LifecycleEnded { .. } => None,
            })
            .collect()
    }

    #[test]
    fn held_requests_let_other_events_pass_and_go_first_once_released() {
        let (pool, events) = mpsc::unbounded();
        let requests = Rc::new(RefCell::new(HeldRequests::default()));
        let mut stream = HoldingEvents {
            events: Box::pin(events),
            requests: requests.clone(),
        };
        let send = |event| pool.unbounded_send(event).unwrap();
        let id = |id| Some(RequestId::new(id));

        requests.borrow_mut().operation = Some("readClipboardText");
        send(request("readClipboardText", 1));
        send(request("listThemes", 2));
        send(request("readClipboardText", 3));
        send(ExtensionEvent::LifecycleEnded {
            key: key(),
            reason: ExtensionExit::Unloaded,
        });
        send(request("listThemes", 4));
        assert_eq!(ready(&mut stream), [id(2), None, id(4)]);
        assert_eq!(requests.borrow().held.len(), 2);

        send(request("readClipboardText", 5));
        requests.borrow_mut().release();
        // Holding again affects only the requests still to be read.
        requests.borrow_mut().operation = Some("readClipboardText");
        assert_eq!(ready(&mut stream), [id(1), id(3)]);
        assert_eq!(requests.borrow().held.len(), 1);
    }
}
