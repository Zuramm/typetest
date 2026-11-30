//! Changing `config.toml` from a frontend while keeping what is hand-written: comments, order
//! and formatting stay, and only the keys that change are touched.
//!
//! Every change is made on the file as it is on disk when the editor opens it, and checked like
//! a config being loaded before it is written, so an edit that would make the config invalid
//! is refused and nothing is written.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use crate::library::{DrillSection, GeneratorSection, LibraryError, LibrarySection, ProfileSection, SourceSection};
use crate::settings::{DisplaySection, HistorySection, InputSection, RequirementsSection, SettingsToml, TextSection};

/// The `[[...]]` lists of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Source,
    Generator,
    Drill,
    Profile,
}

impl EntryKind {
    fn key(self) -> &'static str {
        match self {
            Self::Source => "sources",
            Self::Generator => "generators",
            Self::Drill => "drills",
            Self::Profile => "profiles",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Generator => "generator",
            Self::Drill => "drill",
            Self::Profile => "profile",
        }
    }
}

/// The settings outside the library: what `[input]`, `[requirements]`, `[display]`, `[text]`,
/// `[history]` and `[library]` hold.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct GeneralSettings {
    pub input: InputSection,
    pub requirements: RequirementsSection,
    pub display: DisplaySection,
    pub text: TextSection,
    pub history: HistorySection,
    pub library: LibrarySection,
}

impl From<&SettingsToml> for GeneralSettings {
    fn from(settings: &SettingsToml) -> Self {
        Self {
            input: settings.input.clone(),
            requirements: settings.requirements.clone(),
            display: settings.display.clone(),
            text: settings.text.clone(),
            history: settings.history.clone(),
            library: settings.library.clone(),
        }
    }
}

#[derive(Debug, Error)]
pub enum EditError {
    #[error("failed to read config at {}", path.display())]
    Read { path: PathBuf, source: io::Error },

    #[error("failed to write config at {}", path.display())]
    Write { path: PathBuf, source: io::Error },

    #[error("config at {} is not valid TOML", path.display())]
    Syntax { path: PathBuf, source: toml_edit::TomlError },

    #[error("the change would make the config invalid: {0}")]
    Invalid(String),

    #[error(transparent)]
    Library(#[from] LibraryError),

    #[error("there is no {kind} {id:?}")]
    NotFound { kind: &'static str, id: String },

    #[error("there is already a {kind} {id:?}")]
    Exists { kind: &'static str, id: String },

    #[error("{kind} {id:?} is used by {}", profiles.join(", "))]
    InUse {
        kind: &'static str,
        id: String,
        profiles: Vec<String>,
    },

    #[error("failed to convert the {0} to TOML: {1}")]
    Serialize(&'static str, String),
}

/// `config.toml` opened for changes.
pub struct ConfigEditor {
    path: PathBuf,
    doc: DocumentMut,
}

impl ConfigEditor {
    /// Reads the file at `path`; a missing file is an empty config.
    pub fn open(path: &Path) -> Result<Self, EditError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(source) => {
                return Err(EditError::Read {
                    path: path.to_owned(),
                    source,
                })
            }
        };
        let doc = text.parse().map_err(|source| EditError::Syntax {
            path: path.to_owned(),
            source,
        })?;
        Ok(Self {
            path: path.to_owned(),
            doc,
        })
    }

    /// The config as it would load now, checked.
    pub fn settings(&self) -> Result<SettingsToml, EditError> {
        let settings: SettingsToml =
            toml::from_str(&self.doc.to_string()).map_err(|e| EditError::Invalid(e.message().to_owned()))?;
        settings.check_library()?;
        Ok(settings)
    }

    /// The file's text as it would be saved.
    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    /// Writes the general settings. Keys the file doesn't have yet are only added when their
    /// value differs from the default, so an untouched setting stays out of the file.
    pub fn set_general(&mut self, general: &GeneralSettings) -> Result<(), EditError> {
        let defaults = GeneralSettings::default();
        let sections: [(&str, toml::Value, toml::Value); 6] = [
            ("input", to_value(&general.input, "settings")?, to_value(&defaults.input, "settings")?),
            (
                "requirements",
                to_value(&general.requirements, "settings")?,
                to_value(&defaults.requirements, "settings")?,
            ),
            ("display", to_value(&general.display, "settings")?, to_value(&defaults.display, "settings")?),
            ("text", to_value(&general.text, "settings")?, to_value(&defaults.text, "settings")?),
            ("history", to_value(&general.history, "settings")?, to_value(&defaults.history, "settings")?),
            ("library", to_value(&general.library, "settings")?, to_value(&defaults.library, "settings")?),
        ];
        for (name, new, default) in sections {
            let (toml::Value::Table(new), toml::Value::Table(default)) = (new, default) else {
                continue;
            };
            let root = self.doc.as_table_mut();
            if root.get(name).is_none() && new == default {
                continue;
            }
            let section = root
                .entry(name)
                .or_insert_with(|| Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or_else(|| EditError::Invalid(format!("[{name}] is not a table")))?;
            // Optional keys (`[library] dir`) disappear when they are unset.
            let known: Vec<&String> = default.keys().chain(new.keys()).collect();
            let stale: Vec<String> = section
                .iter()
                .map(|(k, _)| k.to_owned())
                .filter(|k| !new.contains_key(k) && (name == "library" || known.contains(&k)))
                .collect();
            for key in stale {
                section.remove(&key);
            }
            for (key, value) in &new {
                let value = edit_value(value);
                match section.get_mut(key) {
                    Some(old) => merge_item(old, Item::Value(value)),
                    None if default.get(key) != Some(&new[key]) => {
                        section.insert(key, Item::Value(value));
                    }
                    None => {}
                }
            }
        }
        Ok(())
    }

    /// Adds the entry `id` of `kind` (`create`), or changes the existing one in place.
    pub fn upsert<T: Serialize>(&mut self, kind: EntryKind, id: &str, entry: &T, create: bool) -> Result<(), EditError> {
        let index = self.index_of(kind, id)?;
        let toml::Value::Table(new) = to_value(entry, kind.name())? else {
            return Err(EditError::Serialize(kind.name(), "not a table".to_owned()));
        };
        let new = entry_table(&new);
        match (index, create) {
            (Some(_), true) => Err(EditError::Exists {
                kind: kind.name(),
                id: id.to_owned(),
            }),
            (None, false) => Err(EditError::NotFound {
                kind: kind.name(),
                id: id.to_owned(),
            }),
            (None, true) => {
                self.list_mut(kind)?.push(new);
                Ok(())
            }
            (Some(index), false) => {
                let table = self.list_mut(kind)?.get_mut(index).expect("index from the same document");
                merge_table(table, new);
                Ok(())
            }
        }
    }

    pub fn upsert_source(&mut self, entry: &SourceSection, create: bool) -> Result<(), EditError> {
        self.upsert(EntryKind::Source, &entry.id, entry, create)
    }

    pub fn upsert_generator(&mut self, entry: &GeneratorSection, create: bool) -> Result<(), EditError> {
        self.upsert(EntryKind::Generator, &entry.id, entry, create)
    }

    pub fn upsert_drill(&mut self, entry: &DrillSection, create: bool) -> Result<(), EditError> {
        self.upsert(EntryKind::Drill, &entry.id, entry, create)
    }

    /// Profiles are always written with their `id`, so renaming one keeps it.
    pub fn upsert_profile(&mut self, entry: &ProfileSection, create: bool) -> Result<(), EditError> {
        let mut entry = entry.clone();
        let id = entry.id();
        entry.id = Some(id.clone());
        self.upsert(EntryKind::Profile, &id, &entry, create)
    }

    /// Removes the entry, unless a profile still uses it.
    pub fn remove(&mut self, kind: EntryKind, id: &str) -> Result<(), EditError> {
        let settings = self.settings()?;
        let users: Vec<String> = settings
            .profiles
            .iter()
            .filter(|p| match kind {
                EntryKind::Source => p.source == id,
                EntryKind::Generator => p.generator() == id,
                EntryKind::Drill => p.drill.as_deref() == Some(id),
                EntryKind::Profile => false,
            })
            .map(|p| p.name.clone())
            .collect();
        if !users.is_empty() {
            return Err(EditError::InUse {
                kind: kind.name(),
                id: id.to_owned(),
                profiles: users,
            });
        }
        let index = self.index_of(kind, id)?.ok_or_else(|| EditError::NotFound {
            kind: kind.name(),
            id: id.to_owned(),
        })?;
        let list = self.list_mut(kind)?;
        list.remove(index);
        if list.is_empty() {
            self.doc.as_table_mut().remove(kind.key());
        }
        Ok(())
    }

    /// Moves the profile at `from` to `to` (indices in the list before the move); the order
    /// decides ⌘1 to ⌘9 in the app.
    pub fn move_profile(&mut self, from: usize, to: usize) -> Result<(), EditError> {
        let list = self.list_mut(EntryKind::Profile)?;
        if from >= list.len() || to >= list.len() {
            return Err(EditError::Invalid(format!("no profile at {from} or {to}")));
        }
        if from == to {
            return Ok(());
        }
        // Where tables are written follows their position in the file, so the moved profiles
        // take over the positions the profiles had, in their new order.
        let mut positions = Vec::new();
        let mut last = 0;
        for table in list.iter() {
            collect_positions(table, &mut positions, &mut last);
        }
        positions.sort_unstable();
        let mut tables: Vec<Table> = list.iter().cloned().collect();
        let table = tables.remove(from);
        tables.insert(to, table);
        let mut positions = positions.into_iter();
        for table in &mut tables {
            assign_positions(table, &mut positions);
        }
        *list = tables.into_iter().collect();
        Ok(())
    }

    /// Checks the result like a config being loaded and writes it.
    pub fn save(&self) -> Result<(), EditError> {
        self.settings()?;
        if let Some(dir) = self.path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|source| EditError::Write {
                path: dir.to_owned(),
                source,
            })?;
        }
        fs::write(&self.path, self.doc.to_string()).map_err(|source| EditError::Write {
            path: self.path.clone(),
            source,
        })
    }

    fn index_of(&self, kind: EntryKind, id: &str) -> Result<Option<usize>, EditError> {
        let settings = self.settings()?;
        Ok(match kind {
            EntryKind::Source => settings.sources.iter().position(|e| e.id == id),
            EntryKind::Generator => settings.generators.iter().position(|e| e.id == id),
            EntryKind::Drill => settings.drills.iter().position(|e| e.id == id),
            EntryKind::Profile => settings.profiles.iter().position(|e| e.id() == id),
        })
    }

    fn list_mut(&mut self, kind: EntryKind) -> Result<&mut ArrayOfTables, EditError> {
        self.doc
            .as_table_mut()
            .entry(kind.key())
            .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()))
            .as_array_of_tables_mut()
            .ok_or_else(|| EditError::Invalid(format!("{} is not a list of [[{}]]", kind.key(), kind.key())))
    }
}

fn to_value<T: Serialize>(value: &T, what: &'static str) -> Result<toml::Value, EditError> {
    toml::Value::try_from(value).map_err(|e| EditError::Serialize(what, e.to_string()))
}

/// An entry as a table: nested tables inline (`args = { count = 25 }`), except `parameters`,
/// which gets its own `[x.parameters]` table with one inline table per parameter.
fn entry_table(entry: &toml::Table) -> Table {
    let mut table = Table::new();
    for (key, value) in entry {
        match (key.as_str(), value) {
            ("parameters", toml::Value::Table(parameters)) => {
                let mut sub = Table::new();
                for (name, spec) in parameters {
                    sub.insert(name, Item::Value(edit_value(spec)));
                }
                table.insert(key, Item::Table(sub));
            }
            _ => {
                table.insert(key, Item::Value(edit_value(value)));
            }
        }
    }
    table
}

fn edit_value(value: &toml::Value) -> Value {
    match value {
        toml::Value::String(s) => s.as_str().into(),
        toml::Value::Integer(i) => (*i).into(),
        toml::Value::Float(f) => (*f).into(),
        toml::Value::Boolean(b) => (*b).into(),
        toml::Value::Datetime(d) => d
            .to_string()
            .parse::<toml_edit::Datetime>()
            .map(Value::from)
            .unwrap_or_else(|_| d.to_string().into()),
        toml::Value::Array(items) => Value::Array(items.iter().map(edit_value).collect()),
        toml::Value::Table(table) => {
            let mut inline = InlineTable::new();
            for (key, value) in table {
                inline.insert(key, edit_value(value));
            }
            Value::InlineTable(inline)
        }
    }
}

/// Makes `old` hold what `new` holds, changing as little as possible: equal values keep their
/// spelling (`60` stays `60` for `60.0`), changed ones keep their comments and spacing.
fn merge_table(old: &mut Table, new: Table) {
    let stale: Vec<String> = old.iter().map(|(k, _)| k.to_owned()).filter(|k| !new.contains_key(k)).collect();
    for key in stale {
        old.remove(&key);
    }
    for (key, item) in new {
        match old.get_mut(&key) {
            Some(existing) => merge_item(existing, item),
            None => {
                old.insert(&key, item);
            }
        }
    }
}

fn merge_inline(old: &mut InlineTable, new: InlineTable) {
    let stale: Vec<String> = old.iter().map(|(k, _)| k.to_owned()).filter(|k| !new.contains_key(k)).collect();
    for key in stale {
        old.remove(&key);
    }
    for (key, value) in new {
        match old.get_mut(&key) {
            Some(existing) => merge_value(existing, value),
            None => {
                old.insert(&key, value);
            }
        }
    }
}

fn merge_item(old: &mut Item, new: Item) {
    match (old, new) {
        (Item::Table(old), Item::Table(new)) => merge_table(old, new),
        // Written as `[x.args]` by hand: stays a table.
        (Item::Table(old), Item::Value(Value::InlineTable(new))) => merge_table(old, new.into_table()),
        (Item::Value(old), Item::Value(new)) => merge_value(old, new),
        (old, new) => *old = new,
    }
}

fn merge_value(old: &mut Value, new: Value) {
    match (old, new) {
        (Value::InlineTable(old), Value::InlineTable(new)) => merge_inline(old, new),
        (old, new) => {
            if !same_value(old, &new) {
                let decor = old.decor().clone();
                *old = new;
                *old.decor_mut() = decor;
            }
        }
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Integer(b)) => a.value() == b.value(),
        (Value::Float(a), Value::Float(b)) => a.value() == b.value(),
        (Value::Integer(a), Value::Float(b)) | (Value::Float(b), Value::Integer(a)) => *a.value() as f64 == *b.value(),
        (Value::Boolean(a), Value::Boolean(b)) => a.value() == b.value(),
        (Value::Datetime(a), Value::Datetime(b)) => a.value() == b.value(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_value(a, b)),
        (Value::InlineTable(a), Value::InlineTable(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => false,
    }
}

/// The positions of a table and its sub-tables; tables made in code have none and are written
/// after the table before them.
fn collect_positions(table: &Table, positions: &mut Vec<usize>, last: &mut usize) {
    *last = table.position().unwrap_or(*last);
    positions.push(*last);
    for (_, item) in table.iter() {
        if let Item::Table(sub) = item {
            collect_positions(sub, positions, last);
        }
    }
}

fn assign_positions(table: &mut Table, positions: &mut impl Iterator<Item = usize>) {
    if let Some(position) = positions.next() {
        table.set_position(position);
    }
    for (_, item) in table.iter_mut() {
        if let Item::Table(sub) = item {
            assign_positions(sub, positions);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_policy::CorrectionMode;
    use crate::library::{OptionOverrides, ParameterSpec, ParameterValue, RequirementsSpec};
    use crate::pace::PaceCaret;

    const CONFIG: &str = r#"# My typing setup.
[display]
pace_caret = 60   # a calm pace
hit_error_bar = "on"

[[sources]]
id = "en"
name = "English"
category = "words"
file = "en.txt"

# Ladders.
[[generators]]
id = "perm"
script = "perm.lua"
[generators.parameters]
n = { type = "integer", default = 50 }

[[profiles]]
name = "Words"
id = "words"
source = "en"
args = { count = 25 }

[[profiles]]
name = "Perm"
id = "perm"
source = "en"
generator = "perm"
"#;

    fn editor(label: &str, text: &str) -> (ConfigEditor, PathBuf) {
        let path = std::env::temp_dir().join(format!("typetest-edit-{}-{label}.toml", std::process::id()));
        fs::write(&path, text).unwrap();
        (ConfigEditor::open(&path).unwrap(), path)
    }

    #[test]
    fn general_settings_keep_comments_and_untouched_keys() {
        let (mut editor, path) = editor("general", CONFIG);
        let mut general = GeneralSettings::from(&editor.settings().unwrap());
        general.input.correction = CorrectionMode::Word;
        general.requirements.min_accuracy = 96.0;
        editor.set_general(&general).unwrap();
        let text = editor.text();
        assert!(text.starts_with("# My typing setup.\n[display]\npace_caret = 60   # a calm pace\n"), "{text}");
        assert!(text.contains("[input]\ncorrection = \"word\"\n"), "{text}");
        assert!(text.contains("[requirements]\nmin_accuracy = 96.0\n"), "{text}");
        // Defaults the file doesn't set stay out of it.
        assert!(!text.contains("difficulty"), "{text}");

        general.display.pace_caret = PaceCaret::Wpm(70.0);
        editor.set_general(&general).unwrap();
        assert!(editor.text().contains("pace_caret = 70.0   # a calm pace\n"), "{}", editor.text());
        editor.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), editor.text());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn profiles_change_in_place_and_new_ones_are_added() {
        let (mut editor, path) = editor("profiles", CONFIG);
        let settings = editor.settings().unwrap();
        let mut words = settings.profile("words").unwrap().clone();
        words.name = "Many words".into();
        words.args.insert("count".into(), ParameterValue::Integer(40));
        words.options = OptionOverrides {
            requirements: Some(RequirementsSpec {
                min_accuracy: Some(95.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        editor.upsert_profile(&words, false).unwrap();
        let text = editor.text();
        assert!(
            text.contains("name = \"Many words\"\nid = \"words\"\nsource = \"en\"\nargs = { count = 40 }\nrequirements = { min_accuracy = 95.0 }\n"),
            "{text}"
        );

        let new = ProfileSection {
            name: "Quick one".into(),
            source: "en".into(),
            ..Default::default()
        };
        editor.upsert_profile(&new, true).unwrap();
        assert!(editor.text().ends_with("[[profiles]]\nname = \"Quick one\"\nid = \"quick-one\"\nsource = \"en\"\n"), "{}", editor.text());
        assert!(matches!(editor.upsert_profile(&new, true), Err(EditError::Exists { .. })));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn refuses_changes_that_break_the_config() {
        let (mut editor, path) = editor("invalid", CONFIG);
        let mut perm = editor.settings().unwrap().profile("perm").unwrap().clone();
        perm.args.insert("x".into(), ParameterValue::Integer(1));
        editor.upsert_profile(&perm, false).unwrap();
        let error = editor.save().unwrap_err();
        assert!(error.to_string().contains("has no parameter \"x\""), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), CONFIG);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn removing_what_profiles_use_is_refused() {
        let (mut editor, path) = editor("remove", CONFIG);
        let error = editor.remove(EntryKind::Generator, "perm").unwrap_err();
        assert_eq!(error.to_string(), "generator \"perm\" is used by Perm");
        editor.remove(EntryKind::Profile, "perm").unwrap();
        editor.remove(EntryKind::Generator, "perm").unwrap();
        let text = editor.text();
        assert!(!text.contains("[[generators]]") && !text.contains("parameters"), "{text}");
        editor.settings().unwrap();
        let _ = fs::remove_file(path);
    }

    #[test]
    fn generators_get_a_parameters_table() {
        let (mut editor, path) = editor("generator", CONFIG);
        let mut perm = editor.settings().unwrap().generators[0].clone();
        perm.parameters.insert(
            "c".into(),
            ParameterSpec::Integer {
                default: 3,
                min: Some(2),
                max: None,
            },
        );
        editor.upsert_generator(&perm, false).unwrap();
        let text = editor.text();
        assert!(
            text.contains("[generators.parameters]\nn = { type = \"integer\", default = 50 }\nc = { type = \"integer\", default = 3, min = 2 }\n"),
            "{text}"
        );
        let new = GeneratorSection {
            id: "quote".into(),
            name: Some("Quote".into()),
            accepts: Some(vec!["sentences".into()]),
            produces: None,
            script: Some("quote.lua".into()),
            parameters: [("recent".to_owned(), ParameterSpec::Integer { default: 1000, min: None, max: None })].into(),
        };
        editor.upsert_generator(&new, true).unwrap();
        let text = editor.text();
        assert!(
            text.contains("[[generators]]\nid = \"quote\"\nname = \"Quote\"\naccepts = [\"sentences\"]\nscript = \"quote.lua\"\n\n[generators.parameters]\nrecent = { type = \"integer\", default = 1000 }\n"),
            "{text}"
        );
        // The new generator comes right after the existing one, before the profiles.
        assert!(text.find("id = \"quote\"").unwrap() < text.find("[[profiles]]").unwrap(), "{text}");
        editor.settings().unwrap();
        let _ = fs::remove_file(path);
    }

    #[test]
    fn profiles_move() {
        let (mut editor, path) = editor("move", CONFIG);
        editor.move_profile(1, 0).unwrap();
        let ids: Vec<String> = editor.settings().unwrap().profiles.iter().map(ProfileSection::id).collect();
        assert_eq!(ids, ["perm", "words"]);
        let text = editor.text();
        assert!(text.find("id = \"perm\"\nsource").unwrap() < text.find("id = \"words\"").unwrap(), "{text}");
        assert!(text.find("[generators.parameters]").unwrap() < text.find("[[profiles]]").unwrap(), "{text}");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn missing_file_starts_empty() {
        let path = std::env::temp_dir().join(format!("typetest-edit-{}-missing/config.toml", std::process::id()));
        let mut editor = ConfigEditor::open(&path).unwrap();
        editor
            .upsert_source(
                &SourceSection {
                    id: "s".into(),
                    name: None,
                    language: None,
                    category: "words".into(),
                    file: "s.txt".into(),
                },
                true,
            )
            .unwrap();
        editor.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "[[sources]]\nid = \"s\"\ncategory = \"words\"\nfile = \"s.txt\"\n");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
