//! Completion that typing opens: a provider's trigger character opens it at
//! once, and a typed word opens it after `completion.delay` of no more
//! typing. The window decides, because it knows the editor's document and
//! the providers; the editor state decides what the typing calls for.

use gpui::{App, Entity, Window};
use knot_model::editor::TypedCompletion;

use super::*;
use crate::app::completion::CompletionTrigger;
use crate::app::editor::Editor;
use crate::app::workbench::CommandView;

impl KnotWindow {
    /// Open or schedule the completion that typing `text` into `editor`
    /// calls for. Typing also cancels a completion scheduled earlier.
    pub(crate) fn typed_completion(
        &mut self,
        editor: &Entity<Editor>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let generation = editor.update(cx, |editor, _| editor.note_typing());
        let model = editor.read(cx).model();
        let resource = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()
            .and_then(|documents| {
                let documents = documents.0.read(cx);
                let mut documents = documents.documents();
                documents
                    .find(|document| document.model() == model)?
                    .resource_uri()
            });
        let providers = crate::app::extensions::host::completion_providers(resource, cx);
        if providers.is_empty() {
            return;
        }
        let decision = editor
            .read(cx)
            .completion_after_typing(text, &providers, cx);
        match decision {
            TypedCompletion::None => {}
            TypedCompletion::Open {
                providers,
                character,
            } => {
                // Typing may still be inside the editor view's own update,
                // which opening a completion reads, so open it afterwards.
                let (window, editor) = (cx.weak_entity(), editor.downgrade());
                cx.defer(move |cx| {
                    let (Some(window), Some(editor)) = (window.upgrade(), editor.upgrade()) else {
                        return;
                    };
                    window.update(cx, |window, cx| {
                        window.open_completion(
                            &editor,
                            Some(providers),
                            CompletionTrigger::Character(character),
                            cx,
                        )
                    });
                });
            }
            TypedCompletion::After(delay) => {
                let editor = editor.downgrade();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                    let _ = this.update(cx, |window, cx| {
                        let Some(editor) = editor.upgrade() else {
                            return;
                        };
                        let due = editor.read(cx).typing_generation() == generation
                            && editor.read(cx).completion_is_due(cx);
                        if due {
                            window.open_completion(&editor, None, CompletionTrigger::Typed, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// Open a completion in `editor` if it is the focused editor.
    fn open_completion(
        &mut self,
        editor: &Entity<Editor>,
        providers: Option<Vec<crate::app::completion::CompletionProviderRegistration>>,
        trigger: CompletionTrigger,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.focus, Focus::Workbench | Focus::Modal) {
            return;
        }
        let target = self.capture_command_target(cx);
        let focused = matches!(
            target.command_view(cx),
            Some(CommandView::Editor(view)) if view.read(cx).editor() == editor
        );
        if focused {
            crate::app::extensions::host::start_completion(target, providers, trigger, cx);
        }
    }
}

/// Offer the text just typed into an editor of a window to that window.
fn observe_typed_text(editor: &Entity<Editor>, text: &str, window: &mut Window, cx: &mut App) {
    if let Some(window) = super::window_of(window, cx) {
        window.update(cx, |window, cx| window.typed_completion(editor, text, cx));
    }
}

pub(super) fn install_observer(cx: &mut App) {
    cx.set_global(crate::app::commands::key_hold::TypedTextObserver(
        observe_typed_text,
    ));
}
