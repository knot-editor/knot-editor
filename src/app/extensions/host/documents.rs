//! The windows and documents a request names.

use super::*;

impl ProductExtensionHost {
    pub(super) fn document_destination(
        &self,
        request: &knot_protocol::RequestContext,
        target: Option<knot_protocol::DocumentDestination>,
        cx: &App,
    ) -> Result<knot_protocol::DocumentDestination, handlers::AccessError> {
        use knot_protocol::DocumentDestination;
        if let Some(target) = target {
            return Ok(target);
        }
        Ok(DocumentDestination::Window(
            self.operation_window(request, cx)?,
        ))
    }

    pub(super) fn operation_window(
        &self,
        request: &knot_protocol::RequestContext,
        cx: &App,
    ) -> Result<knot_protocol::WindowTarget, handlers::AccessError> {
        use handlers::AccessError;
        use knot_protocol::WindowTarget;
        let window = if let Some(invocation) = request.invocation {
            let root = self
                .commands
                .root_of(invocation)
                .ok_or(AccessError::InvalidTarget)?;
            self.command_targets
                .get(&root)
                .ok_or(AccessError::InvalidTarget)?
                .window
                .entity_id()
        } else {
            product::active_window(cx)
                .ok_or(AccessError::ContextUnavailable)?
                .entity_id()
        };
        Ok(WindowTarget {
            window: product::window_id(window),
        })
    }

    pub(super) fn document_info(
        &mut self,
        id: crate::app::documents::DocumentId,
        cx: &mut Context<Self>,
    ) -> Result<knot_protocol::DocumentInfo, handlers::OpenError> {
        use crate::app::documents::ApplicationDocuments;
        let documents = cx.global::<ApplicationDocuments>().0.clone();
        let model = documents
            .read(cx)
            .get(id)
            .ok_or(handlers::OpenError::BufferClosed)?
            .model()
            .clone();
        let buffer = self.track_buffer(&model, cx);
        let document = documents
            .read(cx)
            .get(id)
            .ok_or(handlers::OpenError::BufferClosed)?;
        Ok(application_document_info(document, buffer, cx))
    }

    pub(super) fn document_presentation(
        &mut self,
        id: crate::app::documents::DocumentId,
        target: knot_protocol::PresentationTarget,
        cx: &mut Context<Self>,
    ) -> Result<knot_protocol::DocumentPresentation, handlers::OpenError> {
        let document = self.document_info(id, cx)?;
        let presentation = self
            .presentation_info(&target, cx)
            .ok_or(handlers::OpenError::BufferClosed)?;
        Ok(knot_protocol::DocumentPresentation {
            presentation,
            document,
        })
    }
}
