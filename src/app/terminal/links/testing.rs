//! Controls through which tests drive and observe the links.

use super::*;

impl LinkTarget {
    pub(crate) fn url(&self) -> Option<&str> {
        match &self.destination {
            LinkDestination::Url(url) => Some(url),
            LinkDestination::File(_) | LinkDestination::Files(_) => None,
        }
    }
}
