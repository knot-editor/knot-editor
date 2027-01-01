//! Controls through which tests observe a view layout.

use super::*;

impl Group {
    /// The text of every label in the controls members, in layout order.
    fn control_labels(&self, cx: &App) -> Vec<String> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => controls.read(cx).labels(),
                Content::Group(group) => group.read(cx).0.control_labels(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }

    /// Every button of the controls members, in layout order.
    fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => controls.read(cx).buttons(),
                Content::Group(group) => group.read(cx).0.control_buttons(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }

    /// The nested groups beneath this one in layout order, this one's
    /// excluded.
    fn groups(&self, cx: &App) -> Vec<Entity<GroupView>> {
        let mut groups = Vec::new();
        for member in &self.members {
            if let Content::Group(group) = &member.content {
                groups.push(group.clone());
                groups.extend(group.read(cx).0.groups(cx));
            }
        }
        groups
    }
}

impl Layout {
    /// The links of every connector, in layout order, as the lines of each
    /// side and the color key.
    pub(crate) fn connector_links(&self, cx: &App) -> Vec<(Range<u32>, Range<u32>, String)> {
        self.root
            .connectors(cx)
            .iter()
            .flat_map(|connector| {
                connector
                    .read(cx)
                    .spec
                    .links
                    .iter()
                    .map(|link| (link.first.clone(), link.second.clone(), link.color.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The text of every label in the controls members, in layout order.
    pub(crate) fn control_labels(&self, cx: &App) -> Vec<String> {
        self.root.control_labels(cx)
    }

    /// The titles of the first tabs group and the index of the member it shows.
    pub(crate) fn tabs(&self, cx: &App) -> Option<(Vec<String>, usize)> {
        self.root.groups(cx).iter().find_map(|group| {
            let group = &group.read(cx).0;
            let titles = group.members.iter().filter_map(|tab| tab.title.clone());
            (group.arrangement == Arrangement::Tabs).then(|| (titles.collect(), group.active))
        })
    }

    /// Every button's label and whether it is disabled, in layout order.
    pub(crate) fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.root.control_buttons(cx)
    }
}

#[cfg(test)]
impl Group {
    /// The running control of every controls member, in layout order.
    fn controls_running(&self, cx: &App) -> Vec<Option<usize>> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => vec![controls.read(cx).running()],
                Content::Group(group) => group.read(cx).0.controls_running(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }
}

#[cfg(test)]
impl Layout {
    /// The running control of every controls member, in layout order.
    pub(crate) fn controls_running(&self, cx: &App) -> Vec<Option<usize>> {
        self.root.controls_running(cx)
    }

    /// The editors each connector joins, in layout order.
    pub(crate) fn connected_editors(&self, cx: &App) -> Vec<Option<[EntityId; 2]>> {
        self.root
            .connectors(cx)
            .iter()
            .map(|connector| {
                connector
                    .read(cx)
                    .editors
                    .as_ref()
                    .map(|editors| editors.each_ref().map(Entity::entity_id))
            })
            .collect()
    }

    /// The links of the first connector as it last laid them out.
    pub(crate) fn connector_shapes(&self, cx: &App) -> Vec<LinkShape> {
        let connectors = self.root.connectors(cx);
        let Some(connector) = connectors.first() else {
            return Vec::new();
        };
        let connector = connector.read(cx);
        let bounds = connector.bounds.get();
        connector.shapes((bounds.left(), bounds.right()), cx)
    }

    /// Show the `index`th tab of the tabs group `group` and return the handle
    /// of the view to give focus.
    pub(crate) fn select_tab(
        &self,
        group: usize,
        index: usize,
        cx: &mut App,
    ) -> Option<FocusHandle> {
        let groups = self.root.groups(cx);
        groups
            .get(group)?
            .update(cx, |group, cx| group.select(index, cx))
    }
}
