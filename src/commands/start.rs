//! `tmux-pounce start <pane>`: shows hints over a pane and acts on the
//! selected match.
//!
//! A hidden window running `cat` is created, the hints are printed to its tty,
//! and its pane is swapped with the target pane. Key presses arrive through
//! the `pounce` key table, whose bindings call `send-input`.

use std::fs::{File, OpenOptions};

use crate::action::{ActionRunner, Overrides, Selection};
use crate::config::Config;
use crate::formatter::MatchFormatter;
use crate::hinter::{self, Hinter};
use crate::input_socket::InputSocket;
use crate::tmux::{Pane, Tmux, Window};
use crate::view::View;
use crate::{dirs, log, patterns};

pub struct Args {
    pub pane: String,
    pub jump: bool,
    pub patterns: Option<String>,
    /// Literal text to hint instead of patterns.
    pub seek: Option<String>,
    pub overrides: Overrides,
}

/// tmux state to restore on exit.
struct Saved {
    last_pane_id: String,
    last_key_table: String,
    prefix: String,
    prefix2: String,
}

pub fn run(args: Args) {
    let config = Config::load();
    let tmux = Tmux::new(&config.tmux_version);

    let Some((target, original)) = resolve_panes(&tmux, &args.pane) else {
        log::error(format!("could not find pane {}", args.pane));
        return;
    };

    let regex = match &args.seek {
        Some(text) => patterns::compile(&patterns::escape(text)),
        None => {
            let Some(pattern_list) = pattern_list(&tmux, &config, args.patterns.as_deref()) else {
                return;
            };
            patterns::compile_all(&pattern_list)
        }
    };
    let regex = match regex {
        Ok(regex) => regex,
        Err(e) => {
            tmux.display_message(&format!("[tmux-pounce] error: {e}"), 5000);
            return;
        }
    };

    let saved = save_state(&tmux);
    let mut lines: Vec<String> = tmux
        .capture_pane(&target, !args.jump)
        .split('\n')
        .map(str::to_owned)
        .collect();
    // Jump mode needs the screen rows as they are, to place the cursor.
    if !args.jump {
        lines = hinter::join_full_rows(lines, target.pane_width);
    }
    let needs_resize = lines
        .iter()
        .any(|line| !line.is_ascii() || line.chars().count() > target.pane_width);

    let hinter = Hinter::new(
        lines,
        target.pane_width,
        regex,
        config.alphabet(),
        MatchFormatter::from_config(&config),
        args.jump,
    );
    // A seek for a character that isn't on screen has nothing to pick.
    if let Some(text) = args.seek.as_deref().filter(|_| hinter.is_empty()) {
        tmux.display_message(&format!("[tmux-pounce] no {text} on screen"), 1000);
        return;
    }

    let Some(window) = tmux.create_window("[pounce]", "cat") else {
        log::error("could not create the pounce window");
        return;
    };
    let tty = match OpenOptions::new().write(true).open(&window.pane_tty) {
        Ok(tty) => tty,
        Err(e) => {
            log::error(format!("could not open {}: {e}", window.pane_tty));
            tmux.kill_pane(&window.pane_id);
            return;
        }
    };

    let mut view = View::new(hinter, tty, args.jump);

    // The pounce window must match the target pane's size, otherwise wrapped
    // and wide lines jump around when the panes are swapped.
    if needs_resize {
        tmux.resize_window(&window.window_id, target.pane_width, target.pane_height);
    }
    let mut restore = Restore {
        tmux: &tmux,
        window: &window,
        target: &target,
        original: &original,
        saved,
        swapped: false,
    };
    // Swapping a zoomed pane first avoids rendering glitches with tabs and
    // double width characters.
    if target.window_zoomed_flag {
        tmux.swap_panes(&window.pane_id, &target.pane_id);
        restore.swapped = true;
        view.render();
    } else {
        view.render();
        tmux.swap_panes(&window.pane_id, &target.pane_id);
        restore.swapped = true;
    }

    if config.benchmark_mode {
        // Leave the hints on screen, for measuring how fast they show up.
        std::mem::forget(restore);
        return;
    }

    handle_input(&tmux, &mut view);

    if !view.state.result.is_empty() {
        let runner = ActionRunner {
            config: &config,
            tmux: &tmux,
            overrides: &args.overrides,
            original_pane: &original,
            target_pane: &target,
            jump: args.jump,
        };
        process_result(&runner, &view, &target);
    }
}

/// Patterns to hint: the named ones, or all configured. Reports unknown names.
fn pattern_list<'a>(
    tmux: &Tmux,
    config: &'a Config,
    names: Option<&'a str>,
) -> Option<Vec<&'a str>> {
    match names {
        Some(names) => match names
            .split(',')
            .map(|n| config.pattern(n).ok_or(n))
            .collect()
        {
            Ok(list) => Some(list),
            Err(unknown) => {
                tmux.display_message(
                    &format!("[tmux-pounce] error: Unknown pattern {unknown}"),
                    5000,
                );
                None
            }
        },
        None => Some(config.patterns.values().map(String::as_str).collect()),
    }
}

fn resolve_panes(tmux: &Tmux, pane: &str) -> Option<(Pane, Pane)> {
    let is_pane_id = pane
        .strip_prefix('%')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if is_pane_id {
        let target = tmux.find_pane_by_id(pane)?;
        return Some((target.clone(), target));
    }
    // Target tokens like {left} resolve relative to the active pane.
    let id = tmux.exec(&["display-message", "-t", pane, "-p", "#{pane_id}"]);
    let target = tmux.find_pane_by_id(&id)?;
    let original = tmux
        .list_panes("#{pane_active}", &target.window_id)
        .into_iter()
        .next()?;
    Some((target, original))
}

fn save_state(tmux: &Tmux) -> Saved {
    let out = tmux.exec(&[
        "display-message",
        "-t",
        "{last}",
        "-p",
        "#{pane_id};#{client_key_table};#{prefix};#{prefix2}",
    ]);
    let mut fields = out.split(';').map(str::to_owned);
    let mut next = || fields.next().unwrap_or_default();
    let last_pane_id = next();
    let last_key_table = Some(next())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "root".into());
    Saved {
        last_pane_id,
        last_key_table,
        prefix: next(),
        prefix2: next(),
    }
}

fn handle_input(tmux: &Tmux, view: &mut View<File>) {
    if view.state.exiting {
        return;
    }
    // Listen before switching key tables, so no key press is lost.
    let socket = match InputSocket::bind(&dirs::socket_path()) {
        Ok(socket) => socket,
        Err(e) => {
            log::error(format!("could not listen for input: {e}"));
            return;
        }
    };
    tmux.disable_prefix();
    tmux.set_key_table("pounce");

    while !view.state.exiting {
        match socket.next_message() {
            Ok(input) => view.process_input(&input),
            Err(e) => {
                log::error(format!("could not read input: {e}"));
                return;
            }
        }
    }
}

fn process_result(runner: &ActionRunner, view: &View<File>, target: &Pane) {
    let state = &view.state;
    let selection = Selection {
        text: &state.result,
        hint: &state.input,
        modifier: &state.modifier,
        offset: view.hinter.lookup(&state.input).map(|t| t.offset),
    };

    match runner.run(&selection) {
        Ok(()) => {
            if runner.config.show_copied_notification {
                runner
                    .tmux
                    .display_message(&format!("Copied: {}", state.result), 1000);
            }
        }
        Err(e) => {
            log::error(format!("error processing result: {e}"));
            let msg = format!("#[bg=red,fg=white,bold][tmux-pounce]#[bg=red,fg=black,nobold] {e}");
            let width = target.pane_width * 2;
            runner.tmux.display_message(&format!("{msg:<width$}"), 3000);
        }
    }
}

/// Puts tmux back as it was when dropped, so it happens however `run` ends,
/// panics included.
struct Restore<'a> {
    tmux: &'a Tmux,
    window: &'a Window,
    target: &'a Pane,
    original: &'a Pane,
    saved: Saved,
    swapped: bool,
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        let (tmux, saved) = (self.tmux, &self.saved);
        if self.swapped {
            tmux.swap_panes(&self.window.pane_id, &self.target.pane_id);
        }
        tmux.kill_pane(&self.window.pane_id);

        // Selecting the last pane first keeps `last-pane` working afterwards.
        if !saved.last_pane_id.is_empty() {
            tmux.select_pane(&saved.last_pane_id);
        }
        tmux.select_pane(&self.original.pane_id);

        tmux.set_key_table(&saved.last_key_table);
        tmux.set_global_option("prefix", &saved.prefix);
        tmux.set_global_option("prefix2", &saved.prefix2);
    }
}
