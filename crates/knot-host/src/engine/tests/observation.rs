use super::*;

#[test]
fn editor_notifications_before_their_watch_reply_reach_the_new_listeners() {
    use knot_protocol::{
        ApplicationSnapshot, EditorEvent, PresentationTarget, WindowTarget, WorkbenchObservation,
    };
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(210);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/early-editor-events.js",
            r#"
import { workbench } from "knot";
globalThis.log = [];
const { snapshot } = await workbench.observe(() => {});
const handle = await workbench.editor(snapshot.windows[0].focusedView);
await handle.onDidChangeSelection(({ caret }) => { log.push(`selection ${caret}`); });
log.push("selection subscribed");
await handle.onDidEditBar(({ bar }) => { log.push(`bar ${bar}`); });
log.push("bars subscribed");
"#,
        )
        .unwrap();
    let respond = |request: &HostRequest, result| {
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(result),
        })
        .unwrap();
    };
    let observe = pool.receive_request().unwrap();
    let target = PresentationTarget {
        window: WindowTarget { window: "1".into() },
        workbench: "1".into(),
        tab: "1".into(),
        presentation: "1".into(),
    };
    respond(
        &observe,
        success::<operations::observe_workbench>(WorkbenchObservation {
            subscription: WorkbenchSubscriptionId::new(912),
            snapshot: ApplicationSnapshot {
                windows: vec![knot_protocol::WindowInfo {
                    target: target.window.clone(),
                    panes: Vec::new(),
                    current_target: Some(target.clone()),
                    status_target: None,
                    focused_view: Some(knot_protocol::ViewNodeTarget {
                        window: target.window.clone(),
                        view: "7".into(),
                    }),
                    status_view: None,
                    last_focused_document: None,
                    modal: None,
                    workspace: knot_protocol::WorkspaceInfo {
                        window: target.window.clone(),
                        roots: Vec::new(),
                        generation: 0,
                    },
                }],
                active_target: Some(target),
                ..ApplicationSnapshot::default()
            },
            watermark: 0,
        }),
    );
    let open = pool.receive_request().unwrap();
    assert_eq!(open.operation.descriptor.name, "openEditor");
    respond(&open, success::<operations::open_editor>(5));

    // Each notification arrives before the reply that installs its listener.
    let watch = pool.receive_request().unwrap();
    assert_eq!(watch.operation.descriptor.name, "watchEditorSelection");
    pool.dispatch_editor_event(runtime, 5, EditorEvent::SelectionChanged)
        .unwrap();
    respond(&watch, success::<operations::watch_editor_selection>(()));
    let mut pending = 2;
    while pending > 0 {
        let request = pool.receive_request().unwrap();
        match request.operation.descriptor.name {
            "acknowledgeEditorSelection" => {
                respond(
                    &request,
                    success::<operations::acknowledge_editor_selection>(
                        operations::AcknowledgedSelection(Some(operations::EditorSelection {
                            anchor: 3,
                            caret: 3,
                        })),
                    ),
                );
                pending -= 1;
            }
            "watchEditorBars" => {
                pool.dispatch_editor_event(runtime, 5, EditorEvent::BarsEdited)
                    .unwrap();
                respond(&request, success::<operations::watch_editor_bars>(()));
            }
            "acknowledgeEditorBars" => {
                respond(
                    &request,
                    success::<operations::acknowledge_editor_bars>(vec![operations::EditedBar {
                        id: "find".into(),
                        fields: Default::default(),
                    }]),
                );
                pending -= 1;
            }
            other => panic!("unexpected request {other}"),
        }
    }
    setup.wait().unwrap();
    assert_eq!(
        &*pool
            .execute(runtime, "verify-editor-events.js", "log.join(', ')")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "selection subscribed, bars subscribed, selection 3, bar find"
    );
    pool.shutdown();
}

#[test]
fn application_observation_installs_before_early_delivery_and_self_disposes() {
    use knot_protocol::{ApplicationSnapshot, WorkbenchObservation};
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(209);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/application-admission.js", r#"
import { documents, workbench } from "knot";
globalThis.calls = 0;
const observation = await workbench.observe(async (event) => {
  if (!globalThis.activationFinished || event.sequence <= observation.watermark) throw new Error("startup observation gap");
  globalThis.calls++;
  await documents.list();
  await observation[Symbol.asyncDispose]();
  globalThis.disposed = true;
});
globalThis.activationFinished = true;
"#).unwrap();
    let admission = pool.receive_request().unwrap();
    assert_eq!(
        admission.operation,
        operation::<operations::observe_workbench>(())
    );
    let subscription = WorkbenchSubscriptionId::new(911);
    let event = |sequence| ApplicationEvent {
        sequence,
        change: ApplicationChange::DocumentClosed {
            document: "document".into(),
        },
    };
    pool.dispatch_application_change(runtime, subscription, event(8))
        .unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: admission.id,
        result: Ok(success::<operations::observe_workbench>(
            WorkbenchObservation {
                subscription,
                snapshot: ApplicationSnapshot::default(),
                watermark: 7,
            },
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let query = pool.receive_request().unwrap();
    assert_eq!(query.operation, operation::<operations::list_documents>(()));
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: query.id,
        result: Ok(success::<operations::list_documents>(vec![])),
    })
    .unwrap();
    let disposal = pool.receive_request().unwrap();
    assert_eq!(
        disposal.operation,
        operation::<operations::unobserve_workbench>(operations::WorkbenchSubscription {
            subscription
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: disposal.id,
        result: Ok(success::<operations::unobserve_workbench>(())),
    })
    .unwrap();
    // A delivery after the listener disposed itself reaches nothing.
    pool.dispatch_application_change(runtime, subscription, event(9))
        .unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-observation.js",
                "`${activationFinished}:${disposed}:${calls}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true:true:1"
    );
    pool.shutdown();
}
