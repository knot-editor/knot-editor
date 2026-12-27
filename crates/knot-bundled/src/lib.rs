//! The vocabulary of compiled bundled extension packages, and the build-script
//! helper that produces them.

/// One bundled package: its manifest text, its compiled modules keyed by the
/// `dist/…` path they are admitted under, its package-relative `.scm` and
/// `.jsonc` data files, and the files of its `assets/` folder keyed by their
/// slash-separated path inside it.
#[derive(Clone, Copy)]
pub struct BundledSource {
    pub manifest: &'static str,
    pub sources: &'static [(&'static str, &'static str)],
    pub data: &'static [(&'static str, &'static str)],
    pub assets: &'static [(&'static str, &'static [u8])],
}

pub mod build;
