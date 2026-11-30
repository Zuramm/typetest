//! Changing `config.toml` from the app's settings window, see `logic::ConfigEditor`.
//!
//! The settings travel as JSON in the shape of `config.toml` itself (the serde form of the
//! `logic` types), so the app mirrors them once in `Codable` types instead of every field
//! being repeated here.

use std::path::{Path, PathBuf};

use logic::{
    ConfigEditor, DrillSection, EntryKind, GeneralSettings, GeneratorSection, ProfileSection, SettingsToml,
    SourceSection,
};
use serde::Serialize;

use crate::{error_chain, FfiError};

/// Which `[[...]]` list an entry belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConfigEntry {
    Source,
    Generator,
    Drill,
    Profile,
}

impl From<ConfigEntry> for EntryKind {
    fn from(kind: ConfigEntry) -> Self {
        match kind {
            ConfigEntry::Source => Self::Source,
            ConfigEntry::Generator => Self::Generator,
            ConfigEntry::Drill => Self::Drill,
            ConfigEntry::Profile => Self::Profile,
        }
    }
}

fn config_path() -> PathBuf {
    logic::default_config_path()
}

fn error(e: impl std::error::Error) -> FfiError {
    FfiError::Settings { message: error_chain(&e) }
}

fn json_error(e: serde_json::Error) -> FfiError {
    FfiError::Settings {
        message: format!("invalid settings from the app: {e}"),
    }
}

#[derive(Serialize)]
struct Snapshot<'a> {
    /// Where `config.toml` is.
    path: String,
    /// Where relative paths of the library start.
    library_dir: String,
    general: GeneralSettings,
    sources: &'a [SourceSection],
    /// The config's own generators; `builtin_generators` can't be changed.
    generators: &'a [GeneratorSection],
    builtin_generators: Vec<GeneratorSection>,
    drills: &'a [DrillSection],
    profiles: Vec<ProfileSection>,
}

/// The whole config as JSON: `{path, library_dir, general: {input, requirements, display, text,
/// history, library}, sources, generators, builtin_generators, drills, profiles}`. Profiles
/// always carry their `id`.
#[uniffi::export]
pub fn read_config() -> Result<String, FfiError> {
    let path = config_path();
    let settings = ConfigEditor::open(&path).and_then(|e| e.settings()).map_err(error)?;
    snapshot(&settings, &path)
}

fn snapshot(settings: &SettingsToml, path: &Path) -> Result<String, FfiError> {
    let snapshot = Snapshot {
        path: path.display().to_string(),
        library_dir: settings.library_dir(path).display().to_string(),
        general: GeneralSettings::from(settings),
        sources: &settings.sources,
        generators: &settings.generators,
        builtin_generators: logic::builtin_generators(),
        drills: &settings.drills,
        profiles: settings
            .profiles
            .iter()
            .map(|p| ProfileSection {
                id: Some(p.id()),
                ..p.clone()
            })
            .collect(),
    };
    serde_json::to_string(&snapshot).map_err(json_error)
}

/// Applies `change` to the file as it is on disk now, checks it and writes it.
fn edit(change: impl FnOnce(&mut ConfigEditor) -> Result<(), logic::EditError>) -> Result<(), FfiError> {
    let mut editor = ConfigEditor::open(&config_path()).map_err(error)?;
    change(&mut editor).map_err(error)?;
    editor.save().map_err(error)
}

/// Writes `[input]`, `[requirements]`, `[display]`, `[text]`, `[history]` and `[library]` from
/// JSON in the shape of `general` in [`read_config`].
#[uniffi::export]
pub fn save_general_settings(json: String) -> Result<(), FfiError> {
    let general: GeneralSettings = serde_json::from_str(&json).map_err(json_error)?;
    edit(|editor| editor.set_general(&general))
}

/// Adds (`create`) or changes an entry, given as JSON in the shape of its `config.toml` table.
#[uniffi::export]
pub fn save_config_entry(kind: ConfigEntry, json: String, create: bool) -> Result<(), FfiError> {
    match kind {
        ConfigEntry::Source => {
            let entry: SourceSection = serde_json::from_str(&json).map_err(json_error)?;
            edit(|editor| editor.upsert_source(&entry, create))
        }
        ConfigEntry::Generator => {
            let entry: GeneratorSection = serde_json::from_str(&json).map_err(json_error)?;
            edit(|editor| editor.upsert_generator(&entry, create))
        }
        ConfigEntry::Drill => {
            let entry: DrillSection = serde_json::from_str(&json).map_err(json_error)?;
            edit(|editor| editor.upsert_drill(&entry, create))
        }
        ConfigEntry::Profile => {
            let entry: ProfileSection = serde_json::from_str(&json).map_err(json_error)?;
            edit(|editor| editor.upsert_profile(&entry, create))
        }
    }
}

/// Removes an entry, unless a profile uses it.
#[uniffi::export]
pub fn delete_config_entry(kind: ConfigEntry, id: String) -> Result<(), FfiError> {
    edit(|editor| editor.remove(kind.into(), &id))
}

/// Moves the profile at `from` to `to` (indices before the move).
#[uniffi::export]
pub fn move_config_profile(from: u32, to: u32) -> Result<(), FfiError> {
    edit(|editor| editor.move_profile(from as usize, to as usize))
}

/// A path from the library (a source's file, a script) as an absolute path.
#[uniffi::export]
pub fn library_file(library_dir: String, path: String) -> String {
    logic::expand_home(Path::new(&library_dir), Path::new(&path)).display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_has_the_config_shape() {
        let settings: SettingsToml = toml::from_str(
            "[display]\npace_caret = 60\n[[sources]]\nid = \"s\"\ncategory = \"words\"\nfile = \"s.txt\"\n[[profiles]]\nname = \"Quick words\"\nsource = \"s\"",
        )
        .unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&snapshot(&settings, Path::new("/x/config.toml")).unwrap()).unwrap();
        assert_eq!(json["library_dir"], "/x");
        assert_eq!(json["general"]["display"]["pace_caret"], 60.0);
        assert_eq!(json["general"]["input"]["correction"], "letter");
        assert_eq!(json["profiles"][0]["id"], "quick-words");
        assert_eq!(json["builtin_generators"][0]["parameters"]["count"]["type"], "integer");
        // What the app sends back is read the same way.
        let profile: ProfileSection = serde_json::from_value(json["profiles"][0].clone()).unwrap();
        assert_eq!(profile.source, "s");
        let general: GeneralSettings = serde_json::from_value(json["general"].clone()).unwrap();
        assert_eq!(general.display.pace_caret, logic::PaceCaret::Wpm(60.0));
    }
}
