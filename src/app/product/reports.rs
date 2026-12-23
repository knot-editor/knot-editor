//! The extension startup and memory reports: read-only Markdown in a center
//! tab the window owns, one per report.
//!
//! The startup report follows the retained report; the memory report's
//! toolbar Refresh button re-reads the heap statistics. A report tab is a
//! composite with no owner, so it is never persisted and closing it never
//! asks.

use super::*;
use crate::app::composite_view::{CompositeTab, CompositeView};
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, MemberSpec, ToolbarButton};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Report {
    Startup,
    Memory,
}

impl Report {
    fn title(self) -> &'static str {
        match self {
            Self::Startup => STARTUP_REPORT_TITLE,
            Self::Memory => EXTENSION_MEMORY_TITLE,
        }
    }

    fn text(self, cx: &App) -> String {
        match self {
            Self::Startup => super::super::extensions::host::startup_report_text(cx),
            Self::Memory => super::super::extensions::host::memory_report(cx),
        }
    }

    fn toolbar(self) -> Vec<ToolbarButton> {
        match self {
            Self::Startup => Vec::new(),
            Self::Memory => vec![ToolbarButton {
                label: "Refresh".into(),
                icon: Some("refresh".into()),
                command: commands::REFRESH_EXTENSION_MEMORY_COMMAND.into(),
                arguments: knot_protocol::CommandArgumentValue::Null,
                toggled: Default::default(),
                disabled: false,
                badge: None,
                spacer: false,
            }],
        }
    }
}

/// An open report tab of a window.
pub(super) struct ReportTab {
    pub(super) view: WeakEntity<CompositeView>,
    pub(super) buffer: Entity<Buffer>,
    /// Replaces the startup report's text when the retained report changes.
    _follow: Option<Subscription>,
}

impl KnotWindow {
    /// Show `report` in this window: focus its tab when open, else open it in
    /// the center. Returns whether a tab shows it.
    pub(crate) fn show_report(&mut self, report: Report, cx: &mut Context<Self>) -> bool {
        if let Some(open) = self.reports.get(&report)
            && let Some(view) = open.view.upgrade()
            && let Some((pane, tab)) = self.composite_location(&view, cx)
        {
            let buffer = open.buffer.clone();
            refresh_buffer(&buffer, &report.text(cx), cx);
            self.activate_tab(pane, tab, cx);
            return true;
        }
        self.reports.remove(&report);
        let text = report.text(cx);
        let buffer = cx.new(|_| Buffer::new(BufferModel::from_read_only_text(text)));
        crate::app::languages::set_language(&buffer, MARKDOWN.into(), cx);
        let layout = GroupSpec {
            arrangement: Arrangement::Column,
            max_width: None,
            continuous: false,
            dividers: true,
            tabs: Default::default(),
            members: vec![MemberSpec {
                key: None,
                size: Default::default(),
                focused: true,
                title: None,
                close: None,
                limit: None,
                resize: None,
                content: ContentSpec::Editor {
                    buffer: buffer.clone(),
                    document: None,
                    placeholder: None,
                    view: None,
                    frame: false,
                    follow: false,
                },
            }],
        };
        let tab = CompositeTab {
            title: report.title().into(),
            toolbar: report.toolbar(),
            ..Default::default()
        };
        let (target, _) = self.open_composite(tab, layout, true, None, true, cx);
        let Some(location) = target.tab else {
            return false;
        };
        let Some(view) = self
            .workbench
            .read(cx)
            .tab(location.pane, location.tab)
            .and_then(|tab| self.workbench.read(cx).composite_view(tab))
            .map(Entity::downgrade)
        else {
            return false;
        };
        let follow = (report == Report::Startup)
            .then(|| super::super::extensions::host::entity(cx))
            .flatten()
            .map(|host| cx.observe(&host, move |window, _, cx| window.follow_startup_report(cx)));
        self.reports.insert(
            report,
            ReportTab {
                view,
                buffer,
                _follow: follow,
            },
        );
        true
    }

    /// Re-read the memory report into its open tab.
    pub(crate) fn refresh_memory_report(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.reports.get(&Report::Memory) else {
            return false;
        };
        let buffer = open.buffer.clone();
        refresh_buffer(&buffer, &Report::Memory.text(cx), cx);
        true
    }

    /// Replace the startup report's text after the extension host changed,
    /// and forget the report once its tab is gone.
    fn follow_startup_report(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.reports.get(&Report::Startup) else {
            return;
        };
        if open.view.upgrade().is_none() {
            self.reports.remove(&Report::Startup);
            return;
        }
        let buffer = open.buffer.clone();
        refresh_buffer(&buffer, &Report::Startup.text(cx), cx);
    }

    fn composite_location(
        &self,
        view: &Entity<CompositeView>,
        cx: &App,
    ) -> Option<(PaneId, TabId)> {
        let workbench = self.workbench.read(cx);
        workbench.panes().iter().find_map(|pane| {
            pane.tabs()
                .iter()
                .find(|tab| workbench.composite_view(tab) == Some(view))
                .map(|tab| (pane.id(), tab.id()))
        })
    }
}

fn refresh_buffer(buffer: &Entity<Buffer>, text: &str, cx: &mut App) {
    buffer.update(cx, |buffer, cx| {
        if buffer.replace_with_text(text) {
            cx.notify();
        }
    });
}
