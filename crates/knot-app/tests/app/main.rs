//! Every bundled package together, in one test binary.

mod bundled_packages;
#[path = "../../../knot-ext-vcs/tests/vcs/fake.rs"]
#[expect(dead_code, reason = "shared with the tests of knot-ext-vcs")]
mod fake;
mod handler_linking;
mod vcs_integrations;
mod vim_integrations;
