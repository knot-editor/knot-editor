//! Painting of the graph that runs down a tree's rows, one row's part at a
//! time.

use gpui::*;

use super::super::convert::ThemePaint as _;
use super::super::design_system;
use super::super::theme::theme;
use crate::app::zoom;
use knot_protocol::TreeGraph;

/// The width of a row's graph in pixels at 100% zoom: the lanes it uses, up
/// to the cap.
pub(super) fn width(graph: &TreeGraph) -> f32 {
    let last = graph
        .above
        .iter()
        .chain(&graph.below)
        .flat_map(|line| [line.from, line.to])
        .fold(graph.dot.lane, u16::max);
    (usize::from(last) + 1).min(design_system::graph::MAX_LANES) as f32
        * design_system::graph::LANE_WIDTH
}

/// Where a lane's center lies in the graph, in pixels at 100% zoom.
fn lane_center(lane: u16) -> f32 {
    (f32::from(lane) + 0.5) * design_system::graph::LANE_WIDTH
}

/// A row's part of the graph, over the full height of its parent, `left`
/// pixels from its edge at 100% zoom, in the tree's `index`th row. Lanes past the cap are cut off.
pub(super) fn element(graph: TreeGraph, index: usize, left: f32) -> impl IntoElement {
    let lanes = width(&graph);
    let painted = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            // Rows meet at whole device pixels, so their lines join.
            let bounds = window.pixel_snap_bounds(bounds);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                paint(&graph, bounds, window, cx);
            });
        },
    )
    .size_full();
    div()
        .debug_selector(move || format!("extension-tree-graph-{index}"))
        .absolute()
        .top_0()
        .h_full()
        .left(zoom::rems(left))
        .w(zoom::rems(lanes))
        .child(painted)
}

fn paint(graph: &TreeGraph, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let theme = theme(cx);
    let middle = bounds.center().y;
    let x = |lane| bounds.left() + zoom::scaled(lane_center(lane), cx);
    let halves = [
        (&graph.above, bounds.top(), middle),
        (&graph.below, middle, bounds.bottom()),
    ];
    for (lines, top, bottom) in halves {
        for line in lines {
            let (from, to) = (point(x(line.from), top), point(x(line.to), bottom));
            let mut path = PathBuilder::stroke(zoom::scaled(design_system::graph::LINE_WIDTH, cx));
            path.move_to(from);
            if line.from == line.to {
                path.line_to(to);
            } else {
                // Upright at both ends, so the halves of a line join smoothly.
                let bend = (top + bottom) / 2.;
                path.cubic_bezier_to(to, point(from.x, bend), point(to.x, bend));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, theme.paint_color(&line.color));
            }
        }
    }
    let radius = zoom::scaled(design_system::graph::DOT_SIZE / 2., cx);
    let center = point(x(graph.dot.lane), middle);
    window.paint_quad(
        fill(
            Bounds::centered_at(center, size(radius * 2., radius * 2.)),
            theme.paint_color(&graph.dot.color),
        )
        .corner_radii(radius),
    );
}

#[cfg(test)]
mod tests {
    use super::{design_system, width};
    use knot_protocol::{TreeGraph, TreeGraphDot, TreeGraphLine};

    #[test]
    fn a_graph_is_as_wide_as_its_lanes_up_to_the_cap() {
        use design_system::graph::{LANE_WIDTH, MAX_LANES};
        let mut graph = TreeGraph {
            dot: TreeGraphDot {
                lane: 0,
                color: "graph.color0".into(),
            },
            above: Vec::new(),
            below: Vec::new(),
        };
        assert_eq!(width(&graph), LANE_WIDTH);
        graph.below.push(TreeGraphLine {
            from: 0,
            to: 2,
            color: "graph.color1".into(),
        });
        assert_eq!(width(&graph), 3. * LANE_WIDTH);
        graph.dot.lane = u16::MAX;
        assert_eq!(width(&graph), MAX_LANES as f32 * LANE_WIDTH);
    }
}
