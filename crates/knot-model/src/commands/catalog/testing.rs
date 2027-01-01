//! What tests observe of the command catalog.

use super::*;

impl CommandCatalog {
    pub fn resolve_extension(&self, name: &str) -> Result<CommandTarget, CommandCatalogError> {
        match self.resolve(name)? {
            CommandTargetKind::Native => Err(CommandCatalogError::NotFound),
            CommandTargetKind::Extension(target) => Ok(target),
        }
    }
}
