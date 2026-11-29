#!/usr/bin/env bash
# Plugin entry point, sourced from tmux.conf (directly or through TPM).
#
# Uses `tmux-pounce` from PATH when installed (e.g. `cargo install --path .`),
# otherwise a release build in this directory, building it when missing or
# outdated.

CURRENT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LOCAL_BINARY="$CURRENT_DIR/target/release/tmux-pounce"

if command -v tmux-pounce &>/dev/null; then
  POUNCE_BINARY="tmux-pounce"
else
  POUNCE_BINARY="$LOCAL_BINARY"
  SOURCE_VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$CURRENT_DIR/Cargo.toml" | head -1)

  if [[ ! -x "$LOCAL_BINARY" || "$("$LOCAL_BINARY" version)" != "$SOURCE_VERSION" ]]; then
    if ! command -v cargo &>/dev/null; then
      tmux display-message -d 10000 "tmux-pounce: cargo not found, install Rust to build tmux-pounce"
      exit 0
    fi

    BUILD_LOG="$CURRENT_DIR/target/build.log"
    mkdir -p "$CURRENT_DIR/target"
    tmux display-message "tmux-pounce: building..."
    # Build in the background, then run this script again to load the config.
    tmux run-shell -b "cargo build --release --locked --manifest-path '$CURRENT_DIR/Cargo.toml' >'$BUILD_LOG' 2>&1 \
      && bash '$CURRENT_DIR/tmux-pounce.tmux' \
      || tmux display-message -d 10000 'tmux-pounce: build failed, see $BUILD_LOG'"
    exit 0
  fi
fi

tmux run "'$POUNCE_BINARY' load-config"
