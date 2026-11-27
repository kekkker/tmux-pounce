//! Finds matches in the captured pane and renders them with hints.

use std::collections::{HashMap, HashSet};
use std::io::{self, Write};

use pcre2::bytes::Regex;
use unicode_width::UnicodeWidthChar;

use crate::formatter::MatchFormatter;
use crate::huffman;
use crate::state::State;

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub text: String,
    pub hint: String,
    /// `(line, column)` of the captured text, column counted in chars.
    pub offset: (usize, usize),
}

#[derive(Debug)]
pub enum Error {
    TooManyMatches,
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::TooManyMatches => f.write_str("Too many matches"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// A match within a line, as byte ranges.
struct Found {
    start: usize,
    end: usize,
    /// Range of the `(?<match>...)` group, when the pattern has one.
    capture: Option<(usize, usize)>,
}

impl Found {
    fn captured<'a>(&self, line: &'a str) -> &'a str {
        let (start, end) = self.capture.unwrap_or((self.start, self.end));
        &line[start..end]
    }
}

pub struct Hinter {
    lines: Vec<String>,
    width: usize,
    regex: Regex,
    match_groups: Vec<usize>,
    alphabet: Vec<String>,
    formatter: MatchFormatter,
    /// Identical matches share one hint (not used in jump mode, where every
    /// position matters).
    reuse_hints: bool,
    n_matches: usize,
    hints: Vec<String>,
    target_by_hint: HashMap<String, Target>,
    hint_by_text: HashMap<String, String>,
}

impl Hinter {
    pub fn new(
        lines: Vec<String>,
        width: usize,
        regex: Regex,
        alphabet: Vec<String>,
        formatter: MatchFormatter,
        reuse_hints: bool,
    ) -> Self {
        let match_groups = regex
            .capture_names()
            .iter()
            .enumerate()
            .filter(|(_, name)| name.as_deref() == Some("match"))
            .map(|(i, _)| i)
            .collect();

        let mut hinter = Hinter {
            lines,
            width,
            regex,
            match_groups,
            alphabet,
            formatter,
            reuse_hints,
            n_matches: 0,
            hints: Vec::new(),
            target_by_hint: HashMap::new(),
            hint_by_text: HashMap::new(),
        };
        hinter.n_matches = hinter.count_matches();
        hinter
    }

    pub fn lookup(&self, hint: &str) -> Option<&Target> {
        self.target_by_hint.get(hint)
    }

    /// Renders every line, highlighting matches whose hint starts with what
    /// was typed so far.
    pub fn run(&mut self, state: &State, out: &mut impl Write) -> Result<(), Error> {
        self.hints = huffman::generate_hints(&self.alphabet, self.n_matches);
        self.target_by_hint.clear();
        self.hint_by_text.clear();

        let lines = std::mem::take(&mut self.lines);
        let result = (|| {
            let mut rendered = String::new();
            for (index, line) in lines.iter().enumerate() {
                self.render_line(line, index, state, &mut rendered)?;
                if index + 1 < lines.len() {
                    rendered.push('\n');
                }
            }
            out.write_all(rendered.as_bytes())?;
            out.flush()?;
            Ok(())
        })();
        self.lines = lines;
        result
    }

    fn render_line(
        &mut self,
        line: &str,
        index: usize,
        state: &State,
        out: &mut String,
    ) -> Result<(), Error> {
        let mut result = String::new();
        let mut last = 0;
        for found in self.find(line) {
            result.push_str(&line[last..found.start]);
            result.push_str(&self.replace(line, &found, index, state)?);
            last = found.end;
        }
        result.push_str(&line[last..]);

        let tab_positions: Vec<usize> = line
            .chars()
            .enumerate()
            .filter(|(_, c)| *c == '\t')
            .map(|(i, _)| i)
            .collect();
        let (result, tab_correction) = expand_tabs(&result, &tab_positions);

        let line_width: usize = line
            .chars()
            .map(|c| if c == '\t' { 1 } else { c.width().unwrap_or(0) })
            .sum();
        let padding = self.width.saturating_sub(line_width + tab_correction);

        out.push_str(&self.formatter.backdrop_style);
        out.push_str(&result);
        out.extend(std::iter::repeat_n(' ', padding));
        Ok(())
    }

    fn replace(
        &mut self,
        line: &str,
        found: &Found,
        line_index: usize,
        state: &State,
    ) -> Result<String, Error> {
        let text = &line[found.start..found.end];
        let captured = found.captured(line);
        let relative_offset = found.capture.map(|(start, _)| {
            (
                line[found.start..start].chars().count(),
                captured.chars().count(),
            )
        });
        let column = line[..found.start].chars().count() + relative_offset.map_or(0, |o| o.0);

        let hint = self.hint_for_text(captured)?;

        // The hint would be longer than the text it covers, give it back.
        if hint.chars().count() > captured.chars().count() {
            self.hints.push(hint);
            return Ok(text.to_owned());
        }

        self.target_by_hint.insert(
            hint.clone(),
            Target {
                text: captured.to_owned(),
                hint: hint.clone(),
                offset: (line_index, column),
            },
        );
        self.hint_by_text.insert(captured.to_owned(), hint.clone());

        if !state.input.is_empty() && !hint.starts_with(&state.input) {
            return Ok(text.to_owned());
        }

        let selected = state.selected_hints.contains(&hint);
        Ok(self
            .formatter
            .format(&hint, text, selected, relative_offset))
    }

    fn hint_for_text(&mut self, text: &str) -> Result<String, Error> {
        if self.reuse_hints
            && let Some(hint) = self.hint_by_text.get(text)
        {
            return Ok(hint.clone());
        }
        self.hints.pop().ok_or(Error::TooManyMatches)
    }

    fn find(&self, line: &str) -> Vec<Found> {
        let mut found = Vec::new();
        for caps in self.regex.captures_iter(line.as_bytes()) {
            let Ok(caps) = caps else { break };
            let Some(whole) = caps.get(0) else { continue };
            // Empty matches can't be highlighted or selected.
            if whole.start() == whole.end() {
                continue;
            }
            let capture = self
                .match_groups
                .iter()
                .find_map(|&i| caps.get(i))
                .map(|m| (m.start(), m.end()))
                .filter(|&(start, end)| start >= whole.start() && end <= whole.end());
            found.push(Found {
                start: whole.start(),
                end: whole.end(),
                capture,
            });
        }
        found
    }

    fn count_matches(&self) -> usize {
        if self.reuse_hints {
            let mut unique = HashSet::new();
            for line in &self.lines {
                for found in self.find(line) {
                    unique.insert(found.captured(line).to_owned());
                }
            }
            unique.len()
        } else {
            self.lines.iter().map(|line| self.find(line).len()).sum()
        }
    }
}

/// Expands tabs to the next multiple of 8, returning the extra chars added.
///
/// `tab_positions` are char indices of the tabs in the original line, since
/// `line` may contain escape sequences.
fn expand_tabs(line: &str, tab_positions: &[usize]) -> (String, usize) {
    let mut correction = 0;
    let mut positions = tab_positions.iter();
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        match (c, c == '\t') {
            (_, true) => match positions.next() {
                Some(position) => {
                    let spaces = 8 - ((position + correction) % 8);
                    correction += spaces - 1;
                    out.extend(std::iter::repeat_n(' ', spaces));
                }
                None => out.push('\t'),
            },
            (c, false) => out.push(c),
        }
    }
    (out, correction)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patterns;

    fn formatter() -> MatchFormatter {
        MatchFormatter {
            hint_style: "[".into(),
            highlight_style: "".into(),
            selected_hint_style: "{".into(),
            selected_highlight_style: "".into(),
            backdrop_style: "".into(),
            hint_on_right: false,
            reset: "]".into(),
        }
    }

    fn hinter(input: &str, extra: &[&str], reuse_hints: bool) -> Hinter {
        let mut all: Vec<&str> = extra.to_vec();
        all.extend(patterns::BUILTIN_PATTERNS.iter().map(|(_, p)| *p));
        Hinter::new(
            input.split('\n').map(str::to_owned).collect(),
            40,
            patterns::compile_all(&all).unwrap(),
            "asdf".chars().map(String::from).collect(),
            formatter(),
            reuse_hints,
        )
    }

    fn render(hinter: &mut Hinter, state: &State) -> String {
        let mut out = Vec::new();
        hinter.run(state, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn renders_hints_over_matches_and_pads_lines() {
        let mut h = hinter("foo 1234 bar\nbaz 5678", &[], true);
        let out = render(&mut h, &State::default());
        assert_eq!(
            out,
            format!(
                "foo ]][f]234] bar{}\nbaz ]][d]678]{}",
                " ".repeat(28),
                " ".repeat(32)
            )
        );
        // Hints are popped from the end of the alphabet.
        assert_eq!(h.lookup("f").unwrap().text, "1234");
        assert_eq!(h.lookup("d").unwrap().offset, (1, 4));
    }

    #[test]
    fn reuses_hints_for_identical_matches() {
        let input = "  modified:   src/cli.cr\n  modified:   src/cli.cr\n  modified:   src/x.cr";
        let mut h = hinter(input, &[], true);
        render(&mut h, &State::default());
        let texts: Vec<_> = ["f", "d"]
            .iter()
            .map(|k| h.lookup(k).unwrap().text.clone())
            .collect();
        assert_eq!(texts, ["src/cli.cr", "src/x.cr"]);
        assert_eq!(h.target_by_hint.len(), 2);
    }

    #[test]
    fn gives_every_match_its_own_hint_without_reuse() {
        let input = "  modified:   src/cli.cr\n  modified:   src/cli.cr\n  modified:   src/cli.cr";
        let mut h = hinter(input, &[], false);
        let first = render(&mut h, &State::default());
        assert_eq!(h.target_by_hint.len(), 3);
        // Rendering again yields the same hints.
        assert_eq!(render(&mut h, &State::default()), first);
    }

    #[test]
    fn only_highlights_captured_groups() {
        let mut h = hinter("On branch main-thing", &["On branch (?<match>.*)"], true);
        let out = render(&mut h, &State::default());
        assert!(out.starts_with("]On branch ][f]ain-thing]"), "{out}");
        assert_eq!(h.lookup("f").unwrap().offset, (0, 10));
        assert_eq!(h.lookup("f").unwrap().text, "main-thing");
    }

    #[test]
    fn hides_hints_not_matching_the_input_and_marks_selected() {
        let input = (0..6)
            .map(|i| format!("{i}{i}{i}{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut h = hinter(&input, &[], true);
        let all = render(&mut h, &State::default());
        // Longer hints go to the top, the bottom (closest to the prompt) gets single letters.
        let starts: Vec<&str> = all.lines().map(|l| &l[..6]).collect();
        assert_eq!(
            starts,
            ["]][sd]", "]][ss]", "]][sa]", "]][f]3", "]][d]4", "]][a]5"],
            "{all}"
        );

        let state = State {
            input: "s".into(),
            selected_hints: vec!["ss".into()],
            ..State::default()
        };
        let filtered = render(&mut h, &state);
        let highlighted: Vec<&str> = filtered.lines().filter(|l| l.contains(']')).collect();
        assert_eq!(highlighted.len(), 3, "{filtered}");
        assert!(filtered.contains("{ss"), "{filtered}");
    }

    #[test]
    fn gives_back_hints_longer_than_the_match() {
        let lines: Vec<String> = (0..5).map(|i| format!("x{i} 1234")).collect();
        let mut h = Hinter::new(
            lines,
            20,
            patterns::compile_all(&["x[0-9]", "[0-9]{4}"]).unwrap(),
            "asdf".chars().map(String::from).collect(),
            formatter(),
            true,
        );
        render(&mut h, &State::default());
        // 6 unique matches but every two-letter hint is too long for "xN".
        assert!(
            h.target_by_hint
                .values()
                .all(|t| t.text.len() >= t.hint.len())
        );
    }

    #[test]
    fn expands_tabs_and_accounts_for_them_in_padding() {
        let mut h = hinter("a\tb", &[], true);
        let out = render(&mut h, &State::default());
        assert_eq!(out, format!("a       b{}", " ".repeat(31)));
    }

    #[test]
    fn pads_using_display_width() {
        let mut h = hinter("日本 ▎x", &[], true);
        let out = render(&mut h, &State::default());
        assert_eq!(out, format!("日本 ▎x{}", " ".repeat(40 - 7)));
    }
}
