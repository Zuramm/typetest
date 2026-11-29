//! Matching a test's free-form `language` (from the input header or `--language`) against the
//! languages of the user's keyboard layouts. Platform-independent; the frontends list the
//! layouts and do the switching.

/// A language as a lowercase BCP 47-ish tag: `base` like `de`, optional `region` like `ch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageTag {
    pub base: String,
    pub region: Option<String>,
}

/// English and native names of common languages, for headers like `language: German`.
const NAMES: &[(&str, &str)] = &[
    ("english", "en"),
    ("german", "de"),
    ("deutsch", "de"),
    ("french", "fr"),
    ("français", "fr"),
    ("francais", "fr"),
    ("spanish", "es"),
    ("español", "es"),
    ("espanol", "es"),
    ("italian", "it"),
    ("italiano", "it"),
    ("portuguese", "pt"),
    ("português", "pt"),
    ("dutch", "nl"),
    ("nederlands", "nl"),
    ("swedish", "sv"),
    ("svenska", "sv"),
    ("norwegian", "nb"),
    ("norsk", "nb"),
    ("danish", "da"),
    ("dansk", "da"),
    ("finnish", "fi"),
    ("suomi", "fi"),
    ("polish", "pl"),
    ("polski", "pl"),
    ("czech", "cs"),
    ("čeština", "cs"),
    ("slovak", "sk"),
    ("hungarian", "hu"),
    ("magyar", "hu"),
    ("romanian", "ro"),
    ("turkish", "tr"),
    ("türkçe", "tr"),
    ("greek", "el"),
    ("russian", "ru"),
    ("ukrainian", "uk"),
    ("japanese", "ja"),
    ("chinese", "zh"),
    ("korean", "ko"),
    ("arabic", "ar"),
    ("hebrew", "he"),
    ("hindi", "hi"),
];

impl LanguageTag {
    /// Parses a tag (`de`, `de-CH`, `de_CH`, `zh-Hant-TW`) or a language name (`German`,
    /// `deutsch`). `None` for anything else, in which case no layout is switched.
    pub fn parse(language: &str) -> Option<Self> {
        let language = language.trim().to_lowercase();
        if let Some(&(_, code)) = NAMES.iter().find(|(name, _)| *name == language) {
            return Some(Self {
                base: code.to_owned(),
                region: None,
            });
        }

        let mut parts = language.split(['-', '_']);
        let base = parts.next()?;
        if !(2..=3).contains(&base.len()) || !base.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        // A region is two letters or three digits; script subtags (`Hant`) are skipped.
        let region = parts.find(|part| {
            (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
                || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()))
        });
        Some(Self {
            base: base.to_owned(),
            region: region.map(str::to_owned),
        })
    }

    /// How well a layout language serves this language: 3 exact, 2 same base without region,
    /// 1 same base with another region, 0 not at all.
    fn score(&self, layout_language: &str) -> u8 {
        let Some(other) = Self::parse(layout_language) else {
            return 0;
        };
        if other.base != self.base {
            0
        } else if other.region == self.region {
            3
        } else if other.region.is_none() {
            2
        } else {
            1
        }
    }
}

/// A keyboard layout as the frontend sees it: an opaque id and its languages, primary first.
///
/// Only the primary language says what the layout is for. macOS lists dozens of further
/// languages per layout (everything its characters can spell; the US layout includes `de`),
/// so those are ignored for matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardLayout {
    pub id: String,
    pub languages: Vec<String>,
}

impl KeyboardLayout {
    fn score(&self, tag: &LanguageTag) -> u8 {
        self.languages.first().map_or(0, |primary| tag.score(primary))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutChoice {
    /// The current layout is already made for the language; leave it, so e.g. Swiss German
    /// isn't replaced by plain German.
    KeepCurrent,
    /// Switch to this layout (its index in the candidates).
    Switch(usize),
    /// Unknown language or no enabled layout made for it; leave the current layout.
    NoMatch,
}

/// Picks the enabled layout that best fits `language`, by its primary language. Ties go to
/// the earlier candidate (the order of the user's input menu).
pub fn choose_layout(
    language: &str,
    current: Option<&KeyboardLayout>,
    candidates: &[KeyboardLayout],
) -> LayoutChoice {
    let Some(tag) = LanguageTag::parse(language) else {
        return LayoutChoice::NoMatch;
    };
    if current.is_some_and(|layout| layout.score(&tag) > 0) {
        return LayoutChoice::KeepCurrent;
    }

    let mut best: Option<(usize, u8)> = None;
    for (index, layout) in candidates.iter().enumerate() {
        let score = layout.score(&tag);
        if score > 0 && best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((index, score));
        }
    }
    match best {
        Some((index, _)) => LayoutChoice::Switch(index),
        None => LayoutChoice::NoMatch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(id: &str, languages: &[&str]) -> KeyboardLayout {
        KeyboardLayout {
            id: id.to_owned(),
            languages: languages.iter().map(|&l| l.to_owned()).collect(),
        }
    }

    fn tag(base: &str, region: Option<&str>) -> Option<LanguageTag> {
        Some(LanguageTag {
            base: base.to_owned(),
            region: region.map(str::to_owned),
        })
    }

    #[test]
    fn parses_tags_and_names() {
        assert_eq!(LanguageTag::parse("de"), tag("de", None));
        assert_eq!(LanguageTag::parse(" de_CH "), tag("de", Some("ch")));
        assert_eq!(LanguageTag::parse("zh-Hant-TW"), tag("zh", Some("tw")));
        assert_eq!(LanguageTag::parse("es-419"), tag("es", Some("419")));
        assert_eq!(LanguageTag::parse("German"), tag("de", None));
        assert_eq!(LanguageTag::parse("Français"), tag("fr", None));
        assert_eq!(LanguageTag::parse("klingon"), None);
        assert_eq!(LanguageTag::parse(""), None);
    }

    #[test]
    fn keeps_current_layout_when_it_fits() {
        let swiss = layout("swiss", &["de-CH", "fr-CH"]);
        let german = layout("german", &["de"]);
        assert_eq!(
            choose_layout("de", Some(&swiss), &[german, swiss.clone()]),
            LayoutChoice::KeepCurrent
        );
    }

    #[test]
    fn switches_to_best_match() {
        let us = layout("us", &["en"]);
        let swiss = layout("swiss", &["de-CH"]);
        let german = layout("german", &["de"]);
        let candidates = [us.clone(), swiss, german];
        assert_eq!(choose_layout("de", Some(&us), &candidates), LayoutChoice::Switch(2));
        assert_eq!(choose_layout("de-CH", Some(&us), &candidates), LayoutChoice::Switch(1));
        assert_eq!(choose_layout("deutsch", None, &candidates), LayoutChoice::Switch(2));
    }

    #[test]
    fn matches_only_primary_languages_then_menu_order() {
        // Like macOS, where the US layout also lists `de` among the languages it can type.
        let us = layout("us", &["en", "de", "fr"]);
        let multi = layout("multi", &["en", "de"]);
        let german_a = layout("german-a", &["de"]);
        let german_b = layout("german-b", &["de"]);
        assert_eq!(
            choose_layout("de", Some(&us), &[multi, german_a, german_b]),
            LayoutChoice::Switch(1)
        );
        assert_eq!(choose_layout("fr", Some(&us), &[us.clone()]), LayoutChoice::NoMatch);
    }

    #[test]
    fn leaves_layout_without_match() {
        let us = layout("us", &["en"]);
        assert_eq!(choose_layout("ja", Some(&us), &[us.clone()]), LayoutChoice::NoMatch);
        assert_eq!(choose_layout("klingon", Some(&us), &[us.clone()]), LayoutChoice::NoMatch);
    }
}
