//! Fingers mode UI: renders hints into the fingers pane and reacts to input.

use std::io::Write;

use crate::hinter::Hinter;
use crate::log;
use crate::state::State;

const CLEAR_SEQ: &str = "\x1b[H\x1b[J";
const HIDE_CURSOR_SEQ: &str = "\x1b[?25l";

pub struct View<W: Write> {
    pub hinter: Hinter,
    pub state: State,
    output: W,
    jump: bool,
}

impl<W: Write> View<W> {
    pub fn new(hinter: Hinter, output: W, jump: bool) -> Self {
        View {
            hinter,
            state: State::default(),
            output,
            jump,
        }
    }

    pub fn render(&mut self) {
        let result = self
            .output
            .write_all(format!("{CLEAR_SEQ}{HIDE_CURSOR_SEQ}").as_bytes())
            .map_err(crate::hinter::Error::from)
            .and_then(|()| self.hinter.run(&self.state, &mut self.output));
        if let Err(e) = result {
            log::error(format!("render failed: {e}"));
            self.state.exiting = true;
        }
    }

    /// Handles a message from `send-input`, e.g. `hint:a:main` or `exit`.
    pub fn process_input(&mut self, input: &str) {
        let mut parts = input.split(':');
        match parts.next() {
            Some("hint") => {
                if let (Some(c), Some(modifier)) = (parts.next(), parts.next()) {
                    self.process_hint(c, modifier);
                }
            }
            Some("exit") => self.state.exiting = true,
            Some("toggle-multi-mode") => self.toggle_multi_mode(),
            _ => {}
        }
    }

    fn process_hint(&mut self, c: &str, modifier: &str) {
        self.state.input.push_str(c);
        self.state.modifier = modifier.to_owned();

        match self.hinter.lookup(&self.state.input) {
            Some(target) => {
                let text = target.text.clone();
                self.handle_match(text);
            }
            None => self.render(),
        }
    }

    fn handle_match(&mut self, text: String) {
        if self.state.multi_mode {
            self.state.multi_matches.push(text);
            let hint = std::mem::take(&mut self.state.input);
            self.state.selected_hints.push(hint);
            self.render();
        } else {
            self.state.result = text;
            self.state.exiting = true;
        }
    }

    fn toggle_multi_mode(&mut self) {
        if self.jump {
            return;
        }
        self.state.multi_mode = !self.state.multi_mode;
        if !self.state.multi_mode {
            self.state.result = self.state.multi_matches.join(" ");
            self.state.exiting = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formatter::MatchFormatter;
    use crate::patterns;

    fn view(input: &str, jump: bool) -> View<Vec<u8>> {
        let formatter = MatchFormatter {
            hint_style: String::new(),
            highlight_style: String::new(),
            selected_hint_style: String::new(),
            selected_highlight_style: String::new(),
            backdrop_style: String::new(),
            hint_on_right: false,
            reset: String::new(),
        };
        let hinter = Hinter::new(
            input.lines().map(str::to_owned).collect(),
            20,
            patterns::compile_all(&["[0-9]{4}"]).unwrap(),
            "asdf".chars().map(String::from).collect(),
            formatter,
            !jump,
        );
        let mut view = View::new(hinter, Vec::new(), jump);
        view.render();
        view
    }

    #[test]
    fn selecting_a_hint_sets_the_result() {
        let mut v = view("1111\n2222", false);
        v.process_input("hint:d:shift");
        assert_eq!(v.state.result, "2222");
        assert_eq!(v.state.modifier, "shift");
        assert!(v.state.exiting);
    }

    #[test]
    fn multi_mode_collects_matches() {
        let mut v = view("1111\n2222\n3333", false);
        v.process_input("toggle-multi-mode");
        v.process_input("hint:s:main");
        v.process_input("hint:f:main");
        assert!(!v.state.exiting);
        assert_eq!(v.state.selected_hints, ["s", "f"]);
        v.process_input("toggle-multi-mode");
        assert_eq!(v.state.result, "3333 1111");
        assert!(v.state.exiting);
    }

    #[test]
    fn multi_mode_is_disabled_in_jump_mode() {
        let mut v = view("1111", true);
        v.process_input("toggle-multi-mode");
        assert!(!v.state.multi_mode);
    }

    #[test]
    fn exit_and_unknown_input() {
        let mut v = view("1111", false);
        v.process_input("toggle-help");
        v.process_input("noop");
        assert!(!v.state.exiting);
        v.process_input("exit");
        assert!(v.state.exiting);
        assert!(v.state.result.is_empty());
    }

    #[test]
    fn partial_hints_rerender() {
        let input: String = (0..6).map(|i| format!("{i}{i}{i}{i}\n")).collect();
        let mut v = view(&input, false);
        v.output.clear();
        v.process_input("hint:s:main");
        assert!(!v.state.exiting);
        assert!(v.output.starts_with(CLEAR_SEQ.as_bytes()));
        v.process_input("hint:s:main");
        assert_eq!(v.state.result, "1111");
    }
}
