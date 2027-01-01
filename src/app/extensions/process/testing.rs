//! Controls through which tests drive and observe extension processes.

use super::*;

#[cfg(test)]
impl Processes {
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }
}

/// Gives processes Knot's own environment with `overrides` applied.
pub(crate) fn install_test_environment(overrides: &[(&str, &str)], cx: &mut App) {
    let overrides: Vec<_> = overrides
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Some((*value).to_owned())))
        .collect();
    let environment = knot_process::merge_environment(&own_environment(), &overrides);
    let task = gpui::Task::ready(Arc::new(environment));
    cx.set_global(ApplicationProcessEnvironment(task.shared()));
}
