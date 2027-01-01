//! Controls through which tests drive and observe the entitlement consent window.

use super::*;

impl EntitlementConsentView {
    pub(crate) fn decide_for_test(
        &mut self,
        name: &str,
        decision: Decision,
        cx: &mut Context<Self>,
    ) {
        let index = self
            .rows
            .iter()
            .position(|row| row.package.name == name)
            .expect("package is listed");
        self.decide(index, decision, cx);
    }

    pub(crate) fn continue_for_test(&mut self, cx: &mut Context<Self>) {
        self.finish(true, cx);
    }

    /// What the window's close button does.
    pub(crate) fn close_for_test(&mut self, cx: &mut Context<Self>) {
        self.finish(false, cx);
    }

    pub(crate) fn listed_for_test(&self) -> Vec<&UndecidedPackage> {
        self.rows.iter().map(|row| &row.package).collect()
    }
}
