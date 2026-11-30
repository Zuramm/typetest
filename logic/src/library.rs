//! The practice library in `config.toml`: sources (word or sentence lists), generators that
//! turn a source into a suite of tests, drills that run suites with their own logic, and
//! profiles that bundle a source, generator and drill with options.
//!
//! Categories connect the pieces: a source has one, a generator `accepts` some (all when left
//! out) and may say what it `produces`, and a drill `accepts` generator categories (`"*"` or
//! left out: any). The checks in [`SettingsToml::check_library`] run when the config loads, so
//! a mismatch shows up before a session starts.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::input::DeleteWordMode;
use crate::input_policy::{CorrectionMode, Difficulty, StopOnError};
use crate::pace::PaceCaret;
use crate::settings::SettingsToml;
use crate::timing::HitErrorBar;

/// Values of generator and drill parameters, by name.
pub type Arguments = BTreeMap<String, ParameterValue>;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ParameterValue {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
}

impl fmt::Display for ParameterValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Boolean(b) => write!(f, "{b}"),
            Self::Integer(i) => write!(f, "{i}"),
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => write!(f, "{s}"),
        }
    }
}

/// `[library]`: where relative paths of sources and scripts start, and the scripts' working
/// directory. Defaults to the directory of `config.toml`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LibrarySection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<PathBuf>,
}

/// One `[[sources]]` entry: a text file with one entry (word, n-gram, sentence) per line.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSection {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub category: String,
    pub file: PathBuf,
}

/// A parameter a generator or drill takes, with its default; the app shows a control for it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum ParameterSpec {
    Integer {
        default: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<i64>,
    },
    Number {
        default: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    Boolean {
        default: bool,
    },
    Choice {
        default: String,
        options: Vec<String>,
    },
}

impl ParameterSpec {
    pub fn default_value(&self) -> ParameterValue {
        match self {
            Self::Integer { default, .. } => ParameterValue::Integer(*default),
            Self::Number { default, .. } => ParameterValue::Number(*default),
            Self::Boolean { default } => ParameterValue::Boolean(*default),
            Self::Choice { default, .. } => ParameterValue::Text(default.clone()),
        }
    }

    /// `value` if it has this parameter's type and lies in its range; an integer is taken
    /// for a number parameter.
    pub fn check(&self, value: &ParameterValue) -> Result<ParameterValue, String> {
        match (self, value) {
            (Self::Integer { min, max, .. }, ParameterValue::Integer(i)) => {
                if min.is_some_and(|min| *i < min) || max.is_some_and(|max| *i > max) {
                    Err(format!("{i} is outside {}", range(min, max)))
                } else {
                    Ok(value.clone())
                }
            }
            (Self::Number { min, max, .. }, ParameterValue::Integer(_) | ParameterValue::Number(_)) => {
                let n = match value {
                    ParameterValue::Integer(i) => *i as f64,
                    ParameterValue::Number(n) => *n,
                    _ => unreachable!(),
                };
                if min.is_some_and(|min| n < min) || max.is_some_and(|max| n > max) {
                    Err(format!("{n} is outside {}", range(min, max)))
                } else {
                    Ok(ParameterValue::Number(n))
                }
            }
            (Self::Boolean { .. }, ParameterValue::Boolean(_)) => Ok(value.clone()),
            (Self::Choice { options, .. }, ParameterValue::Text(text)) => {
                if options.contains(text) {
                    Ok(value.clone())
                } else {
                    Err(format!("{text:?} is not one of {}", options.join(", ")))
                }
            }
            (_, ParameterValue::Text(text)) => Err(format!("{text:?} is not {}", self.type_name())),
            _ => Err(format!("{value} is not {}", self.type_name())),
        }
    }

    /// Parses a command-line value (`count=30`) for this parameter.
    pub fn parse(&self, text: &str) -> Result<ParameterValue, String> {
        let value = match self {
            Self::Integer { .. } => text
                .parse()
                .map(ParameterValue::Integer)
                .map_err(|_| format!("{text:?} is not an integer"))?,
            Self::Number { .. } => text
                .parse()
                .map(ParameterValue::Number)
                .map_err(|_| format!("{text:?} is not a number"))?,
            Self::Boolean { .. } => text
                .parse()
                .map(ParameterValue::Boolean)
                .map_err(|_| format!("{text:?} is not true or false"))?,
            Self::Choice { .. } => ParameterValue::Text(text.to_owned()),
        };
        self.check(&value)
    }

    fn type_name(&self) -> &'static str {
        match self {
            Self::Integer { .. } => "an integer",
            Self::Number { .. } => "a number",
            Self::Boolean { .. } => "true or false",
            Self::Choice { .. } => "a choice",
        }
    }
}

fn range<T: fmt::Display>(min: &Option<T>, max: &Option<T>) -> String {
    match (min, max) {
        (Some(min), Some(max)) => format!("{min}..={max}"),
        (Some(min), None) => format!("{min}.."),
        (None, Some(max)) => format!("..={max}"),
        (None, None) => "any".to_owned(),
    }
}

/// One `[[generators]]` entry: a Lua script that gets `source` and `args` and returns a suite.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratorSection {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Source categories it takes; all when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts: Option<Vec<String>>,
    /// Its own category, for drills to accept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub produces: Option<String>,
    /// `None` for the built-in generators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, ParameterSpec>,
}

/// One `[[drills]]` entry: a Lua script that runs tests from the generator it is given.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DrillSection {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Generator categories it takes; `"*"` or left out: any generator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts: Option<Vec<String>>,
    /// Generator parameters the drill sets itself; every generator it takes must have them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drives: Vec<String>,
    pub script: PathBuf,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, ParameterSpec>,
}

/// The keys of `[input]`, each optional.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RulesSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_word_on_mistake: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_word_on_backspace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_word_mode: Option<DeleteWordMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_word_stop_at_punctuation: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_on_error: Option<StopOnError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<CorrectionMode>,
}

/// The keys of `[requirements]`, each optional.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequirementsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_accuracy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_consistency: Option<f64>,
}

/// Test options that a profile, a drill's `typetest.run` or the command line can override.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<RulesSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements: Option<RequirementsSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pace_caret: Option<PaceCaret>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_error_bar: Option<HitErrorBar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standardize_typography: Option<bool>,
}

/// One `[[profiles]]` entry: the options the TUI takes, under a name. Only `name` and
/// `source` are required; the generator defaults to `random`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSection {
    /// Shown in the app and in errors.
    pub name: String,
    /// Short name for the command line (`--profile ID`), history and the saved state; derived
    /// from `name` when left out, see [`ProfileSection::id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<String>,
    /// Generator parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: Arguments,
    /// Drill parameters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drill_args: Arguments,
    /// Title of the tests instead of `source · generator · drill`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(flatten)]
    pub options: OptionOverrides,
}

pub const DEFAULT_GENERATOR: &str = "random";

impl ProfileSection {
    /// The explicit `id`, or `name` lowercased with every run of other characters than letters
    /// and digits turned into one `-`: "10k mixed 70/30" is `10k-mixed-70-30`.
    pub fn id(&self) -> String {
        if let Some(id) = &self.id {
            return id.clone();
        }
        let mut id = String::new();
        for c in self.name.chars().flat_map(char::to_lowercase) {
            if c.is_alphanumeric() {
                id.push(c);
            } else if !id.is_empty() && !id.ends_with('-') {
                id.push('-');
            }
        }
        id.trim_end_matches('-').to_owned()
    }

    /// Whether `key` (from `--profile`) means this entry: its id, or its full name.
    pub fn is(&self, key: &str) -> bool {
        self.id() == key || self.name == key
    }

    pub fn generator(&self) -> &str {
        self.generator.as_deref().unwrap_or(DEFAULT_GENERATOR)
    }
}

impl SourceSection {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }
}

impl GeneratorSection {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }

    pub fn accepts(&self, source: &SourceSection) -> bool {
        self.accepts
            .as_ref()
            .is_none_or(|accepts| accepts.contains(&source.category))
    }
}

impl DrillSection {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }

    /// Whether the drill takes `generator`: by its category, or any with `"*"`.
    pub fn accepts(&self, generator: &GeneratorSection) -> bool {
        match &self.accepts {
            None => true,
            Some(accepts) => accepts
                .iter()
                .any(|category| category == "*" || Some(category) == generator.produces.as_ref()),
        }
    }

    fn accepts_any(&self) -> bool {
        self.accepts.as_ref().is_none_or(|accepts| accepts.iter().any(|c| c == "*"))
    }
}

/// The generators every config has: `random` (`count` random entries of the source) and
/// `verbatim` (all entries in order).
pub fn builtin_generators() -> Vec<GeneratorSection> {
    vec![
        GeneratorSection {
            id: "random".into(),
            name: Some("Random".into()),
            accepts: None,
            produces: None,
            script: None,
            parameters: BTreeMap::from([(
                "count".into(),
                ParameterSpec::Integer {
                    default: 25,
                    min: Some(1),
                    max: Some(1000),
                },
            )]),
        },
        GeneratorSection {
            id: "verbatim".into(),
            name: Some("Verbatim".into()),
            accepts: None,
            produces: None,
            script: None,
            parameters: BTreeMap::new(),
        },
    ]
}

#[derive(Debug, Error, PartialEq)]
pub enum LibraryError {
    #[error("{kind} {id:?} is defined twice")]
    Duplicate { kind: &'static str, id: String },

    #[error("{owner} refers to the unknown {kind} {id:?}\n\n{available}")]
    Unknown {
        owner: String,
        kind: &'static str,
        id: String,
        available: String,
    },

    #[error("{owner}: generator {generator:?} doesn't accept source {source_id:?} (category {category:?})")]
    SourceNotAccepted {
        owner: String,
        generator: String,
        source_id: String,
        category: String,
    },

    #[error("{owner}: drill {drill:?} doesn't accept generator {generator:?}{}", produces_note(.produces))]
    GeneratorNotAccepted {
        owner: String,
        drill: String,
        generator: String,
        produces: Option<String>,
    },

    #[error("drill {drill:?} drives {parameter:?}, which generator {generator:?} doesn't have")]
    MissingDriven {
        drill: String,
        generator: String,
        parameter: String,
    },

    #[error("{owner}: {message}")]
    Argument { owner: String, message: String },
}

fn produces_note(produces: &Option<String>) -> String {
    match produces {
        Some(category) => format!(" (category {category:?})"),
        None => " (it has no category)".to_owned(),
    }
}

/// Checks `args` against a piece's parameters: known names, right types, in range.
pub fn check_arguments(
    parameters: &BTreeMap<String, ParameterSpec>,
    args: &Arguments,
    whose: &str,
) -> Result<Arguments, String> {
    let mut checked = Arguments::new();
    for (name, value) in args {
        let spec = parameters.get(name).ok_or_else(|| {
            if parameters.is_empty() {
                format!("{whose} takes no parameters, but got {name:?}")
            } else {
                let known: Vec<&str> = parameters.keys().map(String::as_str).collect();
                format!("{whose} has no parameter {name:?} (it has {})", known.join(", "))
            }
        })?;
        let value = spec.check(value).map_err(|e| format!("{whose} parameter {name:?}: {e}"))?;
        checked.insert(name.clone(), value);
    }
    Ok(checked)
}

/// All parameters with their defaults, overridden by `args` (already checked).
pub fn with_defaults(parameters: &BTreeMap<String, ParameterSpec>, args: &Arguments) -> Arguments {
    let mut all: Arguments = parameters
        .iter()
        .map(|(name, spec)| (name.clone(), spec.default_value()))
        .collect();
    all.extend(args.iter().map(|(k, v)| (k.clone(), v.clone())));
    all
}

/// What a run is made of: the pieces by id and their arguments. Built from a profile and/or
/// command-line flags, then checked with [`SettingsToml::check_selection`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Selection {
    pub profile: Option<String>,
    pub source: String,
    pub generator: String,
    pub drill: Option<String>,
    pub args: Arguments,
    pub drill_args: Arguments,
    pub title: Option<String>,
}

impl Selection {
    pub fn from_profile(profile: &ProfileSection) -> Self {
        Self {
            profile: Some(profile.id()),
            source: profile.source.clone(),
            generator: profile.generator().to_owned(),
            drill: profile.drill.clone(),
            args: profile.args.clone(),
            drill_args: profile.drill_args.clone(),
            title: profile.title.clone(),
        }
    }
}

/// The pieces of a checked selection.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub source: SourceSection,
    pub generator: GeneratorSection,
    pub drill: Option<DrillSection>,
    /// Every generator parameter, defaults filled in.
    pub args: Arguments,
    /// Every drill parameter, defaults filled in.
    pub drill_args: Arguments,
}

impl SettingsToml {
    /// The built-in generators followed by the config's.
    pub fn all_generators(&self) -> Vec<GeneratorSection> {
        let mut all = builtin_generators();
        all.extend(self.generators.iter().cloned());
        all
    }

    pub fn source(&self, id: &str) -> Option<&SourceSection> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn generator(&self, id: &str) -> Option<GeneratorSection> {
        self.all_generators().into_iter().find(|g| g.id == id)
    }

    pub fn drill(&self, id: &str) -> Option<&DrillSection> {
        self.drills.iter().find(|d| d.id == id)
    }

    pub fn profile(&self, key: &str) -> Option<&ProfileSection> {
        self.profiles
            .iter()
            .find(|p| p.id() == key)
            .or_else(|| self.profiles.iter().find(|p| p.name == key))
    }

    /// Checks the library when the config loads: unique ids, drills' driven parameters, and
    /// every profile's pieces, categories and arguments.
    pub fn check_library(&self) -> Result<(), LibraryError> {
        let generators = self.all_generators();
        duplicates("source", self.sources.iter().map(|s| s.id.clone()))?;
        duplicates("generator", generators.iter().map(|g| g.id.clone()))?;
        duplicates("drill", self.drills.iter().map(|d| d.id.clone()))?;
        duplicates("profile", self.profiles.iter().map(ProfileSection::id))?;

        for drill in &self.drills {
            if drill.drives.is_empty() || drill.accepts_any() {
                continue;
            }
            for generator in generators.iter().filter(|g| drill.accepts(g)) {
                check_driven(drill, generator)?;
            }
        }
        for profile in &self.profiles {
            self.check_selection(&Selection::from_profile(profile))?;
        }
        Ok(())
    }

    /// Looks up a selection's pieces and checks that they fit together and that the
    /// arguments match their parameters.
    pub fn check_selection(&self, selection: &Selection) -> Result<Resolved, LibraryError> {
        let owner = match &selection.profile {
            Some(id) => format!("profile {id:?}"),
            None => "the command line".to_owned(),
        };
        let unknown = |kind: &'static str, id: &str, available: String| LibraryError::Unknown {
            owner: owner.clone(),
            kind,
            id: id.to_owned(),
            available,
        };
        let source = self
            .source(&selection.source)
            .ok_or_else(|| unknown("source", &selection.source, self.list_sources()))?
            .clone();
        let generator = self
            .generator(&selection.generator)
            .ok_or_else(|| unknown("generator", &selection.generator, self.list_generators()))?;
        if !generator.accepts(&source) {
            return Err(LibraryError::SourceNotAccepted {
                owner,
                generator: generator.id,
                source_id: source.id,
                category: source.category,
            });
        }
        let drill = match &selection.drill {
            None => None,
            Some(id) => {
                let drill = self.drill(id).ok_or_else(|| unknown("drill", id, self.list_drills()))?.clone();
                if !drill.accepts(&generator) {
                    return Err(LibraryError::GeneratorNotAccepted {
                        owner,
                        drill: drill.id,
                        generator: generator.id,
                        produces: generator.produces,
                    });
                }
                check_driven(&drill, &generator)?;
                Some(drill)
            }
        };

        let argument_error = |message| LibraryError::Argument {
            owner: owner.clone(),
            message,
        };
        let args = check_arguments(&generator.parameters, &selection.args, &format!("generator {:?}", generator.id))
            .map_err(argument_error)?;
        let drill_args = match &drill {
            Some(drill) => check_arguments(&drill.parameters, &selection.drill_args, &format!("drill {:?}", drill.id))
                .map_err(argument_error)?,
            None if !selection.drill_args.is_empty() => {
                return Err(argument_error("drill arguments without a drill".to_owned()));
            }
            None => Arguments::new(),
        };
        Ok(Resolved {
            args: with_defaults(&generator.parameters, &args),
            drill_args: drill
                .as_ref()
                .map(|d| with_defaults(&d.parameters, &drill_args))
                .unwrap_or_default(),
            source,
            generator,
            drill,
        })
    }

    /// `id  name` lines of the sources, for help texts and errors.
    pub fn list_sources(&self) -> String {
        listing(
            "Sources (--source ID)",
            self.sources
                .iter()
                .map(|s| (s.id.clone(), format!("{} · {}{}", s.name(), s.category, language_note(&s.language))))
                .collect(),
        )
    }

    pub fn list_generators(&self) -> String {
        listing(
            "Generators (--generator ID, --arg NAME=VALUE)",
            self.all_generators()
                .iter()
                .map(|g| {
                    let parameters: Vec<String> = g
                        .parameters
                        .iter()
                        .map(|(name, spec)| format!("{name}={}", spec.default_value()))
                        .collect();
                    let mut about = g.name().to_owned();
                    if let Some(accepts) = &g.accepts {
                        about += &format!(" · takes {}", accepts.join(", "));
                    }
                    if !parameters.is_empty() {
                        about += &format!(" · {}", parameters.join(" "));
                    }
                    (g.id.clone(), about)
                })
                .collect(),
        )
    }

    pub fn list_drills(&self) -> String {
        listing(
            "Drills (--drill ID, --drill-arg NAME=VALUE)",
            self.drills
                .iter()
                .map(|d| {
                    let mut about = d.name().to_owned();
                    if !d.accepts_any() {
                        about += &format!(" · takes {}", d.accepts.as_deref().unwrap_or_default().join(", "));
                    }
                    (d.id.clone(), about)
                })
                .collect(),
        )
    }

    pub fn list_profiles(&self) -> String {
        listing(
            "Profiles (--profile ID)",
            self.profiles.iter().map(|p| (p.id(), p.name.clone())).collect(),
        )
    }

    /// Applies test option overrides (from a profile, a drill or the command line).
    pub fn apply(&mut self, overrides: &OptionOverrides) {
        if let Some(rules) = &overrides.rules {
            let input = &mut self.input;
            input.difficulty = rules.difficulty.unwrap_or(input.difficulty);
            input.delete_word_on_mistake = rules.delete_word_on_mistake.unwrap_or(input.delete_word_on_mistake);
            input.delete_word_on_backspace = rules.delete_word_on_backspace.unwrap_or(input.delete_word_on_backspace);
            input.delete_word_mode = rules.delete_word_mode.unwrap_or(input.delete_word_mode);
            input.delete_word_stop_at_punctuation = rules
                .delete_word_stop_at_punctuation
                .unwrap_or(input.delete_word_stop_at_punctuation);
            input.stop_on_error = rules.stop_on_error.unwrap_or(input.stop_on_error);
            input.correction = rules.correction.unwrap_or(input.correction);
        }
        if let Some(requirements) = &overrides.requirements {
            let section = &mut self.requirements;
            section.min_wpm = requirements.min_wpm.unwrap_or(section.min_wpm);
            section.min_accuracy = requirements.min_accuracy.unwrap_or(section.min_accuracy);
            section.min_consistency = requirements.min_consistency.unwrap_or(section.min_consistency);
        }
        self.merge_display(overrides.pace_caret, overrides.hit_error_bar);
        if let Some(standardize) = overrides.standardize_typography {
            self.text.standardize_typography = standardize;
        }
    }
}

fn language_note(language: &Option<String>) -> String {
    language.as_ref().map(|l| format!(" · {l}")).unwrap_or_default()
}

fn duplicates(kind: &'static str, ids: impl Iterator<Item = String>) -> Result<(), LibraryError> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if !seen.insert(id.clone()) {
            return Err(LibraryError::Duplicate { kind, id });
        }
    }
    Ok(())
}

fn check_driven(drill: &DrillSection, generator: &GeneratorSection) -> Result<(), LibraryError> {
    match drill.drives.iter().find(|name| !generator.parameters.contains_key(*name)) {
        Some(parameter) => Err(LibraryError::MissingDriven {
            drill: drill.id.clone(),
            generator: generator.id.clone(),
            parameter: parameter.clone(),
        }),
        None => Ok(()),
    }
}

/// A heading and aligned `id  about` lines; says so when there are none.
fn listing(heading: &str, rows: Vec<(String, String)>) -> String {
    if rows.is_empty() {
        let kind = heading.split(' ').next().unwrap_or(heading).to_lowercase();
        return format!("There are no {kind} in the config.");
    }
    let width = rows.iter().map(|(id, _)| id.chars().count()).max().unwrap_or(0);
    let lines: Vec<String> = rows
        .iter()
        .map(|(id, about)| {
            if id == about {
                format!("  {id}")
            } else {
                format!("  {id:<width$}  {about}")
            }
        })
        .collect();
    format!("{heading}:\n{}", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = r#"
[[sources]]
id = "en-200"
name = "English 200"
language = "en"
category = "words"
file = "sets/english-200"

[[sources]]
id = "bigrams"
category = "ngrams"
file = "sets/bigrams"

[[sources]]
id = "wiki"
category = "sentences"
file = "wiki.txt"

[[generators]]
id = "permutation"
name = "Permutation"
accepts = ["ngrams", "words"]
produces = "permutation"
script = "generators/permutation.lua"
[generators.parameters]
n = { type = "integer", default = 50, min = 10, max = 200 }
c = { type = "integer", default = 3 }
r = { type = "integer", default = 1 }

[[drills]]
id = "ladder"
accepts = ["permutation"]
drives = ["n", "c", "r"]
script = "drills/ladder.lua"

[[drills]]
id = "wpm"
accepts = ["*"]
script = "drills/wpm.lua"
[drills.parameters]
start = { type = "number", default = 50 }

[[profiles]]
name = "Bigram ladder"
id = "bigrams"
source = "bigrams"
generator = "permutation"
drill = "ladder"
requirements = { min_wpm = 40, min_accuracy = 100 }

[[profiles]]
name = "Words"
source = "en-200"
args = { count = 10 }
drill = "wpm"
drill_args = { start = 60 }
rules = { delete_word_on_mistake = true }
"#;

    fn parse(toml: &str) -> SettingsToml {
        toml::from_str(toml).unwrap()
    }

    #[test]
    fn library_parses_and_checks() {
        let settings = parse(LIBRARY);
        settings.check_library().unwrap();
        let words = settings.profile("words").unwrap();
        assert_eq!(words.generator(), "random");
        assert_eq!(words.options.rules.as_ref().unwrap().delete_word_on_mistake, Some(true));

        let resolved = settings.check_selection(&Selection::from_profile(words)).unwrap();
        assert_eq!(resolved.source.name(), "English 200");
        assert_eq!(resolved.args["count"], ParameterValue::Integer(10));
        assert_eq!(resolved.drill_args["start"], ParameterValue::Number(60.0));

        let ladder = settings.check_selection(&Selection::from_profile(settings.profile("Bigram ladder").unwrap()));
        assert_eq!(ladder.unwrap().args["n"], ParameterValue::Integer(50));
    }

    #[test]
    fn categories_must_fit() {
        let settings = parse(LIBRARY);
        let select = |source: &str, generator: &str, drill: Option<&str>| {
            settings.check_selection(&Selection {
                source: source.into(),
                generator: generator.into(),
                drill: drill.map(Into::into),
                ..Default::default()
            })
        };
        assert!(matches!(
            select("wiki", "permutation", None),
            Err(LibraryError::SourceNotAccepted { .. })
        ));
        // `random` has no category: only drills taking any generator fit.
        let error = select("en-200", "random", Some("ladder")).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the command line: drill \"ladder\" doesn't accept generator \"random\" (it has no category)"
        );
        assert!(select("en-200", "permutation", Some("wpm")).is_ok());
        assert!(select("wiki", "verbatim", Some("wpm")).is_ok());
        let error = select("nope", "random", None).unwrap_err();
        assert!(error.to_string().starts_with("the command line refers to the unknown source \"nope\"\n\nSources (--source ID):\n  en-200"), "{error}");
    }

    #[test]
    fn driven_parameters_must_exist() {
        let mut settings = parse(LIBRARY);
        settings.generators[0].parameters.remove("r");
        settings.profiles.clear();
        assert_eq!(
            settings.check_library().unwrap_err(),
            LibraryError::MissingDriven {
                drill: "ladder".into(),
                generator: "permutation".into(),
                parameter: "r".into()
            }
        );
    }

    #[test]
    fn arguments_are_checked() {
        let settings = parse(LIBRARY);
        let select = |args: Arguments| {
            settings.check_selection(&Selection {
                source: "bigrams".into(),
                generator: "permutation".into(),
                args,
                ..Default::default()
            })
        };
        let error = select(Arguments::from([("n".into(), ParameterValue::Integer(500))])).unwrap_err();
        assert_eq!(error.to_string(), "the command line: generator \"permutation\" parameter \"n\": 500 is outside 10..=200");
        let error = select(Arguments::from([("x".into(), ParameterValue::Integer(1))])).unwrap_err();
        assert!(error.to_string().contains("has no parameter \"x\" (it has c, n, r)"), "{error}");
        let error = select(Arguments::from([("c".into(), ParameterValue::Text("3".into()))])).unwrap_err();
        assert!(error.to_string().ends_with("\"3\" is not an integer"), "{error}");

        let count = &builtin_generators()[0].parameters["count"];
        assert_eq!(count.parse("30"), Ok(ParameterValue::Integer(30)));
        assert!(count.parse("thirty").is_err());
        let start = ParameterSpec::Number { default: 1.0, min: None, max: None };
        assert_eq!(start.check(&ParameterValue::Integer(2)), Ok(ParameterValue::Number(2.0)));
    }

    #[test]
    fn duplicates_and_unknown_fields_are_errors() {
        let twice = format!("{LIBRARY}\n[[sources]]\nid = \"wiki\"\ncategory = \"x\"\nfile = \"y\"");
        assert_eq!(
            parse(&twice).check_library().unwrap_err(),
            LibraryError::Duplicate { kind: "source", id: "wiki".into() }
        );
        let builtin = "[[generators]]\nid = \"random\"\nscript = \"r.lua\"";
        assert!(matches!(parse(builtin).check_library(), Err(LibraryError::Duplicate { .. })));
        assert!(toml::from_str::<SettingsToml>("[[profiles]]\nname = \"x\"\nsource = \"s\"\nscript = \"a\"").is_err());
    }

    #[test]
    fn profile_options_apply() {
        let settings = parse(LIBRARY);
        let mut applied = settings.clone();
        applied.apply(&settings.profile("bigrams").unwrap().options);
        assert_eq!(applied.requirements().min_accuracy, 100.0);
        assert_eq!(applied.requirements().min_wpm, 40.0);
        assert!(!applied.input_rules().delete_word_on_mistake);
    }

    #[test]
    fn profile_ids() {
        let entry = |name: &str, id: Option<&str>| ProfileSection {
            name: name.into(),
            id: id.map(Into::into),
            ..Default::default()
        };
        assert_eq!(entry("10k mixed 70/30", None).id(), "10k-mixed-70-30");
        assert_eq!(entry("  Wikipedia DE!", None).id(), "wikipedia-de");
        assert_eq!(entry("Übung", None).id(), "übung");
        assert_eq!(entry("Wikipedia DE", Some("wiki-de")).id(), "wiki-de");
        assert!(entry("Wikipedia DE", Some("wiki-de")).is("Wikipedia DE"));
    }

    #[test]
    fn listings() {
        let settings = parse(LIBRARY);
        assert_eq!(
            settings.list_profiles(),
            "Profiles (--profile ID):\n  bigrams  Bigram ladder\n  words    Words"
        );
        assert!(settings.list_generators().contains("  random       Random · count=25"));
        assert!(settings.list_drills().contains("  ladder  ladder · takes permutation"));
        assert_eq!(SettingsToml::default().list_drills(), "There are no drills in the config.");
    }
}
