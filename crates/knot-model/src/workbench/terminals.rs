//! Terminals in container tool windows.

use super::{
    Area, PaneId, TabId, TabSurfaceId, TerminalSessionId, ToolBadge, ToolFrameId, ToolKind,
    Workbench,
};
use crate::program_status::State;

/// The stable ID of the Terminal container, the home of a terminal opened in
/// the center.
pub const TERMINAL_CONTAINER: &str = "builtin.terminal";

/// A terminal's label: `base`, or `base (N)` with the lowest `N` from 2 that
/// `taken` does not hold.
pub fn free_label(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|label| label == base) {
        return base.to_owned();
    }
    (2..)
        .map(|number| format!("{base} ({number})"))
        .find(|label| !taken.contains(label))
        .expect("the labels are finite")
}

impl Workbench {
    /// Open a terminal session in the last focused pane of a container tool
    /// window, creating its first pane when it has none, and show the window.
    pub fn open_terminal_in_tool(
        &mut self,
        tool: ToolFrameId,
        session: TerminalSessionId,
    ) -> Option<(PaneId, TabId)> {
        if self.tool(tool)?.kind() != ToolKind::Container || self.has_terminal_session(session) {
            return None;
        }
        let area = Area::Tool(tool);
        let pane = self
            .area_focus(area)
            .unwrap_or_else(|| self.create_pane(area));
        self.open_terminal_tab(pane, session).map(|tab| (pane, tab))
    }

    /// The pane and tab that hold a terminal session.
    pub fn terminal_tab(&self, session: TerminalSessionId) -> Option<(PaneId, TabId)> {
        self.panes.iter().find_map(|pane| {
            pane.tabs
                .iter()
                .find(|tab| tab.surface_id() == TabSurfaceId::Terminal(session))
                .map(|tab| (pane.id, tab.id))
        })
    }

    /// Whether the session's tab is shown: the active tab of a pane that is
    /// painted.
    pub fn terminal_shown(&self, session: TerminalSessionId) -> bool {
        self.panes.iter().any(|pane| {
            self.pane_shown(pane.id)
                && pane.tabs.iter().any(|tab| {
                    tab.id == pane.active_tab && tab.surface_id() == TabSurfaceId::Terminal(session)
                })
        })
    }

    /// Record a bell rung by a terminal. It marks the tab only while the tab
    /// is not shown. Returns whether a mark was added.
    pub fn mark_bell(&mut self, session: TerminalSessionId) -> bool {
        self.has_terminal_session(session)
            && !self.terminal_shown(session)
            && self.bell_marks.insert(session)
    }

    /// Whether the session's tab carries a bell mark.
    pub fn bell_marked(&self, session: TerminalSessionId) -> bool {
        self.bell_marks.contains(&session)
    }

    /// The dot on a tool window's stripe button: the badge set on it, else,
    /// while it is hidden, the most urgent of its terminals. `state` gives what
    /// a terminal's program reports.
    pub fn stripe_badge(
        &self,
        id: ToolFrameId,
        state: impl Fn(TerminalSessionId) -> Option<State>,
    ) -> Option<ToolBadge> {
        let badge = self.tool(id)?.badge;
        if badge.is_some() || self.tool_visible(id) {
            return badge;
        }
        self.panes
            .iter()
            .filter(|pane| pane.area == Area::Tool(id))
            .flat_map(|pane| &pane.tabs)
            .filter_map(|tab| match tab.surface_id() {
                TabSurfaceId::Terminal(session) => {
                    let reported = match state(session) {
                        Some(State::Error) => Some(ToolBadge::Error),
                        Some(State::Blocked) => Some(ToolBadge::Warning),
                        Some(State::Done) => Some(ToolBadge::Info),
                        Some(State::Idle | State::Working | State::Paused) | None => None,
                    };
                    reported.max(self.bell_marked(session).then_some(ToolBadge::Info))
                }
                _ => None,
            })
            .max()
    }

    /// Drop the marks of tabs that are shown or gone.
    pub(super) fn prune_bell_marks(&mut self) {
        if self.bell_marks.is_empty() {
            return;
        }
        let marks = std::mem::take(&mut self.bell_marks);
        self.bell_marks = marks
            .into_iter()
            .filter(|session| self.has_terminal_session(*session) && !self.terminal_shown(*session))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        DocumentId, Slot, SplitDirection, SplitPlacement, StripeClick, TabMoveDestination,
    };
    use super::*;

    fn session(id: u64) -> TerminalSessionId {
        TerminalSessionId(id)
    }

    #[test]
    fn labels_take_the_lowest_free_suffix() {
        let taken = |labels: &[&str]| {
            labels
                .iter()
                .map(|label| (*label).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(free_label("zsh", &[]), "zsh");
        assert_eq!(free_label("zsh", &taken(&["bash"])), "zsh");
        assert_eq!(free_label("zsh", &taken(&["zsh"])), "zsh (2)");
        assert_eq!(free_label("zsh", &taken(&["zsh", "zsh (3)"])), "zsh (2)");
        assert_eq!(free_label("zsh", &taken(&["zsh", "zsh (2)"])), "zsh (3)");
        assert_eq!(free_label("zsh", &taken(&["zsh (2)"])), "zsh");
    }

    #[test]
    fn bells_mark_only_tabs_that_are_not_shown() {
        let workbench = &mut Workbench::new_for_document(DocumentId::new(1));
        let terminal = workbench.register_tool(
            "knot.terminal",
            "Terminal",
            Slot::BottomLeft,
            ToolKind::Container,
        );
        let (pane, first) = workbench
            .open_terminal_in_tool(terminal, session(1))
            .unwrap();
        let second = workbench.open_terminal_tab(pane, session(2)).unwrap();
        workbench.activate_tab(pane, second);

        // A shown tab marks nothing; a background tab in a shown pane does.
        assert!(!workbench.mark_bell(session(2)));
        assert!(workbench.mark_bell(session(1)));
        assert!(workbench.bell_marked(session(1)));
        assert!(!workbench.mark_bell(session(9)));
        workbench.activate_tab(pane, first);
        assert!(!workbench.bell_marked(session(1)));

        // Hiding the window makes its active tab a background tab, and the
        // mark clears when the window shows again.
        workbench.hide_tool(terminal);
        assert!(workbench.mark_bell(session(1)));
        assert_eq!(
            workbench.stripe_badge(terminal, |_| None),
            Some(ToolBadge::Info)
        );
        workbench.show_tool(terminal);
        assert!(!workbench.bell_marked(session(1)));
        assert_eq!(workbench.stripe_badge(terminal, |_| None), None);

        // Moving a marked tab to the shown center clears its mark.
        workbench.hide_tool(terminal);
        assert!(workbench.mark_bell(session(1)));
        let source = workbench.capture_tab_move(pane, first).unwrap();
        workbench
            .relocate_tab(source, TabMoveDestination::Area(Area::Center))
            .unwrap();
        assert!(!workbench.bell_marked(session(1)));
    }

    #[test]
    fn a_hidden_window_shows_the_most_urgent_state_of_its_terminals() {
        let (mut workbench, terminal, tasks) = two_containers();
        let workbench = &mut workbench;
        for id in [1, 2] {
            workbench
                .open_terminal_in_tool(terminal, session(id))
                .unwrap();
        }
        workbench.open_terminal_in_tool(tasks, session(3)).unwrap();
        let badge = |workbench: &Workbench, first, second| {
            workbench.stripe_badge(terminal, |id| match id.0 {
                1 => first,
                2 => second,
                _ => Some(State::Error),
            })
        };
        assert_eq!(badge(workbench, Some(State::Error), None), None);

        workbench.hide_tool(terminal);
        let (done, blocked, error) = (Some(State::Done), Some(State::Blocked), Some(State::Error));
        for (first, second, expected) in [
            (None, None, None),
            (Some(State::Working), Some(State::Paused), None),
            (done, Some(State::Working), Some(ToolBadge::Info)),
            (done, blocked, Some(ToolBadge::Warning)),
            (error, blocked, Some(ToolBadge::Error)),
        ] {
            assert_eq!(badge(workbench, first, second), expected);
        }

        assert!(workbench.mark_bell(session(1)));
        assert_eq!(badge(workbench, None, None), Some(ToolBadge::Info));
        assert_eq!(badge(workbench, blocked, None), Some(ToolBadge::Warning));

        // A badge set on the window wins.
        workbench.set_tool_badge(terminal, Some(ToolBadge::Info));
        assert_eq!(badge(workbench, error, None), Some(ToolBadge::Info));
    }

    #[test]
    fn a_container_shows_with_its_first_tab_and_hides_with_its_last() {
        let workbench = &mut Workbench::new_for_document(DocumentId::new(1));
        let center = workbench.focused_pane_id().unwrap();
        let terminal = workbench.register_tool(
            "knot.terminal",
            "Terminal",
            Slot::BottomLeft,
            ToolKind::Container,
        );
        assert!(workbench.tool_is_empty(terminal));
        assert_eq!(workbench.stripe_click(terminal), StripeClick::Empty);
        assert!(!workbench.tool_visible(terminal));

        let (pane, first) = workbench
            .open_terminal_in_tool(terminal, session(1))
            .unwrap();
        assert!(workbench.tool_visible(terminal));
        assert_eq!(workbench.focused_pane_id(), Some(pane));
        let second = workbench.open_terminal_tab(pane, session(2)).unwrap();

        // Hiding keeps the tabs, and the click shows them again.
        assert_eq!(workbench.stripe_click(terminal), StripeClick::Hidden);
        assert_eq!(workbench.focused_pane_id(), Some(center));
        assert_eq!(
            workbench.stripe_click(terminal),
            StripeClick::Shown(pane, second)
        );

        // Closing or moving out the last tab hides the window.
        let source = workbench.capture_tab_move(pane, first).unwrap();
        workbench
            .relocate_tab(source, TabMoveDestination::Area(Area::Center))
            .unwrap();
        assert!(workbench.tool_visible(terminal));
        let source = workbench.capture_tab_move(pane, second).unwrap();
        workbench
            .relocate_tab(source, TabMoveDestination::Area(Area::Center))
            .unwrap();
        assert!(!workbench.tool_visible(terminal));
        assert!(workbench.tool_is_empty(terminal));
    }

    /// A workbench with a document and two containers.
    fn two_containers() -> (Workbench, ToolFrameId, ToolFrameId) {
        let mut workbench = Workbench::new_for_document(DocumentId::new(1));
        let terminal = workbench.register_tool(
            TERMINAL_CONTAINER,
            "Terminal",
            Slot::BottomLeft,
            ToolKind::Container,
        );
        let tasks =
            workbench.register_tool("x.tasks", "Tasks", Slot::BottomRight, ToolKind::Container);
        (workbench, terminal, tasks)
    }

    fn move_to(
        workbench: &mut Workbench,
        id: TerminalSessionId,
        area: Area,
    ) -> Option<(PaneId, TabId)> {
        let (pane, tab) = workbench.terminal_tab(id).unwrap();
        let source = workbench.capture_tab_move(pane, tab).unwrap();
        workbench
            .relocate_tab(source, TabMoveDestination::Area(area))
            .map(|moved| (moved.destination.pane_id, moved.destination.tab_id))
    }

    fn home(workbench: &Workbench, id: TerminalSessionId) -> &str {
        let (pane, tab) = workbench.terminal_tab(id).unwrap();
        workbench.tab(pane, tab).unwrap().home().unwrap()
    }

    #[test]
    fn a_terminal_moves_only_between_the_center_and_its_home_container() {
        let (mut workbench, terminal, tasks) = two_containers();
        let workbench = &mut workbench;
        workbench.open_terminal_in_tool(tasks, session(1)).unwrap();
        workbench.open_terminal_in_center(session(2)).unwrap();
        assert_eq!(home(workbench, session(1)), "x.tasks");
        assert_eq!(home(workbench, session(2)), TERMINAL_CONTAINER);

        assert!(move_to(workbench, session(1), Area::Tool(terminal)).is_none());
        assert!(move_to(workbench, session(2), Area::Tool(tasks)).is_none());
        move_to(workbench, session(1), Area::Center).unwrap();
        assert!(move_to(workbench, session(1), Area::Tool(terminal)).is_none());
        move_to(workbench, session(1), Area::Tool(tasks)).unwrap();
        move_to(workbench, session(2), Area::Tool(terminal)).unwrap();
    }

    #[test]
    fn a_split_inherits_the_home_of_the_terminal_it_splits() {
        let (mut workbench, terminal, tasks) = two_containers();
        let workbench = &mut workbench;
        workbench.open_terminal_in_tool(tasks, session(1)).unwrap();
        let (pane, _) = move_to(workbench, session(1), Area::Center).unwrap();
        workbench
            .split_pane_with_terminal(
                pane,
                SplitDirection::Horizontal,
                SplitPlacement::After,
                session(2),
            )
            .unwrap();
        assert_eq!(home(workbench, session(2)), "x.tasks");
        assert!(move_to(workbench, session(2), Area::Tool(terminal)).is_none());
        move_to(workbench, session(2), Area::Tool(tasks)).unwrap();
    }

    #[test]
    fn a_terminal_keeps_its_home_across_windows() {
        let (mut source, _, tasks) = two_containers();
        // The same containers have other frame IDs in the destination.
        let mut destination = Workbench::empty();
        let other_tasks =
            destination.register_tool("x.tasks", "Tasks", Slot::BottomRight, ToolKind::Container);
        let other_terminal = destination.register_tool(
            TERMINAL_CONTAINER,
            "Terminal",
            Slot::BottomLeft,
            ToolKind::Container,
        );
        let (pane, tab) = source.open_terminal_in_tool(tasks, session(1)).unwrap();
        let capture = source.capture_tab_move(pane, tab).unwrap();
        assert!(
            source
                .transfer_tab_to(
                    &mut destination,
                    capture,
                    TabMoveDestination::Area(Area::Tool(other_terminal)),
                )
                .is_none()
        );
        source
            .transfer_tab_to(&mut destination, capture, TabMoveDestination::Empty)
            .unwrap();
        assert_eq!(home(&destination, session(1)), "x.tasks");
        assert!(move_to(&mut destination, session(1), Area::Tool(other_terminal)).is_none());
        move_to(&mut destination, session(1), Area::Tool(other_tasks)).unwrap();
    }

    #[test]
    fn terminals_live_only_in_the_center_and_containers() {
        let workbench = &mut Workbench::new_for_document(DocumentId::new(1));
        let fixed = workbench.register_tool("x.tree", "Tree", Slot::LeftTop, ToolKind::Fixed);
        let container = workbench.register_tool(
            "x.terminal",
            "Terminal",
            Slot::BottomLeft,
            ToolKind::Container,
        );
        let (pane, _) = workbench.tool_tab(fixed).unwrap();
        assert_eq!(workbench.open_terminal_tab(pane, session(1)), None);
        assert_eq!(workbench.open_terminal_in_tool(fixed, session(1)), None);
        let (_, tab) = workbench
            .open_terminal_in_tool(container, session(1))
            .unwrap();
        let source = workbench
            .capture_tab_move(
                workbench.tool_tab(fixed).unwrap().0,
                workbench.tool_tab(fixed).unwrap().1,
            )
            .unwrap();
        assert!(
            workbench
                .relocate_tab(source, TabMoveDestination::Area(Area::Tool(container)))
                .is_none()
        );
        let _ = tab;
    }
}
