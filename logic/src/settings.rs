use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::input::{DeleteWord, DeleteWordMode};
use crate::input_policy::{CorrectionMode, Difficulty, InputRules, StopOnError};
use crate::pace::PaceCaret;
use crate::timing::{HitErrorBar, HitReference};
use crate::runner::TestRequirements;

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct InputSection {
    #[serde(default)]
    pub difficulty: Difficulty,
    #[serde(default)]
    pub delete_word_on_mistake: bool,
    #[serde(default)]
    pub delete_word_on_backspace: bool,
    #[serde(default)]
    pub delete_word_mode: DeleteWordMode,
    #[serde(default)]
    pub delete_word_stop_at_punctuation: bool,
    /// `"letter"`: a wrong letter isn't entered; `"word"`: the next word waits for a right one.
    #[serde(default)]
    pub stop_on_error: StopOnError,
    /// `"letter"`: typed text lines up letter for letter; `"word"`: whitespace moves to the
    /// next word, so a mistake stays in its word.
    #[serde(default)]
    pub correction: CorrectionMode,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct RequirementsSection {
    #[serde(default)]
    pub min_wpm: f64,
    #[serde(default)]
    pub min_accuracy: f64,
    #[serde(default)]
    pub min_consistency: f64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HistorySection {
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for HistorySection {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct TextSection {
    #[serde(default)]
    pub standardize_typography: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct DisplaySection {
    #[serde(default)]
    pub pace_caret: PaceCaret,
    #[serde(default)]
    pub hit_error_bar: HitErrorBar,
}

/// One `[[profiles]]` entry: a named practice routine, either a Lua `script` or a shell
/// `command` whose output is the test text, repeated until canceled.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSection {
    /// Shown in the app and in errors.
    pub name: String,
    /// Short name for the command line (`--profile ID`), history and the saved state; derived
    /// from `name` when left out, see [`ProfileSection::id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Working directory for the profile; defaults to the script's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// Typing time after which a run of the profile ends (after the test that reaches it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
}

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
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct SettingsToml {
    #[serde(default)]
    pub input: InputSection,
    #[serde(default)]
    pub requirements: RequirementsSection,
    #[serde(default)]
    pub history: HistorySection,
    #[serde(default)]
    pub text: TextSection,
    #[serde(default)]
    pub display: DisplaySection,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ProfileSection>,
}

pub struct SettingsLookup<'a> {
    pub config_path: Option<&'a Path>,
    pub skip_file: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RequirementCliOverrides {
    pub min_wpm: Option<f64>,
    pub min_accuracy: Option<f64>,
    pub min_consistency: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InputCliOverrides {
    pub difficulty: Option<Difficulty>,
    pub delete_word_on_mistake: bool,
    pub delete_word_on_backspace: bool,
    pub delete_word_mode: Option<DeleteWordMode>,
    pub delete_word_stop_at_punctuation: bool,
    pub stop_on_error: Option<StopOnError>,
    pub correction: Option<CorrectionMode>,
}

pub fn default_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("typetest")
        .join("config.toml")
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("config file not found: {}", path.display())]
    ConfigNotFound { path: PathBuf },

    #[error("failed to read config at {}", path.display())]
    Read {
        path: PathBuf,
        source: io::Error,
    },

    #[error("failed to write config at {}", path.display())]
    Write {
        path: PathBuf,
        source: io::Error,
    },

    #[error("failed to parse config{}", path.as_ref().map(|p| format!(" at {}", p.display())).unwrap_or_default())]
    Parse {
        path: Option<PathBuf>,
        source: toml::de::Error,
    },

    #[error("failed to serialize config")]
    Serialize(#[from] toml::ser::Error),
}

impl SettingsToml {
    pub fn load(lookup: SettingsLookup<'_>) -> Result<Self, SettingsError> {
        if lookup.skip_file {
            return Ok(Self::default());
        }

        let explicit = lookup.config_path.is_some();
        let path = match lookup.config_path {
            Some(p) => p.to_path_buf(),
            None => default_config_path(),
        };

        let contents = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if explicit {
                    return Err(SettingsError::ConfigNotFound { path });
                }
                return Ok(Self::default());
            }
            Err(source) => return Err(SettingsError::Read { path, source }),
        };

        toml::from_str(&contents).map_err(|source| SettingsError::Parse {
            path: Some(path),
            source,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|source| SettingsError::Write {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let contents = self.to_toml_string()?;
        std::fs::write(path, contents).map_err(|source| SettingsError::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn to_toml_string(&self) -> Result<String, SettingsError> {
        toml::to_string_pretty(self).map_err(SettingsError::from)
    }

    pub fn merge_requirements(&mut self, cli: &RequirementCliOverrides) {
        if let Some(v) = cli.min_wpm {
            self.requirements.min_wpm = v;
        }
        if let Some(v) = cli.min_accuracy {
            self.requirements.min_accuracy = v;
        }
        if let Some(v) = cli.min_consistency {
            self.requirements.min_consistency = v;
        }
    }

    pub fn merge_input(&mut self, cli: &InputCliOverrides) {
        if let Some(d) = cli.difficulty {
            self.input.difficulty = d;
        }
        if cli.delete_word_on_mistake {
            self.input.delete_word_on_mistake = true;
        }
        if cli.delete_word_on_backspace {
            self.input.delete_word_on_backspace = true;
        }
        if let Some(mode) = cli.delete_word_mode {
            self.input.delete_word_mode = mode;
        }
        if cli.delete_word_stop_at_punctuation {
            self.input.delete_word_stop_at_punctuation = true;
        }
        if let Some(stop_on_error) = cli.stop_on_error {
            self.input.stop_on_error = stop_on_error;
        }
        if let Some(correction) = cli.correction {
            self.input.correction = correction;
        }
    }

    pub fn merge_text(&mut self, standardize_typography: bool) {
        if standardize_typography {
            self.text.standardize_typography = true;
        }
    }

    pub fn merge_display(&mut self, pace_caret: Option<PaceCaret>, hit_error_bar: Option<HitErrorBar>) {
        if let Some(pace_caret) = pace_caret {
            self.display.pace_caret = pace_caret;
        }
        if let Some(hit_error_bar) = hit_error_bar {
            self.display.hit_error_bar = hit_error_bar;
        }
    }

    /// What the hit error bar measures against; `None` when it is off.
    pub fn hit_reference(&self) -> Option<HitReference> {
        self.display.hit_error_bar.reference(self.pace_wpm())
    }

    /// Speed of the pace caret, resolved against the requirements; `None` when it is off.
    pub fn pace_wpm(&self) -> Option<f64> {
        self.display.pace_caret.target_wpm(&self.requirements())
    }

    pub fn input_rules(&self) -> InputRules {
        InputRules {
            difficulty: self.input.difficulty,
            delete_word_on_mistake: self.input.delete_word_on_mistake,
            delete_word_on_backspace: self.input.delete_word_on_backspace,
            delete_word: DeleteWord {
                mode: self.input.delete_word_mode,
                stop_at_punctuation: self.input.delete_word_stop_at_punctuation,
            },
            stop_on_error: self.input.stop_on_error,
            correction: self.input.correction,
        }
    }

    pub fn requirements(&self) -> TestRequirements {
        TestRequirements {
            min_wpm: self.requirements.min_wpm,
            min_accuracy: self.requirements.min_accuracy,
            min_consistency: self.requirements.min_consistency,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_config_path(label: &str) -> PathBuf {
        let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "typetest_settings_{}_{}_{label}.toml",
            std::process::id(),
            n
        ))
    }

    #[test]
    fn default_round_trip() {
        let settings = SettingsToml::default();
        let toml = settings.to_toml_string().unwrap();
        let parsed: SettingsToml = toml::from_str(&toml).unwrap();
        assert_eq!(settings, parsed);
    }

    #[test]
    fn partial_requirements_file() {
        let input = r#"
[requirements]
min_wpm = 60
"#;
        let parsed: SettingsToml = toml::from_str(input).unwrap();
        assert_eq!(parsed.requirements.min_wpm, 60.0);
        assert_eq!(parsed.requirements.min_accuracy, 0.0);
        assert_eq!(parsed.requirements.min_consistency, 0.0);
    }

    #[test]
    fn requirements_dispersal() {
        let settings = SettingsToml {
            requirements: RequirementsSection {
                min_wpm: 40.0,
                min_accuracy: 95.0,
                min_consistency: 80.0,
            },
            ..SettingsToml::default()
        };
        let req = settings.requirements();
        assert_eq!(req.min_wpm, 40.0);
        assert_eq!(req.min_accuracy, 95.0);
        assert_eq!(req.min_consistency, 80.0);
    }

    #[test]
    fn pace_caret_from_file_and_flag() {
        let parse = |toml: &str| toml::from_str::<SettingsToml>(toml).unwrap();
        assert_eq!(SettingsToml::default().pace_wpm(), None);
        assert_eq!(parse("[display]\npace_caret = 65").pace_wpm(), Some(65.0));

        let mut settings =
            parse("[display]\npace_caret = \"requirement\"\n[requirements]\nmin_wpm = 40.0");
        assert_eq!(settings.pace_wpm(), Some(40.0));
        settings.merge_display(Some(PaceCaret::Off), None);
        assert_eq!(settings.pace_wpm(), None);
        settings.merge_display(None, None);
        assert_eq!(settings.pace_wpm(), None);

        assert!(toml::from_str::<SettingsToml>("[display]\npace_caret = \"fast\"").is_err());
        assert!(toml::from_str::<SettingsToml>("[display]\npace_caret = -3").is_err());
    }

    #[test]
    fn hit_error_bar_uses_pace_caret_for_cadence() {
        let parse = |toml: &str| toml::from_str::<SettingsToml>(toml).unwrap();
        assert_eq!(SettingsToml::default().hit_reference(), None);
        assert_eq!(parse("[display]\nhit_error_bar = \"on\"").hit_reference(), Some(HitReference::Core));
        assert_eq!(
            parse("[display]\nhit_error_bar = \"on\"\npace_caret = 60").hit_reference(),
            Some(HitReference::Cadence { target_ms: 200.0 })
        );
        let mut settings = parse("[display]\nhit_error_bar = \"core\"\npace_caret = 60");
        assert_eq!(settings.hit_reference(), Some(HitReference::Core));
        settings.merge_display(None, Some(HitErrorBar::Off));
        assert_eq!(settings.hit_reference(), None);
    }

    #[test]
    fn profiles_list() {
        let settings: SettingsToml = toml::from_str(
            r#"
[[profiles]]
name = "30 minutes"
script = "~/typing/thirty.lua"

[[profiles]]
name = "German news"
command = "./gen.sh de 40"
cwd = "~/typing"
"#,
        )
        .unwrap();
        assert_eq!(settings.profiles.len(), 2);
        assert_eq!(settings.profiles[0].id(), "30-minutes");
        assert!(settings.profiles[1].is("German news") && settings.profiles[1].is("german-news"));
        assert_eq!(settings.profiles[0].script.as_deref(), Some(Path::new("~/typing/thirty.lua")));
        assert_eq!(settings.profiles[1].command.as_deref(), Some("./gen.sh de 40"));
        assert!(toml::from_str::<SettingsToml>("[[profiles]]\nname = \"x\"\nscirpt = \"a\"").is_err());
    }

    #[test]
    fn correction_mode_from_file_and_flag() {
        let mut settings: SettingsToml = toml::from_str("[input]\ncorrection = \"word\"").unwrap();
        assert_eq!(settings.input_rules().correction, CorrectionMode::Word);
        settings.merge_input(&InputCliOverrides {
            correction: Some(CorrectionMode::Letter),
            ..Default::default()
        });
        assert_eq!(settings.input_rules().correction, CorrectionMode::Letter);
        assert_eq!(SettingsToml::default().input_rules().correction, CorrectionMode::Letter);
    }

    #[test]
    fn stop_on_error_from_file_and_flag() {
        let mut settings: SettingsToml = toml::from_str("[input]\nstop_on_error = \"word\"").unwrap();
        assert_eq!(settings.input_rules().stop_on_error, StopOnError::Word);
        settings.merge_input(&InputCliOverrides {
            stop_on_error: Some(StopOnError::Letter),
            ..Default::default()
        });
        assert_eq!(settings.input_rules().stop_on_error, StopOnError::Letter);
        assert!(toml::from_str::<SettingsToml>("[input]\nstop_on_error = \"yes\"").is_err());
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
    fn load_explicit_path() {
        let path = temp_config_path("load");
        fs::write(
            &path,
            r#"
[requirements]
min_wpm = 50
"#,
        )
        .unwrap();

        let loaded = SettingsToml::load(SettingsLookup {
            config_path: Some(&path),
            skip_file: false,
        })
        .unwrap();
        assert_eq!(loaded.requirements.min_wpm, 50.0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn load_explicit_missing_path_errors() {
        let path = temp_config_path("missing");
        let err = SettingsToml::load(SettingsLookup {
            config_path: Some(&path),
            skip_file: false,
        })
        .unwrap_err();
        assert!(matches!(err, SettingsError::ConfigNotFound { .. }));
    }

    #[test]
    fn load_skip_file_returns_defaults() {
        let loaded = SettingsToml::load(SettingsLookup {
            config_path: None,
            skip_file: true,
        })
        .unwrap();
        assert_eq!(loaded, SettingsToml::default());
    }

    #[test]
    fn save_and_reload() {
        let path = temp_config_path("save");
        let settings = SettingsToml {
            requirements: RequirementsSection {
                min_wpm: 30.0,
                min_accuracy: 90.0,
                min_consistency: 70.0,
            },
            ..SettingsToml::default()
        };
        settings.save(&path).unwrap();

        let loaded = SettingsToml::load(SettingsLookup {
            config_path: Some(&path),
            skip_file: false,
        })
        .unwrap();
        assert_eq!(loaded, settings);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn merge_keeps_file_when_cli_unset() {
        let mut settings = SettingsToml {
            requirements: RequirementsSection {
                min_wpm: 50.0,
                min_accuracy: 0.0,
                min_consistency: 0.0,
            },
            ..SettingsToml::default()
        };
        settings.merge_requirements(&RequirementCliOverrides::default());
        assert_eq!(settings.requirements.min_wpm, 50.0);
    }

    #[test]
    fn merge_cli_overrides_file() {
        let mut settings = SettingsToml {
            requirements: RequirementsSection {
                min_wpm: 50.0,
                min_accuracy: 0.0,
                min_consistency: 0.0,
            },
            ..SettingsToml::default()
        };
        settings.merge_requirements(&RequirementCliOverrides {
            min_wpm: Some(80.0),
            min_accuracy: None,
            min_consistency: None,
        });
        assert_eq!(settings.requirements.min_wpm, 80.0);
    }

    #[test]
    fn partial_input_file() {
        let input = r#"
[input]
difficulty = "expert"
"#;
        let parsed: SettingsToml = toml::from_str(input).unwrap();
        assert_eq!(parsed.input.difficulty, Difficulty::Expert);
        assert_eq!(parsed.input_rules().difficulty, Difficulty::Expert);
    }

    #[test]
    fn input_dispersal() {
        let settings = SettingsToml {
            input: InputSection {
                difficulty: Difficulty::Master,
                ..InputSection::default()
            },
            ..SettingsToml::default()
        };
        assert_eq!(settings.input_rules().difficulty, Difficulty::Master);
    }

    #[test]
    fn merge_input_cli_overrides_file() {
        let mut settings = SettingsToml {
            input: InputSection {
                difficulty: Difficulty::Expert,
                ..InputSection::default()
            },
            ..SettingsToml::default()
        };
        settings.merge_input(&InputCliOverrides {
            difficulty: Some(Difficulty::Normal),
            delete_word_on_mistake: false,
            delete_word_on_backspace: false,
            ..Default::default()
        });
        assert_eq!(settings.input.difficulty, Difficulty::Normal);
    }

    #[test]
    fn merge_input_cli_enables_delete_word_on_mistake() {
        let mut settings = SettingsToml::default();
        settings.merge_input(&InputCliOverrides {
            difficulty: None,
            delete_word_on_mistake: true,
            delete_word_on_backspace: false,
            ..Default::default()
        });
        assert!(settings.input.delete_word_on_mistake);
        assert!(settings.input_rules().delete_word_on_mistake);
    }

    #[test]
    fn merge_input_cli_enables_delete_word_on_backspace() {
        let mut settings = SettingsToml::default();
        settings.merge_input(&InputCliOverrides {
            difficulty: None,
            delete_word_on_mistake: false,
            delete_word_on_backspace: true,
            ..Default::default()
        });
        assert!(settings.input.delete_word_on_backspace);
        assert!(settings.input_rules().delete_word_on_backspace);
    }

    #[test]
    fn merge_input_cli_sets_delete_word_rule() {
        let mut settings = SettingsToml::default();
        settings.merge_input(&InputCliOverrides {
            delete_word_mode: Some(DeleteWordMode::Expected),
            delete_word_stop_at_punctuation: true,
            ..Default::default()
        });
        assert_eq!(
            settings.input_rules().delete_word,
            DeleteWord {
                mode: DeleteWordMode::Expected,
                stop_at_punctuation: true,
            }
        );
    }

    #[test]
    fn delete_word_rule_from_file() {
        let settings: SettingsToml = toml::from_str(
            r#"
            [input]
            delete_word_mode = "expected"
            delete_word_stop_at_punctuation = true
            "#,
        )
        .unwrap();
        assert_eq!(settings.input.delete_word_mode, DeleteWordMode::Expected);
        assert!(settings.input.delete_word_stop_at_punctuation);
        let parsed: SettingsToml = toml::from_str(&settings.to_toml_string().unwrap()).unwrap();
        assert_eq!(settings, parsed);
    }

    #[test]
    fn merge_defaults_plus_cli() {
        let mut settings = SettingsToml::load(SettingsLookup {
            config_path: None,
            skip_file: true,
        })
        .unwrap();
        settings.merge_requirements(&RequirementCliOverrides {
            min_wpm: Some(60.0),
            min_accuracy: None,
            min_consistency: None,
        });
        assert_eq!(settings.requirements().min_wpm, 60.0);
    }

    #[test]
    fn standardize_typography_off_by_default() {
        assert!(!SettingsToml::default().text.standardize_typography);
    }

    #[test]
    fn text_section_parses_and_merges() {
        let input = r#"
[text]
standardize_typography = true
"#;
        let parsed: SettingsToml = toml::from_str(input).unwrap();
        assert!(parsed.text.standardize_typography);

        let mut settings = SettingsToml::default();
        settings.merge_text(false);
        assert!(!settings.text.standardize_typography);
        settings.merge_text(true);
        assert!(settings.text.standardize_typography);
    }

    #[test]
    fn history_enabled_by_default() {
        assert!(SettingsToml::default().history.enabled);
    }

    #[test]
    fn missing_history_section_defaults_to_enabled() {
        let input = r#"
[requirements]
min_wpm = 60
"#;
        let parsed: SettingsToml = toml::from_str(input).unwrap();
        assert!(parsed.history.enabled);
    }

    #[test]
    fn history_disabled_round_trips() {
        let input = r#"
[history]
enabled = false
"#;
        let parsed: SettingsToml = toml::from_str(input).unwrap();
        assert!(!parsed.history.enabled);

        let toml = parsed.to_toml_string().unwrap();
        let reparsed: SettingsToml = toml::from_str(&toml).unwrap();
        assert_eq!(parsed, reparsed);
    }
}
