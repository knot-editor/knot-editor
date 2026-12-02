//! The running state of the controls that start commands.
//!
//! A control owner (a tree row, a toolbar, a controls member) marks the
//! control that started a command until the command's completion resolves, so
//! the control shows a spinner and the owner's others are disabled.

use gpui::{App, Context, WeakEntity};
use knot_protocol::CommandOutcome;

/// Resolves when a started command finishes.
pub(crate) type Completion = tokio::sync::oneshot::Receiver<CommandOutcome>;

/// Told the completion of a command once it started.
pub(crate) type Started = std::rc::Rc<dyn Fn(Completion, &mut App)>;

/// Run `begin` on `owner` now and `end` once `completion` resolves, however
/// it resolves. A command that did not start (`None`) marks nothing.
pub(crate) fn track<T: 'static>(
    owner: WeakEntity<T>,
    completion: Option<Completion>,
    begin: impl FnOnce(&mut T, &mut Context<T>),
    end: impl FnOnce(&mut T, &mut Context<T>) + 'static,
    cx: &mut App,
) {
    let Some(completion) = completion else {
        return;
    };
    if owner.update(cx, begin).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        let _ = completion.await;
        let _ = owner.update(cx, end);
    })
    .detach();
}

/// [`track`] for an owner that runs one command at a time, keeping the index
/// of the control that started it in the slot `slot` picks.
pub(crate) fn track_index<T: 'static>(
    owner: WeakEntity<T>,
    index: usize,
    completion: Option<Completion>,
    slot: fn(&mut T) -> &mut Option<usize>,
    cx: &mut App,
) {
    track(
        owner,
        completion,
        move |this, cx| {
            *slot(this) = Some(index);
            cx.notify();
        },
        move |this, cx| {
            *slot(this) = None;
            cx.notify();
        },
        cx,
    );
}
