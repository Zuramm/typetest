use thiserror::Error;

/// Descriptive information about a test text: a title to show above it, what language it's in
/// and where it came from.
///
/// Comes from an optional header at the top of the input (see [`split_header`]), with CLI
/// flags as a fallback for whatever the header doesn't set (see [`TestMetadata::or`]). Purely
/// informational: nothing in the rules/metrics engine looks at it. Frontends display the title,
/// and all of it is recorded alongside the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestMetadata {
    /// Shown above the test text for its whole duration, e.g. progress through a practice plan.
    pub title: Option<String>,
    pub language: Option<String>,
    pub source: Option<String>,
}

impl TestMetadata {
    /// Fills each field that is `None` in `self` from `fallback`, so `header.or(flags)` lets a
    /// parsed header win and the flags fill in whatever it left out.
    pub fn or(self, fallback: TestMetadata) -> TestMetadata {
        TestMetadata {
            title: self.title.or(fallback.title),
            language: self.language.or(fallback.language),
            source: self.source.or(fallback.source),
        }
    }
}

/// Whether to look for a metadata header at the top of the input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HeaderMode {
    /// Never parse a header; the whole input is the test text.
    Never,
    /// Strip a header if one parses fully; otherwise use the input untouched.
    #[default]
    Auto,
    /// The input must start with a valid header; anything else is an error.
    Always,
}

impl HeaderMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "never" => Some(Self::Never),
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            _ => None,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HeaderError {
    #[error("input header: no header found at the top of the input")]
    Missing,

    #[error("input header line {line}: expected `key: value`")]
    InvalidLine { line: usize },

    #[error("input header line {line}: unknown key {key:?} (use title, language or source)")]
    UnknownKey { line: usize, key: String },

    #[error("input header line {line}: {key} has no value")]
    EmptyValue { line: usize, key: String },

    #[error("input header line {line}: {key} is set more than once")]
    DuplicateKey { line: usize, key: String },

    #[error("input header: must be followed by an empty line and then the test text")]
    Unterminated,

    #[error("input header: no test text after the header")]
    EmptyBody,
}

/// Splits an optional metadata header off the top of `input`, according to `mode`.
///
/// A header is one or more `key: value` lines starting at the very first line, terminated by
/// an empty line:
///
/// ```text
/// language: english
/// source: The Hobbit
///
/// In a hole in the ground there lived a hobbit.
/// ```
///
/// Keys are case-insensitive; the recognized keys are `language` and `source`. Parsing only
/// succeeds if every line before the empty line is a known key with a non-empty value, no key
/// repeats, and there is text after the empty line. In [`HeaderMode::Auto`] a failed parse
/// returns the input untouched with empty metadata, so ordinary text that merely starts with
/// something like `Note: ...` is never mangled; in [`HeaderMode::Always`] it's an error.
pub fn split_header(input: &str, mode: HeaderMode) -> Result<(TestMetadata, &str), HeaderError> {
    match mode {
        HeaderMode::Never => Ok((TestMetadata::default(), input)),
        HeaderMode::Auto => Ok(parse_header(input).unwrap_or((TestMetadata::default(), input))),
        HeaderMode::Always => parse_header(input),
    }
}

fn parse_header(input: &str) -> Result<(TestMetadata, &str), HeaderError> {
    let mut metadata = TestMetadata::default();
    let mut rest = input;
    let mut line_no = 0;

    loop {
        let (line, after) = match rest.find('\n') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None if line_no == 0 => return Err(HeaderError::Missing),
            None => return Err(HeaderError::Unterminated),
        };
        let line = line.strip_suffix('\r').unwrap_or(line);
        rest = after;

        if line.trim().is_empty() {
            break;
        }
        line_no += 1;

        let Some((key, value)) = line.split_once(':') else {
            return Err(if line_no == 1 {
                HeaderError::Missing
            } else {
                HeaderError::InvalidLine { line: line_no }
            });
        };
        let key = key.trim().to_ascii_lowercase();
        let slot = match key.as_str() {
            "title" => &mut metadata.title,
            "language" => &mut metadata.language,
            "source" => &mut metadata.source,
            _ => return Err(HeaderError::UnknownKey { line: line_no, key }),
        };
        if slot.is_some() {
            return Err(HeaderError::DuplicateKey { line: line_no, key });
        }
        let value = value.trim();
        if value.is_empty() {
            return Err(HeaderError::EmptyValue { line: line_no, key });
        }
        *slot = Some(value.to_owned());
    }

    if line_no == 0 {
        return Err(HeaderError::Missing);
    }
    if rest.trim().is_empty() {
        return Err(HeaderError::EmptyBody);
    }
    Ok((metadata, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(language: Option<&str>, source: Option<&str>) -> TestMetadata {
        TestMetadata {
            title: None,
            language: language.map(str::to_owned),
            source: source.map(str::to_owned),
        }
    }

    fn auto(input: &str) -> (TestMetadata, &str) {
        split_header(input, HeaderMode::Auto).unwrap()
    }

    fn always(input: &str) -> Result<(TestMetadata, &str), HeaderError> {
        split_header(input, HeaderMode::Always)
    }

    #[test]
    fn parses_and_strips_header() {
        let (m, rest) = auto("language: english\nsource: The Hobbit\n\nhello world");
        assert_eq!(m, meta(Some("english"), Some("The Hobbit")));
        assert_eq!(rest, "hello world");
    }

    #[test]
    fn parses_title() {
        let (m, rest) = auto("title: Bigrams · batch 3/10\nlanguage: de\n\nhallo");
        assert_eq!(m.title.as_deref(), Some("Bigrams · batch 3/10"));
        assert_eq!(m.language.as_deref(), Some("de"));
        assert_eq!(rest, "hallo");
    }

    #[test]
    fn single_key_and_case_insensitive_key() {
        let (m, rest) = auto("Language:  german \n\nhallo");
        assert_eq!(m, meta(Some("german"), None));
        assert_eq!(rest, "hallo");
    }

    #[test]
    fn value_may_contain_colons() {
        let (m, _) = auto("source: https://example.com/a\n\nx");
        assert_eq!(m.source.as_deref(), Some("https://example.com/a"));
    }

    #[test]
    fn crlf_line_endings() {
        let (m, rest) = auto("language: english\r\n\r\nhello");
        assert_eq!(m, meta(Some("english"), None));
        assert_eq!(rest, "hello");
    }

    #[test]
    fn never_leaves_valid_header_in_place() {
        let input = "language: english\n\nhello";
        assert_eq!(
            split_header(input, HeaderMode::Never),
            Ok((TestMetadata::default(), input))
        );
    }

    #[test]
    fn auto_leaves_unparseable_input_untouched() {
        for input in [
            "the quick brown fox\n\njumps",
            "Note: read carefully\n\nthe text",
            "language: english\nhello world",
            "language: english\n\n",
            "language: a\nlanguage: b\n\nx",
            "language:\n\nx",
            "\nlanguage: english\n\nx",
        ] {
            assert_eq!(auto(input), (TestMetadata::default(), input), "{input:?}");
        }
    }

    #[test]
    fn always_reports_why_parsing_failed() {
        assert_eq!(always("just text"), Err(HeaderError::Missing));
        assert_eq!(always("just text\n\nmore"), Err(HeaderError::Missing));
        assert_eq!(always("\nlanguage: english\n\nx"), Err(HeaderError::Missing));
        assert_eq!(
            always("language: en\nnot a pair\n\nx"),
            Err(HeaderError::InvalidLine { line: 2 })
        );
        assert_eq!(
            always("Note: hi\n\nx"),
            Err(HeaderError::UnknownKey {
                line: 1,
                key: "note".into()
            })
        );
        assert_eq!(
            always("source:\n\nx"),
            Err(HeaderError::EmptyValue {
                line: 1,
                key: "source".into()
            })
        );
        assert_eq!(
            always("language: a\nlanguage: b\n\nx"),
            Err(HeaderError::DuplicateKey {
                line: 2,
                key: "language".into()
            })
        );
        assert_eq!(always("language: en\nhello"), Err(HeaderError::Unterminated));
        assert_eq!(always("language: en\n\n  \n"), Err(HeaderError::EmptyBody));
    }

    #[test]
    fn always_accepts_valid_header() {
        assert_eq!(
            always("source: book\n\nx"),
            Ok((meta(None, Some("book")), "x"))
        );
    }

    #[test]
    fn header_wins_and_fallback_fills_gaps() {
        let header = meta(Some("english"), None);
        let flags = TestMetadata {
            title: Some("from flag".into()),
            ..meta(Some("german"), Some("cli"))
        };
        assert_eq!(
            header.or(flags),
            TestMetadata {
                title: Some("from flag".into()),
                ..meta(Some("english"), Some("cli"))
            }
        );
    }

    #[test]
    fn parse_header_mode() {
        assert_eq!(HeaderMode::parse("Always"), Some(HeaderMode::Always));
        assert_eq!(HeaderMode::parse("nope"), None);
    }
}
