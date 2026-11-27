//! End-to-end tests driving tmux-fingers the way a user does.
//!
//! An "outer" tmux server hosts a pane running a client attached to an
//! "inner" server configured with tmux-fingers. Keys sent to the outer pane
//! reach the inner client, so they go through real tmux key bindings.
//! Both servers use private sockets and are killed when the test ends.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const FIXTURE: &str = "\
commit 0a1b2c3d4e5f60718293a4b5c6d7e8f901234567
see https://example.com/docs and /usr/local/bin
  modified:   src/main.rs
192.168.0.1 is up
";

struct Harness {
    outer: String,
    inner: String,
    dir: PathBuf,
}

impl Harness {
    fn new(name: &str, extra_conf: &str) -> Harness {
        let id = format!("{}-{name}", std::process::id());
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("e2e-{id}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let fixture = dir.join("fixture.txt");
        std::fs::write(&fixture, FIXTURE).unwrap();
        let conf = dir.join("tmux.conf");
        std::fs::write(
            &conf,
            format!(
                "set -g default-terminal tmux-256color\n\
                 set -g status off\n\
                 set -g @fingers-use-system-clipboard 0\n\
                 set -g @fingers-ctrl-action 'true'\n\
                 set -g @fingers-alt-action 'true'\n\
                 {extra_conf}\n\
                 run-shell '{} load-config'\n",
                env!("CARGO_BIN_EXE_tmux-fingers")
            ),
        )
        .unwrap();

        let harness = Harness {
            outer: format!("fo-{id}"),
            inner: format!("fi-{id}"),
            dir,
        };
        let client = format!(
            "env -u TMUX XDG_STATE_HOME={} tmux -L {} -f {} new-session \"sh -c 'cat {}; exec cat'\"",
            harness.dir.display(),
            harness.inner,
            conf.display(),
            fixture.display()
        );
        harness.outer(&[
            "-f",
            "/dev/null",
            "new-session",
            "-d",
            "-x",
            "80",
            "-y",
            "12",
            &client,
        ]);
        harness.wait_for("fixture to be shown", || {
            harness.screen().contains("192.168.0.1")
        });
        harness
    }

    fn tmux(socket: &str, args: &[&str]) -> String {
        let out = Command::new("tmux")
            .arg("-L")
            .arg(socket)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim_end_matches('\n')
            .to_owned()
    }

    fn outer(&self, args: &[&str]) -> String {
        Self::tmux(&self.outer, args)
    }

    fn inner(&self, args: &[&str]) -> String {
        Self::tmux(&self.inner, args)
    }

    /// What the user sees.
    fn screen(&self) -> String {
        self.outer(&["capture-pane", "-p"])
    }

    fn keys(&self, keys: &[&str]) {
        for key in keys {
            self.outer(&["send-keys", key]);
        }
    }

    fn key_table(&self) -> String {
        self.inner(&["display-message", "-p", "#{client_key_table}"])
    }

    fn wait_for(&self, what: &str, condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            if start.elapsed() > Duration::from_secs(5) {
                let log = std::fs::read_to_string(self.dir.join("tmux-fingers/fingers.log"));
                panic!(
                    "timed out waiting for {what}\nscreen:\n{}\nlog: {log:?}",
                    self.screen()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn enter_fingers_mode(&self, keys: &[&str]) {
        self.keys(keys);
        self.wait_for("fingers mode", || self.key_table() == "fingers");
    }

    /// Waits until fingers has exited and cleaned up after itself.
    fn wait_for_exit(&self) {
        self.wait_for("fingers to exit", || {
            self.key_table() == "root"
                && self.inner(&["list-windows"]).lines().count() == 1
                && self.inner(&["show-options", "-gv", "prefix"]) == "C-b"
        });
    }

    fn buffer(&self) -> String {
        self.inner(&["show-buffer"])
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        // Private sockets only, never the user's server. tmux leaves the
        // socket file behind, so remove it too.
        // Look both up first: the outer server exits by itself once the inner
        // client goes away.
        let paths: Vec<String> = [&self.inner, &self.outer]
            .map(|socket| Self::tmux(socket, &["display-message", "-p", "#{socket_path}"]))
            .into();
        Self::tmux(&self.inner, &["kill-server"]);
        Self::tmux(&self.outer, &["kill-server"]);
        for path in paths.iter().filter(|p| !p.is_empty()) {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn shows_hints_over_matches() {
    let h = Harness::new("hints", "");
    h.enter_fingers_mode(&["C-b", "F"]);
    // Five matches, the alphabet's last letters go top to bottom.
    let screen = h.screen();
    let lines: Vec<&str> = screen.lines().collect();
    assert_eq!(lines[0], "commit ba1b2c3d4e5f60718293a4b5c6d7e8f901234567");
    assert_eq!(lines[1], "see yttps://example.com/docs and tusr/local/bin");
    assert_eq!(lines[2], "  modified:   hrc/main.rs");
    assert_eq!(lines[3], "g92.168.0.1 is up");

    let styled = h.outer(&["capture-pane", "-p", "-e"]);
    assert!(
        styled.contains("\x1b[1m\x1b[32mb\x1b[0m\x1b[33ma1b2c3"),
        "{styled:?}"
    );

    h.keys(&["q"]);
    h.wait_for_exit();
    assert!(h.screen().starts_with("commit 0a1b2c3d"));
}

#[test]
fn copies_the_selected_match() {
    let h = Harness::new("copy", "");
    h.enter_fingers_mode(&["C-b", "F"]);
    h.keys(&["t"]);
    h.wait_for_exit();
    assert_eq!(h.buffer(), "/usr/local/bin");
}

#[test]
fn copies_only_the_match_group() {
    let h = Harness::new("group", "");
    h.enter_fingers_mode(&["C-b", "F"]);
    h.keys(&["h"]);
    h.wait_for_exit();
    assert_eq!(h.buffer(), "src/main.rs");
}

#[test]
fn multi_mode_copies_several_matches() {
    let h = Harness::new("multi", "");
    h.enter_fingers_mode(&["C-b", "F"]);
    // Each key press is delivered by its own process, so give every key time
    // to land before the next one, like a human would.
    h.keys(&["Tab"]);
    std::thread::sleep(Duration::from_millis(300));
    h.keys(&["g"]);
    h.wait_for("the selected hint to render", || {
        h.outer(&["capture-pane", "-p", "-e"])
            .contains("\x1b[1m\x1b[34mg")
    });
    h.keys(&["b"]);
    h.wait_for("the second selection", || {
        h.outer(&["capture-pane", "-p", "-e"])
            .contains("\x1b[1m\x1b[34mb")
    });
    h.keys(&["Tab"]);
    h.wait_for_exit();
    assert_eq!(
        h.buffer(),
        "192.168.0.1 0a1b2c3d4e5f60718293a4b5c6d7e8f901234567"
    );
}

#[test]
fn shift_pastes_into_the_pane() {
    let h = Harness::new("paste", "");
    h.enter_fingers_mode(&["C-b", "F"]);
    h.keys(&["G"]);
    h.wait_for_exit();
    h.wait_for("pasted text", || {
        h.screen().lines().any(|l| l == "192.168.0.1")
    });
}

#[test]
fn jump_mode_moves_the_cursor_to_the_match() {
    let h = Harness::new("jump", "");
    h.enter_fingers_mode(&["C-b", "J"]);
    h.keys(&["t"]);
    h.wait_for_exit();
    let cursor = h.inner(&[
        "display-message",
        "-p",
        "#{pane_in_mode} #{copy_cursor_x},#{copy_cursor_y}",
    ]);
    assert_eq!(cursor, "1 33,1");
}

#[test]
fn custom_patterns_and_actions() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("action-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let conf = format!(
        "set -g @fingers-pattern-up '(?<match>\\S+) is up'\n\
         set -g @fingers-main-action 'sh -c \"echo $MODIFIER $HINT $(cat) > {}\"'",
        out.display()
    );
    let h = Harness::new("custom", &conf);
    h.enter_fingers_mode(&["C-b", "F"]);
    h.keys(&["g"]);
    h.wait_for_exit();
    h.wait_for("action output", || out.exists());
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "main g 192.168.0.1\n"
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn exit_keys_restore_tmux_state() {
    let h = Harness::new("exit", "");
    for exit_key in ["q", "Escape", "C-c"] {
        h.enter_fingers_mode(&["C-b", "F"]);
        assert_eq!(h.inner(&["show-options", "-gv", "prefix"]), "None");
        h.keys(&[exit_key]);
        h.wait_for_exit();
    }
    assert!(h.screen().starts_with("commit 0a1b2c3d"));
}

#[test]
fn reports_configuration_errors() {
    let h = Harness::new("errors", "");
    h.inner(&["set", "-g", "@fingers-hint-style", "fg=pink"]);
    h.inner(&["set", "-g", "@fingers-pattern-x", "a(b"]);
    let out = Command::new(env!("CARGO_BIN_EXE_tmux-fingers"))
        .arg("load-config")
        .env(
            "TMUX",
            h.inner(&["display-message", "-p", "#{socket_path},#{pid},0"]),
        )
        .env("XDG_STATE_HOME", &h.dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[tmux-fingers] Configuration errors:\n\
         \x20 - @fingers-hint-style: Invalid style format 'Invalid color definition: fg=pink'\n\
         \x20 - @fingers-pattern-x: invalid pattern at offset 3: missing closing parenthesis\n"
    );
}
