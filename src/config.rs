//! Configuration, read from `@fingers-*` tmux options by `load-config` and
//! cached as JSON for `start`.

use std::fs;
use std::io;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::{dirs, patterns, style};

/// Letters reserved for fingers mode itself, never used in hints.
pub const DISALLOWED_CHARS: &[char] = &['c', 'i', 'm', 'q', 'n'];

pub const COPY_ACTION: &str = ":copy:";
pub const PASTE_ACTION: &str = ":paste:";
pub const OPEN_ACTION: &str = ":open:";
const ACTIONS: [&str; 3] = [COPY_ACTION, PASTE_ACTION, OPEN_ACTION];

const HINT_POSITIONS: [&str; 2] = ["left", "right"];

pub const ALPHABETS: &[(&str, &str)] = &[
    ("qwerty", "asdfqwerzxcvjklmiuopghtybn"),
    ("qwerty-homerow", "asdfjklgh"),
    ("qwerty-left-hand", "asdfqwerzcxv"),
    ("qwerty-right-hand", "jkluiopmyhn"),
    ("azerty", "qsdfazerwxcvjklmuiopghtybn"),
    ("azerty-homerow", "qsdfjkmgh"),
    ("azerty-left-hand", "qsdfazerwxcv"),
    ("azerty-right-hand", "jklmuiophyn"),
    ("qwertz", "asdfqweryxcvjkluiopmghtzbn"),
    ("qwertz-homerow", "asdfghjkl"),
    ("qwertz-left-hand", "asdfqweryxcv"),
    ("qwertz-right-hand", "jkluiopmhzn"),
    ("dvorak", "aoeuqjkxpyhtnsgcrlmwvzfidb"),
    ("dvorak-homerow", "aoeuhtnsid"),
    ("dvorak-left-hand", "aoeupqjkyix"),
    ("dvorak-right-hand", "htnsgcrlmwvz"),
    ("colemak", "arstqwfpzxcvneioluymdhgjbk"),
    ("colemak-homerow", "arstneiodh"),
    ("colemak-left-hand", "arstqwfpzxcv"),
    ("colemak-right-hand", "neioluymjhk"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub key: String,
    pub jump_key: String,
    /// Key starting seek mode, after prefix and in copy mode. Empty: unbound.
    pub seek_key: String,
    pub use_system_clipboard: bool,
    pub enable_bindings: bool,
    pub benchmark_mode: bool,
    pub show_copied_notification: bool,
    pub skip_wizard: bool,
    pub hint_position: String,
    pub keyboard_layout: String,
    pub enabled_builtin_patterns: String,
    pub main_action: String,
    pub ctrl_action: String,
    pub alt_action: String,
    pub shift_action: String,
    /// Styles are stored already translated into escape sequences.
    pub hint_style: String,
    pub highlight_style: String,
    pub selected_hint_style: String,
    pub selected_highlight_style: String,
    pub backdrop_style: String,
    pub tmux_version: String,
    /// Pattern name => regex, in priority order.
    pub patterns: IndexMap<String, String>,
}

fn default_style(definition: &str) -> String {
    style::print(definition, false).expect("default styles are valid")
}

impl Default for Config {
    fn default() -> Self {
        Config {
            key: "F".into(),
            jump_key: "J".into(),
            seek_key: String::new(),
            use_system_clipboard: true,
            enable_bindings: true,
            benchmark_mode: false,
            show_copied_notification: false,
            skip_wizard: false,
            hint_position: "left".into(),
            keyboard_layout: "qwerty".into(),
            enabled_builtin_patterns: "all".into(),
            main_action: COPY_ACTION.into(),
            ctrl_action: OPEN_ACTION.into(),
            alt_action: String::new(),
            shift_action: PASTE_ACTION.into(),
            hint_style: default_style("fg=green,bold"),
            highlight_style: default_style("fg=yellow"),
            selected_hint_style: default_style("fg=blue,bold"),
            selected_highlight_style: default_style("fg=blue"),
            backdrop_style: String::new(),
            tmux_version: String::new(),
            patterns: IndexMap::new(),
        }
    }
}

impl Config {
    /// Loads the cached config, falling back to defaults when there is none.
    pub fn load() -> Config {
        fs::read(dirs::config_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        dirs::ensure()?;
        fs::write(dirs::config_path(), serde_json::to_vec(self)?)
    }

    pub fn alphabet(&self) -> Vec<String> {
        let letters = ALPHABETS
            .iter()
            .find(|(name, _)| *name == self.keyboard_layout)
            .map_or(ALPHABETS[0].1, |(_, letters)| *letters);
        letters
            .chars()
            .filter(|c| !DISALLOWED_CHARS.contains(c))
            .map(String::from)
            .collect()
    }

    /// Looks up a pattern by name. `-` and `_` are interchangeable.
    pub fn pattern(&self, name: &str) -> Option<&str> {
        let wanted = normalize(name);
        self.patterns
            .iter()
            .find(|(n, _)| normalize(n) == wanted)
            .map(|(_, p)| p.as_str())
    }

    /// Adds the enabled built-in patterns after the user defined ones.
    pub fn add_builtin_patterns(&mut self) {
        let names: Vec<&str> = if self.enabled_builtin_patterns == "all" {
            patterns::BUILTIN_PATTERNS.iter().map(|(n, _)| *n).collect()
        } else {
            self.enabled_builtin_patterns.split(',').collect()
        };
        for name in names {
            if let Some(pattern) = patterns::builtin(name) {
                self.patterns.insert(name.to_owned(), pattern.to_owned());
            }
        }
    }

    /// Validates and applies one option. `name` is the tmux option name without
    /// the `@fingers-` prefix, e.g. `hint-style` or `pattern-0`.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        if let Some(pattern_name) = name.strip_prefix("pattern") {
            patterns::validate(value)?;
            let pattern_name = pattern_name
                .strip_prefix(['-', '_'])
                .filter(|_| !pattern_name.is_empty())
                .unwrap_or(name);
            self.patterns
                .insert(pattern_name.to_owned(), value.to_owned());
            return Ok(());
        }

        let parse_bool = || value == "1" || value.eq_ignore_ascii_case("true");

        match normalize(name).as_str() {
            "key" => self.key = value.to_owned(),
            "jump_key" => self.jump_key = value.to_owned(),
            "seek_key" => self.seek_key = value.to_owned(),
            "use_system_clipboard" => self.use_system_clipboard = parse_bool(),
            "enable_bindings" => self.enable_bindings = parse_bool(),
            "benchmark_mode" => self.benchmark_mode = parse_bool(),
            "show_copied_notification" => self.show_copied_notification = parse_bool(),
            "skip_wizard" => self.skip_wizard = parse_bool(),
            "hint_position" => self.hint_position = one_of(value, &HINT_POSITIONS)?,
            "keyboard_layout" => {
                let layouts: Vec<&str> = ALPHABETS.iter().map(|(n, _)| *n).collect();
                self.keyboard_layout = one_of(value, &layouts)?;
            }
            "enabled_builtin_patterns" => {
                let mut possible = vec!["all"];
                possible.extend(patterns::BUILTIN_PATTERNS.iter().map(|(n, _)| *n));
                let invalid: Vec<&str> =
                    value.split(',').filter(|v| !possible.contains(v)).collect();
                if !invalid.is_empty() {
                    return Err(format!(
                        "Invalid value(s) '{}'. Possible values are: {}",
                        invalid.join(","),
                        possible.join(", ")
                    ));
                }
                self.enabled_builtin_patterns = value.to_owned();
            }
            "main_action" => self.main_action = action(value)?,
            "ctrl_action" => self.ctrl_action = action(value)?,
            "alt_action" => self.alt_action = action(value)?,
            "shift_action" => self.shift_action = action(value)?,
            "hint_style" => self.hint_style = style_option(value)?,
            "highlight_style" => self.highlight_style = style_option(value)?,
            "selected_hint_style" => self.selected_hint_style = style_option(value)?,
            "selected_highlight_style" => self.selected_highlight_style = style_option(value)?,
            "backdrop_style" => self.backdrop_style = style_option(value)?,
            "tmux_version" => self.tmux_version = value.to_owned(),
            other => return Err(format!("Unknown option: {other}")),
        }
        Ok(())
    }
}

fn normalize(name: &str) -> String {
    name.replace('-', "_")
}

fn one_of(value: &str, possible: &[&str]) -> Result<String, String> {
    if possible.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(format!(
            "Invalid value '{value}'. Possible values are: {}",
            possible.join(", ")
        ))
    }
}

/// `:name:` values must be a built-in action, anything else is a shell command.
fn action(value: &str) -> Result<String, String> {
    let is_builtin_syntax = value.len() > 1 && value.starts_with(':') && value.ends_with(':');
    if is_builtin_syntax && !ACTIONS.contains(&value) {
        return Err(format!(
            "Invalid action '{value}'. Possible actions are: {}",
            ACTIONS.join(", ")
        ));
    }
    Ok(value.to_owned())
}

fn style_option(value: &str) -> Result<String, String> {
    style::print(value, false).map_err(|e| format!("Invalid style format '{e}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alphabet_skips_disallowed_chars() {
        let config = Config::default();
        assert_eq!(config.alphabet().concat(), "asdfwerzxvjkluopghtyb");
        let config = Config {
            keyboard_layout: "colemak-homerow".into(),
            ..Config::default()
        };
        assert_eq!(config.alphabet().concat(), "arsteodh");
    }

    #[test]
    fn parses_bools() {
        let mut config = Config::default();
        config.set("use-system-clipboard", "0").unwrap();
        assert!(!config.use_system_clipboard);
        config.set("show-copied-notification", "TRUE").unwrap();
        assert!(config.show_copied_notification);
    }

    #[test]
    fn styles_are_stored_as_escape_sequences() {
        let mut config = Config::default();
        config.set("hint-style", "fg=red,bold").unwrap();
        assert_eq!(config.hint_style, "\x1b[38;5;1m\x1b[1m");
        assert_eq!(
            config.set("backdrop-style", "fg=pink"),
            Err("Invalid style format 'Invalid color definition: fg=pink'".into())
        );
    }

    #[test]
    fn validates_enums_and_actions() {
        let mut config = Config::default();
        assert!(config.set("hint-position", "right").is_ok());
        assert_eq!(
            config.set("hint-position", "up"),
            Err("Invalid value 'up'. Possible values are: left, right".into())
        );
        assert!(config.set("keyboard-layout", "dvorak").is_ok());
        assert!(config.set("keyboard-layout", "workman").is_err());
        assert!(config.set("main-action", "xargs echo").is_ok());
        assert!(config.set("main-action", ":paste:").is_ok());
        assert!(config.set("main-action", ":yolo:").is_err());
        assert!(config.set("enabled-builtin-patterns", "ip,url").is_ok());
        assert_eq!(
            config
                .set("enabled-builtin-patterns", "ip,nope,nah")
                .unwrap_err()
                .split('.')
                .next(),
            Some("Invalid value(s) 'nope,nah'")
        );
    }

    #[test]
    fn rejects_unknown_options() {
        assert_eq!(
            Config::default().set("yolo", "1"),
            Err("Unknown option: yolo".into())
        );
    }

    #[test]
    fn custom_patterns_keep_their_names_and_precede_builtins() {
        let mut config = Config {
            enabled_builtin_patterns: "ip,sha".into(),
            ..Config::default()
        };
        config.set("pattern-0", "yolo").unwrap();
        config.set("pattern-my-quote", "▎ +\\S").unwrap();
        config.add_builtin_patterns();
        let names: Vec<&str> = config.patterns.keys().map(String::as_str).collect();
        assert_eq!(names, ["0", "my-quote", "ip", "sha"]);
        assert_eq!(config.pattern("my_quote"), Some("▎ +\\S"));
        assert!(config.set("pattern-1", "(oops").is_err());
    }

    #[test]
    fn round_trips_through_json() {
        let mut config = Config::default();
        config.set("pattern-z", "z").unwrap();
        config.set("pattern-a", "a").unwrap();
        let json = serde_json::to_string(&config).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back, config);
        assert_eq!(back.patterns.keys().collect::<Vec<_>>(), ["z", "a"]);
    }
}
