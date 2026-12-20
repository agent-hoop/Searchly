use std::path::{Path, PathBuf};

use memchr::memmem;
use regex::RegexBuilder;

#[derive(Clone, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

#[derive(Clone)]
pub struct Match {
    pub line: usize,
    pub text: String,
}

#[derive(Clone)]
pub struct SearchGroup {
    pub path: PathBuf,
    pub matches: Vec<Match>,
}

pub fn compile_regex(query: &str, options: &SearchOptions) -> Option<regex::Regex> {
    RegexBuilder::new(query)
        .case_insensitive(!options.case_sensitive)
        .build()
        .ok()
}

pub fn find_matches(
    content: &str,
    haystack_query: &str,
    options: &SearchOptions,
    regex: Option<&regex::Regex>,
    _path: &Path,
) -> Vec<Match> {
    let mut matches = Vec::new();

    for (index, line) in content.split_inclusive('\n').enumerate() {
        let line_text = line.trim_end_matches(['\r', '\n']);
        if let Some(regex) = regex {
            for mat in regex.find_iter(line_text) {
                if options.whole_word && !is_whole_word(line_text, mat.start(), mat.end()) {
                    continue;
                }
                matches.push(Match {
                    line: index + 1,
                    text: line_text.to_string(),
                });
            }
            continue;
        }

        let comparable = if options.case_sensitive {
            line_text.to_string()
        } else {
            line_text.to_lowercase()
        };
        let needle = if options.case_sensitive {
            haystack_query
        } else {
            haystack_query
        };
        let finder = memmem::Finder::new(needle.as_bytes());
        let mut start = 0;
        while start <= comparable.len() {
            let Some(relative) = finder.find(&comparable.as_bytes()[start..]) else {
                break;
            };
            let column = start + relative;
            let end = column + needle.len();
            if options.whole_word && !is_whole_word(&comparable, column, end) {
                start = end.max(start + 1);
                continue;
            }
            matches.push(Match {
                line: index + 1,
                text: line_text.to_string(),
            });
            start = end.max(start + 1);
        }
    }

    matches
}

fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start]
        .chars()
        .next_back()
        .map(|c| c.is_alphanumeric() || c == '_')
        .unwrap_or(false);
    let after = text[end..]
        .chars()
        .next()
        .map(|c| c.is_alphanumeric() || c == '_')
        .unwrap_or(false);
    !before && !after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_case_insensitive_substrings() {
        let matches = find_matches(
            "fn handleLogin() {}\n",
            "handlelogin",
            &SearchOptions::default(),
            None,
            Path::new("lib.rs"),
        );
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].line, 1);
    }

    #[test]
    fn whole_word_does_not_match_inside_identifier() {
        let matches = find_matches(
            "fn handleLogin() {}\n",
            "handle",
            &SearchOptions {
                whole_word: true,
                ..SearchOptions::default()
            },
            None,
            Path::new("lib.rs"),
        );
        assert_eq!(matches.len(), 0);
    }

    #[test]
    fn regex_search_works() {
        let options = SearchOptions {
            regex: true,
            ..SearchOptions::default()
        };
        let regex = compile_regex(r"user_\w+", &options);
        let matches = find_matches(
            "let user_id = 1;\n",
            "",
            &options,
            regex.as_ref(),
            Path::new("main.rs"),
        );
        assert_eq!(matches.len(), 1);
    }
}
