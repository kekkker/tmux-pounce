# tmux-fingers (Rust)

A Rust port of [Morantron/tmux-fingers](https://github.com/Morantron/tmux-fingers): copy pasting in tmux with vimium/vimperator-like hints.
All credit for the idea and design goes to upstream, see [Credits](#credits).

Press <kbd>prefix</kbd> + <kbd>F</kbd> and matches in the current pane (paths, URLs, SHAs, IPs, UUIDs, numbers, git status and diff output, kubernetes resources) get letter hints.
Type a hint to copy the match.

It is a drop-in replacement: same `@fingers-*` options, same CLI, same patterns (PCRE2, so `\K`, lookarounds and named groups keep working).

## How much faster

Measured with [`bench/compare.sh`](bench/compare.sh) against the official upstream 2.6.2 release binary, median of 50 runs, on an AMD Ryzen 7 7800X3D running Arch Linux and tmux 3.8:

| | upstream (Crystal) | this port (Rust) | speedup |
| --- | --- | --- | --- |
| key press until hints are on screen | 30.3 ms | 12.4 ms | 2.4x |
| `load-config`, on every tmux.conf reload | 277.0 ms | 16.5 ms | 16.8x |
| process startup, on every key press in fingers mode | 17.7 ms | 0.3 ms | over 50x |
| binary size | 3.4 MB | 1.0 MB | 3.4x smaller |

The overhead of the measurement itself (spawning processes, `tmux run-shell`) is subtracted, so the numbers are the time spent in tmux-fingers and the tmux commands it runs.
Startup is too small to measure precisely, between 0.2 and 0.3 ms over several runs.

Where the time goes:

* **Startup.** Every key press in fingers mode runs `tmux-fingers send-input` as a new process, and the upstream binary takes about 18 ms just to start.
* **Fewer processes.** Upstream runs each tmux command through a shell, and binds the 92 fingers mode keys with 92 separate `sh` + `tmux` runs. The port calls tmux directly and binds all keys in one call.
* **Hint generation.** Upstream caches Huffman hints on disk because its priority queue is slow. The port computes them in microseconds and needs no cache.

To reproduce:

```sh
cargo build --release
bench/compare.sh /path/to/upstream/tmux-fingers target/release/tmux-fingers 50
```

Building only needs a Rust toolchain, and `cargo install` works anywhere Rust does.

It also fixes a few upstream bugs:

* Lines with CJK or emoji are padded by their display width, so they no longer wrap and scroll the hinted view.
* A hint covering a wide character keeps the line aligned.
* `@fingers-show-copied-notification` works (upstream never shows it) and defaults to off, as documented.
* Custom pattern names keep their dashes, so `@fingers-pattern-my-thing` can be used as `--patterns my-thing` (`my_thing` still works).
* Jump mode with a target like `{left}` jumps in the targeted pane.
* tmux state (prefix, key table, panes) is always restored, even when something fails mid-way.
* tmux commands are passed as argument vectors, never through a shell, so values with quotes or spaces are safe.
* Jump mode only moves the cursor, it no longer overwrites the clipboard with the match.

It also adds a seek mode, like the bidirectional `f` motion of [vim-easymotion](https://github.com/easymotion/vim-easymotion): type a character and every occurrence of it on screen gets a hint that moves the copy mode cursor there.
Enable it with `@fingers-seek-key`, see [Configuration](#configuration).
When a hint is longer than its match, it covers the characters after it.
When two matches are too close for that, only the first letter shows, and typing it reveals the rest.

## Installation

Requires tmux 3.0 or newer and a Rust toolchain.

With [TPM](https://github.com/tmux-plugins/tpm), add to `.tmux.conf` and press <kbd>prefix</kbd> + <kbd>I</kbd>:

```tmux
set -g @plugin 'kekkker/tmux-fingers-rs'
```

Or manually, clone the repo:

```sh
git clone https://github.com/kekkker/tmux-fingers-rs ~/.tmux/plugins/tmux-fingers-rs
```

And source it in `.tmux.conf`, after your `@fingers-*` options:

```tmux
run-shell ~/.tmux/plugins/tmux-fingers-rs/tmux-fingers.tmux
```

The first time it builds itself with `cargo build --release` in the background, then loads.
It rebuilds when `Cargo.toml`'s version changes.

Alternatively install the binary on your `PATH` with `cargo install --path .`, the plugin script uses it when present.

### Migrating from upstream

Replace `set -g @plugin 'Morantron/tmux-fingers'` with `set -g @plugin 'kekkker/tmux-fingers-rs'`.
All options and `#{@fingers-cli}` bindings keep working.

## Key shortcuts

While in fingers mode:

* <kbd>a</kbd>-<kbd>z</kbd>: copy the match (runs `@fingers-main-action`).
* <kbd>Ctrl</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@fingers-ctrl-action`, `:open:` by default.
* <kbd>Shift</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@fingers-shift-action`, `:paste:` by default.
* <kbd>Alt</kbd> + <kbd>a</kbd>-<kbd>z</kbd>: runs `@fingers-alt-action`, nothing by default.
* <kbd>Tab</kbd>: toggle multi mode. Select several matches, press <kbd>Tab</kbd> again to copy them all, space separated.
* <kbd>q</kbd>, <kbd>Esc</kbd> or <kbd>Ctrl</kbd> + <kbd>c</kbd>: exit.

Every action also copies the match to the tmux buffer.

## Configuration

Source `.tmux.conf` again for changes to take effect.

| Option | Default | Description |
| --- | --- | --- |
| `@fingers-key` | `F` | Key (after prefix) to start fingers mode. |
| `@fingers-jump-key` | `J` | Key (after prefix) to start jump mode, which moves the cursor to the selected match in copy mode. |
| `@fingers-seek-key` | | Key to start seek mode, after prefix and in copy mode. Prompts for a character, hints every occurrence on screen and moves the copy mode cursor to the selected one. Unbound by default, and bound even with `@fingers-enable-bindings` set to `0`. |
| `@fingers-pattern-<name>` | | Extra PCRE2 pattern. Use a `(?<match>...)` group to only highlight and copy part of the match. |
| `@fingers-main-action` | `:copy:` | Action for plain hints. |
| `@fingers-ctrl-action` | `:open:` | Action when holding <kbd>Ctrl</kbd>. |
| `@fingers-alt-action` | | Action when holding <kbd>Alt</kbd>. |
| `@fingers-shift-action` | `:paste:` | Action when holding <kbd>Shift</kbd>. |
| `@fingers-hint-style` | `fg=green,bold` | Style of the hints. |
| `@fingers-highlight-style` | `fg=yellow` | Style of the matches. |
| `@fingers-backdrop-style` | | Style of everything else. |
| `@fingers-selected-hint-style` | `fg=blue,bold` | Style of selected hints in multi mode. |
| `@fingers-selected-highlight-style` | `fg=blue` | Style of selected matches in multi mode. |
| `@fingers-hint-position` | `left` | `left` or `right` of the match. |
| `@fingers-keyboard-layout` | `qwerty` | `qwerty`, `qwertz`, `azerty`, `colemak` or `dvorak`, each optionally with `-homerow`, `-left-hand` or `-right-hand`. |
| `@fingers-enabled-builtin-patterns` | `all` | Comma separated list of: `ip`, `uuid`, `sha`, `digit`, `url`, `path`, `hex`, `kubernetes`, `kubernetes-pod`, `git-status`, `git-status-branch`, `diff`. |
| `@fingers-show-copied-notification` | `0` | Show a message with the copied text. |
| `@fingers-use-system-clipboard` | `1` | Also copy to the system clipboard (OSC 52 through tmux, plus `pbcopy`, `wl-copy`, `xclip`, ... when installed). |
| `@fingers-enable-bindings` | `1` | Set to `0` to skip the default bindings and bind `#{@fingers-cli}` yourself. |

Styles use the tmux status line syntax, supporting colors, `colourN`, `bold`, `bright`, `dim`, `underscore`, `italics`, `reverse` and `no<style>`.

Actions are either `:copy:`, `:open:`, `:paste:`, or a shell command.
A shell command gets the match on stdin, runs in the pane's directory, and has `MODIFIER` (`main`, `ctrl`, `alt` or `shift`) and `HINT` in its environment.

### Custom bindings

The plugin sets `@fingers-cli` to the binary path:

```tmux
# Without prefix
bind -n M-f run -b "#{@fingers-cli} start #{pane_id}"
bind -n M-j run -b "#{@fingers-cli} start #{pane_id} --mode jump"

# Only some patterns
bind u run -b "#{@fingers-cli} start #{pane_id} --patterns url"

# Arbitrary commands
bind e run -b "#{@fingers-cli} start #{pane_id} --patterns path --main-action 'xargs tmux new-window nvim'"

# Adjacent panes, using tmux target tokens
bind -n M-h run -b "#{@fingers-cli} start {left}"
```

`start` accepts `--mode`, `--patterns`, `--seek`, `--main-action`, `--ctrl-action`, `--alt-action` and `--shift-action`, see `tmux-fingers start --help`.

## Development

```sh
cargo test
```

The end-to-end tests in `tests/e2e.rs` need tmux.
They start private tmux servers (never touching your session) and type keys through a real tmux client.

Logs go to `$XDG_STATE_HOME/tmux-fingers/fingers.log`, and `tmux-fingers info` prints the paths in use.

## Credits

This is a port of [tmux-fingers](https://github.com/Morantron/tmux-fingers) by [Jorge Morante](https://github.com/Morantron) and its contributors.
The design, the hint algorithm, the built-in patterns, the options and their documentation all come from upstream, this project only reimplements them in Rust.
If you like it, go star the original.

Seek mode is modeled on [tmux-easy-motion](https://github.com/IngoMeyer441/tmux-easy-motion) by [Ingo Meyer](https://github.com/IngoMeyer441).

## License

MIT, same as upstream, see [LICENSE](LICENSE).
