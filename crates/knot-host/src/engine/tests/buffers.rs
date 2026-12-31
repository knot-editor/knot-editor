use super::*;
use knot_protocol::{
    ContributionChange, Decoration, DecorationStyle, EditorContribution, FontFace, GutterMark,
    GutterStyle, StyledRange, TextStyle, VirtualText, VirtualTextPlacement,
};

fn install_buffer_listener(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    subscription: BufferSubscriptionId,
    module: &str,
) {
    let execution = execute_captured_fixture(
        pool,
        runtime,
        module,
        r#"
            const buffer = await editor.activeBuffer();
            globalThis.events = [];
            await buffer.onDidChange(globalThis.listener);
        "#,
    );
    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(3),
        ))),
    })
    .unwrap();
    let subscribe = pool.receive_request().unwrap();
    assert_eq!(
        subscribe.operation,
        operation::<operations::subscribe_buffer_changes>(operations::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: subscribe.id,
        result: Ok(success::<operations::subscribe_buffer_changes>(
            subscription,
        )),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
}

#[test]
fn facade_rejects_malformed_coordinates_revisions_and_json_before_transport() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(190);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/validation.js",
        r#"
      const buffer = await editor.activeBuffer();
      async function expect(operation, name) {
        try { await operation(); } catch (error) { if (error.name === name) return; throw error; }
        throw new Error(`expected ${name}`);
      }
      for (const value of [undefined, null, "1", true, {}, 1n]) {
        await expect(() => buffer.applyEdits([], { ifRevision: value }), "TypeError");
        await expect(() => buffer.contributions.replace([], { ifRevision: value }), "TypeError");
      }
      for (const value of [-1, 1.5, Infinity, NaN, Number.MAX_SAFE_INTEGER + 1]) {
        await expect(() => buffer.applyEdits([], { ifRevision: value }), "RangeError");
        await expect(() => buffer.snapshot({ startByteOffset: 0, endByteOffset: value }), "RangeError");
      }
      await expect(() => buffer.applyEdits([]), "TypeError");
      await expect(() => buffer.contributions.replace([]), "TypeError");
      await expect(() => buffer.snapshot({ startByteOffset: 2, endByteOffset: 1 }), "RangeError");
      await expect(() => buffer.applyEdits([{ range: { startByteOffset: 0, endByteOffset: 0 }, text: 4 }], { ifRevision: 0 }), "TypeError");
      for (const decoration of [4, "error", { color: "error" }, { color: "error", style: "dotted" }, { color: "error", style: "bold" }, { color: 4, style: "wavy" }, { color: "error", style: "text", fontStyle: "oblique" }]) {
        await expect(() => buffer.contributions.replace([{ range: { startByteOffset: 0, endByteOffset: 0 }, decoration }], { ifRevision: 0 }), "TypeError");
      }
      for (const fontWeight of [50, 1000, 450.5]) {
        await expect(() => buffer.contributions.replace([{ range: { startByteOffset: 0, endByteOffset: 0 }, decoration: { color: "error", style: "text", fontWeight } }], { ifRevision: 0 }), "TypeError");
      }
      const cyclic = {}; cyclic.self = cyclic;
      const custom = { toJSON() { return {}; } };
      const sparse = new Array(2);
      const symbolKey = { [Symbol()]: 1 };
      const extra = []; extra.hidden = () => {};
      for (const value of [undefined, () => {}, Symbol(), 1n, NaN, Infinity, new Date(), cyclic, custom, sparse, symbolKey, extra]) {
        // Undefined at the root defaults to null, so use it in a record.
        await expect(() => commands.invoke("never", { value }), "TypeError");
      }
      await expect(() => commands.invalidArguments(4), "TypeError");
      const snapshot = await buffer.snapshot();
      for (const value of ["0", {}, true, undefined]) {
        await expect(() => snapshot.byteOffsetAtUtf16(value), "TypeError");
        await expect(() => snapshot.utf16OffsetAtByte(value), "TypeError");
      }
      for (const value of [-1, 0.5, Infinity, Number.MAX_SAFE_INTEGER + 1]) {
        await expect(() => snapshot.byteOffsetAtUtf16(value), "RangeError");
        await expect(() => snapshot.utf16OffsetAtByte(value), "RangeError");
      }
      Array.prototype[1] = 99;
      try { await expect(() => snapshot.byteOffsetAtUtf16(1), "RangeError"); }
      finally { delete Array.prototype[1]; }
      await expect(() => snapshot.utf16OffsetAtByte(1), "RangeError");
    "#,
    );
    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(3),
        ))),
    })
    .unwrap();
    let snapshot = pool.receive_request().unwrap();
    assert!(
        snapshot
            .operation
            .arguments::<operations::snapshot>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("😀"),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 4,
            },
            revision: 0,
        })),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.shutdown();
}

#[test]
fn native_integers_are_checked_before_v8_conversion() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(193);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/exact-number.js",
        r#"
      const buffer = await editor.activeBuffer();
      let rejected = false;
      try { await buffer.snapshot(); } catch (error) { if (error.code !== "UnsupportedOperation") throw error; rejected = true; }
      if (!rejected) throw new Error("rounded revision accepted");
    "#,
    );
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(3),
        ))),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: MAX_JS_INTEGER + 1,
        })),
    })
    .unwrap();
    assert_eq!(setup.wait().unwrap(), CommandOutcome::Completed);
    pool.shutdown();
}

#[test]
fn buffer_requests_and_typed_responses_round_trip() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(40);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/buffers.js",
        r#"
                    const buffer = await editor.activeBuffer();
                globalThis.snapshot = await buffer.snapshot({ startByteOffset: 1, endByteOffset: 7 });
                globalThis.edit = await buffer.applyEdits([{
                  range: { startByteOffset: 2, endByteOffset: 5 }, text: "λ",
                }], { ifRevision: 7 });
                await buffer.contributions.replace([{
                  range: { startByteOffset: 0, endByteOffset: 2 },
                  decoration: { color: "warning", style: "wavy", fontWeight: 300, fontStyle: "italic" }, gutter: { color: "error", style: "dot", hover: "Broken\nline" }, command: "fixture.command", change: "modified", virtualText: { text: [{ text: "a" }, { text: "b", color: "error" }], placement: "endOfLine", hover: "Why" },
                }], { ifRevision: 8 });
                const disposable = await buffer.onDidChange(() => {});
                await disposable[Symbol.asyncDispose]();
                await buffer.contributions[Symbol.asyncDispose]();
            "#,
    );

    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(3),
        ))),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::snapshot>(operations::SnapshotArguments {
            buffer: BufferHandle::new(3),
            range: Some(ByteRange {
                start_byte_offset: 1,
                end_byte_offset: 7
            }),
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("é中z"),
            range: ByteRange {
                start_byte_offset: 1,
                end_byte_offset: 7,
            },
            revision: 7,
        })),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::apply_edits>(operations::EditArguments {
            buffer: BufferHandle::new(3),
            edits: vec![TextEdit {
                range: ByteRange {
                    start_byte_offset: 2,
                    end_byte_offset: 5
                },
                text: "λ".into(),
            }],
            if_revision: 7,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::apply_edits>(8)),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::replace_editor_contributions>(operations::ContributionArguments {
            buffer: BufferHandle::new(3),
            items: vec![EditorContribution {
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 2
                },
                decoration: Some(Decoration {
                    font: FontFace {
                        weight: Some(300),
                        italic: true,
                    },
                    ..Decoration::new("warning", DecorationStyle::Wavy)
                }),
                gutter: Some(GutterMark {
                    hover: Some("Broken\nline".into()),
                    ..GutterMark::new("error", GutterStyle::Dot)
                }),
                command: Some("fixture.command".into()),
                change: Some(ContributionChange::Modified),
                virtual_text: Some(VirtualText {
                    text: "ab".into(),
                    styles: vec![StyledRange {
                        range: 1..2,
                        style: TextStyle {
                            color: Some("error".into()),
                            ..TextStyle::default()
                        },
                    }],
                    placement: VirtualTextPlacement::EndOfLine,
                    hover: Some("Why".into()),
                }),
            }],
            if_revision: 8,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::replace_editor_contributions>(())),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::subscribe_buffer_changes>(operations::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    let subscription = BufferSubscriptionId::new(12);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::subscribe_buffer_changes>(
            subscription,
        )),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::unsubscribe_buffer_changes>(operations::SubscriptionArguments {
            subscription
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::unsubscribe_buffer_changes>(())),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::dispose_editor_contributions>(operations::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::dispose_editor_contributions>(())),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    pool.execute(runtime, "verify-buffers.js", r#"
        if (snapshot.text !== "é中z" || snapshot.revision !== 7) throw new Error("snapshot");
        if (snapshot.byteOffsetAtUtf16(1) !== 2 || snapshot.utf16OffsetAtByte(5) !== 2) throw new Error("unicode");
        if (edit.revision !== 8) throw new Error("edit");
    "#).unwrap().wait().unwrap();
    pool.shutdown();
}

#[test]
fn external_utf16_snapshot_storage_is_shared_and_released_on_unload() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtimes = [key(41), key(42)];
    let text: Arc<[u16]> = "héllo".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    for runtime in runtimes {
        pool.load(runtime, IsolateConfig::default()).unwrap();
        let execution = execute_captured_fixture(
            &pool,
            runtime,
            format!("file:///fixtures/external-{}.js", runtime.extension.value()),
            r#"
                            const buffer = await editor.activeBuffer();
                    globalThis.heldSnapshot = await buffer.snapshot();
                "#,
        );
        let active = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: active.id,
            result: Ok(success::<operations::active_buffer>(Some(
                BufferHandle::new(1),
            ))),
        })
        .unwrap();
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(success::<operations::snapshot>(TextSnapshot {
                text: SnapshotText(Arc::clone(&text)),
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 6,
                },
                revision: 0,
            })),
        })
        .unwrap();
        assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    }
    drop(text);
    assert_eq!(weak.strong_count(), 2);
    pool.unload(runtimes[0]).unwrap();
    assert_eq!(weak.strong_count(), 1);
    pool.unload(runtimes[1]).unwrap();
    assert_eq!(weak.strong_count(), 0);
    pool.shutdown();
}

#[test]
fn buffer_change_callbacks_are_serial_and_survive_listener_failure() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(44);
    let subscription = BufferSubscriptionId::new(9);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "listener.js",
        r#"
        globalThis.listener = async (event) => {
          events.push(event.revision);
          if (event.revision === 1) throw new Error("expected listener failure");
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(&pool, runtime, subscription, "file:///fixtures/listener.js");
    for revision in 1..=2 {
        pool.dispatch_buffer_change(
            runtime,
            subscription,
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: revision - 1,
                revision,
                edits: vec![TextEdit {
                    range: ByteRange {
                        start_byte_offset: 0,
                        end_byte_offset: 0,
                    },
                    text: revision.to_string(),
                }],
            },
        )
        .unwrap();
    }
    pool.execute(
        runtime,
        "verify-events.js",
        r#"
        if (events.join(",") !== "1,2") throw new Error("events reordered");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    let metrics = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(metrics.max_depth >= 1);
    assert!(metrics.max_enqueue_to_start_lag > Duration::ZERO);
    pool.shutdown();
}

#[test]
fn finite_slow_buffer_change_burst_is_lossless_and_measured() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(45);
    let subscription = BufferSubscriptionId::new(10);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "slow-listener.js",
        r#"
        globalThis.listener = async (event) => {
          if (event.revision === 1) await event.buffer.snapshot();
          events.push(event.revision);
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        runtime,
        subscription,
        "file:///fixtures/slow-listener.js",
    );
    for revision in 1..=8 {
        pool.dispatch_buffer_change(
            runtime,
            subscription,
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: revision - 1,
                revision,
                edits: vec![],
            },
        )
        .unwrap();
    }
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    let queued = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(queued.max_depth >= 1, "metrics: {queued:?}");
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: 1,
        })),
    })
    .unwrap();
    pool.execute(
        runtime,
        "verify-burst.js",
        r#"
        if (events.join(",") !== "1,2,3,4,5,6,7,8") throw new Error("events lost");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    let metrics = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(metrics.max_depth >= 1, "metrics: {metrics:?}");
    assert!(metrics.max_enqueue_to_start_lag > Duration::ZERO);
    pool.shutdown();
}

#[test]
fn awaiting_buffer_listener_yields_single_worker_to_another_extension() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let waiting = key(46);
    let neighbor = key(47);
    let subscription = BufferSubscriptionId::new(11);
    pool.load(waiting, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    pool.execute(
        waiting,
        "async-listener.js",
        r#"
        globalThis.listener = async (event) => {
          await event.buffer.snapshot();
          events.push(event.revision);
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        waiting,
        subscription,
        "file:///fixtures/async-listener.js",
    );
    pool.dispatch_buffer_change(
        waiting,
        subscription,
        BufferChange {
            buffer: BufferHandle::new(3),
            before_revision: 0,
            revision: 1,
            edits: vec![],
        },
    )
    .unwrap();
    let request = pool.receive_request().unwrap();
    wait_for_state(&pool, waiting, ExtensionState::AwaitingHostWork);
    assert_eq!(
        &*pool
            .execute(neighbor, "neighbor.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    pool.respond(HostResponse {
        extension: waiting.extension,
        lifecycle: waiting.lifecycle,
        id: request.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: 1,
        })),
    })
    .unwrap();
    pool.execute(
        waiting,
        "verify-async-event.js",
        r#"
        if (events.join(",") !== "1") throw new Error("listener did not resume");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn unloading_a_buffer_listener_awaiting_host_work_rejects_its_late_response() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(49);
    let subscription = BufferSubscriptionId::new(12);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "unload-listener.js",
        "globalThis.listener = async (event) => { await event.buffer.snapshot(); };",
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        runtime,
        subscription,
        "file:///fixtures/unload-listener.js",
    );
    pool.dispatch_buffer_change(
        runtime,
        subscription,
        BufferChange {
            buffer: BufferHandle::new(3),
            before_revision: 0,
            revision: 1,
            edits: vec![],
        },
    )
    .unwrap();
    let request = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);

    pool.unload(runtime).unwrap();
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(success::<operations::snapshot>(TextSnapshot {
                text: SnapshotText::from_utf8(""),
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 0
                },
                revision: 1
            })),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );
    pool.shutdown();
}
