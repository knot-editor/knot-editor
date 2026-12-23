//! Native presentation and interaction state for a semantic extension tree.

use crate::app::convert::ThemePaint as _;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app::prepaint::PrepaintExt as _;
use gpui::{prelude::FluentBuilder, *};

use super::keys::Keystroke;
use knot_model::matching::{MatchStyle, Matcher, Query};

use knot_protocol::{
    Command, CommandArgumentValue, ExtensionId, ExtensionLifecycleId, TreeAction,
    TreeChildrenRequest, TreeChildrenResponse, TreeCollapsibleState, TreeGroupStyle, TreeItem,
    TreeItemKind, TreeProviderRegistrationId, ViewId,
};

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod bench;
mod drag;
mod edit;
mod graph;
mod rows;
mod style;
use crate::app::zoom;
use drag::DragState;
pub(crate) use drag::TreeDrag;
use edit::TreeEdit;
pub(crate) use edit::{EditSession, EditTarget};
use rows::{Rows, VisibleRow};
pub(crate) use style::TreeDensity;

use super::TREE_KEY_CONTEXT;
use super::design_system;
use super::icons::{AppIcon, Spinner, icon_definition, ref_definition};
use super::resource_decorations::{ApplicationResourceDecorations, Badge, ResolvedDecoration};
use super::theme::{color, theme};
use super::tooltip::tooltip;
use super::view_layout::toolbar_button_face;
use knot_model::icons::IconDefinition;

/// `item`'s label in the style of its pieces, with typeahead `matches`
/// drawn over them.
fn styled_label(
    item: &TreeItem,
    matches: &[std::ops::Range<usize>],
    selected: bool,
    theme: &knot_model::theme::Theme,
) -> StyledText {
    StyledText::new(item.label.clone())
        .with_highlights(label_highlights(item, matches, selected, theme))
}

/// The styles of `item`'s label pieces, with typeahead `matches` on top. A
/// selected row keeps its pieces' font but not their color, which might not
/// read on the selection.
pub(super) fn label_highlights(
    item: &TreeItem,
    matches: &[std::ops::Range<usize>],
    selected: bool,
    theme: &knot_model::theme::Theme,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let pieces = item.label_styles.iter().map(|piece| {
        let mut style = theme.paint_text_style(&piece.style);
        if selected {
            style.color = None;
        }
        (piece.range.clone(), style)
    });
    let matched = HighlightStyle {
        color: Some(theme.paint_color(color::LIST_MATCH_FOREGROUND)),
        font_weight: Some(design_system::weight::STRONG),
        ..HighlightStyle::default()
    };
    let matches = matches.iter().map(|range| (range.clone(), matched));
    combine_highlights(pieces, matches).collect()
}

/// The context menu's actions in display order, split into groups: groups
/// alphabetical with ungrouped actions last, then by `order`.
fn menu_groups(mut actions: Vec<TreeAction>) -> Vec<Vec<TreeAction>> {
    actions.sort_by(|a, b| {
        (a.group.is_none(), &a.group)
            .cmp(&(b.group.is_none(), &b.group))
            .then(a.order.total_cmp(&b.order))
    });
    let mut groups: Vec<Vec<TreeAction>> = Vec::new();
    for action in actions {
        match groups.last_mut() {
            Some(last) if last[0].group == action.group => last.push(action),
            _ => groups.push(vec![action]),
        }
    }
    groups
}

/// A row's `item.pills`: each a text tinted with a theme color, as a picker
/// paints its badge. They shrink along with the label.
fn pills_element(
    item: &TreeItem,
    index: usize,
    leading: bool,
    theme: &knot_model::theme::Theme,
) -> Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(zoom::rems(design_system::space::XS))
        .when(leading, |pills| {
            pills.mr(zoom::rems(design_system::pill::LEADING_GAP))
        })
        .when(!leading, |pills| {
            pills.mx(zoom::rems(design_system::pill::MARGIN))
        })
        .children(
            item.pills
                .iter()
                .enumerate()
                .map(|(position, pill)| pill_element(pill, index, position, theme)),
        )
}

fn pill_element(
    pill: &knot_protocol::PickerBadge,
    index: usize,
    position: usize,
    theme: &knot_model::theme::Theme,
) -> Div {
    let tint = theme.paint_color(&pill.color);
    div()
        .debug_selector(move || format!("extension-tree-pill-{index}-{position}"))
        .flex()
        .items_center()
        .justify_center()
        .h(crate::app::zoom::rems(design_system::pill::HEIGHT))
        .min_w(crate::app::zoom::rems(design_system::pill::WIDTH))
        .max_w(crate::app::zoom::rems(design_system::pill::MAX_WIDTH))
        .px(zoom::rems(design_system::pill::PADDING_X))
        .rounded_full()
        .text_size(crate::app::zoom::rems(design_system::pill::TEXT_SIZE))
        .font_weight(design_system::pill::WEIGHT)
        .bg(tint.opacity(design_system::opacity::TINT))
        .text_color(tint)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(pill.text.clone())),
        )
}

/// A row's `cells` in the tree's `columns`. Their width depends on the row's
/// alone, never on its other content, so they line up from row to row.
fn cells_element(
    cells: &[String],
    columns: &[f32],
    index: usize,
    theme: &knot_model::theme::Theme,
) -> Div {
    let mut element = div()
        .flex()
        .items_center()
        .min_w_0()
        .overflow_hidden()
        .flex_basis(zoom::rems(columns.iter().sum()))
        .text_size(zoom::rems(design_system::list::DESCRIPTION_TEXT_SIZE))
        .text_color(theme.paint_color(color::TEXT_MUTED))
        .children(columns.iter().enumerate().map(|(column, width)| {
            div()
                .debug_selector(move || format!("extension-tree-cell-{index}-{column}"))
                .flex_initial()
                .flex_basis(zoom::rems(*width))
                .min_w_0()
                .overflow_hidden()
                .children(cells.get(column).map(|cell| {
                    // The gap is inside, so a cell can shrink to nothing.
                    div()
                        .pl(zoom::rems(design_system::list::CELL_GAP))
                        .truncate()
                        .child(cell.clone())
                }))
        }));
    // The cells give up their width before the rest of the row does.
    element.style().flex_grow = Some(0.);
    element.style().flex_shrink = Some(1000.);
    element
}

/// An action's face: its icon when it has one, else its label.
fn action_content(action: &TreeAction, cx: &App) -> AnyElement {
    match action.icon.as_ref() {
        Some(icon) => AppIcon::new(ref_definition(icon, false, cx)).into_any_element(),
        None => action.label.clone().into_any_element(),
    }
}

/// An icon-only action names itself in a tooltip.
fn action_tooltip(
    action: &TreeAction,
) -> Option<impl Fn(&mut Window, &mut App) -> AnyView + use<>> {
    action.icon.as_ref()?;
    Some(tooltip(action.label.clone()))
}

pub(crate) static NEXT_VIEW_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_TREE_GENERATION: AtomicU64 = AtomicU64::new(1);
/// How many rows before the last loaded one the tree asks for more.
const PAGE_AHEAD: usize = 50;
/// How far the text of a status row is from its indent, past an icon's place.
const STATUS_INSET: f32 = 14.;
/// The most rows between the top of the screen and one still near it.
const NEAR_ROWS: usize = 200;

/// How a row was activated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TreeGesture {
    Click,
    DoubleClick,
    MiddleClick,
    RightClick,
    Enter,
}

impl TreeGesture {
    fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::DoubleClick => "doubleClick",
            Self::MiddleClick => "middleClick",
            Self::RightClick => "rightClick",
            Self::Enter => "enter",
        }
    }

    /// Whether the gesture expands or collapses an expandable row.
    fn toggles(self) -> bool {
        matches!(self, Self::Click | Self::Enter)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TreeProviderIdentity {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub registration: TreeProviderRegistrationId,
}

#[derive(Clone)]
pub(crate) enum TreeViewEvent {
    RequestChildren {
        provider: TreeProviderIdentity,
        request: TreeChildrenRequest,
    },
    InvokeCommand {
        provider: TreeProviderIdentity,
        command: String,
        arguments: CommandArgumentValue,
        /// The window showing the tree.
        window: String,
        /// The tree, which must still have focus there.
        view: ViewId,
        /// The resource of the row the command was invoked on.
        resource: Option<knot_protocol::TreeResource>,
        /// Told the command's completion once it started.
        started: Option<crate::app::running::Started>,
    },
    /// Another row is selected, or none, by the user or by `reveal`.
    SelectionChanged {
        provider: TreeProviderIdentity,
        /// The window showing the tree.
        window: String,
        view: ViewId,
        key: Option<String>,
        /// The ID of the selected row.
        selected: Option<String>,
    },
    /// The row context menu opened and took focus.
    ContextMenuOpened,
    /// The row context menu closed.
    ContextMenuClosed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TreeViewRegistrationError {
    WrongView,
    ProviderInUse,
    ProviderNotFound,
}

/// The loaded children of one parent.
#[derive(Clone, Debug, Default)]
struct ChildrenState {
    items: Vec<Rc<TreeItem>>,
    generation: u64,
    loading: bool,
    /// Whether the last request, still running or failed, was for the rows
    /// after the loaded ones rather than for all of them.
    paging: bool,
    /// Whether the provider has rows after the loaded ones.
    more: bool,
    error: Option<String>,
}

/// Keyboard action mode: the row whose actions are being navigated, or frame
/// actions when no row qualifies.
#[derive(Clone, Debug, Eq, PartialEq)]
struct ActionFocus {
    row: Option<String>,
    index: usize,
}

/// Typeahead over the loaded rows: the typed query, the rows it matches in
/// display order with the label ranges to highlight, and the current match.
struct SpeedSearch {
    query: String,
    matches: Vec<String>,
    ranges: HashMap<String, Vec<Range<usize>>>,
    current: usize,
}

/// The character a key types into a search, if it types one.
fn typed_character(keystroke: &Keystroke) -> Option<char> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let text = match (&keystroke.key_char, keystroke.key.as_str()) {
        (Some(text), _) => text.clone(),
        (None, "space") => " ".to_owned(),
        (None, key) if key.chars().count() == 1 && modifiers.shift => key.to_uppercase(),
        (None, key) if key.chars().count() == 1 => key.to_owned(),
        _ => return None,
    };
    let mut chars = text.chars();
    let character = chars.next()?;
    (chars.next().is_none() && !character.is_control()).then_some(character)
}

/// A row's ID and its bounds when last painted.
type RowBounds = Option<(String, Bounds<Pixels>)>;

/// Foreground-owned cache and presentation state for one native tree surface.
pub(crate) struct TreeView {
    view_id: String,
    window: String,
    instance_id: ViewId,
    /// The key of the layout member that shows the tree, if it has one.
    member: Option<String>,
    provider: Option<TreeProviderIdentity>,
    frame_actions: Vec<TreeAction>,
    children: HashMap<Option<String>, ChildrenState>,
    expanded: HashSet<String>,
    /// The selected row, kept while a refresh leaves it out so that it is
    /// selected again when it comes back; written by `select`.
    selected: Option<String>,
    /// The selection last emitted: none while its row is missing.
    emitted_selection: Option<String>,
    /// The ID path of a reveal waiting for rows to load.
    pending_reveal: Option<Vec<String>>,
    search: Option<SpeedSearch>,
    edit: Option<TreeEdit>,
    action_focus: Option<ActionFocus>,
    /// The row under the pointer, whose hover-only actions show.
    hovered: Option<String>,
    /// The command each row is running, by row ID and command name; the
    /// row's other actions wait for it.
    running: HashMap<String, String>,
    context_menu: Option<crate::app::popup_menu::PopupMenu>,
    /// The selected row and its bounds when last painted.
    selected_bounds: Rc<RefCell<RowBounds>>,
    focus: FocusHandle,
    /// The rows as flattened last; none once something they show changed.
    rows: RefCell<Option<Rc<Rows>>>,
    /// Row heights and scroll position; kept in step with the visible rows
    /// while rendering.
    list: ListState,
    /// The rows `list` is in step with.
    listed: Rc<Rows>,
    /// The size of a rem when `list` measured its rows.
    measured_rem: Pixels,
    /// A row to bring into view once the list knows the rows it indexes.
    pending_scroll: Option<usize>,
    drag: DragState,
    density: TreeDensity,
    /// The widths of the columns for the rows' cells, at 100% zoom.
    columns: Rc<[f32]>,
    /// Whether row menus end with the `resource` menu items.
    resource_menu: bool,
}

impl TreeView {
    pub(crate) fn kind(&self) -> &str {
        &self.view_id
    }

    pub(crate) fn new(
        view_id: impl Into<String>,
        window: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            view_id: view_id.into(),
            window: window.into(),
            instance_id: ViewId::new(NEXT_VIEW_ID.fetch_add(1, Ordering::Relaxed)),
            member: None,
            provider: None,
            frame_actions: Vec::new(),
            children: HashMap::new(),
            expanded: HashSet::new(),
            selected: None,
            emitted_selection: None,
            pending_reveal: None,
            search: None,
            edit: None,
            action_focus: None,
            hovered: None,
            running: HashMap::new(),
            context_menu: None,
            selected_bounds: Rc::default(),
            focus: cx.focus_handle(),
            rows: RefCell::default(),
            list: ListState::new(0, ListAlignment::Top, px(240.)),
            listed: Rc::default(),
            measured_rem: px(zoom::BASE_REM),
            pending_scroll: None,
            drag: DragState::default(),
            density: TreeDensity::default(),
            columns: Rc::default(),
            resource_menu: true,
        }
    }

    /// The tree as shown by the layout member keyed `member`.
    pub(crate) fn in_member(mut self, member: Option<String>) -> Self {
        self.member = member;
        self
    }

    /// The key of the layout member that shows the tree, if it has one.
    pub(crate) fn member(&self) -> Option<&str> {
        self.member.as_deref()
    }

    /// Set whether row menus end with the `resource` menu items.
    pub(crate) fn set_resource_menu(&mut self, resource_menu: bool) {
        self.resource_menu = resource_menu;
    }

    /// Set how much room the tree's rows take.
    pub(crate) fn set_density(&mut self, density: TreeDensity, cx: &mut Context<Self>) {
        if self.density != density {
            self.density = density;
            self.list.remeasure();
            cx.notify();
        }
    }

    /// Set the widths of the columns for the rows' cells, at 100% zoom.
    pub(crate) fn set_columns(&mut self, columns: Vec<f32>, cx: &mut Context<Self>) {
        if *self.columns != *columns {
            self.columns = columns.into();
            cx.notify();
        }
    }

    pub(crate) fn instance_id(&self) -> ViewId {
        self.instance_id
    }

    /// The selected row and its bounds when it was last painted.
    pub(crate) fn selected_row_bounds(&self) -> Option<(String, Bounds<Pixels>)> {
        let selected = self.selected.as_ref()?;
        self.selected_bounds
            .borrow()
            .clone()
            .filter(|(row, _)| row == selected)
    }

    pub(crate) fn selected_item_id(&self) -> Option<String> {
        self.selected.clone()
    }

    /// The `resource` of the selected row, if it has one.
    pub(crate) fn selected_resource(&self) -> Option<knot_protocol::TreeResource> {
        self.item(self.selected.as_deref()?)?.resource.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn selected_label(&self) -> Option<String> {
        let selected = self.selected.as_deref()?;
        self.children
            .values()
            .flat_map(|children| &children.items)
            .find(|item| item.id == selected)
            .map(|item| item.label.clone())
    }

    #[cfg(test)]
    pub(crate) fn select_item(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self
            .children
            .values()
            .flat_map(|children| &children.items)
            .any(|item| item.id == id)
        {
            return false;
        }
        self.select(Some(id.to_owned()), cx);
        cx.notify();
        true
    }

    /// Select row `id`, which is loaded, or none.
    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id;
        self.emit_selection(self.selected.clone(), cx);
    }

    /// Tell the provider that `selected` is the selected row, unless it was
    /// told already.
    fn emit_selection(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        if self.emitted_selection == selected {
            return;
        }
        self.emitted_selection = selected.clone();
        if let Some(provider) = self.provider {
            cx.emit(TreeViewEvent::SelectionChanged {
                provider,
                window: self.window.clone(),
                view: self.instance_id,
                key: self.member.clone(),
                selected,
            });
        }
    }

    /// Whether row `id` is loaded and so are all its ancestors, expanded or
    /// not.
    fn is_loaded(&self, id: &str) -> bool {
        let mut parents = vec![None];
        while let Some(parent) = parents.pop() {
            let Some(state) = self.children.get(&parent) else {
                continue;
            };
            for item in &state.items {
                if item.id == id {
                    return true;
                }
                if item.kind == TreeItemKind::Group
                    || item.collapsible_state != TreeCollapsibleState::None
                {
                    parents.push(Some(item.id.clone()));
                }
            }
        }
        false
    }

    pub(crate) fn handle_command(
        &self,
        command: &Command,
        cx: &mut Context<Self>,
    ) -> super::commands::dispatch::CommandClaim {
        use super::commands::dispatch::{ApplicationProductCommands, COPY_COMMAND, CommandClaim};

        if command.name.as_ref() == COPY_COMMAND && self.selected.is_none() {
            return CommandClaim::Declined;
        }
        let catalog = cx
            .global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog();
        let Some(handler) = catalog
            .borrow()
            .resolve_view(self.instance_id, command.name.as_ref())
        else {
            return CommandClaim::Declined;
        };
        CommandClaim::Extension {
            handler,
            view: Some(self.instance_id),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn activate_row_for_test(&mut self, id: &str, cx: &mut Context<Self>) {
        self.activate(id, TreeGesture::Click, cx);
    }

    /// Activate row `id` with the gesture named as the API names it.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn activate_row_as_for_test(
        &mut self,
        id: &str,
        gesture: &str,
        cx: &mut Context<Self>,
    ) {
        let gesture = [
            TreeGesture::Click,
            TreeGesture::DoubleClick,
            TreeGesture::MiddleClick,
            TreeGesture::RightClick,
            TreeGesture::Enter,
        ]
        .into_iter()
        .find(|candidate| candidate.name() == gesture)
        .expect("a known gesture");
        self.activate(id, gesture, cx);
    }

    /// The ID of the first visible row labelled `label`.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn row_id_for_test(&self, label: &str) -> Option<String> {
        self.visible_rows()
            .items()
            .find(|(_, item)| item.label == label)
            .map(|(_, item)| item.id.clone())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn muted_for_test(&self, id: &str) -> bool {
        self.item(id).is_some_and(|item| item.muted)
    }

    /// The ID of the selected row.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn selected_id_for_test(&self) -> Option<String> {
        self.selected.clone()
    }

    #[cfg(test)]
    pub(crate) fn owns_provider(
        &self,
        registration: TreeProviderRegistrationId,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> bool {
        self.provider.is_some_and(|provider| {
            provider.registration == registration
                && provider.extension == extension
                && provider.lifecycle == lifecycle
        })
    }

    pub(crate) fn register_provider(
        &mut self,
        view_id: &str,
        provider: TreeProviderIdentity,
        frame_actions: Vec<TreeAction>,
        cx: &mut Context<Self>,
    ) -> Result<(), TreeViewRegistrationError> {
        if view_id != self.view_id {
            return Err(TreeViewRegistrationError::WrongView);
        }
        if self.provider.is_some() {
            return Err(TreeViewRegistrationError::ProviderInUse);
        }
        self.provider = Some(provider);
        self.frame_actions = frame_actions;
        self.invalidate(provider.registration, None, cx)?;
        Ok(())
    }

    /// Replace the toolbar actions; the window's header repaints.
    pub(crate) fn set_frame_actions(&mut self, actions: Vec<TreeAction>, cx: &mut Context<Self>) {
        self.frame_actions = actions;
        if self
            .action_focus
            .as_ref()
            .is_some_and(|focus| focus.row.is_none() && focus.index >= self.frame_actions.len())
        {
            self.action_focus = None;
        }
        cx.notify();
    }

    pub(crate) fn invalidate(
        &mut self,
        registration: TreeProviderRegistrationId,
        parent_id: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), TreeViewRegistrationError> {
        let provider = self
            .provider
            .filter(|provider| provider.registration == registration)
            .ok_or(TreeViewRegistrationError::ProviderNotFound)?;
        if parent_id.is_none() {
            // Keep stale rows visible while the refresh is in flight so
            // selection and keyboard navigation stay usable. Group children
            // still refetch when the new root response arrives.
            self.action_focus = None;
        }
        self.request_children(provider, parent_id, false, cx);
        Ok(())
    }

    /// Ask the provider for the children of `parent_id`: for the rows after
    /// the loaded ones when `paging`, otherwise for all of them, at least as
    /// many as are loaded. The answer to an earlier request is dropped.
    fn request_children(
        &mut self,
        provider: TreeProviderIdentity,
        parent_id: Option<String>,
        paging: bool,
        cx: &mut Context<Self>,
    ) {
        let generation = NEXT_TREE_GENERATION.fetch_add(1, Ordering::Relaxed);
        let state = self.children.entry(parent_id.clone()).or_default();
        state.generation = generation;
        state.loading = true;
        state.paging = paging;
        state.error = None;
        let (after, count) = if paging {
            (state.items.last().map(|item| item.id.clone()), 0)
        } else {
            (None, state.items.len())
        };
        cx.emit(TreeViewEvent::RequestChildren {
            provider,
            request: TreeChildrenRequest {
                registration: provider.registration,
                window: self.window.clone(),
                view: self.instance_id,
                key: self.member.clone(),
                parent_id,
                after,
                count,
                generation,
            },
        });
        self.rows_changed();
        cx.notify();
    }

    /// Ask for the rows after the loaded children of `parent_id`, unless a
    /// request is running, the last one failed, or there are none.
    fn load_more(&mut self, parent_id: &Option<String>, cx: &mut Context<Self>) {
        if let Some(provider) = self.provider
            && let Some(state) = self.children.get(parent_id)
            && state.more
            && !state.loading
            && state.error.is_none()
        {
            self.request_children(provider, parent_id.clone(), true, cx);
        }
    }

    /// Repeat the failed request for children of `parent_id`.
    fn retry(&mut self, parent_id: &Option<String>, cx: &mut Context<Self>) {
        if let Some(provider) = self.provider
            && let Some(state) = self.children.get(parent_id)
            && state.error.is_some()
        {
            self.request_children(provider, parent_id.clone(), state.paging, cx);
        }
    }

    pub(crate) fn unregister_provider(
        &mut self,
        registration: TreeProviderRegistrationId,
        cx: &mut Context<Self>,
    ) -> Result<(), TreeViewRegistrationError> {
        if self
            .provider
            .is_none_or(|provider| provider.registration != registration)
        {
            return Err(TreeViewRegistrationError::ProviderNotFound);
        }
        self.clear_provider(cx);
        Ok(())
    }

    /// Reload root children for a still-registered provider.
    pub(crate) fn refresh_root(&mut self, cx: &mut Context<Self>) {
        if let Some(provider) = self.provider {
            let _ = self.invalidate(provider.registration, None, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_loading(&self) -> bool {
        self.children.values().any(|state| state.loading)
    }

    #[cfg(test)]
    pub(crate) fn root_generation(&self) -> u64 {
        self.children[&None].generation
    }

    #[cfg(test)]
    pub(crate) fn lifecycle_state(&self) -> (bool, usize, bool, usize) {
        (
            self.provider.is_some(),
            self.children.len(),
            self.is_loading(),
            self.children
                .values()
                .filter(|state| state.error.is_some())
                .count(),
        )
    }

    #[cfg(test)]
    pub(crate) fn root_labels(&self) -> Vec<String> {
        self.children
            .get(&None)
            .map(|state| state.items.iter().map(|item| item.label.clone()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        cx: &mut Context<Self>,
    ) {
        if self.provider.is_some_and(|provider| {
            provider.extension == extension && provider.lifecycle == lifecycle
        }) {
            self.clear_provider(cx);
        }
    }

    fn clear_provider(&mut self, cx: &mut Context<Self>) {
        self.provider = None;
        self.frame_actions.clear();
        self.drag = DragState::default();
        self.children.clear();
        self.expanded.clear();
        self.selected = None;
        self.emitted_selection = None;
        self.pending_reveal = None;
        self.search = None;
        self.edit = None;
        self.action_focus = None;
        self.rows_changed();
        cx.notify();
    }

    /// Match the query against the visible rows and move to the best match,
    /// or keep the current one when `keep_current` and it still matches.
    fn refresh_search(&mut self, keep_current: bool) {
        let Some(search) = self.search.take() else {
            return;
        };
        let rows = self.visible_rows();
        let labels = rows
            .items()
            .filter(|(_, item)| item.selectable)
            .map(|(_, item)| (&item.id, &item.label))
            .collect::<Vec<_>>();
        let styles = [MatchStyle::Substring, MatchStyle::Flex];
        // Speed search ignores case, so the query is never smart-cased.
        let query = Query::new(&search.query.to_lowercase(), &styles);
        let ranked = Matcher::new().rank(
            &query,
            &labels
                .iter()
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
        );
        let best = ranked.first().map(|(index, _)| labels[*index].0.clone());
        let mut found = ranked.iter().map(|(index, _)| *index).collect::<Vec<_>>();
        found.sort_unstable();
        let matches = found
            .iter()
            .map(|index| labels[*index].0.clone())
            .collect::<Vec<_>>();
        let ranges = ranked
            .into_iter()
            .map(|(index, found)| (labels[index].0.clone(), found.ranges))
            .collect();
        let previous = keep_current
            .then(|| search.matches.get(search.current))
            .flatten()
            .filter(|id| matches.contains(id))
            .cloned();
        let current = previous
            .or(best)
            .and_then(|id| matches.iter().position(|candidate| *candidate == id))
            .unwrap_or(0);
        self.search = Some(SpeedSearch {
            query: search.query,
            matches,
            ranges,
            current,
        });
    }

    /// Select the current search match and scroll it into view.
    fn select_search_match(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .search
            .as_ref()
            .and_then(|search| search.matches.get(search.current).cloned())
        else {
            return;
        };
        let position = self.visible_rows().position(&id);
        self.select(Some(id), cx);
        if let Some(flat) = position {
            self.scroll_to_row(flat);
        }
    }

    /// Handle a key while the search is active or starting; false when the
    /// key belongs to ordinary navigation.
    fn search_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let key = keystroke.key.to_lowercase();
        if self.search.is_some() {
            match key.as_str() {
                "escape" => {
                    self.search = None;
                }
                "backspace" => {
                    let search = self.search.as_mut().expect("search is active");
                    search.query.pop();
                    if search.query.is_empty() {
                        self.search = None;
                    } else {
                        self.refresh_search(false);
                        self.select_search_match(cx);
                    }
                }
                "up" | "down" => {
                    let search = self.search.as_mut().expect("search is active");
                    let count = search.matches.len();
                    if count > 0 {
                        search.current = if key == "down" {
                            (search.current + 1) % count
                        } else {
                            (search.current + count - 1) % count
                        };
                        self.select_search_match(cx);
                    }
                }
                // Enter and the other navigation keys act on the selected row
                // and end the search.
                "enter" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "tab" => {
                    self.search = None;
                    return false;
                }
                _ => {
                    let Some(character) = typed_character(keystroke) else {
                        return false;
                    };
                    self.search
                        .as_mut()
                        .expect("search is active")
                        .query
                        .push(character);
                    self.refresh_search(false);
                    self.select_search_match(cx);
                }
            }
            cx.notify();
            return true;
        }
        match typed_character(keystroke) {
            Some(character) if !character.is_whitespace() => {
                self.search = Some(SpeedSearch {
                    query: character.to_string(),
                    matches: Vec::new(),
                    ranges: HashMap::new(),
                    current: 0,
                });
                self.refresh_search(false);
                self.select_search_match(cx);
                cx.notify();
                true
            }
            _ => false,
        }
    }

    /// Expand each ancestor named by `path`, wait for its children, then
    /// select and scroll to the last ID. A path that names a missing row
    /// stops where it breaks.
    pub(crate) fn reveal(&mut self, path: Vec<String>, cx: &mut Context<Self>) {
        self.pending_reveal = (!path.is_empty()).then_some(path);
        self.advance_reveal(cx);
    }

    /// Continue the pending reveal as far as the loaded rows allow.
    fn advance_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.pending_reveal.clone() else {
            return;
        };
        let Some(provider) = self.provider else {
            self.pending_reveal = None;
            return;
        };
        let mut parent: Option<String> = None;
        for (index, id) in path.iter().enumerate() {
            let Some(state) = self.children.get(&parent) else {
                // An ancestor that was never loaded: load it and resume when
                // its children arrive.
                if parent.is_some() {
                    let _ = self.invalidate(provider.registration, parent, cx);
                } else {
                    self.pending_reveal = None;
                }
                return;
            };
            // Loading or failing to load more leaves the loaded rows good.
            let found = state.items.iter().any(|item| &item.id == id);
            if state.loading && !(state.paging && found) {
                return;
            }
            if !found || (state.error.is_some() && !state.paging) {
                self.pending_reveal = None;
                return;
            }
            if index + 1 == path.len() {
                self.pending_reveal = None;
                self.select(Some(id.clone()), cx);
                self.action_focus = None;
                // The revealed row may be new, so the list scrolls once it
                // knows the rows.
                self.pending_scroll = self.visible_rows().position(id);
                cx.notify();
                return;
            }
            self.expanded.insert(id.clone());
            self.rows_changed();
            parent = Some(id.clone());
        }
    }

    pub(crate) fn apply_response(
        &mut self,
        response: TreeChildrenResponse,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(provider) = self.provider else {
            return false;
        };
        if provider.registration != response.registration
            || response.window != self.window
            || response.view != self.instance_id
        {
            return false;
        }
        let Some(state) = self.children.get(&response.parent_id) else {
            return false;
        };
        if state.generation != response.generation {
            return false;
        }
        let loaded = response.result.map(|page| {
            // A page's rows follow the loaded ones, which it may repeat when
            // the provider's rows moved meanwhile.
            let known = if state.paging {
                state.items.iter().map(|item| item.id.as_str()).collect()
            } else {
                HashSet::new()
            };
            let items = page
                .items
                .into_iter()
                .filter(|item| !known.contains(item.id.as_str()))
                .map(Rc::new)
                .collect::<Vec<_>>();
            (items, page.more)
        });
        // Groups always reload so a refreshed tree reflects their current
        // children; expanded items load once.
        let children_to_load = loaded
            .iter()
            .flat_map(|(items, _)| items)
            .filter(|item| {
                item.kind == TreeItemKind::Group
                    || (item.collapsible_state == TreeCollapsibleState::Expanded
                        && !self.children.contains_key(&Some(item.id.clone())))
            })
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let state = self
            .children
            .get_mut(&response.parent_id)
            .expect("the parent was just found");
        state.loading = false;
        match loaded {
            Ok((items, more)) => {
                for item in &items {
                    if item.collapsible_state != TreeCollapsibleState::Expanded {
                        continue;
                    }
                    // A section title opens only when it first appears, so a
                    // refresh keeps the user's choice.
                    if item.kind != TreeItemKind::Group
                        || !state.items.iter().any(|old| old.id == item.id)
                    {
                        self.expanded.insert(item.id.clone());
                    }
                }
                // An answer without a new row leaves nothing to ask after.
                state.more = more && !items.is_empty();
                if state.paging {
                    state.items.extend(items);
                } else {
                    state.items = items;
                }
            }
            Err(error) => state.error = Some(error.message),
        }
        self.rows_changed();
        for id in children_to_load {
            let _ = self.invalidate(provider.registration, Some(id), cx);
        }
        self.advance_reveal(cx);
        let present = self.selected.clone().filter(|id| self.is_loaded(id));
        self.emit_selection(present, cx);
        self.refresh_search(true);
        self.drop_orphaned_edit(cx);
        cx.notify();
        true
    }

    fn item(&self, id: &str) -> Option<&TreeItem> {
        self.children
            .values()
            .flat_map(|state| &state.items)
            .find(|item| item.id == id)
            .map(|item| &**item)
    }

    /// Expand row `id`, loading its children when they are not yet.
    fn expand(&mut self, id: &str, cx: &mut Context<Self>) {
        self.expanded.insert(id.to_owned());
        self.rows_changed();
        if !self.children.contains_key(&Some(id.to_owned()))
            && let Some(provider) = self.provider
        {
            let _ = self.invalidate(provider.registration, Some(id.to_owned()), cx);
        }
        cx.notify();
    }

    fn activate(&mut self, id: &str, gesture: TreeGesture, cx: &mut Context<Self>) {
        let Some(item) = self.item(id).cloned() else {
            return;
        };
        if item.selectable {
            self.select(Some(id.to_owned()), cx);
        }
        // A group header organizes rows and exposes actions; it only
        // toggles when it is collapsible.
        if item.kind == TreeItemKind::Group && item.collapsible_state == TreeCollapsibleState::None
        {
            cx.notify();
            return;
        }
        match item.collapsible_state {
            TreeCollapsibleState::None => {
                if let (Some(provider), Some(command)) = (self.provider, item.command) {
                    let arguments = CommandArgumentValue::Object(
                        [
                            (
                                "gesture".to_owned(),
                                CommandArgumentValue::String(gesture.name().to_owned()),
                            ),
                            ("arguments".to_owned(), item.arguments),
                        ]
                        .into(),
                    );
                    cx.emit(TreeViewEvent::InvokeCommand {
                        provider,
                        command,
                        arguments,
                        window: self.window.clone(),
                        view: self.instance_id,
                        resource: item.resource,
                        started: None,
                    });
                }
            }
            _ if !gesture.toggles() => {}
            _ if self.expanded.remove(id) => self.rows_changed(),
            _ => {
                self.expand(id, cx);
            }
        }
        self.refresh_search(true);
        cx.notify();
    }

    /// The rows the tree shows, before scrolling.
    #[cfg(test)]
    pub(crate) fn row_count(&self) -> usize {
        self.visible_rows().len()
    }

    /// The height of the first `limit` rows at 100% zoom; a row with detail
    /// text counts as its least height.
    pub(crate) fn natural_height(&self, limit: usize) -> f32 {
        self.visible_rows()
            .iter()
            .take(limit)
            .enumerate()
            .map(|(index, row)| match row {
                VisibleRow::Item { item, .. } if item.detail.is_some() => {
                    design_system::list::TWO_LINE_ROW_HEIGHT
                }
                VisibleRow::Item { item, .. } => {
                    let group = item.kind == TreeItemKind::Group;
                    style::row_height(
                        &style::row(
                            self.density,
                            group.then_some(item.group_style),
                            false,
                            false,
                            true,
                        ),
                        index,
                    ) + style::header_space_above(item.header, group, index)
                }
                VisibleRow::Draft { .. }
                | VisibleRow::EditMessage { .. }
                | VisibleRow::End { .. } => design_system::list::ROW_HEIGHT,
            })
            .sum::<f32>()
            + design_system::list::ROW_INSET
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn visible_labels(&self) -> Vec<String> {
        self.visible_rows()
            .items()
            .map(|(_, item)| item.label.clone())
            .collect()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn context_menu_rows_for_test(&self, cx: &App) -> Vec<String> {
        self.context_menu
            .as_ref()
            .map(|menu| menu.rows_for_test(cx))
            .unwrap_or_default()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn context_menu_for_test(&self) -> Option<&crate::app::popup_menu::PopupMenu> {
        self.context_menu.as_ref()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn actions_for_row_for_test(&self, id: &str) -> Vec<TreeAction> {
        self.actions_for_row(id)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn frame_actions_for_test(&self) -> Vec<TreeAction> {
        self.frame_actions.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn status_for_test(&self, id: &str) -> Option<(Option<String>, Option<String>)> {
        self.item(id)
            .map(|item| (item.status_text.clone(), item.badge.clone()))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn loading_for_test(&self, id: &str) -> bool {
        self.item(id).is_some_and(|item| item.loading)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn decoration_for_test(&self, id: &str, cx: &App) -> Option<ResolvedDecoration> {
        row_decoration(self.item(id)?, cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn description_for_test(&self, id: &str) -> Option<String> {
        self.item(id).and_then(|item| item.description.clone())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn detail_for_test(&self, id: &str) -> Option<String> {
        self.item(id).and_then(|item| item.detail.clone())
    }

    /// The command row `row` is running.
    #[cfg(test)]
    pub(crate) fn running_for_test(&self, row: &str) -> Option<String> {
        self.running.get(row).cloned()
    }

    #[cfg(test)]
    pub(crate) fn action_focus_for_test(&self) -> Option<(Option<String>, usize)> {
        self.action_focus
            .as_ref()
            .map(|focus| (focus.row.clone(), focus.index))
    }

    /// Every action of a row, for its context menu.
    fn actions_for_row(&self, id: &str) -> Vec<TreeAction> {
        self.item(id)
            .map(|item| item.actions.clone())
            .unwrap_or_default()
    }

    /// The actions a row shows as buttons.
    fn inline_actions_for_row(&self, id: &str) -> Vec<TreeAction> {
        let mut actions = self.actions_for_row(id);
        actions.retain(|action| !action.menu_only);
        actions
    }

    /// The frame actions the toolbar shows as buttons.
    fn frame_bar_actions(&self) -> Vec<TreeAction> {
        let mut actions = self.frame_actions.clone();
        actions.retain(|action| !action.menu_only);
        actions
    }

    /// The frame actions the options menu of the pane showing this tree
    /// lists.
    pub(crate) fn frame_menu_actions(&self) -> Vec<TreeAction> {
        let mut actions = self.frame_actions.clone();
        actions.retain(|action| action.menu_only);
        actions
    }

    fn focused_actions(&self) -> Vec<TreeAction> {
        let Some(focus) = &self.action_focus else {
            return Vec::new();
        };
        match &focus.row {
            Some(row) => self.inline_actions_for_row(row),
            None => self.frame_bar_actions(),
        }
    }

    /// Enter keyboard action mode for the current row, falling back to the
    /// frame's toolbar when that row exposes no actions.
    fn enter_action_focus(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.selected.clone()
            && !self.running.contains_key(&selected)
            && !self.inline_actions_for_row(&selected).is_empty()
        {
            self.action_focus = Some(ActionFocus {
                row: Some(selected),
                index: 0,
            });
            cx.notify();
            return;
        }
        if !self.frame_bar_actions().is_empty() {
            self.action_focus = Some(ActionFocus {
                row: None,
                index: 0,
            });
            cx.notify();
        }
    }

    /// The frame's action buttons for the header of the pane showing this
    /// tree; none when the tree has no frame actions outside the options
    /// menu. Keyboard focus stays in the tree, which highlights the button
    /// action mode has reached.
    pub(crate) fn frame_actions_bar(
        entity: &Entity<Self>,
        owner: WeakEntity<crate::app::product::KnotWindow>,
        unavailable: &std::collections::BTreeSet<String>,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        let tree = entity.read(cx);
        let actions = tree.frame_bar_actions();
        if actions.is_empty() {
            return None;
        }
        let focused_index = tree
            .action_focus
            .as_ref()
            .filter(|focus| focus.row.is_none())
            .map(|focus| focus.index);
        let mut bar = div()
            .id("extension-tree-frame-actions")
            .flex()
            .flex_row()
            .items_center()
            .gap(crate::app::zoom::rems(design_system::toolbar::GAP));
        for (action_index, action) in actions.iter().enumerate() {
            let target = action.clone();
            let entity = entity.clone();
            let owner = owner.clone();
            let disabled = unavailable.contains(&action.command);
            bar = bar.child(
                toolbar_button_face(
                    div()
                        .id(("extension-tree-frame-action", action_index))
                        .debug_selector(move || {
                            format!("extension-tree-frame-action-{action_index}")
                        }),
                    action.toggled,
                    disabled,
                    focused_index == Some(action_index),
                    cx,
                )
                .child(action_content(action, cx))
                .when_some(action_tooltip(action), |button, tooltip| {
                    button.tooltip(tooltip)
                })
                .when(!disabled, |button| {
                    button.on_click(move |_, window, cx| {
                        let handle = entity.read(cx).focus_handle(cx);
                        handle.focus(window, cx);
                        // The window learns of the focus only on the next
                        // frame, so tell it now: the command runs on the tree
                        // only while the tree has focus.
                        let _ = owner.update(cx, |owner, cx| owner.focus_view(&handle, cx));
                        entity.update(cx, |tree, cx| {
                            tree.invoke_action(None, target.clone(), cx);
                        });
                        cx.stop_propagation();
                    })
                }),
            );
        }
        Some(bar)
    }

    /// Run `action`, which belongs to the row `row`, or to the frame when
    /// none. The row shows the action running until its command completes,
    /// and runs nothing else meanwhile.
    pub(crate) fn invoke_action(
        &mut self,
        row: Option<String>,
        action: TreeAction,
        cx: &mut Context<Self>,
    ) {
        let Some(provider) = self.provider else {
            return;
        };
        if row
            .as_ref()
            .is_some_and(|row| self.running.contains_key(row))
        {
            return;
        }
        let resource = row
            .as_deref()
            .and_then(|row| self.item(row)?.resource.clone());
        let started = row.map(|row| {
            let tree = cx.weak_entity();
            let command = action.command.clone();
            Rc::new(move |completion, cx: &mut App| {
                let (begin, end) = ((row.clone(), command.clone()), row.clone());
                crate::app::running::track(
                    tree.clone(),
                    Some(completion),
                    move |this: &mut Self, cx| {
                        this.running.insert(begin.0, begin.1);
                        cx.notify();
                    },
                    move |this, cx| {
                        this.running.remove(&end);
                        cx.notify();
                    },
                    cx,
                );
            }) as crate::app::running::Started
        });
        cx.emit(TreeViewEvent::InvokeCommand {
            provider,
            command: action.command,
            arguments: action.arguments,
            window: self.window.clone(),
            view: self.instance_id,
            resource,
            started,
        });
    }

    /// Select row `id` and open its context menu. A row with neither actions
    /// nor a resource has no menu, so the click activates it as
    /// `rightClick`; with a menu the focus moves to the menu, away from the
    /// tree the command needs.
    fn right_click(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open_context_menu(id, position, window, cx) {
            self.activate(id, TreeGesture::RightClick, cx);
        }
    }

    /// Select row `id` and open a menu of its actions, then, unless the tree
    /// leaves them out, the `resource` menu items for its resource, at
    /// `position`, which takes focus and returns it to the tree when
    /// dismissed. False when the menu would be empty.
    pub(crate) fn open_context_menu(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let actions = self.actions_for_row(id);
        let (resource_groups, unavailable) = match self
            .item(id)
            .and_then(|item| item.resource.clone())
            .filter(|_| self.resource_menu)
        {
            Some(resource) => {
                crate::app::product::row_menu_groups(&self.window, &self.view_id, resource, cx)
            }
            None => (
                Vec::new(),
                crate::app::product::unavailable_for_view(&self.window, &self.view_id, cx),
            ),
        };
        if actions.is_empty() && resource_groups.is_empty() {
            return false;
        }
        let running = self.running.get(id).cloned();
        self.select(Some(id.to_owned()), cx);
        self.action_focus = None;
        let mut groups = Self::action_menu(
            cx.entity().downgrade(),
            &self.view_id,
            Some(id.to_owned()),
            actions,
            &unavailable,
            running.as_deref(),
            cx,
        );
        // Each group keeps its place after the row's own.
        let resource_actions = resource_groups
            .into_iter()
            .enumerate()
            .flat_map(|(index, group)| {
                group
                    .into_iter()
                    .enumerate()
                    .map(move |(order, entry)| TreeAction {
                        label: entry.title,
                        command: entry.command,
                        arguments: entry.arguments,
                        icon: None,
                        menu_only: true,
                        group: Some(format!("{index:04}")),
                        order: order as f64,
                        show_on_hover: false,
                        toggled: false,
                    })
            })
            .collect::<Vec<_>>();
        groups.extend(Self::action_menu(
            cx.entity().downgrade(),
            &self.view_id,
            Some(id.to_owned()),
            resource_actions,
            &unavailable,
            running.as_deref(),
            cx,
        ));
        let menu = crate::app::popup_menu::PopupMenu::open(
            window,
            cx,
            position,
            groups,
            Some(self.focus.clone()),
            Self::close_context_menu,
        );
        self.context_menu = Some(menu);
        cx.emit(TreeViewEvent::ContextMenuOpened);
        cx.notify();
        true
    }

    /// Menu rows for `actions`, grouped and ordered as a context menu shows
    /// them, each checked when `toggled`, with a checkmark gutter when any
    /// is. Choosing one runs it on `row` of `tree`, a tree of kind
    /// `view_id`, or on the frame when none. While `running` names a command,
    /// every row is disabled and its row spins.
    pub(crate) fn action_menu(
        tree: WeakEntity<Self>,
        view_id: &str,
        row: Option<String>,
        actions: Vec<TreeAction>,
        unavailable: &std::collections::BTreeSet<String>,
        running: Option<&str>,
        cx: &App,
    ) -> Vec<Vec<crate::app::popup_menu::MenuEntry>> {
        let checks = actions.iter().any(|action| action.toggled);
        let bindings = crate::app::product::KnotWindow::view_shown_bindings(Some(view_id), cx);
        menu_groups(actions)
            .into_iter()
            .map(|group| {
                group
                    .into_iter()
                    .map(|action| {
                        let (tree, row) = (tree.clone(), row.clone());
                        let item = crate::app::popup_menu::MenuRow {
                            icons: false,
                            checks,
                            checked: action.toggled,
                            icon: None,
                            title: action.label.clone(),
                            keys: bindings.get(&action.command).cloned(),
                            disabled: running.is_some() || unavailable.contains(&action.command),
                            busy: running == Some(action.command.as_str()),
                        };
                        crate::app::popup_menu::MenuEntry::new(item, move |cx| {
                            let _ = tree.update(cx, |tree, cx| {
                                tree.invoke_action(row.clone(), action.clone(), cx)
                            });
                        })
                    })
                    .collect()
            })
            .collect()
    }

    /// Open the selected row's context menu below it; false when no row is
    /// selected or its menu would be empty.
    pub(crate) fn open_selected_context_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(selected) = self.selected.clone() else {
            return false;
        };
        let position = self
            .selected_bounds
            .borrow()
            .as_ref()
            .filter(|(row, _)| *row == selected)
            .map_or_else(Point::default, |(_, bounds)| bounds.bottom_left());
        self.open_context_menu(&selected, position, window, cx)
    }

    fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.emit(TreeViewEvent::ContextMenuClosed);
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn context_menu_open(&self) -> bool {
        self.context_menu.is_some()
    }

    /// Give the open context menu a key the keymap left; false when no menu
    /// is open or it ignores the key.
    pub(crate) fn menu_key_down(&self, keystroke: &Keystroke, cx: &mut App) -> bool {
        self.context_menu
            .as_ref()
            .is_some_and(|menu| menu.key_down(keystroke, cx))
    }

    /// Handle a key the keymap left unclaimed; false when the tree ignores
    /// it.
    pub(crate) fn key_down(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.edit_key(keystroke, cx) {
            return true;
        }
        let key = keystroke.key.to_lowercase();
        if let Some(focus) = self.action_focus.clone() {
            let actions = self.focused_actions();
            // A running row's actions are all disabled: there is nothing to
            // move to or run.
            let busy = focus
                .row
                .as_ref()
                .is_some_and(|row| self.running.contains_key(row));
            if !actions.is_empty() {
                match key.as_str() {
                    "up" | "down" | "enter" | "space" if busy => {}
                    "up" => {
                        self.action_focus = Some(ActionFocus {
                            row: focus.row,
                            index: focus.index.saturating_sub(1),
                        });
                        cx.notify();
                    }
                    "down" => {
                        self.action_focus = Some(ActionFocus {
                            row: focus.row,
                            index: (focus.index + 1).min(actions.len() - 1),
                        });
                        cx.notify();
                    }
                    "enter" | "space" => {
                        let action = actions[focus.index.min(actions.len() - 1)].clone();
                        self.invoke_action(focus.row, action, cx);
                    }
                    "escape" | "left" => {
                        self.action_focus = None;
                        cx.notify();
                    }
                    _ => return false,
                }
                return true;
            }
            // The focused row disappeared (for example after a refresh); fall
            // through so the arrow still moves the row cursor.
            self.action_focus = None;
        }

        if self.search_key(keystroke, cx) {
            return true;
        }
        let rows = self.visible_rows();
        let Some(first) = rows.selectable(0..rows.len()).next() else {
            return false;
        };
        let current = self
            .selected
            .as_deref()
            .and_then(|selected| rows.position(selected))
            .filter(|flat| rows.selectable(*flat..*flat + 1).next().is_some());
        let row = |flat: usize| match &rows[flat] {
            VisibleRow::Item {
                item, parent_id, ..
            } => (item, parent_id),
            _ => unreachable!("only items are selectable"),
        };
        let flat = match key.as_str() {
            "up" => match current {
                None => first,
                Some(flat) => match rows.selectable(0..flat).next_back() {
                    Some(previous) => previous,
                    // Past the first or last row the key belongs to the
                    // tree's parent.
                    None => return false,
                },
            },
            "down" => match current {
                None => first,
                Some(flat) => match rows.selectable(flat + 1..rows.len()).next() {
                    Some(next) => next,
                    None => return self.wait_for_more(flat, cx),
                },
            },
            "home" => first,
            "end" => rows
                .selectable(first..rows.len())
                .next_back()
                .unwrap_or(first),
            "left" => {
                let Some(flat) = current else {
                    return false;
                };
                let (item, parent) = row(flat);
                if self.expanded.remove(&item.id) {
                    self.rows_changed();
                    self.refresh_search(true);
                    cx.notify();
                } else if let Some(parent) = parent.as_deref()
                    && self.item(parent).is_some_and(|item| item.selectable)
                {
                    let parent = parent.to_owned();
                    self.select(Some(parent), cx);
                }
                return true;
            }
            "right" => {
                let Some(flat) = current else {
                    // With no row cursor, enter the frame's own actions.
                    self.enter_action_focus(cx);
                    return true;
                };
                let (item, _) = row(flat);
                if item.collapsible_state != TreeCollapsibleState::None {
                    self.activate(&item.id, TreeGesture::Enter, cx);
                } else {
                    self.enter_action_focus(cx);
                }
                return true;
            }
            "enter" => {
                self.activate(&row(current.unwrap_or(first)).0.id, TreeGesture::Enter, cx);
                return true;
            }
            _ => return false,
        };
        let id = row(flat).0.id.clone();
        self.select(Some(id), cx);
        self.action_focus = None;
        self.scroll_to_row(flat);
        cx.notify();
        true
    }

    /// Whether Down on the last selectable row, `flat`, stays in the tree
    /// because more rows are to come after it; retries the ones that failed.
    fn wait_for_more(&mut self, flat: usize, cx: &mut Context<Self>) -> bool {
        let rows = self.visible_rows();
        let mut waits = false;
        for row in &rows[flat + 1..] {
            if let VisibleRow::End { parent_id, .. } = row
                && self.children.get(parent_id).is_some_and(|state| state.more)
            {
                waits = true;
                self.retry(parent_id, cx);
            }
        }
        waits
    }

    /// Bring the `flat`th row into view.
    fn scroll_to_row(&self, flat: usize) {
        // The list can scroll just as far as needed only past rows it has
        // measured, which are the ones near the screen.
        let top = self.list.logical_scroll_top().item_ix;
        let near = flat <= top
            || (flat - top <= NEAR_ROWS
                && (top..=flat).all(|row| self.list.bounds_for_item(row).is_some()));
        if near {
            self.list.scroll_to_reveal_item(flat);
        } else {
            self.jump_to_row(flat);
        }
    }

    /// Scroll the `flat`th row close to the top, with a little of what comes
    /// before it.
    fn jump_to_row(&self, flat: usize) {
        self.list.scroll_to(ListOffset {
            item_ix: flat.saturating_sub(2),
            offset_in_item: px(0.),
        });
    }

    /// Select the first selectable row, or the last when `last`, as arrows
    /// entering the tree from a neighbor do; false when no row can take the
    /// selection.
    pub(crate) fn select_edge(&mut self, last: bool, cx: &mut Context<Self>) -> bool {
        let rows = self.visible_rows();
        let mut found = rows.selectable(0..rows.len());
        let Some(flat) = (if last {
            found.next_back()
        } else {
            found.next()
        }) else {
            return false;
        };
        self.select(rows.item(flat).map(|item| item.id.clone()), cx);
        self.action_focus = None;
        self.search = None;
        self.scroll_to_row(flat);
        cx.notify();
        true
    }

    /// Select no row, as when arrows leave the tree for a neighbor.
    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.select(None, cx);
        self.action_focus = None;
        self.search = None;
        cx.notify();
    }

    /// The disclosure icon's name; none for a row that cannot expand.
    fn disclosure_name(item: &TreeItem, expanded: bool) -> Option<&'static str> {
        if item.collapsible_state == TreeCollapsibleState::None {
            None
        } else if expanded {
            Some("tree.expanded")
        } else {
            Some("tree.collapsed")
        }
    }

    /// The inline edit field, framed like a text field so that typing is
    /// evident among the plain rows.
    fn edit_field(input: &Entity<crate::app::text_input::TextInput>, cx: &App) -> Div {
        let theme = theme(cx);
        div()
            .px(zoom::rems(design_system::space::XS))
            .border_1()
            .rounded(crate::app::zoom::rems(
                crate::app::design_system::radius::SM,
            ))
            .border_color(theme.paint_color(color::INPUT_FOCUSED_BORDER))
            .bg(theme.paint_color(color::INPUT_BACKGROUND))
            .child(input.clone())
    }

    /// How far the text ending the children of `parent_id` is from the indent
    /// of their rows, in pixels at 100% zoom: where a label starts, clear of
    /// the graph if they have one.
    fn end_inset(&self, parent_id: &Option<String>) -> f32 {
        self.children
            .get(parent_id)
            .and_then(|state| state.items.last()?.graph.as_ref())
            .map_or(STATUS_INSET, |graph| {
                graph::width(graph) + design_system::space::XS
            })
    }

    /// A row that says something about the rows around it, its text `inset`
    /// from the indent of its `depth`.
    fn status_row(
        index: usize,
        depth: usize,
        inset: f32,
        text: SharedString,
        error: bool,
        theme: &knot_model::theme::Theme,
    ) -> Stateful<Div> {
        div()
            .id(("extension-tree-status", index))
            .debug_selector(move || format!("extension-tree-status-{index}"))
            .w_full()
            .pl(zoom::rems(
                design_system::list::TREE_INSET
                    + inset
                    + depth as f32 * design_system::list::TREE_INDENT,
            ))
            .pr(zoom::rems(design_system::space::MD))
            .py(zoom::rems(design_system::space::XXS))
            .flex()
            .flex_row()
            .items_center()
            .gap(zoom::rems(design_system::space::XS))
            .text_size(zoom::rems(design_system::list::TEXT_SIZE))
            .h(zoom::rems(design_system::list::ROW_HEIGHT))
            .text_color(theme.paint_color(if error {
                color::ERROR
            } else {
                color::TEXT_MUTED
            }))
            .child(
                div()
                    .debug_selector(move || format!("extension-tree-status-text-{index}"))
                    .min_w_0()
                    .truncate()
                    .child(text),
            )
    }

    fn disclosure(item: &TreeItem, expanded: bool, cx: &App) -> AppIcon {
        match Self::disclosure_name(item, expanded) {
            Some(name) => AppIcon::new(icon_definition(name, cx)),
            None => AppIcon::blank(),
        }
    }

    /// The row's icon, in its `.open` form when the row is expanded.
    fn icon_definition(item: &TreeItem, expanded: bool, cx: &App) -> Option<IconDefinition> {
        Some(ref_definition(item.icon.as_ref()?, expanded, cx))
    }

    fn icon(item: &TreeItem, expanded: bool, cx: &App) -> Option<AppIcon> {
        Self::icon_definition(item, expanded, cx).map(AppIcon::new)
    }
}

impl EventEmitter<TreeViewEvent> for TreeView {}

impl Focusable for TreeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TreeView {
    /// Records whether the pointer is over row `id`, which shows its
    /// hover-only actions.
    fn set_hovered(&mut self, id: &str, over: bool, cx: &mut Context<Self>) {
        let hovered = if over {
            Some(id.to_owned())
        } else if self.hovered.as_deref() == Some(id) {
            None
        } else {
            return;
        };
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.notify();
        }
    }
}

impl Render for TreeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.visible_rows();
        let search_bar = self.search.as_ref().map(|search| {
            (
                search.query.clone(),
                search.matches.len(),
                search.current + 1,
            )
        });
        let context_menu = self.context_menu.as_ref().map(|open| open.element());
        let entity = cx.entity();
        let border = theme(cx).paint_color(color::BORDER);
        let mut key_context = KeyContext::default();
        key_context.add(TREE_KEY_CONTEXT);
        key_context.add(super::commands::keymaps::view_context(&self.view_id));

        self.sync_list(&rows, window.rem_size());
        if let Some(flat) = self.pending_scroll.take() {
            self.jump_to_row(flat);
        }
        let instance = self.instance_id;
        let unavailable =
            crate::app::product::unavailable_for_view(&self.window, &self.view_id, cx);
        let can_drop = self.takes_drops();
        let density = self.density;
        let focused = self.focus.contains_focused(window, cx);
        let highlight = theme(cx).paint_color(color::LIST_SELECTED_BACKGROUND);
        let list = list(self.list.clone(), move |index, _, cx| {
            // Drawing a row close enough to the end of paged children loads
            // their next page.
            for (_, parent_id) in rows.pages_within(index..index + PAGE_AHEAD) {
                let (entity, parent_id) = (entity.clone(), parent_id.clone());
                cx.defer(move |cx| entity.update(cx, |tree, cx| tree.load_more(&parent_id, cx)));
            }
            let tree = entity.read(cx);
            let theme = theme(cx);
            match &rows[index] {
                VisibleRow::Item {
                    item,
                    depth,
                    arrow_slot,
                    ..
                } => {
                    let has_detail = item.detail.is_some();
                    // Beside a row's first line: the leading and trailing
                    // parts of a row with a detail line up with its label.
                    let first_line = |part: AnyElement| {
                        if has_detail {
                            div()
                                .h(crate::app::zoom::rems(
                                    design_system::list::FIRST_LINE_HEIGHT,
                                ))
                                .flex_none()
                                .flex()
                                .items_center()
                                .child(part)
                                .into_any_element()
                        } else {
                            part
                        }
                    };
                    let id = item.id.clone();
                    let is_selected = tree.selected.as_deref() == Some(&item.id);
                    let decoration = row_decoration(item, cx);
                    let is_group = item.kind == TreeItemKind::Group;
                    let look = style::row(
                        density,
                        is_group.then_some(item.group_style),
                        is_selected,
                        item.muted,
                        focused,
                    );
                    let bold_title = look.section_title == Some(TreeGroupStyle::Bold);
                    // A bold title's count gives way to its actions while
                    // they show.
                    let mut actions_show = false;
                    let row_action_focus = tree.action_focus.as_ref().and_then(|focus| {
                        (focus.row.as_deref() == Some(item.id.as_str())).then_some(focus.index)
                    });
                    let row_running = tree.running.get(&item.id);
                    let row_hovered = tree.hovered.as_deref() == Some(item.id.as_str());
                    // On a row with detail text, the buttons sit under the text as
                    // in a notification popup; hover-only ones stay at the top right.
                    let mut trailing = Vec::new();
                    let mut below = Vec::new();
                    for (action_index, action) in item
                        .actions
                        .iter()
                        .filter(|action| !action.menu_only)
                        .enumerate()
                    {
                        let focused = row_action_focus == Some(action_index);
                        let started = row_running == Some(&action.command);
                        let blocked = unavailable.contains(&action.command);
                        let waiting = (row_running.is_some() && !started) || blocked;
                        let target = action.clone();
                        let row_id = item.id.clone();
                        let entity = entity.clone();
                        // A group's buttons stay quiet beside its title.
                        let on_hover = action.show_on_hover || is_group;
                        let under = has_detail && !on_hover;
                        // A hover-only button takes no room until its row
                        // is pointed at, selected, or the button focused.
                        if on_hover && !focused && !is_selected && !row_hovered {
                            continue;
                        }
                        actions_show = true;
                        let button = div()
                            .id(("extension-tree-action", index * 1024 + action_index))
                            .debug_selector(move || {
                                format!("extension-tree-action-{index}-{action_index}")
                            })
                            .rounded(zoom::rems(design_system::link_button::RADIUS))
                            .text_size(zoom::rems(design_system::text::SMALL))
                            .text_color(theme.paint_color(color::TEXT_ACCENT))
                            .when(under, |button| {
                                button
                                    .px(zoom::rems(design_system::link_button::PADDING_X))
                                    .py(zoom::rems(design_system::link_button::PADDING_Y))
                                    .font_weight(design_system::link_button::WEIGHT)
                            })
                            .when(!under, |button| {
                                button
                                    .px(zoom::rems(design_system::space::XS))
                                    .bg(theme.paint_color(color::BUTTON_BACKGROUND))
                            })
                            // A hover-only button is a quiet glyph until pointed at.
                            .when(on_hover && !focused, |button| {
                                button
                                    .bg(gpui::transparent_black())
                                    .text_color(theme.paint_color(color::TEXT_MUTED))
                            })
                            .when(focused, |button| {
                                button.bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
                            })
                            .when(row_running.is_none() && !blocked, |button| {
                                button.hover(|style| {
                                    style.bg(theme.paint_color(color::BUTTON_HOVER_BACKGROUND))
                                })
                            })
                            .when(waiting, |button| {
                                button.opacity(design_system::opacity::DISABLED)
                            })
                            .child(if started {
                                Spinner.into_any_element()
                            } else {
                                action_content(action, cx)
                            })
                            .when_some(action_tooltip(action), |button, tooltip| {
                                button.tooltip(tooltip)
                            })
                            .when(!blocked, |button| {
                                button.on_click(move |_, window, cx| {
                                    entity.update(cx, |tree, cx| {
                                        tree.focus_handle(cx).focus(window, cx);
                                        tree.invoke_action(
                                            Some(row_id.clone()),
                                            target.clone(),
                                            cx,
                                        );
                                    });
                                    cx.stop_propagation();
                                })
                            })
                            .into_any_element();
                        if under {
                            below.push(button);
                        } else {
                            trailing.push(first_line(button));
                        }
                    }
                    let has_below = !below.is_empty();
                    let mut row = div()
                        .id(("extension-tree-row", index))
                        .debug_selector(move || format!("extension-tree-row-{index}"))
                        .w_full()
                        .overflow_hidden()
                        .rounded(crate::app::zoom::rems(design_system::radius::SM))
                        .pr(zoom::rems(design_system::space::MD))
                        .flex()
                        .flex_row()
                        .text_size(crate::app::zoom::rems(design_system::list::TEXT_SIZE))
                        .when(has_detail, |row| {
                            row.py(zoom::rems(design_system::space::MD))
                                .pr(zoom::rems(design_system::space::XL))
                                .min_h(crate::app::zoom::rems(
                                    design_system::list::TWO_LINE_ROW_HEIGHT,
                                ))
                        })
                        // A button's own padding stands in for the bottom edge.
                        .when(has_below, |row| {
                            row.pb(zoom::rems(design_system::space::XS))
                        })
                        .when(!has_detail, |row| {
                            row.py(zoom::rems(design_system::space::XXS))
                                .h(crate::app::zoom::rems(style::row_height(&look, index)))
                        })
                        // A section title's own box is just its line; the room
                        // around it belongs to the wrapper, outside the
                        // selection.
                        .when_some(look.section_title, |row, title| {
                            row.py_0()
                                .h(crate::app::zoom::rems(
                                    design_system::list::GROUP_TITLE_LINE_HEIGHT,
                                ))
                                .text_size(crate::app::zoom::rems(match title {
                                    TreeGroupStyle::Caps => design_system::list::GROUP_TEXT_SIZE,
                                    TreeGroupStyle::Bold => design_system::list::TEXT_SIZE,
                                }))
                                .line_height(crate::app::zoom::rems(
                                    design_system::list::GROUP_TITLE_LINE_HEIGHT,
                                ))
                                .font_weight(design_system::weight::EMPHASIS)
                        })
                        .when_some(look.background, |row, key| row.bg(theme.paint_color(key)))
                        .when(item.header, |row| {
                            row.rounded(crate::app::zoom::rems(design_system::radius::MD))
                        })
                        .when(item.header && look.background.is_none(), |row| {
                            row.bg(theme.paint_color(color::LIST_HEADER_BACKGROUND))
                        })
                        .when_some(look.foreground, |row, key| {
                            row.text_color(theme.paint_color(key))
                        })
                        .when_some(look.hover, |row, key| {
                            row.hover(|style| style.bg(theme.paint_color(key)))
                        });
                    let graph_width = item.graph.as_ref().map(graph::width);
                    // Everything but the cells, which keep to the row's end.
                    let mut content = div()
                        .flex_1()
                        .when(!item.cells.is_empty(), |content| {
                            content.flex_basis(zoom::rems(design_system::list::CELLS_CONTENT_WIDTH))
                        })
                        .min_w_0()
                        .pl(crate::app::zoom::rems(
                            design_system::list::TREE_INSET - design_system::list::ROW_INSET
                                + *depth as f32 * design_system::list::TREE_INDENT,
                        ))
                        .flex()
                        .flex_row()
                        .gap(zoom::rems(design_system::space::XS))
                        .map(|content| {
                            if has_detail {
                                content.items_start()
                            } else {
                                content.items_center()
                            }
                        })
                        // The room the row's graph paints in.
                        .children(graph_width.map(|width| div().flex_none().w(zoom::rems(width))))
                        // A collapsible section title has its chevron first, as a row does.
                        .when(
                            (!is_group && *arrow_slot)
                                || (is_group
                                    && item.collapsible_state != TreeCollapsibleState::None),
                            |row| {
                                row.child(first_line(
                                    Self::disclosure(item, tree.expanded.contains(&item.id), cx)
                                        .into_any_element(),
                                ))
                            },
                        )
                        .children(
                            // A row without an icon shows its pills where the icon would be.
                            (!item.pills.is_empty() && item.icon.is_none() && !item.loading).then(
                                || {
                                    first_line(
                                        pills_element(item, index, true, theme).into_any_element(),
                                    )
                                },
                            ),
                        )
                        .children(
                            // A loading row shows the spinner where its icon would be.
                            if item.loading {
                                Some(Spinner.into_any_element())
                            } else {
                                Self::icon(item, tree.expanded.contains(&item.id), cx).map(|icon| {
                                    icon.tinted(item.icon_color.clone()).into_any_element()
                                })
                            }
                            .map(|icon| {
                                // The icon of a card is larger than text.
                                first_line(if has_detail {
                                    div()
                                        .text_size(crate::app::zoom::rems(
                                            design_system::list::DETAIL_ICON_SIZE,
                                        ))
                                        .child(icon)
                                        .into_any_element()
                                } else {
                                    icon
                                })
                            }),
                        )
                        .child(
                            div()
                                .flex_auto()
                                // A description follows the label directly
                                // and takes the rest of the row.
                                .when(item.description.is_some(), |column| column.flex_initial())
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    match (
                                        tree.label_input(&item.id),
                                        tree.search
                                            .as_ref()
                                            .and_then(|search| search.ranges.get(&item.id)),
                                    ) {
                                        (Some(input), _) => Self::edit_field(input, cx),
                                        (None, Some(ranges)) => div()
                                            .truncate()
                                            .child(styled_label(item, ranges, is_selected, theme)),
                                        (None, None)
                                            if look.section_title == Some(TreeGroupStyle::Caps) =>
                                        {
                                            crate::app::typography::spaced_text(
                                                &item.label.to_uppercase(),
                                                design_system::list::GROUP_LETTER_SPACING,
                                            )
                                            .overflow_hidden()
                                        }
                                        (None, None) if !item.label_styles.is_empty() => div()
                                            .truncate()
                                            .child(styled_label(item, &[], is_selected, theme)),
                                        (None, None) => div().truncate().child(item.label.clone()),
                                    }
                                    .when(has_detail, |label| {
                                        label.h(crate::app::zoom::rems(
                                            design_system::list::FIRST_LINE_HEIGHT,
                                        ))
                                    })
                                    .when(item.bold, |label| {
                                        label.font_weight(design_system::weight::STRONG)
                                    })
                                    .when_some(
                                        style::decorated_label_color(
                                            decoration
                                                .as_ref()
                                                .and_then(|decoration| decoration.color.as_deref()),
                                            item.decoration_color,
                                            is_selected,
                                        ),
                                        |label, key| label.text_color(theme.paint_color(key)),
                                    ),
                                )
                                .when_some(item.detail.clone(), |column, detail| {
                                    column.child(
                                        div()
                                            .mt(zoom::rems(design_system::list::DETAIL_SPACE_ABOVE))
                                            .line_height(relative(1.4))
                                            .when_some(item.detail_max_lines, |detail, lines| {
                                                detail.line_clamp(lines as usize).text_ellipsis()
                                            })
                                            .max_w(crate::app::zoom::rems(
                                                design_system::list::DETAIL_MAX_WIDTH,
                                            ))
                                            .text_size(zoom::rems(design_system::text::SMALL))
                                            .text_color(theme.paint_color(color::TEXT_MUTED))
                                            .child(detail),
                                    )
                                })
                                .when(!below.is_empty(), |column| {
                                    column.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(zoom::rems(design_system::link_button::GAP))
                                            .mt(zoom::rems(
                                                design_system::list::ACTIONS_SPACE_ABOVE,
                                            ))
                                            .ml(zoom::rems(design_system::link_button::ROW_INDENT))
                                            .children(below),
                                    )
                                }),
                        )
                        .when_some(item.description.clone(), |row, description| {
                            // The description gives up its width before the
                            // label does.
                            let mut description_cell = div()
                                .debug_selector(move || {
                                    format!("extension-tree-description-{index}")
                                })
                                .min_w_0()
                                .truncate()
                                .text_size(crate::app::zoom::rems(
                                    design_system::list::DESCRIPTION_TEXT_SIZE,
                                ))
                                .text_color(theme.paint_color(color::TEXT_MUTED))
                                .child(description);
                            description_cell.style().flex_grow = Some(1.);
                            description_cell.style().flex_shrink = Some(1000.);
                            row.child(first_line(description_cell.into_any_element()))
                        });
                    if is_selected {
                        let selected_bounds = tree.selected_bounds.clone();
                        let id = item.id.clone();
                        row = row.on_prepaint(move |bounds, _, _| {
                            *selected_bounds.borrow_mut() = Some((id, bounds));
                        });
                    }
                    let mut count_pill = None;
                    if let Some(count) = item.status_text.clone().filter(|_| bold_title) {
                        if !actions_show {
                            count_pill = Some(
                                div()
                                    .debug_selector(move || format!("extension-tree-count-{index}"))
                                    .flex_shrink_0()
                                    .px(zoom::rems(design_system::list::COUNT_PADDING_X))
                                    .rounded_full()
                                    .bg(theme.paint_color(color::LIST_COUNT_BACKGROUND))
                                    .text_size(zoom::rems(design_system::text::SMALL))
                                    .font_weight(design_system::weight::CONTROL)
                                    .line_height(crate::app::zoom::rems(
                                        design_system::list::COUNT_LINE_HEIGHT,
                                    ))
                                    .child(count),
                            );
                        }
                    } else if let Some(status) = item.status_text.clone() {
                        content = content.child(first_line(
                            div()
                                .flex_shrink_0()
                                .when(has_detail, |status| {
                                    status.mr(zoom::rems(design_system::space::XS))
                                })
                                .text_size(zoom::rems(design_system::text::SMALL))
                                .text_color(theme.paint_color(color::TEXT_MUTED))
                                .child(status)
                                .into_any_element(),
                        ));
                    }
                    if !item.pills.is_empty() && (item.icon.is_some() || item.loading) {
                        content = content.child(first_line(
                            pills_element(item, index, false, theme).into_any_element(),
                        ));
                    }
                    if let Some(keys) = item.keys.as_deref() {
                        content = content.child(first_line(
                            crate::app::keycaps::keycap_row(
                                keys,
                                Some(format!("extension-tree-keycap-{index}")),
                                cx,
                            )
                            .into_any_element(),
                        ));
                    }
                    // The buttons come before the badge, which keeps its
                    // place when they show.
                    content = content.children(count_pill).children(trailing);
                    if let Some(decoration) = &decoration {
                        if let Some(badge) = &decoration.badge {
                            let tint = decoration.color.clone().filter(|_| !is_selected);
                            content = content.child(first_line(
                                div()
                                    .debug_selector(move || {
                                        format!("extension-tree-decoration-{index}")
                                    })
                                    .child(decoration_badge(badge, tint, cx))
                                    .into_any_element(),
                            ));
                        }
                        if let Some(tooltip) = decoration.tooltip.clone() {
                            let tooltip = SharedString::from(tooltip);
                            row = row.tooltip(crate::app::tooltip::tooltip(tooltip));
                        }
                    }
                    if let Some(tooltip) = item
                        .tooltip
                        .clone()
                        .filter(|_| decoration.as_ref().is_none_or(|d| d.tooltip.is_none()))
                    {
                        let tooltip = SharedString::from(tooltip);
                        row = row.tooltip(crate::app::tooltip::tooltip(tooltip));
                    }
                    if let Some(badge) = &item.badge {
                        content = content.child(first_line(
                            div()
                                .debug_selector(move || format!("extension-tree-badge-{index}"))
                                .size(crate::app::zoom::rems(design_system::list::BADGE_SIZE))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(theme.paint_color(badge))
                                .into_any_element(),
                        ));
                    }
                    row = row.child(content);
                    if !item.cells.is_empty() {
                        row = row.child(
                            cells_element(&item.cells, &tree.columns, index, theme)
                                .when(has_detail, |cells| {
                                    cells.h(zoom::rems(design_system::list::FIRST_LINE_HEIGHT))
                                }),
                        );
                    }
                    row = drag::row_hooks(row, &entity, item, instance, can_drop, highlight);
                    // Hover is state the next render reads, never a hover
                    // style that adds an element: one that changes between
                    // prepaint and paint would paint what was never laid out.
                    let hover_id = item.id.clone();
                    let hover_entity = entity.clone();
                    row = row.on_hover(move |over, _, cx| {
                        hover_entity.update(cx, |tree, cx| {
                            tree.set_hovered(&hover_id, *over, cx);
                        });
                    });
                    // The row is inset from the list's edges, so its rounded
                    // selection and hover float inside the card.
                    let caps_space =
                        (look.section_title == Some(TreeGroupStyle::Caps)).then(|| {
                            style::row_height(&look, index)
                                - design_system::list::GROUP_TITLE_LINE_HEIGHT
                                - design_system::list::GROUP_SPACE_BELOW
                        });
                    let header_space = style::header_space_above(item.header, is_group, index);
                    div()
                        .relative()
                        .w_full()
                        .px(crate::app::zoom::rems(design_system::list::ROW_INSET))
                        .pt(crate::app::zoom::rems(header_space))
                        .when(bold_title, |wrapper| {
                            wrapper.pt(crate::app::zoom::rems(
                                style::row_height(&look, index)
                                    - design_system::list::GROUP_TITLE_LINE_HEIGHT,
                            ))
                        })
                        .when_some(caps_space, |wrapper, above| {
                            // A title after other rows has a separator line
                            // over it; the first has plain room.
                            let wrapper = if index > 0 {
                                wrapper.child(
                                    div()
                                        .mx(zoom::rems(design_system::space::XS))
                                        .my(crate::app::zoom::rems(
                                            design_system::list::GROUP_SEPARATOR_MARGIN,
                                        ))
                                        .h(zoom::rems(design_system::size::LINE))
                                        .bg(theme.paint_color(color::BORDER)),
                                )
                            } else {
                                wrapper.pt(crate::app::zoom::rems(above))
                            };
                            wrapper.pb(crate::app::zoom::rems(
                                design_system::list::GROUP_SPACE_BELOW,
                            ))
                        })
                        .child(
                            row.on_click({
                                let entity = entity.clone();
                                let id = id.clone();
                                move |event, window, cx| {
                                    let gesture = if event.click_count() >= 2 {
                                        TreeGesture::DoubleClick
                                    } else {
                                        TreeGesture::Click
                                    };
                                    entity.update(cx, |tree, cx| {
                                        tree.focus_handle(cx).focus(window, cx);
                                        tree.activate(&id, gesture, cx);
                                    });
                                }
                            })
                            .on_mouse_down(MouseButton::Middle, {
                                let entity = entity.clone();
                                let id = id.clone();
                                move |_, window, cx| {
                                    entity.update(cx, |tree, cx| {
                                        tree.focus_handle(cx).focus(window, cx);
                                        tree.activate(&id, TreeGesture::MiddleClick, cx);
                                    });
                                    cx.stop_propagation();
                                }
                            })
                            .on_mouse_down(MouseButton::Right, {
                                let entity = entity.clone();
                                move |event, window, cx| {
                                    entity.update(cx, |tree, cx| {
                                        tree.focus_handle(cx).focus(window, cx);
                                        tree.right_click(&id, event.position, window, cx);
                                    });
                                    cx.stop_propagation();
                                }
                            }),
                        )
                        // Over the row rather than in it, so that it reaches
                        // the rows around it.
                        .children(item.graph.clone().map(|graph| {
                            graph::element(
                                graph,
                                index,
                                design_system::list::TREE_INSET
                                    + *depth as f32 * design_system::list::TREE_INDENT,
                            )
                        }))
                        .into_any_element()
                }
                VisibleRow::Draft { icon, depth } => div()
                    .id(("extension-tree-draft", index))
                    .debug_selector(move || format!("extension-tree-draft-{index}"))
                    .w_full()
                    .pl(crate::app::zoom::rems(
                        design_system::list::TREE_INSET
                            + *depth as f32 * design_system::list::TREE_INDENT,
                    ))
                    .pr(zoom::rems(design_system::space::MD))
                    .py(zoom::rems(design_system::space::XXS))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(zoom::rems(design_system::space::XS))
                    .text_size(crate::app::zoom::rems(design_system::list::TEXT_SIZE))
                    .h(crate::app::zoom::rems(design_system::list::ROW_HEIGHT))
                    .child(AppIcon::blank())
                    .children(
                        icon.as_ref()
                            .map(|icon| AppIcon::new(ref_definition(icon, false, cx))),
                    )
                    .children(
                        tree.draft_input()
                            .map(|input| Self::edit_field(input, cx).flex_1()),
                    )
                    .into_any_element(),
                VisibleRow::EditMessage { message, depth } => {
                    Self::status_row(index, *depth, STATUS_INSET, message.clone(), true, theme)
                        .into_any_element()
                }
                VisibleRow::End {
                    parent_id,
                    depth,
                    error: None,
                } => Self::status_row(
                    index,
                    *depth,
                    tree.end_inset(parent_id),
                    "Loading…".into(),
                    false,
                    theme,
                )
                .into_any_element(),
                VisibleRow::End {
                    parent_id,
                    depth,
                    error: Some(error),
                } => {
                    let inset = tree.end_inset(parent_id);
                    let (entity, parent_id) = (entity.clone(), parent_id.clone());
                    Self::status_row(index, *depth, inset, error.clone(), true, theme)
                        .tooltip(tooltip(error.clone()))
                        .child(
                            div()
                                .id(("extension-tree-retry", index))
                                .debug_selector(move || format!("extension-tree-retry-{index}"))
                                .flex_none()
                                .px(zoom::rems(design_system::link_button::PADDING_X))
                                .rounded(zoom::rems(design_system::link_button::RADIUS))
                                .font_weight(design_system::link_button::WEIGHT)
                                .text_size(zoom::rems(design_system::text::SMALL))
                                .text_color(theme.paint_color(color::TEXT_ACCENT))
                                .hover(|style| {
                                    style.bg(theme.paint_color(color::BUTTON_HOVER_BACKGROUND))
                                })
                                .child("Retry")
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |tree, cx| {
                                        tree.focus_handle(cx).focus(window, cx);
                                        tree.retry(&parent_id, cx);
                                    });
                                    cx.stop_propagation();
                                }),
                        )
                        .into_any_element()
                }
            }
        })
        .flex_1();

        // The tree holds focus while its context menu or edit field does, so
        // the window keeps the tree as the target of what they run.
        div()
            .track_focus(&self.focus)
            .key_context(key_context)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                    cx.stop_propagation();
                }
            }))
            .on_drag_move::<TreeDrag>(cx.listener(
                |tree, event: &DragMoveEvent<TreeDrag>, _, cx| {
                    let drag = event.drag(cx).clone();
                    tree.drag_moved(&drag, event.bounds, event.event.position, cx);
                },
            ))
            .size_full()
            .flex()
            .flex_col()
            .pt(crate::app::zoom::rems(design_system::list::ROW_INSET))
            .child(list)
            .when_some(search_bar, |container, (query, matches, current)| {
                let theme = theme(cx);
                container.child(
                    div()
                        .id("extension-tree-speed-search")
                        .w_full()
                        .px(zoom::rems(design_system::space::MD))
                        .py(zoom::rems(design_system::space::XXS))
                        .flex()
                        .flex_row()
                        .gap(zoom::rems(design_system::space::MD))
                        .border_t_1()
                        .border_color(border)
                        .text_size(crate::app::zoom::rems(design_system::list::TEXT_SIZE))
                        .child(div().flex_1().truncate().child(query))
                        .child(
                            div()
                                .text_color(theme.paint_color(color::TEXT_MUTED))
                                .child(if matches == 0 {
                                    "no matches".to_owned()
                                } else {
                                    format!("{current}/{matches}")
                                }),
                        ),
                )
            })
            .when_some(context_menu, |container, menu| container.child(menu))
    }
}

#[cfg(test)]
mod tests;

/// The decoration `item` has itself, or else the one the application paints on
/// its resource, if any.
fn row_decoration(item: &TreeItem, cx: &App) -> Option<ResolvedDecoration> {
    if item.decoration.is_some() {
        return item.decoration.clone();
    }
    let resource = knot_model::resource::ResourceUri::parse(&item.resource.as_ref()?.uri).ok()?;
    cx.try_global::<ApplicationResourceDecorations>()?
        .0
        .lookup(&resource)
        .cloned()
}

/// A decoration's badge at the right of a row, in the decoration's color.
fn decoration_badge(badge: &Badge, tint: Option<String>, cx: &App) -> AnyElement {
    match badge {
        Badge::Icon(name) => AppIcon::new(icon_definition(name, cx))
            .tinted(tint)
            .into_any_element(),
        Badge::Text(text) => div()
            .flex_shrink_0()
            .text_xs()
            .when_some(tint, |badge, key| {
                badge.text_color(theme(cx).paint_color(&key))
            })
            .child(text.clone())
            .into_any_element(),
    }
}
