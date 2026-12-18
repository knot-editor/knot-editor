//! Modals that packages open.
//!
//! A modal belongs to the lifecycle that opened it and closes when that
//! lifecycle ends. Knot closing it (Escape, `modal.close`, its window) tells
//! the owner once, with the reason.

use gpui::{App, Context, EntityId, WeakEntity};
use knot_protocol::ExtensionKey;
use serde::Deserialize;

use super::ProductExtensionHost;
use super::composites::LayoutWire;
use super::handlers::{AccessError, ModalError};
use crate::app::product::{self, KnotWindow, ModalClose, ModalSpec, ModalUpdate};
use crate::app::view_layout::ToolbarButton;

/// What `openModal` sets besides its layout.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ModalOptions {
    /// Names the modal in its key context; Knot picks one without.
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    pub toolbar: Vec<ToolbarButton>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default = "dismissable")]
    pub dismissable: bool,
}

fn dismissable() -> bool {
    true
}

/// What `updateModal` replaces; a part left out stays.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ModalChanges {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub toolbar: Option<Vec<ToolbarButton>>,
}

pub(super) struct OwnedModal {
    owner: ExtensionKey,
    window: WeakEntity<KnotWindow>,
    /// The modal's key-context name, which the window knows it by.
    name: String,
    /// Why Knot closed it, until the owner has been told.
    closed: Option<ModalClose>,
}

impl ProductExtensionHost {
    /// Open the modal of the window `window` for `owner`; returns its handle.
    pub(crate) fn open_modal(
        &mut self,
        owner: ExtensionKey,
        window: &knot_protocol::WindowTarget,
        options: ModalOptions,
        layout: LayoutWire,
        cx: &mut Context<Self>,
    ) -> Result<u64, ModalError> {
        for size in [options.width, options.height].into_iter().flatten() {
            if !size.is_finite() || size <= 0. {
                return Err(AccessError::InvalidTarget.into());
            }
        }
        let layout = self.composite_spec(owner, None, layout, &*cx)?;
        self.next_modal += 1;
        let handle = self.next_modal;
        let name = options.id.unwrap_or_else(|| format!("modal.{handle}"));
        let spec = ModalSpec {
            id: name.clone(),
            title: options.title,
            toolbar: options.toolbar,
            layout,
            width: options.width,
            height: options.height,
            dismissable: options.dismissable,
        };
        let (window_entity, hosted) = product::operations::open_modal(window, spec, cx)?;
        self.owned_modals.insert(
            handle,
            OwnedModal {
                owner,
                window: window_entity.downgrade(),
                name,
                closed: None,
            },
        );
        let window = product::window_id(window_entity.entity_id());
        for view in hosted {
            self.attach_hosted_view(&window, view, cx);
        }
        Ok(handle)
    }

    fn modal_window(
        &self,
        owner: ExtensionKey,
        handle: u64,
        cx: &App,
    ) -> Result<gpui::Entity<KnotWindow>, ModalError> {
        self.owned_modals
            .get(&handle)
            .filter(|modal| modal.owner == owner && modal.closed.is_none())
            .and_then(|modal| modal.window.upgrade())
            .filter(|window| window.read(cx).modal_view().is_some())
            .ok_or_else(|| AccessError::InvalidTarget.into())
    }

    /// Replace what an open modal of `owner` shows.
    pub(crate) fn update_modal(
        &mut self,
        owner: ExtensionKey,
        handle: u64,
        changes: ModalChanges,
        layout: Option<LayoutWire>,
        cx: &mut Context<Self>,
    ) -> Result<(), ModalError> {
        let window = self.modal_window(owner, handle, cx)?;
        let layout = layout
            .map(|layout| self.composite_spec(owner, None, layout, &*cx))
            .transpose()?;
        let hosted = window
            .update(cx, |window, cx| {
                window.update_modal(
                    ModalUpdate {
                        title: changes.title,
                        toolbar: changes.toolbar,
                        layout,
                    },
                    cx,
                )
            })
            .map_err(|_| AccessError::InvalidTarget)?;
        let id = product::window_id(window.entity_id());
        for view in hosted {
            self.attach_hosted_view(&id, view, cx);
        }
        Ok(())
    }

    /// Close an open modal of `owner`; the owner is not told.
    pub(crate) fn close_modal(
        &mut self,
        owner: ExtensionKey,
        handle: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), ModalError> {
        let window = self.modal_window(owner, handle, cx)?;
        self.owned_modals.remove(&handle);
        window.update(cx, |window, cx| window.close_modal(ModalClose::Command, cx));
        Ok(())
    }

    /// Knot closed the modal `name` of `window`: record why and tell its owner.
    fn modal_was_closed(&mut self, window: EntityId, name: &str, reason: ModalClose) {
        let Some((handle, modal)) = self.owned_modals.iter_mut().find(|(_, modal)| {
            modal.closed.is_none() && modal.name == name && modal.window.entity_id() == window
        }) else {
            return;
        };
        modal.closed = Some(reason);
        let _ = self.pool.dispatch_editor_event(
            modal.owner,
            *handle,
            knot_protocol::EditorEvent::ModalClosed,
        );
    }

    /// A modal notification's listener turn began: why Knot closed the
    /// modal, once.
    pub(crate) fn acknowledge_modal(
        &mut self,
        owner: ExtensionKey,
        handle: u64,
    ) -> Option<&'static str> {
        let modal = self.owned_modals.get(&handle)?;
        if modal.owner != owner {
            return None;
        }
        let reason = modal.closed?;
        self.owned_modals.remove(&handle);
        Some(reason.name())
    }

    /// Close the modals one lifecycle owns.
    pub(super) fn release_modals_of(&mut self, owner: ExtensionKey, cx: &mut App) {
        let handles: Vec<u64> = self
            .owned_modals
            .iter()
            .filter(|(_, modal)| modal.owner == owner)
            .map(|(handle, _)| *handle)
            .collect();
        for handle in handles {
            let Some(modal) = self.owned_modals.remove(&handle) else {
                continue;
            };
            if modal.closed.is_none()
                && let Some(window) = modal.window.upgrade()
            {
                window.update(cx, |window, cx| window.close_modal(ModalClose::Command, cx));
            }
        }
    }
}

/// Tell the host that the modal `name` of `window` closed.
pub(crate) fn modal_closed(window: EntityId, name: String, reason: ModalClose, cx: &mut App) {
    if let Some(host) = super::entity(cx) {
        // Deferred, since the host may be closing the modal itself.
        cx.defer(move |cx| {
            host.update(cx, |host, _| host.modal_was_closed(window, &name, reason));
        });
    }
}
