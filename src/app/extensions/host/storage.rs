//! Extension storage shutdown, and quitting once it has drained.

use super::*;

pub(crate) fn quit_after_storage(cx: &mut App) {
    #[cfg(test)]
    QUITS.with(|quits| quits.set(quits.get() + 1));
    let Some(host) = entity(cx) else {
        KnotWindow::close_all_terminals(cx);
        crate::app::logging::flush();
        cx.quit();
        return;
    };
    // Each process runs in its own group, so none ends with Knot unless killed.
    host.update(cx, |host, _| host.kill_processes_for_quit());
    let Some(drain) = host.update(cx, |host, cx| {
        host.flush_persisted_buffers(cx);
        host.shutdown_storage()
    }) else {
        return;
    };
    let window_flush = cx.spawn(async move |cx| {
        // Windows are recorded once the window that started quit is released,
        // and before quitting closes them and their terminals.
        let flush = cx.update(|cx| {
            let flush = crate::app::window_record::record_for_quit(cx);
            KnotWindow::close_all_terminals(cx);
            flush
        });
        match flush {
            Some(flush) => flush.await.is_ok(),
            None => true,
        }
    });
    // Debounced application-state writes may still be pending; force them
    // out before exiting so the last customization survives the restart.
    let state_flush = cx
        .try_global::<crate::app::record_store::ApplicationState>()
        .map(|state| state.0.flush());
    // A recovery capture inside its debounce window is drained so the last
    // edits reach the durable store before exit.
    let recovery_flush = cx
        .try_global::<crate::app::recovery::ApplicationRecovery>()
        .map(|recovery| recovery.0.store().flush());
    cx.spawn(async move |cx| {
        drain.await;
        if let Some(flush) = recovery_flush {
            let _ = flush.await;
        }
        window_flush.await;
        if let Some(flush) = state_flush {
            let _ = flush.await;
        }
        crate::app::logging::flush();
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Test hosts keep extension storage in memory, so bundled packages never
/// read the developer's real records and every test starts empty.
/// Production uses the platform application-data root.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_storage(
    cx: &mut Context<ProductExtensionHost>,
) -> Result<crate::app::extensions::storage::ExtensionStorage, String> {
    Ok(
        crate::app::extensions::storage::ExtensionStorage::in_memory(
            cx.background_executor().clone(),
        ),
    )
}

#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn test_storage(
    cx: &mut Context<ProductExtensionHost>,
) -> Result<crate::app::extensions::storage::ExtensionStorage, String> {
    crate::app::extensions::storage::ExtensionStorage::user_root().map(|root| {
        crate::app::extensions::storage::ExtensionStorage::new(
            root,
            cx.background_executor().clone(),
        )
    })
}

impl ProductExtensionHost {
    #[cfg(test)]
    pub(crate) fn storage_stopping(&self) -> bool {
        self.storage_stopping
    }

    pub(crate) fn shutdown_storage(&mut self) -> Option<Task<()>> {
        if self.storage_stopping {
            return None;
        }
        self.storage_stopping = true;
        Some(
            match std::mem::replace(
                &mut self.storage,
                Err("application is shutting down".into()),
            ) {
                Ok(storage) => storage.shutdown(),
                Err(_) => Task::ready(()),
            },
        )
    }

    pub(super) fn refresh_storage_callers(&mut self) {
        let callers = std::mem::take(&mut self.storage_callers);
        self.storage_callers = callers
            .into_iter()
            .filter(|(request, caller)| {
                let Some(caller) = caller.upgrade() else {
                    return false;
                };
                if !self.operation_is_live(
                    ExtensionKey::new(request.extension, request.lifecycle),
                    request.invocation,
                ) {
                    caller.store(false, Ordering::Release);
                    return false;
                }
                true
            })
            .collect();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_test_storage_root(&mut self, root: PathBuf, cx: &Context<Self>) {
        self.storage = Ok(crate::app::extensions::storage::ExtensionStorage::new(
            root,
            cx.background_executor().clone(),
        ));
    }
}
