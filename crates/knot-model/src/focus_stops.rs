//! The keyboard focus stops of a layout and the order Tab moves through them.
//!
//! A stop is a control that takes focus, a tree, or a framed editor. An
//! unframed editor keeps Tab for editing and a web page takes it itself, so
//! neither is a stop. Tab and Shift+Tab move through the stops in layout order
//! and wrap.

/// A member of a layout that focus can reach, in layout order.
#[derive(Clone, Debug, PartialEq)]
pub enum FocusMember {
    /// An editor; only a framed one, drawn as a text field, is a stop.
    Editor {
        framed: bool,
    },
    Tree,
    Web,
    /// A row of controls, with whether each item takes focus.
    Controls(Vec<bool>),
    /// A member of tabs that does not show, which is no stop.
    Hidden,
}

/// Where focus is in a layout: a member and, in a row of controls, its item.
/// Places order by layout order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FocusStop {
    pub member: usize,
    /// The item of a row of controls; 0 for a view.
    pub item: usize,
}

impl FocusStop {
    pub fn member(member: usize) -> Self {
        Self { member, item: 0 }
    }
}

/// The stops of `members` in layout order.
pub fn focus_stops(members: &[FocusMember]) -> Vec<FocusStop> {
    let mut stops = Vec::new();
    for (member, kind) in members.iter().enumerate() {
        match kind {
            FocusMember::Editor { framed: true } | FocusMember::Tree => {
                stops.push(FocusStop::member(member));
            }
            FocusMember::Editor { framed: false } | FocusMember::Web | FocusMember::Hidden => {}
            FocusMember::Controls(items) => stops.extend(
                items
                    .iter()
                    .enumerate()
                    .filter(|(_, focusable)| **focusable)
                    .map(|(item, _)| FocusStop { member, item }),
            ),
        }
    }
    stops
}

/// The stop after `from`, or before it unless `forward`, wrapping; `from`
/// need not be a stop. None when the layout has no stop.
pub fn step_focus(members: &[FocusMember], from: FocusStop, forward: bool) -> Option<FocusStop> {
    let stops = focus_stops(members);
    if forward {
        stops
            .iter()
            .find(|stop| **stop > from)
            .or_else(|| stops.first())
            .copied()
    } else {
        stops
            .iter()
            .rev()
            .find(|stop| **stop < from)
            .or_else(|| stops.last())
            .copied()
    }
}

/// Where focus goes when a layout opens: the member the layout marks focused,
/// else the control it marks, else its first view, else its first stop.
pub fn initial_focus(
    members: &[FocusMember],
    focused_member: Option<usize>,
    focused_control: Option<FocusStop>,
) -> FocusStop {
    focused_member
        .map(FocusStop::member)
        .or(focused_control)
        .or_else(|| {
            members
                .iter()
                .position(|member| !matches!(member, FocusMember::Controls(_)))
                .map(FocusStop::member)
        })
        .or_else(|| focus_stops(members).first().copied())
        .unwrap_or(FocusStop::member(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(member: usize, item: usize) -> FocusStop {
        FocusStop { member, item }
    }

    /// A tree, a header with a disabled button and a dropdown, an unframed
    /// editor, a framed editor, a web view, and checkboxes and a button.
    fn form() -> Vec<FocusMember> {
        vec![
            FocusMember::Tree,
            FocusMember::Controls(vec![false, false, true]),
            FocusMember::Editor { framed: false },
            FocusMember::Editor { framed: true },
            FocusMember::Web,
            FocusMember::Controls(vec![true, true, true]),
        ]
    }

    #[test]
    fn the_stops_are_controls_trees_and_framed_editors_in_layout_order() {
        assert_eq!(
            focus_stops(&form()),
            [
                stop(0, 0),
                stop(1, 2),
                stop(3, 0),
                stop(5, 0),
                stop(5, 1),
                stop(5, 2)
            ]
        );
    }

    #[test]
    fn tab_moves_through_the_stops_and_wraps() {
        let members = form();
        assert_eq!(step_focus(&members, stop(3, 0), true), Some(stop(5, 0)));
        assert_eq!(step_focus(&members, stop(5, 0), true), Some(stop(5, 1)));
        assert_eq!(step_focus(&members, stop(5, 2), true), Some(stop(0, 0)));
        assert_eq!(step_focus(&members, stop(0, 0), false), Some(stop(5, 2)));
        assert_eq!(step_focus(&members, stop(3, 0), false), Some(stop(1, 2)));
    }

    #[test]
    fn tab_from_a_place_that_is_no_stop_goes_to_the_nearest_stop_that_way() {
        let members = form();
        assert_eq!(step_focus(&members, stop(2, 0), true), Some(stop(3, 0)));
        assert_eq!(step_focus(&members, stop(4, 0), false), Some(stop(3, 0)));
        assert_eq!(step_focus(&members, stop(1, 0), true), Some(stop(1, 2)));
    }

    #[test]
    fn a_member_of_tabs_that_does_not_show_is_passed_over() {
        let members = [
            FocusMember::Tree,
            FocusMember::Hidden,
            FocusMember::Controls(vec![true]),
        ];
        assert_eq!(step_focus(&members, stop(0, 0), true), Some(stop(2, 0)));
    }

    #[test]
    fn a_layout_without_stops_has_nowhere_to_go() {
        let members = [FocusMember::Editor { framed: false }, FocusMember::Web];
        assert_eq!(step_focus(&members, stop(0, 0), true), None);
        let only = [FocusMember::Tree];
        assert_eq!(step_focus(&only, stop(0, 0), true), Some(stop(0, 0)));
    }

    #[test]
    fn focus_opens_on_the_marked_member_then_control_then_first_view_then_first_stop() {
        let members = form();
        assert_eq!(
            initial_focus(&members, Some(3), Some(stop(5, 1))),
            stop(3, 0)
        );
        assert_eq!(initial_focus(&members, None, Some(stop(5, 1))), stop(5, 1));
        assert_eq!(initial_focus(&members, None, None), stop(0, 0));
        let controls = [
            FocusMember::Controls(vec![false]),
            FocusMember::Controls(vec![false, true]),
        ];
        assert_eq!(initial_focus(&controls, None, None), stop(1, 1));
    }
}
