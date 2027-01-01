//! Controls through which tests drive and observe list dropdowns.

use super::*;

impl ListDropdown {
    /// The breadcrumb segments a breadcrumb dropdown moves along.
    pub(in crate::app::product) fn breadcrumb_click(
        &self,
    ) -> Option<&crate::app::editor::BreadcrumbClick> {
        match &self.source {
            DropdownSource::Breadcrumbs { click, .. } => Some(click),
            DropdownSource::Choices { .. } => None,
        }
    }
}
