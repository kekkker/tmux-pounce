//! Renders a single highlighted match with its hint.

use crate::config::Config;
use crate::style::ANSI_RESET;

pub struct MatchFormatter {
    pub hint_style: String,
    pub highlight_style: String,
    pub selected_hint_style: String,
    pub selected_highlight_style: String,
    pub backdrop_style: String,
    pub hint_on_right: bool,
    pub reset: String,
}

impl MatchFormatter {
    pub fn from_config(config: &Config) -> Self {
        MatchFormatter {
            hint_style: config.hint_style.clone(),
            highlight_style: config.highlight_style.clone(),
            selected_hint_style: config.selected_hint_style.clone(),
            selected_highlight_style: config.selected_highlight_style.clone(),
            backdrop_style: config.backdrop_style.clone(),
            hint_on_right: config.hint_position == "right",
            reset: ANSI_RESET.to_owned(),
        }
    }

    /// `offset` is `(start, length)` in chars of the captured part within
    /// `highlight`. Only that part is highlighted, the rest gets the backdrop.
    pub fn format(
        &self,
        hint: &str,
        highlight: &str,
        selected: bool,
        offset: Option<(usize, usize)>,
    ) -> String {
        let mut out = self.reset.clone();
        match offset {
            None => out.push_str(&self.format_hint(hint, highlight, selected)),
            Some((start, length)) => {
                if start > 0 {
                    out.push_str(&self.backdrop_style);
                    out.push_str(chars(highlight, 0, start));
                }
                let within = chars(highlight, start, start + length);
                out.push_str(&self.format_hint(hint, within, selected));
                out.push_str(&self.backdrop_style);
                out.push_str(chars(highlight, start + length, usize::MAX));
            }
        }
        out.push_str(&self.backdrop_style);
        out
    }

    /// The hint replaces the first (or last) chars of the highlighted text, so
    /// the line keeps its length.
    fn format_hint(&self, hint: &str, highlight: &str, selected: bool) -> String {
        let hint_len = hint.chars().count();
        let highlight_len = highlight.chars().count();
        let (hint_style, highlight_style) = if selected {
            (&self.selected_hint_style, &self.selected_highlight_style)
        } else {
            (&self.hint_style, &self.highlight_style)
        };
        let reset = &self.reset;

        if self.hint_on_right {
            let chopped = chars(highlight, 0, highlight_len.saturating_sub(hint_len));
            format!("{reset}{highlight_style}{chopped}{reset}{hint_style}{hint}{reset}")
        } else {
            let chopped = chars(highlight, hint_len, usize::MAX);
            format!("{reset}{hint_style}{hint}{reset}{highlight_style}{chopped}{reset}")
        }
    }
}

/// Substring by char indices, clamped to the string.
fn chars(s: &str, start: usize, end: usize) -> &str {
    let byte = |idx: usize| s.char_indices().nth(idx).map_or(s.len(), |(b, _)| b);
    let start = byte(start);
    let end = byte(end).max(start);
    &s[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatter(hint_on_right: bool) -> MatchFormatter {
        MatchFormatter {
            hint_style: "#[hint]".into(),
            highlight_style: "#[highlight]".into(),
            selected_hint_style: "#[selected_hint]".into(),
            selected_highlight_style: "#[selected_highlight]".into(),
            backdrop_style: "#[backdrop]".into(),
            hint_on_right,
            reset: "#[reset]".into(),
        }
    }

    #[test]
    fn places_the_hint_on_the_left() {
        assert_eq!(
            formatter(false).format("a", "yolo", false, None),
            "#[reset]#[reset]#[hint]a#[reset]#[highlight]olo#[reset]#[backdrop]"
        );
    }

    #[test]
    fn places_the_hint_on_the_right() {
        assert_eq!(
            formatter(true).format("a", "yolo", false, None),
            "#[reset]#[reset]#[highlight]yol#[reset]#[hint]a#[reset]#[backdrop]"
        );
    }

    #[test]
    fn uses_selected_styles() {
        assert_eq!(
            formatter(false).format("a", "yolo", true, None),
            "#[reset]#[reset]#[selected_hint]a#[reset]#[selected_highlight]olo#[reset]#[backdrop]"
        );
    }

    #[test]
    fn only_highlights_at_offset() {
        assert_eq!(
            formatter(false).format("a", "yoloyoloyolo", false, Some((1, 5))),
            "#[reset]#[backdrop]y#[reset]#[hint]a#[reset]#[highlight]loyo#[reset]#[backdrop]loyolo#[backdrop]"
        );
    }

    #[test]
    fn offset_at_the_beginning() {
        assert_eq!(
            formatter(false).format("a", "yolo", false, Some((0, 3))),
            "#[reset]#[reset]#[hint]a#[reset]#[highlight]ol#[reset]#[backdrop]o#[backdrop]"
        );
    }

    #[test]
    fn slices_by_chars_not_bytes() {
        assert_eq!(
            formatter(false).format("a", "é✓ü", false, Some((1, 2))),
            "#[reset]#[backdrop]é#[reset]#[hint]a#[reset]#[highlight]ü#[reset]#[backdrop]#[backdrop]"
        );
    }
}
