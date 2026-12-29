//! Pickers, inputs, confirmations, and the folder picker.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerArguments {
    pub title: String,
    pub items: Vec<PickerItem>,
    pub target: Option<String>,
}
impl HostArguments for PickerArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let items = serde_json::to_value(reader.command_arguments(3)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Vec<PickerItem>>(value).ok())
            .ok_or(DecodeError::Type("invalid picker items"))?;
        Ok(Self {
            title: reader.text(2, "picker title must be text")?,
            items,
            target: reader.optional_text(4, "window target must be text")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InputArguments {
    pub title: String,
    pub value: Option<String>,
    pub prompt: Option<String>,
    pub target: Option<String>,
    pub history: Vec<String>,
    pub placeholder: Option<String>,
}
impl HostArguments for InputArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            title: reader.text(2, "input title must be text")?,
            value: reader.optional_text(3, "input value must be text or null")?,
            prompt: reader.optional_text(4, "input prompt must be text or null")?,
            target: reader.optional_text(5, "window target must be text")?,
            history: reader.text_list(6)?,
            placeholder: reader.optional_text(7, "input placeholder must be text or null")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ConfirmationArguments {
    pub title: String,
    pub message: Option<String>,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub target: Option<String>,
}
impl HostArguments for ConfirmationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            title: reader.text(2, "confirmation title must be text")?,
            message: reader.optional_text(3, "confirmation message must be text or null")?,
            confirm_label: reader.optional_text(4, "confirm label must be text or null")?,
            cancel_label: reader.optional_text(5, "cancel label must be text or null")?,
            target: reader.optional_text(6, "window target must be text")?,
        })
    }
}

fn transient_owner(request: &knot_protocol::RequestContext) -> TransientOwner {
    TransientOwner {
        extension: request.extension,
        lifecycle: request.lifecycle,
        invocation: request.invocation,
        root: None,
    }
}

/// The owner of a picker, with the root of its command.
fn picker_owner(
    host: &ProductExtensionHost,
    request: &knot_protocol::RequestContext,
) -> TransientOwner {
    TransientOwner {
        root: request
            .invocation
            .and_then(|invocation| host.commands.root_of(invocation)),
        ..transient_owner(request)
    }
}

#[host_operation("showPicker")]
pub(crate) async fn show_picker(
    context: HostContext,
    arguments: PickerArguments,
) -> Result<PickerResult, TransientError> {
    let request = context.request;
    let PickerArguments {
        title,
        items,
        target,
    } = arguments;
    let receiver = context.foreground(|host, cx| {
        let owner = picker_owner(host, &request);
        host.with_transient_window(
            &request,
            target.as_deref(),
            move |window, cx| window.begin_picker(owner, title, items, None, cx),
            cx,
        )
    })??;
    match receiver.await {
        Ok(outcome) => picker_result(outcome),
        Err(_) => Err(TransientError::Cancelled),
    }
}

/// The public result of a settled picker.
fn picker_result(outcome: TransientOutcome) -> Result<PickerResult, TransientError> {
    match outcome {
        TransientOutcome::Picker(id, path) => Ok(PickerResult::Selected {
            id,
            alternate: false,
            path,
        }),
        TransientOutcome::PickerAlternate(id, path) => Ok(PickerResult::Selected {
            id,
            alternate: true,
            path,
        }),
        TransientOutcome::PickerAction(id, action, query, path) => Ok(PickerResult::Action {
            id,
            action,
            query,
            path,
        }),
        TransientOutcome::PickerQuery {
            query,
            toggled,
            highlighted,
            path,
        } => Ok(PickerResult::Query {
            query,
            toggled,
            highlighted,
            path,
        }),
        TransientOutcome::Dismissed => Ok(PickerResult::Dismissed),
        _ => Err(TransientError::Cancelled),
    }
}

/// The values a surface passes its callback for an answer, and what becomes
/// of each answer.
pub(super) struct Answered<Q> {
    values: Option<tokio::sync::watch::Receiver<Q>>,
    /// Whether a value is passed while an earlier call still runs.
    concurrent: bool,
    argument: fn(&Q) -> serde_json::Value,
    apply: ApplyAnswer<Q>,
    /// Whether the outcome waits for the call of a value, as it does for a
    /// row that runs a command: the command is a child of the surface's
    /// command, which would cancel it by finishing.
    awaited: fn(&Q) -> bool,
}

/// Shows a callback's answer as JSON text for a value, or `None` when the
/// call failed. Returns the argument that asks for a further answer to the
/// same value, when one is wanted.
type ApplyAnswer<Q> = Box<dyn FnMut(&HostContext, &Q, Option<String>) -> Option<serde_json::Value>>;

/// Settles with a surface's outcome while calling the callback the command
/// passed with it (the `session` the bootstrap numbered) as tasks of the
/// command's package. A new value of `answered` is passed to the callback at
/// once when the source is concurrent, and otherwise once the previous call
/// has returned; its answer goes to `apply` only when no later value was
/// passed meanwhile, as `None` when the call failed, and may ask for a further
/// answer to the same value. Each new highlight is
/// passed once the previous one's call has returned. A failing call stops
/// further calls, unless its answer was dropped for a later one; values of a
/// serial source then still go to `apply` as `None`, so a field waiting for
/// an answer to its text gets one. Concurrent answers still pending when the surface settles
/// are dropped, but the outcome waits for the calls of a serial source, for
/// the `awaited` ones, and for a highlight's, so a preview never lands after
/// the command resumes.
pub(super) async fn follow_surface<Q: Clone>(
    context: &HostContext,
    session: u64,
    mut completion: tokio::sync::oneshot::Receiver<TransientOutcome>,
    answered: Answered<Q>,
    mut highlights: Option<tokio::sync::watch::Receiver<PickerHighlight>>,
) -> Result<TransientOutcome, TransientError> {
    use futures::{FutureExt as _, StreamExt as _, future::LocalBoxFuture};
    use std::task::Poll;

    enum Next<Q> {
        Settled(Result<TransientOutcome, tokio::sync::oneshot::error::RecvError>),
        Answer(u64, Q, Option<String>),
        Highlighted(Option<String>),
        Answered(bool),
        Highlight(bool),
    }
    let Answered {
        values: mut answered,
        concurrent,
        argument,
        mut apply,
        awaited,
    } = answered;
    let mut waiting = 0_usize;
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    let call = |argument: serde_json::Value| -> LocalBoxFuture<'static, Option<String>> {
        let execution = context
            .foreground(|host, _| {
                host.pool.call_surface(
                    key,
                    knot_protocol::SurfaceCallbackRequest {
                        session,
                        argument: argument.to_string(),
                    },
                )
            })
            .ok()
            .and_then(Result::ok);
        async move { execution?.await.ok()?.ok() }.boxed_local()
    };
    let mut answers = futures::stream::FuturesUnordered::new();
    let mut highlight: Option<LocalBoxFuture<'static, Option<String>>> = None;
    let mut generation = 0;
    let mut failed = false;
    let outcome = loop {
        let next = {
            let answering = !concurrent && !answers.is_empty();
            let mut answer = std::pin::pin!(async {
                match answered
                    .as_mut()
                    .filter(|_| !(failed && concurrent) && !answering)
                {
                    Some(answered) => answered.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            });
            let highlighting = highlight.is_some();
            let mut highlighted = std::pin::pin!(async {
                match highlights.as_mut().filter(|_| !failed && !highlighting) {
                    Some(highlights) => highlights.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            });
            std::future::poll_fn(|task| {
                if let Poll::Ready(outcome) = std::pin::Pin::new(&mut completion).poll(task) {
                    return Poll::Ready(Next::Settled(outcome));
                }
                if let Some(Poll::Ready(result)) =
                    highlight.as_mut().map(|call| call.poll_unpin(task))
                {
                    return Poll::Ready(Next::Highlighted(result));
                }
                if let Poll::Ready(Some((generation, value, result))) =
                    answers.poll_next_unpin(task)
                {
                    return Poll::Ready(Next::Answer(generation, value, result));
                }
                if let Poll::Ready(open) = answer.as_mut().poll(task) {
                    return Poll::Ready(Next::Answered(open));
                }
                highlighted.as_mut().poll(task).map(Next::Highlight)
            })
            .await
        };
        match next {
            Next::Settled(outcome) => break outcome,
            Next::Highlighted(result) => {
                highlight = None;
                failed |= result.is_none();
            }
            Next::Answer(answered, value, result) => {
                waiting -= usize::from(awaited(&value));
                if answered == generation {
                    failed |= result.is_none();
                    if let Some(further) = apply(context, &value, result) {
                        let pending = call(further);
                        answers.push(
                            pending
                                .map(move |result| (answered, value, result))
                                .boxed_local(),
                        );
                    }
                }
            }
            Next::Answered(false) => answered = None,
            Next::Answered(true) => {
                let value = answered
                    .as_mut()
                    .expect("answered values")
                    .borrow_and_update()
                    .clone();
                if failed {
                    apply(context, &value, None);
                    continue;
                }
                generation += 1;
                waiting += usize::from(awaited(&value));
                let pending = call(argument(&value));
                answers.push(
                    pending
                        .map(move |result| (generation, value, result))
                        .boxed_local(),
                );
            }
            Next::Highlight(false) => highlights = None,
            Next::Highlight(true) => {
                let PickerHighlight { id, path } = highlights
                    .as_mut()
                    .expect("highlights")
                    .borrow_and_update()
                    .clone();
                highlight = Some(call(
                    serde_json::json!({ "kind": "highlight", "id": id, "path": path }),
                ));
            }
        }
    };
    if let Some(highlight) = highlight {
        highlight.await;
    }
    if !concurrent {
        while answers.next().await.is_some() {}
    }
    while waiting > 0
        && let Some((_, value, _)) = answers.next().await
    {
        waiting -= usize::from(awaited(&value));
    }
    outcome.map_err(|_| TransientError::Cancelled)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FollowPickerArguments {
    picker: PickerArguments,
    /// The callback session the bootstrap numbered for this picker.
    session: u64,
    /// Whether the callback supplies the rows for each query.
    queried: bool,
    /// Whether the callback follows the highlighted item.
    highlights: bool,
    tabs: Vec<PickerTab>,
    /// The index of the tab that starts active.
    initial_tab: usize,
    sections: Vec<PickerSection>,
    actions: Vec<knot_protocol::PickerAction>,
    toggles: Vec<knot_protocol::PickerToggle>,
    /// The text the field starts with.
    query: String,
    /// Whether the callback answers the rows that open lists.
    opens: bool,
    /// The IDs of the rows already opened, with the list each opened.
    path: Vec<String>,
    levels: Vec<knot_protocol::PickerLevel>,
    /// Whether the alternate accept key settles with the query.
    accepts_query: bool,
    /// Whether row badges end their rows instead of leading them.
    badges_at_end: bool,
    /// Whether the picker reopens with its last query.
    restore_query: bool,
}
impl HostArguments for FollowPickerArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            picker: PickerArguments::decode(reader)?,
            session: reader.integer(5)?,
            queried: reader.integer(6)? != 0,
            highlights: reader.integer(7)? != 0,
            tabs: serde_json::to_value(reader.command_arguments(8)?)
                .ok()
                .and_then(|value| serde_json::from_value::<Vec<PickerTab>>(value).ok())
                .ok_or(DecodeError::Type("invalid picker tabs"))?,
            initial_tab: reader.integer(9)? as usize,
            sections: serde_json::to_value(reader.command_arguments(10)?)
                .ok()
                .and_then(|value| serde_json::from_value::<Vec<PickerSection>>(value).ok())
                .ok_or(DecodeError::Type("invalid picker sections"))?,
            actions: serde_json::to_value(reader.command_arguments(11)?)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
                .ok_or(DecodeError::Type("invalid picker actions"))?,
            query: reader.text(12, "picker query must be text")?,
            opens: reader.integer(13)? != 0,
            path: reader.text_list(14)?,
            levels: serde_json::to_value(reader.command_arguments(15)?)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
                .ok_or(DecodeError::Type("invalid picker levels"))?,
            toggles: serde_json::to_value(reader.command_arguments(16)?)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
                .ok_or(DecodeError::Type("invalid picker toggles"))?,
            accepts_query: reader.integer(17)? != 0,
            badges_at_end: reader.integer(18)? != 0,
            restore_query: reader.integer(19)? != 0,
        })
    }
}

/// Open a picker with tabs, or whose callback follows its highlight or
/// supplies the rows for each query, and settle with its outcome.
#[host_operation("followPicker")]
pub(crate) async fn follow_picker(
    context: HostContext,
    arguments: FollowPickerArguments,
) -> Result<PickerResult, TransientError> {
    let request = context.request;
    let FollowPickerArguments {
        picker:
            PickerArguments {
                title,
                items,
                target,
            },
        session,
        queried,
        highlights,
        tabs,
        initial_tab,
        sections,
        actions,
        toggles,
        query,
        opens,
        path,
        levels,
        accepts_query,
        badges_at_end,
        restore_query,
    } = arguments;
    let scope = PickerScope {
        tabs,
        initial_tab,
        sections,
        actions,
        toggles,
        query,
        path,
        levels,
        accepts_query,
        badges_at_end,
        restore_query,
    };
    let (sender, changes) = tokio::sync::watch::channel(PickerHighlight::default());
    let (query_sender, queries) = tokio::sync::watch::channel(None);
    let (completion, picker) = context.foreground(|host, cx| {
        let owner = picker_owner(host, &request);
        host.with_transient_window(
            &request,
            target.as_deref(),
            move |window, cx| {
                if queried {
                    window.begin_queried_picker(owner, title, scope, sender, query_sender, cx)
                } else {
                    window.begin_tabbed_picker(
                        owner,
                        title,
                        items,
                        scope,
                        (Some(sender), opens.then_some(query_sender)),
                        cx,
                    )
                }
            },
            cx,
        )
    })??;
    let answered = Answered {
        values: (queried || opens).then_some(queries),
        concurrent: true,
        argument: |ask: &Option<PickerRequest>| match ask {
            Some(PickerRequest::Open(open)) => {
                serde_json::json!({ "kind": "open", "path": open.path })
            }
            Some(PickerRequest::Rows { ask, path }) => serde_json::json!({
                "kind": "query",
                "query": ask.query,
                "tab": ask.tab,
                "toggled": ask.toggled,
                "path": path,
            }),
            None => serde_json::json!({
                "kind": "query", "query": "", "tab": null, "toggled": [], "path": [],
            }),
        },
        awaited: |ask| matches!(ask, Some(PickerRequest::Open(_))),
        apply: Box::new(
            move |context: &HostContext, ask: &Option<PickerRequest>, answer: Option<String>| {
                let (Some(picker), Some(ask)) = (picker.upgrade(), ask.clone()) else {
                    return None;
                };
                let more = context.foreground(|_, cx| {
                    picker.update(cx, |picker, cx| match ask {
                        PickerRequest::Rows { ask, path } => {
                            // Null follows the last of several answers.
                            let Some(answer) = answer.and_then(|answer| {
                                serde_json::from_str::<Option<knot_protocol::PickerAnswer>>(&answer)
                                    .ok()
                                    .flatten()
                            }) else {
                                picker.end_answers(&path, &ask, cx);
                                return false;
                            };
                            let rows = crate::app::picker::SuppliedRows {
                                entries: answer.rows.into_iter().map(picker_entry).collect(),
                                sections: Some(
                                    answer
                                        .sections
                                        .into_iter()
                                        .map(|section| crate::app::picker::PickerSection {
                                            id: section.id,
                                            label: section.label,
                                        })
                                        .collect(),
                                ),
                                footer: answer.footer,
                                more: answer.more,
                            };
                            let supplied = picker.supply(&path, &ask, rows, cx);
                            if let (true, Some(tab)) = (supplied, answer.tab) {
                                picker.show_tab(&tab, cx);
                            }
                            supplied && answer.more
                        }
                        // A row that runs a command answers no level: the
                        // picker the command shows stands in for it.
                        PickerRequest::Open(open) => {
                            let level = answer.and_then(|level| {
                                serde_json::from_str::<knot_protocol::PickerLevel>(&level).ok()
                            });
                            picker.answer_open(&open, level.map(Into::into), cx);
                            false
                        }
                    })
                });
                more.unwrap_or(false)
                    .then(|| serde_json::json!({ "kind": "more" }))
            },
        ),
    };
    let highlights = highlights.then_some(changes);
    picker_result(follow_surface(&context, session, completion, answered, highlights).await?)
}

fn picker_entry(row: PickerRow) -> crate::app::picker::PickerEntry {
    let PickerRow {
        item,
        label_matches,
        description_matches,
    } = row;
    let ranges = |text: &str, matches: Option<Vec<[usize; 2]>>| {
        matches.map_or_else(Vec::new, |matches| {
            knot_model::matching::byte_ranges(text, &matches)
        })
    };
    crate::app::picker::PickerEntry {
        label_matches: ranges(&item.label, label_matches),
        description_matches: item
            .description
            .as_deref()
            .map_or_else(Vec::new, |text| ranges(text, description_matches)),
        ..item.into()
    }
}

/// What a callback following a text field answers for one value.
#[derive(Default, serde::Deserialize)]
pub(super) struct FieldFeedback {
    pub(super) message: Option<String>,
    #[serde(default)]
    items: Vec<InputCompletion>,
}

/// The answers of a field's callback to `changes`, serially: each value is
/// passed as JSON text, and `feedback` shows the answer for the value it
/// answers, or no message and completions when the callback failed.
pub(super) fn field_answers(
    changes: tokio::sync::watch::Receiver<Option<String>>,
    feedback: impl Fn(&HostContext, &str, FieldFeedback) + 'static,
) -> Answered<Option<String>> {
    Answered {
        values: Some(changes),
        concurrent: false,
        awaited: |_| false,
        argument: |value: &Option<String>| {
            serde_json::Value::from(value.clone().unwrap_or_default())
        },
        apply: Box::new(move |context, value, answer| {
            let answer = match answer {
                Some(answer) => serde_json::from_str::<FieldFeedback>(&answer).unwrap_or_default(),
                None => FieldFeedback::default(),
            };
            feedback(context, value.as_deref().unwrap_or_default(), answer);
            None
        }),
    }
}

#[host_operation("showInput")]
pub(crate) async fn show_input(
    context: HostContext,
    arguments: InputArguments,
) -> Result<InputResult, TransientError> {
    let request = context.request;
    let owner = transient_owner(&request);
    let InputArguments {
        title,
        value,
        prompt,
        target,
        history,
        placeholder,
    } = arguments;
    let (receiver, _) = context.foreground(|host, cx| {
        host.with_transient_window(
            &request,
            target.as_deref(),
            move |window, cx| {
                window.begin_input(
                    owner,
                    InputSpec {
                        title,
                        initial: value.unwrap_or_default(),
                        prompt,
                        history,
                        placeholder,
                    },
                    None,
                    cx,
                )
            },
            cx,
        )
    })??;
    match receiver.await {
        Ok(TransientOutcome::Input(value, highlighted)) => {
            Ok(InputResult::Accepted { value, highlighted })
        }
        Ok(TransientOutcome::Dismissed) => Ok(InputResult::Dismissed),
        _ => Err(TransientError::Cancelled),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FollowInputArguments {
    input: InputArguments,
    /// The callback session the bootstrap numbered for this input.
    session: u64,
}
impl HostArguments for FollowInputArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            input: InputArguments::decode(reader)?,
            session: reader.integer(8)?,
        })
    }
}

/// Open an input whose callback answers each value with a message and
/// completions, and settle with its outcome.
#[host_operation("followInput")]
pub(crate) async fn follow_input(
    context: HostContext,
    arguments: FollowInputArguments,
) -> Result<InputResult, TransientError> {
    let request = context.request;
    let owner = transient_owner(&request);
    let FollowInputArguments {
        input:
            InputArguments {
                title,
                value,
                prompt,
                target,
                history,
                placeholder,
            },
        session,
    } = arguments;
    let (sender, changes) = tokio::sync::watch::channel(None);
    let (completion, input) = context.foreground(|host, cx| {
        host.with_transient_window(
            &request,
            target.as_deref(),
            move |window, cx| {
                window.begin_input(
                    owner,
                    InputSpec {
                        title,
                        initial: value.unwrap_or_default(),
                        prompt,
                        history,
                        placeholder,
                    },
                    Some(sender),
                    cx,
                )
            },
            cx,
        )
    })??;
    let answered = field_answers(changes, move |context, value, feedback| {
        let Some(input) = input.upgrade() else { return };
        let _ = context.foreground(|_, cx| {
            input.update(cx, |input, cx| {
                if input.text(cx) == value {
                    input.set_feedback(feedback.message, feedback.items, cx);
                }
            })
        });
    });
    match follow_surface(&context, session, completion, answered, None).await? {
        TransientOutcome::Input(value, highlighted) => {
            Ok(InputResult::Accepted { value, highlighted })
        }
        TransientOutcome::Dismissed => Ok(InputResult::Dismissed),
        _ => Err(TransientError::Cancelled),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MatchArguments {
    pub query: String,
    pub candidates: Vec<String>,
    pub styles: Option<Vec<String>>,
}
impl HostArguments for MatchArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let candidates = serde_json::to_value(reader.command_arguments(3)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok())
            .ok_or(DecodeError::Type("match candidates must be text"))?;
        let styles = serde_json::to_value(reader.command_arguments(4)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Option<Vec<String>>>(value).ok())
            .ok_or(DecodeError::Type("match styles must be text"))?;
        Ok(Self {
            query: reader.text(2, "match query must be text")?,
            candidates,
            styles,
        })
    }
}

/// Match candidates against a query in the user's `completion.styles`, or the
/// styles the caller names, and return the matches best first.
#[host_operation("matchCandidates")]
async fn match_candidates(
    context: HostContext,
    arguments: MatchArguments,
) -> Result<Vec<knot_protocol::MatchedCandidate>, AccessError> {
    use knot_model::matching::{Matcher, Query, styles_from_names, utf16_ranges};

    let MatchArguments {
        query,
        candidates,
        styles,
    } = arguments;
    let names = match styles {
        Some(names) => names,
        None => context.foreground(|_, cx| {
            crate::app::settings::strings(crate::app::settings::COMPLETION_STYLES, cx)
        })?,
    };
    let query = Query::new(&query, &styles_from_names(&names));
    Ok(Matcher::new()
        .rank(&query, &candidates)
        .into_iter()
        .map(|(index, found)| knot_protocol::MatchedCandidate {
            index,
            ranges: utf16_ranges(&candidates[index], &found.ranges),
        })
        .collect())
}

#[host_operation("showConfirmation")]
pub(crate) async fn show_confirmation(
    context: HostContext,
    arguments: ConfirmationArguments,
) -> Result<ConfirmationResult, TransientError> {
    let request = context.request;
    let owner = transient_owner(&request);
    let ConfirmationArguments {
        title,
        message,
        confirm_label,
        cancel_label,
        target,
    } = arguments;
    let receiver = context.foreground(|host, cx| {
        host.with_transient_window(
            &request,
            target.as_deref(),
            move |window, cx| {
                window.begin_confirmation(
                    Some(owner),
                    PromptText { title, message },
                    confirm_label.unwrap_or_else(|| "OK".to_owned()),
                    cancel_label.unwrap_or_else(|| "Cancel".to_owned()),
                    cx,
                )
            },
            cx,
        )
    })??;
    match receiver.await {
        Ok(TransientOutcome::Confirmed) => Ok(ConfirmationResult::Confirmed),
        Ok(TransientOutcome::Dismissed) => Ok(ConfirmationResult::Dismissed),
        _ => Err(TransientError::Cancelled),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FolderPickerArguments {
    pub target: Option<String>,
}

impl HostArguments for FolderPickerArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: reader.optional_text(2, "window target must be text")?,
        })
    }
}

#[host_operation("pickFolder")]
pub(crate) async fn pick_folder(
    context: HostContext,
    arguments: FolderPickerArguments,
) -> Result<FolderPickerResult, FolderPickerError> {
    let request = context.request;
    let owner = transient_owner(&request);
    let receiver = context.foreground(|host, cx| {
        host.with_transient_window(
            &request,
            arguments.target.as_deref(),
            move |window, cx| window.begin_folder_picker(Some(owner), cx),
            cx,
        )
    })??;
    let path = match receiver.await {
        Ok(TransientOutcome::Folder(path)) => path,
        Ok(TransientOutcome::Dismissed) => return Ok(FolderPickerResult::Dismissed),
        Ok(TransientOutcome::Failed(message)) => return Err(FolderPickerError::Dialog { message }),
        _ => return Err(TransientError::Cancelled.into()),
    };
    let (sender, response) = tokio::sync::oneshot::channel();
    context.foreground(|_, cx| {
        product::operations::resolve_directory(
            path,
            move |result| {
                let _ = sender.send(result);
            },
            cx,
        )
    })?;
    let result = response.await.map_err(|_| TransientError::Cancelled)?;
    let uri = context.foreground(|_, _| result)??;
    Ok(FolderPickerResult::Selected {
        uri: uri.to_string(),
    })
}
