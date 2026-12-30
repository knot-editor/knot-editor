//! A window's notification popups: the cards the store says this window
//! shows, their timeouts, and the stack painted over the workbench.
//!
//! The window mirrors the store into `NoticePopups` whenever the store or a
//! setting changes. A card that leaves stays, fading out, until its exit
//! animation ends. Timers are revalidated by notice ID: one that fires for a
//! notice no longer shown does nothing.

use crate::app::prepaint::PrepaintExt as _;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use super::launch::dispatch_launch_request;
use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::icons::{AppIcon, defined_icon};
use crate::app::notifications::{self, ApplicationNotifications, Notice, Position, Severity};
use crate::app::status_bar::StatusCommand;
use crate::app::theme::{chrome, color, theme};
use crate::app::{design_system, settings, zoom};

/// The command that opens the notification history.
const SHOW_NOTIFICATIONS_COMMAND: &str = "notifications.show";
/// The history panel's view, which the popups give way to while it shows.
const NOTIFICATIONS_VIEW: &str = "builtin.notifications";
const CARD_WIDTH: f32 = 360.;
const EDGE_GAP: f32 = 12.;
const STACK_GAP: f32 = 8.;
const SLIDE: f32 = 28.;
const ENTER: Duration = Duration::from_millis(240);
const EXIT: Duration = Duration::from_millis(160);
/// How often a running ring repaints.
const RING_FRAME: Duration = Duration::from_millis(50);
const DEFAULT_TIMEOUT: f32 = 8.;
const MIN_TIMEOUT: f32 = 0.5;
const DEFAULT_MAX_VISIBLE: usize = 3;

/// The bundle identifier in `packaging/macos/Info.plist`, which also names
/// Knot to the notification center on Windows.
const APP_IDENTIFIER: &str = "com.knot-editor";

/// Name Knot to the system's notification center and follow clicks on its
/// notifications.
pub(super) fn install_system(cx: &mut App) {
    cx.set_app_identity(APP_IDENTIFIER, "Knot");
    cx.on_system_notification_response(|response, cx| open_clicked(&response.tag, cx));
}

/// Show the window of the clicked system notification `tag` and run the
/// notice's command there. Without that window, only show the most recently
/// active one.
fn open_clicked(tag: &str, cx: &mut App) {
    let (window, command) = notifications::click_system(tag, cx)
        .and_then(|click| match click.window {
            Some(id) => find_window(&id, cx).map(|window| (Some(window), click.command)),
            None => Some((None, click.command)),
        })
        .unwrap_or_default();
    let Some(window) = window.or_else(|| windows_by_activation(cx).into_iter().next()) else {
        dispatch_launch_request(None, cx);
        return;
    };
    window.update(cx, |window, cx| {
        window.activate_window(cx);
        if let Some(command) = command {
            window.run_notice_command(command, cx);
        }
    });
    cx.activate(true);
}

/// How much of an auto-dismissing popup's timeout has passed.
struct Countdown {
    /// Time spent running before the current run.
    elapsed: Duration,
    /// When the current run began; none while the stack is hovered.
    since: Option<Instant>,
}

impl Countdown {
    fn elapsed(&self, now: Instant) -> Duration {
        self.elapsed + self.since.map_or(Duration::ZERO, |since| now - since)
    }
}

struct Card {
    notice: Notice,
    /// Whether the card is fading out after leaving the store's popups.
    leaving: bool,
}

#[derive(Default)]
pub(super) struct NoticePopups {
    /// The cards painted, newest first.
    cards: Vec<Card>,
    /// How many notices the limit collapsed.
    more: usize,
    /// Whether the pointer is on the stack, which pauses every timer.
    hovered: bool,
    timers: HashMap<u64, Task<()>>,
    countdowns: HashMap<u64, Countdown>,
    /// Repaints the rings while any countdown runs.
    ticker: Option<Task<()>>,
    /// The timeout the countdowns run against.
    timeout: Duration,
    exits: HashMap<u64, Task<()>>,
}

impl NoticePopups {
    #[cfg(test)]
    pub(super) fn shown(&self) -> Vec<u64> {
        self.cards
            .iter()
            .filter(|card| !card.leaving)
            .map(|card| card.notice.id)
            .collect()
    }

    #[cfg(test)]
    pub(super) fn painted(&self) -> usize {
        self.cards.len()
    }

    /// The fraction of a popup's timeout still to run, if it dismisses itself.
    #[cfg(test)]
    pub(super) fn remaining(&self, id: u64, now: Instant) -> Option<f32> {
        self.countdowns.get(&id).map(|countdown| {
            (1. - countdown.elapsed(now).as_secs_f32() / self.timeout.as_secs_f32()).max(0.)
        })
    }

    #[cfg(test)]
    pub(super) fn more(&self) -> usize {
        self.more
    }
}

/// Stroke the arc that starts at the top and sweeps clockwise over `fraction`
/// of a full turn.
fn paint_arc(
    window: &mut Window,
    center: Point<Pixels>,
    radius: Pixels,
    width: Pixels,
    fraction: f32,
    color: Hsla,
) {
    if fraction <= 0. {
        return;
    }
    const SEGMENTS: usize = 48;
    let steps = ((SEGMENTS as f32 * fraction).ceil() as usize).max(1);
    let mut path = PathBuilder::stroke(width);
    for step in 0..=steps {
        let turn = (step as f32 / steps as f32 * fraction).min(1.);
        let angle = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let at = point(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        );
        if step == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn severity_icon(severity: Severity) -> (&'static str, &'static str) {
    match severity {
        Severity::Info => ("info", color::NOTIFICATION_INFO),
        Severity::Warning => ("circle-alert", color::NOTIFICATION_WARNING),
        Severity::Error => ("circle-x", color::NOTIFICATION_ERROR),
    }
}

impl KnotWindow {
    /// Mirror the store into this window's popups, start the timers of cards
    /// that need one, and start the exit of cards that left.
    pub(super) fn sync_notices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = window_id(cx.entity_id());
        let popups = if settings::boolean(settings::NOTIFICATIONS_POPUPS, cx) {
            let limit = settings::number(settings::NOTIFICATIONS_MAX_VISIBLE, cx)
                .map_or(DEFAULT_MAX_VISIBLE, |count| count.max(0.) as usize);
            cx.try_global::<ApplicationNotifications>()
                .map(|notifications| notifications.0.popups(&key, limit))
                .unwrap_or_default()
        } else {
            notifications::Popups::default()
        };
        let mut cards = popups
            .shown
            .into_iter()
            .map(|notice| Card {
                notice,
                leaving: false,
            })
            .collect::<Vec<_>>();
        let mut newly_leaving = Vec::new();
        for card in std::mem::take(&mut self.notices.cards) {
            if cards.iter().any(|shown| shown.notice.id == card.notice.id) {
                continue;
            }
            if !card.leaving {
                newly_leaving.push(card.notice.id);
            }
            cards.push(Card {
                notice: card.notice,
                leaving: true,
            });
        }
        cards.sort_by_key(|card| std::cmp::Reverse(card.notice.id));
        self.notices.cards = cards;
        self.notices.more = popups.more;

        // Hiding the stack under the pointer ends its hover without an event.
        if self.history_shown(cx) {
            self.notices.hovered = false;
        }
        let now = cx.background_executor().now();
        let timeout = Duration::from_secs_f32(
            settings::number(settings::NOTIFICATIONS_TIMEOUT, cx)
                .unwrap_or(DEFAULT_TIMEOUT)
                .max(MIN_TIMEOUT),
        );
        self.notices.timeout = timeout;
        let timed = self
            .notices
            .cards
            .iter()
            .filter(|card| !card.leaving && card.notice.auto_dismiss)
            .map(|card| card.notice.id)
            .collect::<Vec<_>>();
        self.notices.countdowns.retain(|id, _| timed.contains(id));
        self.notices.timers.retain(|id, _| timed.contains(id));
        for id in timed {
            let countdown = self.notices.countdowns.entry(id).or_insert(Countdown {
                elapsed: Duration::ZERO,
                since: None,
            });
            if self.notices.hovered {
                // Pausing keeps what has run and stops the timer.
                if let Some(since) = countdown.since.take() {
                    countdown.elapsed += now - since;
                }
                self.notices.timers.remove(&id);
            } else if countdown.since.is_none() {
                countdown.since = Some(now);
                let left = timeout.saturating_sub(countdown.elapsed);
                let task = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(left).await;
                    this.update_in(cx, |this, _, cx| this.expire_notice(id, cx))
                        .ok();
                });
                self.notices.timers.insert(id, task);
            }
        }
        let running = self
            .notices
            .countdowns
            .values()
            .any(|countdown| countdown.since.is_some());
        if !running {
            self.notices.ticker = None;
        } else if self.notices.ticker.is_none() {
            self.notices.ticker = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(RING_FRAME).await;
                    if this.update_in(cx, |_, window, _| window.refresh()).is_err() {
                        break;
                    }
                }
            }));
        }
        for id in newly_leaving {
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(EXIT).await;
                this.update_in(cx, |this, window, _| {
                    this.notices
                        .cards
                        .retain(|card| !(card.leaving && card.notice.id == id));
                    this.notices.exits.remove(&id);
                    window.refresh();
                })
                .ok();
            });
            self.notices.exits.insert(id, task);
        }
        window.refresh();
    }

    /// Hide a popup whose timeout ended, unless it already went.
    fn expire_notice(&mut self, id: u64, cx: &mut Context<Self>) {
        let key = window_id(cx.entity_id());
        notifications::update(cx, |store| store.hide_popup(id, &key));
    }

    /// Close a popup, which marks its notice read.
    fn close_notice(&mut self, id: u64, cx: &mut Context<Self>) {
        notifications::update(cx, |store| store.mark_read(&[id]));
    }

    /// Run one of a notice's commands in this window as a status item click
    /// does, then close the popup.
    fn run_notice_action(&mut self, id: u64, index: usize, cx: &mut Context<Self>) {
        let command = cx
            .try_global::<ApplicationNotifications>()
            .and_then(|notifications| notifications.0.get(id))
            .and_then(|notice| notice.actions.get(index))
            .map(|action| action.command.clone());
        if let Some(command) = command {
            self.run_notice_command(command, cx);
        }
        self.close_notice(id, cx);
    }

    fn run_notice_command(&mut self, command: StatusCommand, cx: &mut Context<Self>) {
        let target = self.capture_command_target(cx);
        self.dispatch_command(
            knot_protocol::Command {
                name: command.name.into(),
                arguments: command.arguments,
            },
            target,
            cx,
        );
    }

    /// Whether this window shows the notification history panel.
    fn history_shown(&self, cx: &App) -> bool {
        let workbench = self.workbench.read(cx);
        workbench
            .tool_by_stable_id(NOTIFICATIONS_VIEW)
            .is_some_and(|tool| workbench.tool_visible(tool))
    }

    /// The popup stack, in the corner `notifications.position` names.
    pub(super) fn render_notices(
        &self,
        toolbar: bool,
        status_bar: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The panel lists what the popups would say; they come back with
        // whatever is still pending when it closes.
        if self.notices.cards.is_empty() || self.history_shown(cx) {
            return None;
        }
        let position = Position::parse(&settings::text(settings::NOTIFICATIONS_POSITION, cx));
        let mut cards = self
            .notices
            .cards
            .iter()
            .map(|card| self.render_notice(card, position, cx))
            .collect::<Vec<_>>();
        let pill = (self.notices.more > 0).then(|| self.render_more_pill(cx));
        // Newest sits nearest the edge the stack grows from.
        if position.is_top() {
            cards.extend(pill);
        } else {
            cards.reverse();
            cards.splice(0..0, pill);
        }
        let stack = div()
            .id("notice-stack")
            .debug_selector(|| "notice-stack".to_owned())
            .flex()
            .flex_col()
            .gap(zoom::rems(STACK_GAP))
            .w(zoom::rems(CARD_WIDTH))
            // The stack hides the workbench under it from the pointer.
            .occlude()
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.notices.hovered = *hovered;
                this.sync_notices(window, cx);
            }))
            .on_prepaint(crate::app::web_view::overlay)
            .children(cards);
        let edge = zoom::rems(EDGE_GAP);
        let row = div()
            .absolute()
            .left_0()
            .right_0()
            .flex()
            .flex_row()
            .px(edge)
            .map(|row| match position {
                Position::BottomLeft | Position::TopLeft => row.justify_start(),
                Position::TopCenter => row.justify_center(),
                Position::BottomRight | Position::TopRight => row.justify_end(),
            });
        Some(
            if position.is_top() {
                let toolbar = if toolbar {
                    design_system::chrome::TOOLBAR_HEIGHT
                } else {
                    0.
                };
                row.top(zoom::rems(toolbar + EDGE_GAP))
            } else {
                let bar = if status_bar {
                    design_system::chrome::STATUS_BAR_HEIGHT
                } else {
                    0.
                };
                row.bottom(zoom::rems(bar + EDGE_GAP))
            }
            .child(stack)
            .into_any_element(),
        )
    }

    /// Open the notification history in this window, through the command the
    /// notifications package registers.
    fn show_notice_history(&mut self, cx: &mut Context<Self>) {
        let target = self.capture_command_target(cx);
        self.dispatch_command(
            knot_protocol::Command {
                name: SHOW_NOTIFICATIONS_COMMAND.into(),
                arguments: knot_protocol::CommandArgumentValue::Null,
            },
            target,
            cx,
        );
    }

    fn render_more_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme(cx);
        div()
            .id("notice-more")
            .debug_selector(|| "notice-more".to_owned())
            .flex()
            .flex_row()
            .justify_center()
            .child(
                div()
                    .id("notice-more-pill")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.show_notice_history(cx)))
                    .px(zoom::rems(design_system::notice::MORE_PADDING_X))
                    .py(zoom::rems(design_system::notice::MORE_PADDING_Y))
                    .rounded_full()
                    .border_1()
                    .border_color(theme.paint_color(color::NOTIFICATION_BORDER))
                    .bg(theme.paint_color(color::NOTIFICATION_BACKGROUND))
                    .text_size(zoom::rems(design_system::notice::TEXT_SIZE))
                    .text_color(theme.paint_color(color::NOTIFICATION_DESCRIPTION_FOREGROUND))
                    .child(format!("+{} more", self.notices.more)),
            )
            .into_any_element()
    }

    /// The ring that drains around the close button of a popup that dismisses
    /// itself over its timeout; it stands still while the stack is hovered.
    fn render_countdown_ring(
        &self,
        id: u64,
        accent: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let countdown = self.notices.countdowns.get(&id)?;
        let theme = theme(cx);
        let accent = theme.paint_color(accent);
        let track = theme.paint_color(color::NOTIFICATION_BORDER);
        let now = cx.background_executor().now();
        let remaining = (1.
            - countdown.elapsed(now).as_secs_f32() / self.notices.timeout.as_secs_f32())
        .clamp(0., 1.);
        let ring = move |remaining: f32| {
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = bounds.size.width.min(bounds.size.height) / 2. - px(1.);
                    let width = px(1.5);
                    paint_arc(window, center, radius, width, 1., track);
                    paint_arc(window, center, radius, width, remaining, accent);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .debug_selector(move || format!("notice-ring-{id}"))
                .child(ring(remaining))
                .into_any_element(),
        )
    }

    fn render_notice(&self, card: &Card, position: Position, cx: &mut Context<Self>) -> AnyElement {
        let Card { notice, leaving } = card;
        let id = notice.id;
        let (icon_name, accent) = severity_icon(notice.severity);
        let ring = self.render_countdown_ring(id, accent, cx);
        let theme = theme(cx);
        let icon = AppIcon::new(
            defined_icon(icon_name, cx)
                .unwrap_or_else(|| knot_model::icons::IconDefinition::lucide(icon_name)),
        )
        .tinted(Some(accent.to_owned()));
        let group = SharedString::from(format!("notice-{id}"));
        let foreground = theme.paint_color(color::NOTIFICATION_FOREGROUND);
        let description = theme.paint_color(color::NOTIFICATION_DESCRIPTION_FOREGROUND);
        let hover = theme.paint_color(color::BUTTON_HOVER_BACKGROUND);
        let actions = notice
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let selector = format!("notice-action-{id}-{index}");
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .px(zoom::rems(design_system::link_button::PADDING_X))
                    .py(zoom::rems(design_system::link_button::PADDING_Y))
                    .rounded(zoom::rems(design_system::link_button::RADIUS))
                    .cursor_pointer()
                    .text_size(zoom::rems(design_system::notice::TEXT_SIZE))
                    .font_weight(design_system::link_button::WEIGHT)
                    .text_color(theme.paint_color(color::TEXT_ACCENT))
                    .hover(move |style| style.bg(hover))
                    .child(action.title.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_notice_action(id, index, cx);
                    }))
            })
            .collect::<Vec<_>>();
        let close_selector = format!("notice-close-{id}");
        let close = div()
            .id(SharedString::from(close_selector.clone()))
            .debug_selector(move || close_selector.clone())
            .absolute()
            .top(zoom::rems(design_system::notice::CLOSE_INSET))
            .right(zoom::rems(design_system::notice::CLOSE_INSET))
            .size(zoom::rems(design_system::notice::CLOSE_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(zoom::rems(design_system::radius::SM))
            .cursor_pointer()
            .text_color(description)
            .hover(move |style| style.bg(hover))
            .child("×")
            .when_some(ring, |button, ring| button.child(ring))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| this.close_notice(id, cx)));
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(zoom::rems(design_system::notice::BODY_GAP))
            .pr(zoom::rems(design_system::notice::CLOSE_ROOM))
            .when_some(notice.title.clone(), |body, title| {
                body.child(
                    div()
                        .font_weight(design_system::weight::EMPHASIS)
                        .text_color(foreground)
                        .child(title),
                )
            })
            .child(
                div()
                    .line_clamp(4)
                    .text_size(zoom::rems(design_system::notice::MESSAGE_TEXT_SIZE))
                    .text_color(if notice.title.is_some() {
                        description
                    } else {
                        foreground
                    })
                    .child(notice.message.clone()),
            )
            .when(!actions.is_empty(), |body| {
                body.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(zoom::rems(design_system::link_button::GAP))
                        .mt(zoom::rems(design_system::notice::ACTIONS_SPACE_ABOVE))
                        .ml(zoom::rems(design_system::link_button::ROW_INDENT))
                        .children(actions),
                )
            });
        let card = div()
            .id(SharedString::from(format!("notice-{id}")))
            .debug_selector(move || format!("notice-{id}"))
            .group(group)
            .relative()
            .flex()
            .flex_row()
            .items_start()
            .gap(zoom::rems(design_system::notice::GAP))
            .w_full()
            .p(zoom::rems(design_system::notice::PADDING))
            .rounded(zoom::rems(
                chrome(cx).card_radius.max(design_system::radius::MD),
            ))
            .border_1()
            .border_color(theme.paint_color(color::NOTIFICATION_BORDER))
            .bg(theme.paint_color(color::NOTIFICATION_BACKGROUND))
            .shadow_lg()
            .text_size(zoom::rems(design_system::list::TEXT_SIZE))
            .text_color(foreground)
            .child(
                div()
                    .pt(zoom::rems(design_system::notice::ICON_SPACE_ABOVE))
                    .child(icon),
            )
            .child(body)
            .child(close);
        let from_left = matches!(position, Position::BottomLeft | Position::TopLeft);
        let from_top = position == Position::TopCenter;
        let slide = move |card: Stateful<Div>, remaining: f32| {
            let offset = px(SLIDE * remaining);
            let card = card.relative();
            if from_top {
                card.top(-offset)
            } else if from_left {
                card.left(-offset)
            } else {
                card.left(offset)
            }
        };
        if *leaving {
            card.with_animation(
                ElementId::NamedInteger("notice-exit".into(), id),
                Animation::new(EXIT).with_easing(ease_in_out),
                move |card, delta| slide(card, delta).opacity(1. - delta),
            )
            .into_any_element()
        } else {
            card.with_animation(
                ElementId::NamedInteger("notice-enter".into(), id),
                Animation::new(ENTER).with_easing(ease_out_quint()),
                move |card, delta| slide(card, 1. - delta).opacity(delta),
            )
            .into_any_element()
        }
    }
}
