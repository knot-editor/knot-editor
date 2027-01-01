//! Running a dependency plan in tests.

use super::*;

impl DependencyPlan {
    pub async fn execute<Start, F, C>(self, start: Start) -> LoadReport
    where
        Start: FnMut(&InstalledPackage) -> StartupAttempt<F, C>,
        F: Future<Output = Result<(), String>>,
        C: FnOnce(),
    {
        self.execute_with_progress(start, |_| {}).await
    }
}
