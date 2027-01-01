//! What tests observe of a declared request.

use super::*;

impl DeclaredRequest {
    pub fn arguments<H: Handler>(&self) -> Option<&H::Arguments> {
        (self.descriptor.name == H::NAME)
            .then(|| self.arguments.as_any().downcast_ref::<H::Arguments>())
            .flatten()
    }
}
