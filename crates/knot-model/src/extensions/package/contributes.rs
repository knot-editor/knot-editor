//! Declarative `contributes` entries in `knot.jsonc` and their resolved data.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use knot_protocol::{LanguageInfo, declarations::DecodeError};
use serde::Deserialize;

use crate::{
    commands::keymaps::KeymapPresetSpec,
    editing::{BracketPair, CommentTokens, EditingDefinition},
    icons::{IconDefinition, IconSpec},
    languages::{LanguageDefinition, LanguageQueries},
    theme::ColorDefinition,
    themes::{ThemeDefinition, color_default},
};

/// Static contributions declared under `contributes` in `knot.jsonc`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contributes {
    #[serde(default)]
    pub colors: Vec<ManifestColor>,
    #[serde(default)]
    pub icons: BTreeMap<String, IconSpec>,
    #[serde(default)]
    pub languages: Vec<ManifestLanguage>,
    #[serde(default)]
    pub themes: Vec<String>,
    #[serde(default)]
    pub keymap_presets: Vec<String>,
}

impl Contributes {
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
            && self.icons.is_empty()
            && self.languages.is_empty()
            && self.themes.is_empty()
            && self.keymap_presets.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestColor {
    pub key: String,
    pub description: String,
    pub defaults: ManifestColorDefaults,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestColorDefaults {
    pub dark: String,
    pub light: String,
}

/// One relative `.scm` file path, or a non-empty ordered list of `.scm` paths
/// concatenated with `"\n"`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum QueryPaths {
    One(String),
    Many(Vec<String>),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestLanguageQueries {
    pub highlights: QueryPaths,
    #[serde(default)]
    pub injections: Option<QueryPaths>,
    #[serde(default)]
    pub indents: Option<QueryPaths>,
    #[serde(default)]
    pub folds: Option<QueryPaths>,
    #[serde(default)]
    pub symbols: Option<QueryPaths>,
    #[serde(default)]
    pub textobjects: Option<QueryPaths>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManifestLanguage {
    pub id: String,
    pub name: String,
    pub grammar: String,
    #[serde(default)]
    pub file_extensions: Vec<String>,
    #[serde(default)]
    pub file_names: Vec<String>,
    #[serde(default)]
    pub interpreters: Vec<String>,
    pub queries: ManifestLanguageQueries,
    #[serde(default)]
    pub comments: Option<CommentTokens>,
    #[serde(default)]
    pub brackets: Option<Vec<BracketPair>>,
    #[serde(default)]
    pub auto_close_before: Option<String>,
    #[serde(default)]
    pub settings: serde_json::Map<String, serde_json::Value>,
}

/// Resolved declarative contributions ready for foreground registration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackageContributions {
    pub colors: Vec<ColorDefinition>,
    pub icons: Vec<(String, IconDefinition)>,
    pub languages: Vec<LanguageDefinition>,
    pub themes: Vec<ThemeDefinition>,
    pub keymap_presets: Vec<KeymapPresetSpec>,
}

impl PackageContributions {
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
            && self.icons.is_empty()
            && self.languages.is_empty()
            && self.themes.is_empty()
            && self.keymap_presets.is_empty()
    }
}

pub(super) fn validate_relative_file_path(
    field: &str,
    path: &str,
    extensions: &[&str],
) -> Result<(), String> {
    let value = Path::new(path);
    let valid_extension = value
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| extensions.contains(&ext));
    if !valid_extension
        || path.contains('\\')
        || path.split('/').any(str::is_empty)
        || value
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        let expected = extensions
            .iter()
            .map(|ext| format!(".{ext}"))
            .collect::<Vec<_>>()
            .join(" or ");
        return Err(format!(
            "invalid {field} path {path}: expected a relative {expected} path within the package"
        ));
    }
    Ok(())
}

pub(super) fn resolve_contributions(
    contributes: &Contributes,
    mut read_file: impl FnMut(&str) -> Result<String, String>,
) -> Result<PackageContributions, String> {
    let mut colors = Vec::with_capacity(contributes.colors.len());
    for entry in &contributes.colors {
        if entry.key.is_empty() {
            return Err("color key must be nonempty".into());
        }
        let dark = color_default(&entry.defaults.dark).ok_or_else(|| {
            format!(
                "color {}: dark default must be #rrggbb, #rrggbbaa, or a color key",
                entry.key
            )
        })?;
        let light = color_default(&entry.defaults.light).ok_or_else(|| {
            format!(
                "color {}: light default must be #rrggbb, #rrggbbaa, or a color key",
                entry.key
            )
        })?;
        colors.push(ColorDefinition {
            key: entry.key.clone(),
            description: entry.description.clone(),
            dark,
            light,
        });
    }

    let mut icons = Vec::with_capacity(contributes.icons.len());
    for (name, spec) in &contributes.icons {
        if !knot_protocol::is_icon_name(name) {
            return Err(format!(
                "icon {name:?}: icon name must use letters, digits, and . - _"
            ));
        }
        let definition = spec
            .clone()
            .definition()
            .map_err(|error| cause(error.within(name).within("icons")))?;
        icons.push((name.clone(), definition));
    }

    let mut languages = Vec::with_capacity(contributes.languages.len());
    for language in &contributes.languages {
        if language.id.is_empty() || language.id.chars().any(char::is_whitespace) {
            return Err(format!(
                "language {:?}: language id must be nonempty and contain no whitespace",
                language.id
            ));
        }
        if language.grammar.is_empty() {
            return Err(format!(
                "language {}: grammar must be nonempty",
                language.id
            ));
        }
        if language
            .file_extensions
            .iter()
            .any(|ext| ext.is_empty() || ext.starts_with('.'))
        {
            return Err(format!(
                "language {}: file extensions must be nonempty and omit the leading dot",
                language.id
            ));
        }
        if language.settings.keys().any(String::is_empty) {
            return Err(format!(
                "language {}: setting key must be nonempty",
                language.id
            ));
        }
        let editing = EditingDefinition {
            comments: language.comments.clone(),
            brackets: language.brackets.clone(),
            auto_close_before: language.auto_close_before.clone(),
        };
        editing
            .check()
            .map_err(|error| format!("language {}: {}", language.id, cause(error)))?;
        let id = &language.id;
        let queries = LanguageQueries {
            highlights: resolve_query(
                id,
                "highlights",
                Some(&language.queries.highlights),
                &mut read_file,
            )?,
            injections: resolve_query(
                id,
                "injections",
                language.queries.injections.as_ref(),
                &mut read_file,
            )?,
            indents: resolve_query(
                id,
                "indents",
                language.queries.indents.as_ref(),
                &mut read_file,
            )?,
            folds: resolve_query(id, "folds", language.queries.folds.as_ref(), &mut read_file)?,
            symbols: resolve_query(
                id,
                "symbols",
                language.queries.symbols.as_ref(),
                &mut read_file,
            )?,
            textobjects: resolve_query(
                id,
                "textobjects",
                language.queries.textobjects.as_ref(),
                &mut read_file,
            )?,
        };
        languages.push(LanguageDefinition {
            info: LanguageInfo {
                id: language.id.clone(),
                name: language.name.clone(),
                grammar: language.grammar.clone(),
                file_extensions: language.file_extensions.clone(),
                file_names: language.file_names.clone(),
                interpreters: language.interpreters.clone(),
            },
            queries,
            editing,
            settings: language.settings.clone(),
        });
    }

    let mut themes = Vec::with_capacity(contributes.themes.len());
    for path in &contributes.themes {
        validate_relative_file_path("themes", path, &["jsonc"])?;
        let text = read_file(path).map_err(|cause| format!("theme {path}: {cause}"))?;
        let value: serde_json::Value =
            jsonc_parser::parse_to_serde_value(&text, &Default::default())
                .map_err(|error| format!("theme {path}: invalid JSONC: {error}"))?;
        let theme: ThemeDefinition =
            serde_json::from_value(value).map_err(|error| format!("theme {path}: {error}"))?;
        theme
            .check()
            .map_err(|error| format!("theme {path}: {}", cause(error)))?;
        if let Some(capture) = theme.unknown_capture() {
            return Err(format!(
                "theme {path}: {capture} is not a highlight capture name or prefix"
            ));
        }
        themes.push(theme);
    }

    let mut keymap_presets = Vec::with_capacity(contributes.keymap_presets.len());
    for path in &contributes.keymap_presets {
        validate_relative_file_path("keymapPresets", path, &["jsonc"])?;
        let text = read_file(path).map_err(|cause| format!("keymapPreset {path}: {cause}"))?;
        let value: serde_json::Value =
            jsonc_parser::parse_to_serde_value(&text, &Default::default())
                .map_err(|error| format!("keymapPreset {path}: invalid JSONC: {error}"))?;
        let preset: KeymapPresetSpec = serde_json::from_value(value)
            .map_err(|error| format!("keymapPreset {path}: {error}"))?;
        if let Some(cause) = preset.invalid_value() {
            return Err(format!("keymapPreset {path}: {cause}"));
        }
        keymap_presets.push(preset);
    }

    Ok(PackageContributions {
        colors,
        icons,
        languages,
        themes,
        keymap_presets,
    })
}

/// The text of an error from a check that manifests share with the API.
fn cause(error: DecodeError) -> String {
    match error {
        DecodeError::Field(error) => error.to_string(),
        other => format!("{other:?}"),
    }
}

fn resolve_query(
    language_id: &str,
    query_name: &str,
    paths: Option<&QueryPaths>,
    read_file: &mut impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    let field = format!("language {language_id} {query_name}");
    match paths {
        None => Ok(String::new()),
        Some(QueryPaths::One(path)) => {
            validate_relative_file_path(&field, path, &["scm"])?;
            read_file(path).map_err(|cause| format!("{field} {path}: {cause}"))
        }
        Some(QueryPaths::Many(paths)) => {
            if paths.is_empty() {
                return Err(format!("{field}: query path list must be nonempty"));
            }
            let mut parts = Vec::with_capacity(paths.len());
            for path in paths {
                validate_relative_file_path(&field, path, &["scm"])?;
                let text = read_file(path).map_err(|cause| format!("{field} {path}: {cause}"))?;
                parts.push(text);
            }
            Ok(parts.join("\n"))
        }
    }
}
