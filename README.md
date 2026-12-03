# tmux-pounce

Letter hints for everything on screen in tmux.
Copy a path, URL or SHA with two keystrokes, or jump the copy mode cursor anywhere you can see.

Based on [Morantron/tmux-fingers](https://github.com/Morantron/tmux-fingers), rewritten in Rust, with a seek mode modeled on [vim-easymotion](https://github.com/easymotion/vim-easymotion).
See [Credits](#credits).

* **Hints**, <kbd>prefix</kbd> + <kbd>F</kbd>: matches in the current pane (paths, URLs, SHAs, IPs, UUIDs, numbers, git status and diff output, kubernetes resources) get letter hints.
  Type a hint to copy the match, or hold a modifier to open or paste it.
* **Jump**, <kbd>prefix</kbd> + <kbd>J</kbd>: the same hints, but picking one moves the copy mode cursor to the match.
* **Seek**, opt-in with `@pounce-seek-key`: type a character, and every occurrence of it on screen gets a hint that moves the copy mode cursor there.
  It works after the prefix and inside copy mode, like the bidirectional `f` motion of easymotion.

Patterns are PCRE2, so `\K`, lookarounds and named groups work.

## How much faster

### Than tmux-fingers

Measured with [`bench/compare.sh`](bench/compare.sh) against the official tmux-fingers 2.6.2 release binary, median of 50 runs, on an AMD Ryzen 7 7800X3D running Arch Linux and tmux 3.8:

| | tmux-fingers (Crystal) | tmux-pounce (Rust) | speedup |
| --- | --- | --- | --- |
| key press until hints are on screen | 30.3 ms | 12.4 ms | 2.4x |
| `load-config`, on every tmux.conf reload | 277.0 ms | 16.5 ms | 16.8x |
| process startup, on every key press in hint mode | 17.7 ms | 0.3 ms | over 50x |
| binary size | 3.4 MB | 1.0 MB | 3.4x smaller |

The overhead of the measurement itself (spawning processes, `tmux run-shell`) is subtracted, so the numbers are the time spent in each binary and the tmux commands it runs.
Startup is too small to measure precisely, between 0.2 and 0.3 ms over several runs.

Where the time goes:

* **Startup.** Every key press in hint mode runs `send-input` as a new process, and the upstream binary takes about 18 ms just to start.
* **Fewer processes.** Upstream runs each tmux command through a shell, and binds the 92 hint mode keys with 92 separate `sh` + `tmux` runs. tmux-pounce calls tmux directly and binds all keys in one call.
* **Hint generation.** Upstream caches Huffman hints on disk because its priority queue is slow. tmux-pounce computes them in microseconds and needs no cache.

To reproduce:

```sh
cargo build --release
bench/compare.sh /path/to/upstream/tmux-fingers target/release/tmux-pounce 50
```

### Than tmux-easy-motion

Seek mode against the bidirectional `f` motion of [tmux-easy-motion](https://github.com/IngoMeyer441/tmux-easy-motion) (commit `1a1aca6`), measured with [`bench/seek.sh`](bench/seek.sh) on the same machine, median of 50 runs:

| | tmux-easy-motion (bash + Python) | tmux-pounce (Rust) | speedup |
| --- | --- | --- | --- |
| typing the character until hints are on screen | 129.2 ms | 14.0 ms | 9.3x |

Keys go through a real tmux client, and both tools hint the same text in the same pane with the same style.
The clock starts when the character is typed at the prompt, and the latency of the measurement itself (a key press echoed in the pane, about 5 ms) is subtracted.

Where the time goes: easy-motion runs a chain of bash scripts that call `tmux` and helpers like `mktemp`, `mkfifo` and `cut` dozens of times, then starts Python, which takes about 27 ms on its own.
tmux-pounce is a single process that starts in under a millisecond.

To reproduce:

```sh
cargo build --release
git clone https://github.com/IngoMeyer441/tmux-easy-motion /tmp/tmux-easy-motion
bench/seek.sh /tmp/tmux-easy-motion target/release/tmux-pounce 50
```

Building only needs a Rust toolchain, and `cargo install` works anywhere Rust does.

## Fixes over tmux-fingers

* Lines with CJK or emoji are padded by their display width, so they no longer wrap and scroll the hinted view.
* A hint covering a wide character keeps the line aligned.
* `@pounce-show-copied-notification` works (upstream never shows it) and defaults to off, as documented.
* Custom pattern names keep their dashes, so `@pounce-pattern-my-thing` can be used as `--patterns my-thing` (`my_thing` still works).
* Jump mode with a target like `{left}` jumps in the targeted pane.
* tmux state (prefix, key table, panes) is always restored, even when something fails mid-way.
* The letters of a hint typed quickly can't arrive out of order and pick another match.
* tmux commands are passed as argument vectors, never through a shell, so values with quotes or spaces are safe.
* Text that full screen programs like Codex draw row by row, such as a long URL, is matched as a whole when it fills the rows to the edge, so the whole URL gets copied.
* Jump mode only moves the cursor, it no longer overwrites the clipboard with the match.
* Jump hints longer than their match cover the characters after it, instead of disappearing.
  When two matches are too close for that, only the first letter shows, and typing it reveals the rest.

## Installation

Requires tmux 3.0 or newer and a Rust toolchain.

With [TPM](https://github.com/tmux-plugins/tpm), add to `.tmux.conf` and press <kbd>prefix</kbd> + <kbd>I</kbd>:

```tmux
set -g @plugin 'kekkker/tmux-pounce'
```

Or manually, clone the repo:

```sh
git clone https://github.com/kekkker/tmux-pounce ~/.tmux/plugins/tmux-pounce
```

And source it in `.tmux.conf`, after your `@pounce-*` options:

```tmux
run-shell ~/.tmux/plugins/tmux-pounce/tmux-pounce.tmux
```

The first time it builds itself with `cargo build --release` in the background, then loads.
It rebuilds when `Cargo.toml`'s version changes.

Alternatively install the binary on your `PATH` with `cargo install --path .`, the plugin script uses it when present.

### Migrating from tmux-fingers

Replace `set -g @plugin 'Morantron/tmux-fingers'` with `set -g @plugin 'kekkker/tmux-pounce'`, and rename the options from `@fingers-*` to `@pounce-*`:

```sh
sed -i 's/@fingers-/@pounce-/g' ~/.tmux.conf
```

Everything else is the same: option values, patterns, the `start` command line and its flags.
Custom bindings use `#{@pounce-cli}` instead of `#{@fingers-cli}`, which the `sed` above takes care of.

## Key shortcuts

While in hint mode:

* <kbd>a</kbd>-<kbd>z</kbd>: copy the match (runs `@pounce-main-action`).
* <kbd>Ctrl</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@pounce-ctrl-action`, `:open:` by default.
* <kbd>Shift</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@pounce-shift-action`, `:paste:` by default.
* <kbd>Alt</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@pounce-alt-action`, nothing by default.
* <kbd>Tab</kbd>: toggle multi mode. Select several matches, press <kbd>Tab</kbd> again to copy them all, space separated.
* <kbd>q</kbd>, <kbd>Esc</kbd> or <kbd>Ctrl</kbd> + <kbd>c</kbd>: exit.

Every action also copies the match to the tmux buffer.

## Configuration

Source `.tmux.conf` again for changes to take effect.

| Option | Default | Description |
| --- | --- | --- |
| `@pounce-key` | `F` | Key (after prefix) to start hint mode. |
| `@pounce-jump-key` | `J` | Key (after prefix) to start jump mode, which moves the cursor to the selected match in copy mode. |
| `@pounce-seek-key` | | Key to start seek mode, after prefix and in copy mode. Prompts for a character, hints every occurrence on screen and moves the copy mode cursor to the selected one. Unbound by default, and bound even with `@pounce-enable-bindings` set to `0`. |
| `@pounce-pattern-<name>` | | Extra PCRE2 pattern. Use a `(?<match>...)` group to only highlight and copy part of the match. |
| `@pounce-main-action` | `:copy:` | Action for plain hints. |
| `@pounce-ctrl-action` | `:open:` | Action when holding <kbd>Ctrl</kbd>. |
| `@pounce-alt-action` | | Action when holding <kbd>Alt</kbd>. |
| `@pounce-shift-action` | `:paste:` | Action when holding <kbd>Shift</kbd>. |
| `@pounce-hint-style` | `fg=green,bold` | Style of the hints. |
| `@pounce-highlight-style` | `fg=yellow` | Style of the matches. |
| `@pounce-backdrop-style` | | Style of everything else. |
| `@pounce-selected-hint-style` | `fg=blue,bold` | Style of selected hints in multi mode. |
| `@pounce-selected-highlight-style` | `fg=blue` | Style of selected matches in multi mode. |
| `@pounce-hint-position` | `left` | `left` or `right` of the match. |
| `@pounce-keyboard-layout` | `qwerty` | `qwerty`, `qwertz`, `azerty`, `colemak` or `dvorak`, each optionally with `-homerow`, `-left-hand` or `-right-hand`. |
| `@pounce-enabled-builtin-patterns` | `all` | Comma separated list of: `ip`, `uuid`, `sha`, `digit`, `url`, `path`, `hex`, `kubernetes`, `kubernetes-pod`, `git-status`, `git-status-branch`, `diff`. |
| `@pounce-show-copied-notification` | `0` | Show a message with the copied text. |
| `@pounce-use-system-clipboard` | `1` | Also copy to the system clipboard (OSC 52 through tmux, plus `pbcopy`, `wl-copy`, `xclip`, ... when installed). |
| `@pounce-enable-bindings` | `1` | Set to `0` to skip the default bindings and bind `#{@pounce-cli}` yourself. |

Styles use the tmux status line syntax, supporting colors, `colourN`, `bold`, `bright`, `dim`, `underscore`, `italics`, `reverse` and `no<style>`.

Actions are either `:copy:`, `:open:`, `:paste:`, or a shell command.
A shell command gets the match on stdin, runs in the pane's directory, and has `MODIFIER` (`main`, `ctrl`, `alt` or `shift`) and `HINT` in its environment.

### Custom bindings

The plugin sets `@pounce-cli` to the binary path:

```tmux
# Without prefix
bind -n M-f run -b "#{@pounce-cli} start #{pane_id}"
bind -n M-j run -b "#{@pounce-cli} start #{pane_id} --mode jump"

# Only some patterns
bind u run -b "#{@pounce-cli} start #{pane_id} --patterns url"

# Arbitrary commands
bind e run -b "#{@pounce-cli} start #{pane_id} --patterns path --main-action 'xargs tmux new-window nvim'"

# Adjacent panes, using tmux target tokens
bind -n M-h run -b "#{@pounce-cli} start {left}"
```

`start` accepts `--mode`, `--patterns`, `--seek`, `--main-action`, `--ctrl-action`, `--alt-action` and `--shift-action`, see `tmux-pounce start --help`.

## Development

```sh
cargo test
```

The end-to-end tests in `tests/e2e.rs` need tmux.
They start private tmux servers (never touching your session) and type keys through a real tmux client.

Logs go to `$XDG_STATE_HOME/tmux-pounce/pounce.log`, and `tmux-pounce info` prints the paths in use.

## Credits

tmux-pounce started as a port of [tmux-fingers](https://github.com/Morantron/tmux-fingers) by [Jorge Morante](https://github.com/Morantron) and its contributors.
The design, the hint algorithm, the built-in patterns, the options and their documentation all come from tmux-fingers.
If you like it, go star the original.

Seek mode is modeled on [tmux-easy-motion](https://github.com/IngoMeyer441/tmux-easy-motion) by [Ingo Meyer](https://github.com/IngoMeyer441).

## License

MIT, same as upstream, see [LICENSE](LICENSE).
