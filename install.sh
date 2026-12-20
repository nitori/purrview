#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --release --locked
data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/purrview" "$HOME/.local/bin/purrview"
install -Dm644 assets/purrview.png "$data/icons/hicolor/512x512/apps/purrview.png"
install -Dm644 assets/purrview.desktop "$data/applications/purrview.desktop"
