//! Translates tmux style definitions (`fg=green,bold`) into ANSI escape sequences.

use std::fmt;

pub const ANSI_RESET: &str = "\x1b[0m";

#[derive(Debug, PartialEq)]
pub struct InvalidFormat(pub String);

impl fmt::Display for InvalidFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const COLORS: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

fn style_code(name: &str) -> Option<&'static str> {
    Some(match name {
        "bright" | "bold" => "\x1b[1m",
        "dim" => "\x1b[2m",
        "underscore" => "\x1b[4m",
        "reverse" => "\x1b[7m",
        "italics" => "\x1b[3m",
        _ => return None,
    })
}

/// Converts a tmux style definition into escape sequences.
///
/// Styles are applied left to right. `fg=default`/`bg=default` and `no<style>`
/// emit a reset followed by every style that is still applied.
pub fn print(input: &str, reset_styles_after: bool) -> Result<String, InvalidFormat> {
    // Insertion-ordered, so re-emitting after a reset keeps the original order.
    let mut applied: Vec<(String, String)> = Vec::new();
    let mut output = String::new();

    for style in input.split([' ', ',']).filter(|s| !s.is_empty()) {
        let chunk = match style
            .strip_prefix("fg=")
            .map(|c| ("fg", c))
            .or_else(|| style.strip_prefix("bg=").map(|c| ("bg", c)))
        {
            Some((layer, color)) => parse_color(&mut applied, style, layer, color)?,
            None => parse_style(&mut applied, style)?,
        };
        output.push_str(&chunk);
    }

    if reset_styles_after && !applied.is_empty() {
        output.push_str(ANSI_RESET);
    }

    Ok(output)
}

fn parse_color(
    applied: &mut Vec<(String, String)>,
    style: &str,
    layer: &str,
    color: &str,
) -> Result<String, InvalidFormat> {
    if color == "default" {
        applied.retain(|(name, _)| name != layer);
        return Ok(reset_to_applied(applied));
    }

    let code = color
        .strip_prefix("colour")
        .or_else(|| color.strip_prefix("color"))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .or_else(|| {
            COLORS
                .iter()
                .position(|c| *c == color)
                .map(|i| i.to_string())
        })
        .ok_or_else(|| InvalidFormat(format!("Invalid color definition: {style}")))?;

    let layer_code = if layer == "bg" { 48 } else { 38 };
    let result = format!("\x1b[{layer_code};5;{code}m");
    set_applied(applied, layer, &result);
    Ok(result)
}

fn parse_style(applied: &mut Vec<(String, String)>, style: &str) -> Result<String, InvalidFormat> {
    let (remove, name) = match style.strip_prefix("no") {
        Some(rest) => (true, rest),
        None => (false, style),
    };

    let code = style_code(name)
        .ok_or_else(|| InvalidFormat(format!("Invalid style definition: {name}")))?;

    if remove {
        applied.retain(|(n, _)| n != name);
        return Ok(reset_to_applied(applied));
    }

    set_applied(applied, name, code);
    Ok(code.to_owned())
}

fn set_applied(applied: &mut Vec<(String, String)>, name: &str, code: &str) {
    match applied.iter_mut().find(|(n, _)| n == name) {
        Some(entry) => entry.1 = code.to_owned(),
        None => applied.push((name.to_owned(), code.to_owned())),
    }
}

fn reset_to_applied(applied: &[(String, String)]) -> String {
    let mut out = ANSI_RESET.to_owned();
    for (_, code) in applied {
        out.push_str(code);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_tmux_style_into_escape_sequences() {
        let result = print("bg=red,fg=yellow,bold", true).unwrap();
        assert_eq!(result, "\x1b[48;5;1m\x1b[38;5;3m\x1b[1m\x1b[0m");
    }

    #[test]
    fn supports_numbered_colours_and_space_separators() {
        assert_eq!(
            print("fg=colour123 bg=color4", false).unwrap(),
            "\x1b[38;5;123m\x1b[48;5;4m"
        );
    }

    #[test]
    fn default_color_resets_and_reapplies_remaining_styles() {
        let result = print("fg=red,bold,fg=default", false).unwrap();
        assert_eq!(result, "\x1b[38;5;1m\x1b[1m\x1b[0m\x1b[1m");
    }

    #[test]
    fn no_prefix_removes_a_style() {
        let result = print("bold,fg=green,nobold", false).unwrap();
        assert_eq!(result, "\x1b[1m\x1b[38;5;2m\x1b[0m\x1b[38;5;2m");
    }

    #[test]
    fn empty_input_is_empty_output() {
        assert_eq!(print("", true).unwrap(), "");
    }

    #[test]
    fn rejects_unknown_styles_and_colors() {
        assert_eq!(
            print("blink", false),
            Err(InvalidFormat("Invalid style definition: blink".into()))
        );
        assert_eq!(
            print("fg=purple", false),
            Err(InvalidFormat("Invalid color definition: fg=purple".into()))
        );
        assert!(print("fg=colour", false).is_err());
    }
}
