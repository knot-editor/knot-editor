//! Versioned window layouts shared by native window hot exit and extension
//! sessions.
//!
//! A layout records window geometry, the center's split tree, each tool
//! window's slot, state, sizes, and split tree, ordered tabs and the selected
//! tab per pane, the focused pane, and each editor tab's view state. It never
//! contains pane, tab, view, or window handles. Every tab records only what
//! its kind needs to recreate a presentation in the same position: a document
//! tab its document identity, resource URI, and explicit language, and a
//! terminal tab its shell's working directory. A fixed tool window records no
//! tabs, since its tab is the tool itself.
//!
//! Restoring plans a pruned arrangement in one place for both restorers:
//! unresolved documents, unregistered or repeated tool windows, tabs the
//! window does not allow, and repeated documents within a pane are dropped,
//! then empty panes and one-child splits collapse.

use serde::{Deserialize, Serialize};

use crate::{
    editor::EditorViewState,
    workbench::{
        Area, Arrangement, PlanNode, Rect, Slot, SplitDirection, ToolArrangement, ToolFrameId,
        ToolKind, Workbench, WorkbenchLayout, WorkbenchTab,
    },
};

pub const WINDOW_LAYOUT_VERSION: u32 = 5;

/// Maps a document tab's identity and URI to a live document.
type Resolve<'a, D> = dyn FnMut(Option<&str>, Option<&str>) -> Option<D> + 'a;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowLayout {
    pub version: u32,
    pub geometry: Option<WindowGeometry>,
    pub center: Option<LayoutNode>,
    pub tools: Vec<LayoutTool>,
    /// Index of the focused pane among the center's panes and the container
    /// tool windows' panes, in layout order.
    pub focused: Option<usize>,
}

impl knot_protocol::declarations::HostSuccess for WindowLayout {
    fn encode(
        self,
    ) -> Result<knot_protocol::declarations::EncodedValue, knot_protocol::declarations::DecodeError>
    {
        knot_protocol::declarations::encode_json(self)
    }
}

/// One tool window: where it docks, whether it shows and has a stripe
/// button, its size and share of its side, and a container's split tree.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct LayoutTool {
    pub tool: String,
    pub slot: Slot,
    pub shown: bool,
    pub sidebar: bool,
    pub size: f32,
    pub share: f32,
    pub root: Option<LayoutNode>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LayoutNode {
    Pane {
        selected: usize,
        tabs: Vec<LayoutTab>,
    },
    Split {
        direction: SplitDirection,
        /// The fraction of the split's extent given to `first`.
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

impl LayoutNode {
    fn tabs(&self, visit: &mut impl FnMut(&LayoutTab)) {
        match self {
            Self::Pane { tabs, .. } => tabs.iter().for_each(&mut *visit),
            Self::Split { first, second, .. } => {
                first.tabs(visit);
                second.tabs(visit);
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LayoutTab {
    Document {
        document: Option<String>,
        uri: Option<String>,
        view: EditorViewState,
        /// The document's explicit language; detected languages are not
        /// recorded, so restoration detects them again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        /// The values scoped to exactly this document, by setting key.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        settings: std::collections::BTreeMap<String, serde_json::Value>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    Terminal {
        /// The shell's working directory as a file URI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory: Option<String>,
        /// The label its tab shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
}

fn is_false(value: &bool) -> bool {
    !value
}

impl LayoutTab {
    pub fn is_pinned(&self) -> bool {
        match self {
            Self::Document { pinned, .. } | Self::Terminal { pinned, .. } => *pinned,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowState {
    Windowed,
    Maximized,
    Fullscreen,
}

/// Logical window bounds, presentation state, and the display it was on.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub state: WindowState,
    pub display: Option<String>,
}

impl WindowGeometry {
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Transported JSON numbers are doubles; offsets and indices decode from their
/// integral values.
fn integral(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0. && (0. ..=u64::MAX as f64).contains(&float) => {
                Value::from(float as u64)
            }
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(integral).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, integral(value)))
                .collect(),
        ),
        other => other,
    }
}

impl WindowLayout {
    /// Decode a stored layout. An unsupported version or invalid shape yields
    /// `None`, so callers fall back to their layout-free arrangement.
    pub fn decode(value: &serde_json::Value) -> Option<Self> {
        let value = integral(value.clone());
        if value.get("version").and_then(serde_json::Value::as_u64)
            != Some(u64::from(WINDOW_LAYOUT_VERSION))
        {
            return None;
        }
        let layout: Self = serde_json::from_value(value).ok()?;
        let sizes_valid = layout
            .tools
            .iter()
            .all(|tool| tool.size.is_finite() && tool.share.is_finite());
        let geometry = layout.geometry.as_ref().is_none_or(|geometry| {
            [geometry.x, geometry.y, geometry.width, geometry.height]
                .iter()
                .all(|value| value.is_finite())
                && geometry.width > 0.
                && geometry.height > 0.
        });
        (sizes_valid && geometry).then_some(layout)
    }

    /// Capture a workbench with its window geometry. `record` reports what
    /// recreates a tab, or `None` for a tab that is not recorded.
    pub fn capture(
        workbench: &Workbench,
        geometry: Option<WindowGeometry>,
        mut record: impl FnMut(&WorkbenchTab) -> Option<LayoutTab>,
    ) -> Self {
        fn node(
            layout: &WorkbenchLayout,
            workbench: &Workbench,
            record: &mut dyn FnMut(&WorkbenchTab) -> Option<LayoutTab>,
        ) -> LayoutNode {
            match layout {
                WorkbenchLayout::Pane(id) => {
                    let pane = workbench.pane(*id).expect("layout panes are live");
                    // Tabs that are not recorded, such as diffs, leave no gap
                    // in the selection index.
                    let (ids, tabs): (Vec<_>, Vec<_>) = pane
                        .tabs()
                        .iter()
                        .filter_map(|tab| record(tab).map(|recorded| (tab.id(), recorded)))
                        .unzip();
                    LayoutNode::Pane {
                        selected: ids
                            .iter()
                            .position(|id| *id == pane.active_tab_id())
                            .unwrap_or_default(),
                        tabs,
                    }
                }
                WorkbenchLayout::Split {
                    direction,
                    ratio,
                    first,
                    second,
                } => LayoutNode::Split {
                    direction: *direction,
                    ratio: *ratio,
                    first: Box::new(node(first, workbench, record)),
                    second: Box::new(node(second, workbench, record)),
                },
            }
        }
        let tools = workbench
            .areas()
            .into_iter()
            .filter_map(|area| match area {
                Area::Tool(id) => workbench.tool(id),
                Area::Center => None,
            })
            .map(|tool| LayoutTool {
                tool: tool.stable_id.clone(),
                slot: tool.slot(),
                shown: tool.is_shown(),
                sidebar: tool.on_sidebar(),
                size: tool.size(),
                share: tool.share(),
                root: (tool.kind() == ToolKind::Container)
                    .then(|| {
                        workbench
                            .area_layout(Area::Tool(tool.id))
                            .map(|layout| node(layout, workbench, &mut record))
                    })
                    .flatten(),
            })
            .collect();
        let recorded = workbench
            .areas()
            .into_iter()
            .filter(|area| match area {
                Area::Center => true,
                Area::Tool(id) => workbench
                    .tool(*id)
                    .is_some_and(|tool| tool.kind() == ToolKind::Container),
            })
            .flat_map(|area| workbench.area_panes(area))
            .collect::<Vec<_>>();
        Self {
            version: WINDOW_LAYOUT_VERSION,
            geometry,
            center: workbench
                .area_layout(Area::Center)
                .map(|layout| node(layout, workbench, &mut record)),
            tools,
            focused: workbench
                .focused_pane_id()
                .and_then(|focused| recorded.iter().position(|pane| *pane == focused)),
        }
    }

    /// The roots of the center and the container tool windows.
    fn roots(&self) -> impl Iterator<Item = &LayoutNode> {
        self.center
            .iter()
            .chain(self.tools.iter().filter_map(|tool| tool.root.as_ref()))
    }

    /// Distinct document references of this layout's document tabs, as
    /// identity and URI, in layout order.
    pub fn documents(&self) -> Vec<(Option<String>, Option<String>)> {
        let mut documents = Vec::new();
        for root in self.roots() {
            root.tabs(&mut |tab| {
                if let LayoutTab::Document { document, uri, .. } = tab {
                    let reference = (document.clone(), uri.clone());
                    if !documents.contains(&reference) {
                        documents.push(reference);
                    }
                }
            });
        }
        documents
    }

    /// Plan the pruned arrangement of this layout. `resolve` maps a document
    /// tab's identity and URI to a live document; `tool` maps a stable tool
    /// ID to the tool window registered in the destination window and its
    /// kind.
    pub fn plan<D: Copy + PartialEq>(
        &self,
        mut resolve: impl FnMut(Option<&str>, Option<&str>) -> Option<D>,
        tool: impl Fn(&str) -> Option<(ToolFrameId, ToolKind)>,
    ) -> Arrangement<PlannedTab<D>> {
        struct Pruning<'a, D> {
            resolve: &'a mut Resolve<'a, D>,
            /// Whether the window being planned is a container, which takes
            /// terminals only.
            container: bool,
            pane: usize,
            focused: Option<usize>,
        }
        fn prune<D: Copy + PartialEq>(
            node: &LayoutNode,
            state: &mut Pruning<'_, D>,
        ) -> Option<PlanNode<PlannedTab<D>>> {
            match node {
                LayoutNode::Pane { selected, tabs } => {
                    let index = state.pane;
                    state.pane += 1;
                    let mut planned = Vec::new();
                    let mut selection = 0;
                    let mut pinned = 0;
                    // Pinned tabs come first, whatever order the record has.
                    let ordered = tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, tab)| tab.is_pinned())
                        .chain(tabs.iter().enumerate().filter(|(_, tab)| !tab.is_pinned()));
                    for (position, tab) in ordered {
                        if state.container && !matches!(tab, LayoutTab::Terminal { .. }) {
                            continue;
                        }
                        let kept = match tab {
                            LayoutTab::Document {
                                document,
                                uri,
                                view,
                                language,
                                settings,
                                ..
                            } => (state.resolve)(document.as_deref(), uri.as_deref())
                                .filter(|resolved| {
                                    !planned.iter().any(|tab| {
                                        matches!(tab, PlannedTab::Document { document, .. } if document == resolved)
                                    })
                                })
                                .map(|document| PlannedTab::Document {
                                    document,
                                    view: view.clone(),
                                    language: language.clone(),
                                    settings: settings.clone(),
                                }),
                            LayoutTab::Terminal {
                                directory, name, ..
                            } => Some(PlannedTab::Terminal {
                                directory: directory
                                    .as_deref()
                                    .and_then(|uri| url::Url::parse(uri).ok())
                                    .and_then(|url| url.to_file_path().ok()),
                                name: name.clone(),
                            }),
                        };
                        if let Some(kept) = kept {
                            if position == *selected {
                                selection = planned.len();
                            }
                            pinned += usize::from(tab.is_pinned());
                            planned.push(kept);
                        }
                    }
                    if planned.is_empty() {
                        return None;
                    }
                    Some(PlanNode::Pane {
                        selected: selection,
                        focused: state.focused == Some(index),
                        pinned,
                        tabs: planned,
                    })
                }
                LayoutNode::Split {
                    direction,
                    ratio,
                    first,
                    second,
                } => match (prune(first, state), prune(second, state)) {
                    (Some(first), Some(second)) => Some(PlanNode::Split {
                        direction: *direction,
                        ratio: *ratio,
                        first: Box::new(first),
                        second: Box::new(second),
                    }),
                    (Some(remaining), None) | (None, Some(remaining)) => Some(remaining),
                    (None, None) => None,
                },
            }
        }
        let mut state = Pruning {
            resolve: &mut resolve,
            container: false,
            pane: 0,
            focused: self.focused,
        };
        let center = self
            .center
            .as_ref()
            .and_then(|root| prune(root, &mut state));
        let mut seen = Vec::new();
        let mut tools = Vec::new();
        for stored in &self.tools {
            let Some((id, kind)) = tool(&stored.tool) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            state.container = kind == ToolKind::Container;
            let root = if state.container {
                stored
                    .root
                    .as_ref()
                    .and_then(|root| prune(root, &mut state))
            } else {
                None
            };
            tools.push(ToolArrangement {
                tool: id,
                slot: stored.slot,
                shown: stored.shown,
                sidebar: stored.sidebar,
                size: stored.size,
                share: stored.share,
                root,
            });
        }
        Arrangement { center, tools }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlannedTab<D> {
    Document {
        document: D,
        view: EditorViewState,
        language: Option<String>,
        settings: std::collections::BTreeMap<String, serde_json::Value>,
    },
    /// A fresh shell, started in `directory` when it still exists.
    Terminal {
        directory: Option<std::path::PathBuf>,
        /// The name set with Rename Session, when there is one.
        name: Option<String>,
    },
}

/// A connected display: its persisted identity and logical bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayArea {
    pub uuid: Option<String>,
    pub bounds: Rect,
}

/// Height of the strip a window must keep on a display so its title bar can
/// still be grabbed, and the minimum reachable width of that strip.
const TITLE_BAR_HEIGHT: f32 = 28.;
const TITLE_BAR_REACH: f32 = 80.;

/// Fit saved bounds to the connected displays. Bounds are kept when enough of
/// their title bar lies on some display; otherwise the window is sized to fit
/// and centered on its saved display, or else on the primary display. Returns
/// the bounds and the index of the display they were fitted to, if any.
pub fn fit_to_displays(
    saved: &WindowGeometry,
    displays: &[DisplayArea],
    primary: Option<usize>,
) -> (Rect, Option<usize>) {
    let bounds = saved.rect();
    let title = Rect {
        height: TITLE_BAR_HEIGHT.min(bounds.height),
        ..bounds
    };
    let reachable = displays.iter().position(|display| {
        title.intersection(&display.bounds).is_some_and(|visible| {
            visible.width >= TITLE_BAR_REACH.min(bounds.width)
                && visible.height >= title.height.min(TITLE_BAR_HEIGHT / 2.)
        })
    });
    if let Some(index) = reachable {
        return (bounds, Some(index));
    }
    let target = saved
        .display
        .as_ref()
        .and_then(|uuid| {
            displays
                .iter()
                .position(|display| display.uuid.as_ref() == Some(uuid))
        })
        .or(primary)
        .or((!displays.is_empty()).then_some(0));
    let Some(index) = target else {
        return (bounds, None);
    };
    let area = displays[index].bounds;
    let width = bounds.width.min(area.width);
    let height = bounds.height.min(area.height);
    (
        Rect {
            x: area.x + (area.width - width) / 2.,
            y: area.y + (area.height - height) / 2.,
            width,
            height,
        },
        Some(index),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{DocumentId, TerminalSessionId};
    use serde_json::json;

    fn view(caret: usize) -> EditorViewState {
        EditorViewState {
            anchor: caret,
            caret,
            top: 0,
            scroll_x: 0.,
            folds: Vec::new(),
        }
    }

    fn document(id: &str) -> serde_json::Value {
        json!({ "kind": "document", "document": id, "uri": null,
                "view": { "anchor": 1, "caret": 1, "top": 0, "scrollX": 0 } })
    }

    fn layout(
        center: serde_json::Value,
        tools: serde_json::Value,
        focused: Option<usize>,
    ) -> WindowLayout {
        WindowLayout::decode(&json!({
            "version": 5,
            "geometry": null,
            "center": center,
            "tools": tools,
            "focused": focused,
        }))
        .unwrap()
    }

    fn resolve(document: Option<&str>, uri: Option<&str>) -> Option<u32> {
        match (document, uri) {
            (Some("a"), _) => Some(1),
            (Some("b"), _) => Some(2),
            (_, Some("mem://c")) => Some(3),
            _ => None,
        }
    }

    fn tool_window(
        tool: &str,
        slot: &str,
        shown: bool,
        root: serde_json::Value,
    ) -> serde_json::Value {
        json!({ "tool": tool, "slot": slot, "shown": shown, "sidebar": true,
                "size": 240, "share": 0.5, "root": root })
    }

    fn terminals() -> serde_json::Value {
        json!({ "kind": "pane", "selected": 0, "tabs": [{ "kind": "terminal" }] })
    }

    /// Fixed tool windows are `ToolFrameId`s the test registers; containers
    /// are the tool IDs ending in `.terminal`.
    fn tool_ids() -> (Workbench, impl Fn(&str) -> Option<(ToolFrameId, ToolKind)>) {
        let mut workbench = Workbench::empty();
        let ids = [
            ("knot.explorer", ToolKind::Fixed),
            ("knot.other", ToolKind::Fixed),
            ("knot.terminal", ToolKind::Container),
        ]
        .map(|(name, kind)| {
            (
                name,
                workbench.register_tool(name, name, Slot::LeftTop, kind),
                kind,
            )
        });
        let lookup = move |name: &str| {
            ids.iter()
                .find(|(stable, _, _)| *stable == name)
                .map(|(_, id, kind)| (*id, *kind))
        };
        (workbench, lookup)
    }

    #[test]
    fn layouts_round_trip_through_json() {
        let original = layout(
            json!({ "kind": "split", "direction": "horizontal", "ratio": 0.25,
                    "first": { "kind": "pane", "selected": 0, "tabs": [document("b")] },
                    "second": { "kind": "pane", "selected": 1,
                                "tabs": [document("a"),
                                         { "kind": "terminal", "directory": "file:///work/",
                                           "pinned": true },
                                         { "kind": "terminal" },
                                         { "kind": "document", "document": "b", "uri": null,
                                           "language": "rust",
                                           "settings": { "editor.softWrap": true },
                                           "view": { "anchor": 0, "caret": 0, "top": 0, "scrollX": 0 } }] } }),
            json!([
                tool_window("knot.explorer", "leftTop", true, json!(null)),
                tool_window("knot.terminal", "bottomLeft", false, terminals()),
            ]),
            Some(1),
        );
        let encoded = serde_json::to_value(&original).unwrap();
        assert_eq!(WindowLayout::decode(&encoded).unwrap(), original);
        // Extension transport delivers every number as a double.
        let doubles: serde_json::Value =
            serde_json::from_str(&encoded.to_string().replace(":1,", ":1.0,")).unwrap();
        assert_eq!(WindowLayout::decode(&doubles).unwrap(), original);
        let payload = encoded.to_string();
        // Only an explicit language and pinned tabs are recorded.
        assert_eq!(payload.matches("\"language\"").count(), 1);
        assert_eq!(payload.matches("\"settings\"").count(), 1);
        assert_eq!(payload.matches("\"pinned\"").count(), 1);
        for forbidden in ["pane\":", "tab\":", "window\":", "presentation"] {
            assert!(!payload.contains(forbidden), "layout leaks {forbidden}");
        }
    }

    #[test]
    fn unsupported_versions_and_invalid_shapes_are_ignored() {
        let valid = serde_json::to_value(layout(
            json!(null),
            json!([tool_window("knot.explorer", "leftTop", true, json!(null))]),
            None,
        ))
        .unwrap();
        let mut infinite = valid.clone();
        infinite["tools"][0]["size"] = json!(f64::INFINITY);
        let mut unknown_slot = valid.clone();
        unknown_slot["tools"][0]["slot"] = json!("middle");
        for invalid in [
            json!({ "version": 2, "root": null, "focused": null, "geometry": null,
                    "docks": { "left": { "size": 240, "visible": true, "root": null } } }),
            json!("layout"),
            json!({ "version": 5, "center": { "kind": "window" }, "focused": null,
                    "geometry": null, "tools": [] }),
            json!({ "version": 5, "center": null, "focused": null, "geometry": null }),
            json!({ "version": 5, "center": null, "focused": null, "tools": [],
                    "geometry": { "x": 0, "y": 0, "width": 0, "height": 10,
                                  "state": "windowed", "display": null } }),
            infinite,
            unknown_slot,
        ] {
            assert_eq!(WindowLayout::decode(&invalid), None, "{invalid}");
        }
        assert!(WindowLayout::decode(&valid).is_some());
    }

    #[test]
    fn pruning_drops_unknown_tools_unmatched_documents_duplicates_and_misplaced_kinds() {
        let layout = layout(
            json!({ "kind": "pane", "selected": 3, "tabs": [
                document("a"), document("missing"), document("a"),
                { "kind": "document", "document": null, "uri": "mem://c",
                  "language": "rust", "settings": { "editor.tabSize": 2 },
                  "view": { "anchor": 0, "caret": 0, "top": 0, "scrollX": 0 } },
                { "kind": "terminal" },
                { "kind": "terminal", "directory": "file:///work/", "name": "build" },
                { "kind": "terminal", "directory": "not a uri" },
            ] }),
            json!([
                tool_window("knot.explorer", "leftTop", true, json!(null)),
                tool_window("gone.tool", "leftBottom", true, json!(null)),
                tool_window("knot.explorer", "rightTop", true, json!(null)),
                tool_window(
                    "knot.terminal",
                    "bottomLeft",
                    true,
                    json!({
                    "kind": "split", "direction": "vertical", "ratio": 0.3,
                    "first": { "kind": "pane", "selected": 1, "tabs": [
                        document("a"), { "kind": "terminal" },
                    ] },
                    "second": { "kind": "pane", "selected": 0, "tabs": [document("b")] } })
                ),
            ]),
            Some(1),
        );
        let (_workbench, lookup) = tool_ids();
        let plan = layout.plan(resolve, lookup);
        assert_eq!(
            plan.center,
            Some(PlanNode::Pane {
                selected: 1,
                focused: false,
                pinned: 0,
                tabs: vec![
                    PlannedTab::Document {
                        document: 1,
                        view: view(1),
                        language: None,
                        settings: Default::default(),
                    },
                    PlannedTab::Document {
                        document: 3,
                        view: view(0),
                        language: Some("rust".into()),
                        settings: [("editor.tabSize".to_owned(), json!(2))].into(),
                    },
                    PlannedTab::Terminal {
                        directory: None,
                        name: None
                    },
                    PlannedTab::Terminal {
                        directory: url::Url::parse("file:///work/")
                            .unwrap()
                            .to_file_path()
                            .ok(),
                        name: Some("build".into()),
                    },
                    PlannedTab::Terminal {
                        directory: None,
                        name: None
                    },
                ],
            })
        );
        // Unregistered and repeated windows are dropped; a container keeps
        // only its terminals and collapses what empties.
        let kept = plan
            .tools
            .iter()
            .map(|tool| (tool.slot, tool.root.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            kept,
            [
                (Slot::LeftTop, None),
                (
                    Slot::BottomLeft,
                    Some(PlanNode::Pane {
                        selected: 0,
                        // Focus counts panes across the center and containers.
                        focused: true,
                        pinned: 0,
                        tabs: vec![PlannedTab::Terminal {
                            directory: None,
                            name: None
                        }],
                    })
                ),
            ]
        );
        assert!(plan.tools[1].shown && plan.tools[1].sidebar);
        assert_eq!(plan.tools[1].size, 240.);
    }

    #[test]
    fn pinned_tabs_plan_first_and_count_only_kept_tabs() {
        let layout = layout(
            json!({ "kind": "pane", "selected": 2, "tabs": [
                document("a"),
                { "kind": "terminal", "pinned": true },
                { "kind": "document", "document": "missing", "uri": null, "pinned": true,
                  "view": { "anchor": 0, "caret": 0, "top": 0, "scrollX": 0 } },
                { "kind": "document", "document": "b", "uri": null, "pinned": true,
                  "view": { "anchor": 0, "caret": 0, "top": 0, "scrollX": 0 } },
            ] }),
            json!([]),
            Some(0),
        );
        let Some(PlanNode::Pane {
            pinned,
            selected,
            tabs,
            ..
        }) = layout.plan(resolve, |_| None).center
        else {
            panic!("expected a pane");
        };
        assert_eq!(pinned, 2);
        assert_eq!(
            tabs[0],
            PlannedTab::Terminal {
                directory: None,
                name: None
            }
        );
        assert!(matches!(tabs[1], PlannedTab::Document { document: 2, .. }));
        assert!(matches!(tabs[2], PlannedTab::Document { document: 1, .. }));
        // The selected tab was pruned, so the first kept tab is selected.
        assert_eq!(selected, 0);
    }

    #[test]
    fn pruning_collapses_empty_panes_and_nested_one_child_splits() {
        let layout = layout(
            json!({ "kind": "split", "direction": "vertical", "ratio": 0.5,
                    "first": { "kind": "split", "direction": "horizontal", "ratio": 0.5,
                               "first": { "kind": "pane", "selected": 0,
                                          "tabs": [document("missing")] },
                               "second": { "kind": "split", "direction": "vertical", "ratio": 0.5,
                                           "first": { "kind": "pane", "selected": 9,
                                                      "tabs": [document("b")] },
                                           "second": { "kind": "pane", "selected": 0,
                                                       "tabs": [] } } },
                    "second": { "kind": "pane", "selected": 0, "tabs": [] } }),
            json!([tool_window("knot.explorer", "leftTop", true, json!(null))]),
            Some(7),
        );
        let plan = layout.plan(resolve, |_| None);
        assert_eq!(
            plan.center,
            Some(PlanNode::Pane {
                selected: 0,
                // An out-of-range focus marks no pane; the installer falls back.
                focused: false,
                pinned: 0,
                tabs: vec![PlannedTab::Document {
                    document: 2,
                    view: view(1),
                    language: None,
                    settings: Default::default(),
                }],
            })
        );
        assert!(plan.tools.is_empty());
    }

    #[test]
    fn capture_leaves_no_selection_gap_for_unrecorded_tabs() {
        let mut workbench = Workbench::empty();
        let (pane, _) = workbench.open_document_in_center(DocumentId::new(1));
        workbench.open_tab_for_document(pane, DocumentId::new(2));
        let last = workbench
            .open_tab_for_document(pane, DocumentId::new(3))
            .unwrap();
        workbench.activate_tab(pane, last);
        let captured = WindowLayout::capture(&workbench, None, |tab| {
            (tab.document_id() != Some(DocumentId::new(2))).then(terminal)
        });
        assert_eq!(
            captured.center,
            Some(LayoutNode::Pane {
                selected: 1,
                tabs: vec![terminal(), terminal()],
            })
        );
    }

    #[test]
    fn captured_focus_counts_container_panes() {
        let mut workbench = Workbench::empty();
        workbench.open_document_in_center(DocumentId::new(1));
        workbench.register_tool("fixed", "Fixed", Slot::LeftTop, ToolKind::Fixed);
        let container =
            workbench.register_tool("shells", "Shells", Slot::BottomLeft, ToolKind::Container);
        let (pane, _) = workbench
            .open_terminal_in_tool(container, TerminalSessionId(1))
            .unwrap();
        workbench.focus_pane(pane);
        let captured = WindowLayout::capture(&workbench, None, |_| Some(terminal()));
        assert_eq!(captured.focused, Some(1));
        assert_eq!(captured.tools[0].root, None);
        assert!(captured.tools[1].root.is_some());
    }

    fn terminal() -> LayoutTab {
        LayoutTab::Terminal {
            directory: None,
            name: None,
            pinned: false,
        }
    }

    fn display(uuid: &str, x: f32, y: f32, width: f32, height: f32) -> DisplayArea {
        DisplayArea {
            uuid: Some(uuid.into()),
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
        }
    }

    fn saved(x: f32, y: f32, width: f32, height: f32, display: Option<&str>) -> WindowGeometry {
        WindowGeometry {
            x,
            y,
            width,
            height,
            state: WindowState::Windowed,
            display: display.map(Into::into),
        }
    }

    #[test]
    fn saved_bounds_stay_while_their_title_bar_is_reachable() {
        let displays = [
            display("main", 0., 0., 1440., 900.),
            display("side", 1440., 0., 1920., 1080.),
        ];
        let partly = saved(1300., 40., 1000., 700., Some("side"));
        assert_eq!(
            fit_to_displays(&partly, &displays, Some(0)),
            (partly.rect(), Some(0))
        );
        // Only the bottom edge remains visible: the title bar is off screen.
        let hidden = saved(100., -680., 1000., 700., Some("main"));
        assert_eq!(
            fit_to_displays(&hidden, &displays, Some(1)),
            (
                Rect {
                    x: 220.,
                    y: 100.,
                    width: 1000.,
                    height: 700.
                },
                Some(0)
            )
        );
    }

    #[test]
    fn disconnected_displays_center_a_fitted_window_on_the_primary_display() {
        let displays = [display("laptop", 0., 0., 1280., 800.)];
        let geometry = saved(3000., 200., 1600., 1000., Some("external"));
        assert_eq!(
            fit_to_displays(&geometry, &displays, Some(0)),
            (
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 1280.,
                    height: 800.
                },
                Some(0)
            )
        );
        let small = saved(3000., 200., 600., 400., None);
        assert_eq!(
            fit_to_displays(&small, &displays, None),
            (
                Rect {
                    x: 340.,
                    y: 200.,
                    width: 600.,
                    height: 400.
                },
                Some(0)
            )
        );
        assert_eq!(fit_to_displays(&small, &[], None), (small.rect(), None));
    }
}
