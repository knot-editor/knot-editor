//! Transient interactions: the window that shows one, and their cancellation.

use super::*;

impl ProductExtensionHost {
    pub(super) fn transient_session(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<&str>,
        cx: &App,
    ) -> Result<Entity<KnotWindow>, handlers::AccessError> {
        let window = match (explicit, request.invocation) {
            (Some(window), _) => window.to_owned(),
            // An explicit target or an admitted command capture is required;
            // activation and context-free callbacks cannot borrow active focus.
            (None, Some(_)) => self.operation_window(request, cx)?.window,
            (None, None) => return Err(handlers::AccessError::ContextUnavailable),
        };
        product::find_window(&window, cx).ok_or(handlers::AccessError::InvalidTarget)
    }

    /// Run one transient interaction install against the resolved window.
    pub(super) fn with_transient_window<R>(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<&str>,
        access: impl FnOnce(
            &mut KnotWindow,
            &mut Context<KnotWindow>,
        ) -> Result<R, handlers::TransientError>,
        cx: &mut Context<Self>,
    ) -> Result<R, handlers::TransientError> {
        let window = self.transient_session(request, explicit, cx)?;
        window.update(cx, |window, cx| access(window, cx))
    }

    /// Settle any live transient interaction owned by the given extension
    /// lifetime, optionally narrowed to one command invocation.
    pub(super) fn cancel_transients(
        &self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        invocation: Option<CommandInvocationId>,
        cx: &mut App,
    ) {
        let owner = TransientOwner {
            extension,
            lifecycle,
            invocation,
            root: None,
        };
        for window in product::windows(cx) {
            window.update(cx, |window, cx| window.cancel_transient(owner, cx));
        }
    }
}
