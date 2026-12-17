//! The right-click menus of a tab header (`tab` items) and of a surface's
//! content (`content` items), whose commands run against the clicked tab
//! rather than the focused one, and the command that opens the focused
//! surface's menu from the keyboard.

use super::*;
use crate::app::menus::{ApplicationMenus, CommandLabel, MenuEntry, MenuLocation, MenuScope};
use crate::app::popup_menu::{self, MenuRow, PopupMenu};
use crate::app::workbench::CommandView;

/// The label of `command`, which is its name when the catalog lacks it.
pub(crate) fn command_label(
    labels: &std::collections::HashMap<String, CommandLabel>,
    command: &str,
) -> CommandLabel {
    labels
        .get(command)
        .cloned()
        .unwrap_or_else(|| CommandLabel {
            title: command.to_owned(),
            icon: None,
        })
}

impl KnotWindow {
    /// A command target for the tab `tab` of `pane`, which is not necessarily
    /// the focused one: the tab's own view takes its commands. Only the
    /// focused pane's active extension view is named, as for a focused
    /// capture.
    pub(crate) fn capture_tab_target(
        &mut self,
        pane: PaneId,
        tab: TabId,
        cx: &mut Context<Self>,
    ) -> Option<ProductCommandTarget> {
        let workbench = self.workbench.read(cx);
        let clicked = workbench.tab(pane, tab)?;
        let is_active_focus = matches!(self.focus, Focus::Workbench | Focus::Popup)
            && workbench
                .focused_pane()
                .is_some_and(|focused| focused.id() == pane && focused.active_tab_id() == tab);
        let view = match workbench.command_view(clicked) {
            Some(CommandView::Extension(extension)) if is_active_focus => {
                Some(extension.instance_id(cx))
            }
            _ => None,
        };
        let target = TargetTab {
            pane,
            tab,
            surface: clicked.surface_id(),
            presentation: clicked.presentation(),
        };
        Some(
            self.with_resource(
                ProductCommandTarget {
                    window: cx.entity().downgrade(),
                    workbench: self.workbench.downgrade(),
                    tab: Some(target),
                    focused: true,
                    view,
                    leaf: is_active_focus
                        .then(|| workbench.focused_leaf(clicked, cx))
                        .flatten(),
                    center: None,
                    active_editor: None,
                    resource: None,
                },
                cx,
            ),
        )
    }

    /// The view kind and key contexts of a captured tab's surface, which the
    /// menu items' scopes match.
    fn target_scope(target: &ProductCommandTarget, cx: &App) -> (Option<String>, Vec<String>) {
        match target.command_view(cx) {
            Some(CommandView::Editor(view)) => {
                let contexts = view
                    .read(cx)
                    .editor()
                    .read(cx)
                    .live_key_contexts(cx)
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                (Some("editor".to_owned()), contexts)
            }
            Some(CommandView::Terminal(_)) => (Some("terminal".to_owned()), Vec::new()),
            Some(CommandView::Web(_)) => (Some("web".to_owned()), Vec::new()),
            Some(CommandView::Extension(view)) => (Some(view.kind(cx)), Vec::new()),
            None => (None, Vec::new()),
        }
    }

    /// The commands whose condition is false in `scope`.
    pub(crate) fn unavailable_commands(
        scope: &knot_model::commands::condition::ContextScope,
        cx: &App,
    ) -> std::collections::BTreeSet<String> {
        Self::command_dispatcher(cx)
            .read(cx)
            .catalog()
            .borrow()
            .definitions()
            .filter(|definition| !definition.when.is_empty() && !definition.when.holds(scope))
            .map(|definition| definition.name.to_string())
            .collect()
    }

    /// Each command's title and icon, which its menu items show.
    pub(crate) fn command_labels(cx: &App) -> std::collections::HashMap<String, CommandLabel> {
        Self::command_dispatcher(cx)
            .read(cx)
            .catalog()
            .borrow()
            .definitions()
            .map(|definition| {
                (
                    definition.name.to_string(),
                    CommandLabel {
                        title: definition.title.clone(),
                        icon: definition.icon.clone(),
                    },
                )
            })
            .collect()
    }

    /// The key bindings shown for the commands of the surface `target`
    /// captured, as `display_key` formats them.
    fn shown_bindings(
        target: &ProductCommandTarget,
        cx: &App,
    ) -> std::collections::HashMap<String, String> {
        let (view, _) = Self::target_scope(target, cx);
        Self::view_shown_bindings(view.as_deref(), cx)
    }

    /// The key bindings shown for the commands of a view of kind `view`.
    pub(crate) fn view_shown_bindings(
        view: Option<&str>,
        cx: &App,
    ) -> std::collections::HashMap<String, String> {
        cx.try_global::<crate::app::commands::keymaps::ApplicationKeymaps>()
            .map(|keymaps| keymaps.0.shown_bindings(view))
            .unwrap_or_default()
            .into_iter()
            .map(|(command, key)| {
                (
                    command.to_string(),
                    crate::app::commands::keymaps::display_key(&key),
                )
            })
            .collect()
    }

    /// The groups of a menu at `location` for the surface `target` captured,
    /// followed on a tab by the `resource` items for its resource.
    pub(crate) fn menu_groups(
        &self,
        location: MenuLocation,
        target: &ProductCommandTarget,
        cx: &App,
    ) -> Vec<Vec<MenuEntry>> {
        let (view, contexts) = Self::target_scope(target, cx);
        let contexts = contexts.iter().map(String::as_str).collect::<Vec<_>>();
        let condition = Self::context_scope(target, self.key_contexts().clone(), cx);
        let scope = MenuScope {
            view: view.as_deref(),
            contexts: &contexts,
            condition: Some(&condition),
        };
        let mut groups = Self::location_groups(location, scope, cx);
        if location == MenuLocation::Tab && target.resource.is_some() {
            groups.extend(Self::location_groups(MenuLocation::Resource, scope, cx));
        }
        groups
    }

    /// The groups of the items at `location` that apply in `scope`.
    fn location_groups(
        location: MenuLocation,
        scope: MenuScope<'_>,
        cx: &App,
    ) -> Vec<Vec<MenuEntry>> {
        let Some(menus) = cx.try_global::<ApplicationMenus>() else {
            return Vec::new();
        };
        let labels = Self::command_labels(cx);
        menus
            .0
            .groups(location, scope, |command| command_label(&labels, command))
    }

    /// The `resource` items of a tree row of a view of kind `view` that
    /// stands for `row`, and the commands among them unavailable on it.
    pub(crate) fn row_menu_groups(
        &self,
        view: &str,
        row: knot_protocol::TreeResource,
        cx: &App,
    ) -> (Vec<Vec<MenuEntry>>, std::collections::BTreeSet<String>) {
        let resource = knot_model::commands::resource::command_resource(
            &row.uri,
            row.kind,
            &self.workspace_roots(),
        );
        let condition = self.view_scope(view, resource.map(|resource| resource.kind), cx);
        let groups = Self::location_groups(
            MenuLocation::Resource,
            MenuScope {
                view: Some(view),
                contexts: &[],
                condition: Some(&condition),
            },
            cx,
        );
        (groups, Self::unavailable_commands(&condition, cx))
    }

    /// Open the menu of tab `tab` at `position`. It takes focus, which returns
    /// to the active surface when it closes; the clicked tab stays as it was.
    pub(super) fn open_tab_menu(
        &mut self,
        pane: PaneId,
        tab: TabId,
        position: Point<Pixels>,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_surface_menu(MenuLocation::Tab, pane, tab, position, native_window, cx);
    }

    /// Open the content menu of the active tab of `pane` at `position`, when
    /// it shows an editor or a terminal.
    pub(super) fn open_content_menu(
        &mut self,
        pane: PaneId,
        position: Point<Pixels>,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self
            .workbench
            .read(cx)
            .pane(pane)
            .map(|pane| pane.active_tab_id());
        if let Some(tab) = tab {
            self.open_surface_menu(
                MenuLocation::Content,
                pane,
                tab,
                position,
                native_window,
                cx,
            );
        }
    }

    fn open_surface_menu(
        &mut self,
        location: MenuLocation,
        pane: PaneId,
        tab: TabId,
        position: Point<Pixels>,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.capture_tab_target(pane, tab, cx) else {
            return;
        };
        let groups = self.menu_groups(location, &target, cx);
        if groups.is_empty() {
            return;
        }
        let unavailable = Self::unavailable_commands(
            &Self::context_scope(&target, self.key_contexts().clone(), cx),
            cx,
        );
        let bindings = Self::shown_bindings(&target, cx);
        let window = cx.entity().downgrade();
        let groups = groups
            .into_iter()
            .map(|group| {
                group
                    .into_iter()
                    .map(|entry| {
                        let window = window.clone();
                        let target = target.clone();
                        let row = MenuRow {
                            icons: false,
                            checks: false,
                            checked: false,
                            icon: entry.icon.clone(),
                            title: entry.title.clone(),
                            keys: bindings.get(&entry.command).cloned(),
                            disabled: unavailable.contains(&entry.command),
                            busy: false,
                        };
                        popup_menu::MenuEntry::new(row, move |cx| {
                            let command = knot_protocol::Command {
                                name: entry.command.clone().into(),
                                arguments: entry.arguments.clone(),
                            };
                            let target = target.clone();
                            let _ = window
                                .update(cx, |this, cx| this.dispatch_command(command, target, cx));
                        })
                    })
                    .collect()
            })
            .collect();
        let menu = PopupMenu::open(
            native_window,
            cx,
            position,
            groups,
            None,
            Self::close_surface_menu,
        );
        self.surface_menu = Some(menu);
        self.set_focus(Focus::Popup, cx);
        cx.notify();
    }

    fn close_surface_menu(&mut self, cx: &mut Context<Self>) {
        if self.surface_menu.take().is_some() {
            self.close_popup_focus(cx);
            cx.notify();
        }
    }
}

/// `workbench.show-context-menu`: open the menu of the focused surface: a
/// tree's selected row, or an editor's content menu at the caret.
#[crate::app::commands::declarations::command("workbench.show-context-menu", title = "Show Context Menu", description = "Show the context menu of the focused tree row or editor.", id = SHOW_CONTEXT_MENU_COMMAND, participant = Workbench)]
pub(crate) async fn show_context_menu(
    context: crate::app::commands::declarations::CommandContext,
    (): (),
) -> Result<(), knot_protocol::CommandOutcome> {
    use crate::app::workbench::ExtensionView;
    use knot_protocol::CommandOutcome;
    context
        .foreground(|target, cx| {
            let tab = target
                .tab
                .filter(|_| target.focused)
                .ok_or(CommandOutcome::Unavailable)?;
            let window = target
                .native_window(cx)
                .ok_or(CommandOutcome::Unavailable)?;
            let product = target.window.clone();
            let opened = match target.command_view(cx) {
                Some(CommandView::Extension(ExtensionView::Tree(tree))) => window
                    .update(cx, |_, window, cx| {
                        tree.update(cx, |tree, cx| tree.open_selected_context_menu(window, cx))
                    })
                    .map_err(|_| CommandOutcome::InvalidTarget)?,
                Some(CommandView::Editor(view)) => window
                    .update(cx, |_, window, cx| {
                        let position = view.read(cx).caret_menu_position(window, cx);
                        product
                            .update(cx, |product, cx| {
                                product.open_content_menu(tab.pane, position, window, cx);
                                product.surface_menu.is_some()
                            })
                            .unwrap_or(false)
                    })
                    .map_err(|_| CommandOutcome::InvalidTarget)?,
                _ => false,
            };
            opened.then_some(()).ok_or(CommandOutcome::Unavailable)
        })
        .await
}

/// `workbench.show-tool-options`: open the options menu (⋮) of the focused
/// tool window below its button.
#[crate::app::commands::declarations::command("workbench.show-tool-options", title = "Show Tool Window Options", description = "Show the options menu of the focused tool window.", id = SHOW_TOOL_OPTIONS_COMMAND, participant = Workbench)]
pub(crate) async fn show_tool_options(
    context: crate::app::commands::declarations::CommandContext,
    (): (),
) -> Result<(), knot_protocol::CommandOutcome> {
    use knot_protocol::CommandOutcome;
    context
        .foreground(|target, cx| {
            let tab = target
                .tab
                .filter(|_| target.focused)
                .ok_or(CommandOutcome::Unavailable)?;
            let window = target
                .native_window(cx)
                .ok_or(CommandOutcome::Unavailable)?;
            let product = target.window.clone();
            let opened = window
                .update(cx, |_, window, cx| {
                    product
                        .update(cx, |product, cx| {
                            product.open_pane_tool_menu(tab.pane, window, cx)
                        })
                        .unwrap_or(false)
                })
                .map_err(|_| CommandOutcome::InvalidTarget)?;
            opened.then_some(()).ok_or(CommandOutcome::Unavailable)
        })
        .await
}
