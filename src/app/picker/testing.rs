//! Controls through which tests drive and observe a picker.

use super::*;

impl Picker {
    /// Labels of the visible rows, best first.
    pub(crate) fn visible_labels(&self) -> Vec<String> {
        self.list()
            .matches()
            .iter()
            .map(|found| self.entry(found.entry).label.clone())
            .collect()
    }
}

#[cfg(test)]
impl Picker {
    pub(crate) fn trail(&self) -> Vec<String> {
        self.session.trail()
    }

    /// The shown lines, headers as `# label`.
    pub(crate) fn shown_lines(&self) -> Vec<String> {
        self.list()
            .lines()
            .iter()
            .map(|line| match line {
                ListLine::Header(label) => format!("# {label}"),
                ListLine::Match(index) => {
                    let found = &self.list().matches()[*index];
                    self.entry(found.entry).label.clone()
                }
            })
            .collect()
    }

    pub(crate) fn footer(&self) -> Option<&str> {
        self.session.footer()
    }

    pub(crate) fn placeholder(&self, cx: &App) -> String {
        self.input.read(cx).placeholder().to_string()
    }

    /// The active tab's ID, when the picker has tabs.
    pub(crate) fn active_tab_id(&self) -> Option<String> {
        self.list().active_tab().map(|tab| tab.id.clone())
    }

    /// Entry indices of the visible rows, best first.
    pub(crate) fn visible_entries(&self) -> Vec<usize> {
        self.list()
            .matches()
            .iter()
            .map(|found| found.entry)
            .collect()
    }

    pub(crate) fn query(&self) -> &str {
        self.session.query()
    }

    pub(crate) fn awaits_first_answer(&self) -> bool {
        !self.session.is_answered()
    }

    pub(crate) fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let effects = self.session.move_selection(delta);
        self.apply(effects, cx);
    }

    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let effects = self.session.confirm();
        self.apply(effects, cx);
    }
}
