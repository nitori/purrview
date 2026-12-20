#!/bin/sh
set -eu
cd "$(dirname "$0")"
case ${1:-} in
    --omarchy)
        set -- sdl3 alsa-lib pkgconf gcc
        if ! cargo --version >/dev/null 2>&1 || ! rustc --version >/dev/null 2>&1; then
            set -- "$@" rust
        fi
        omarchy pkg add "$@"
        ;;
    "") ;;
    *) echo "Usage: sh install.sh [--omarchy]" >&2; exit 2 ;;
esac

target=${CARGO_TARGET_DIR:-target}
cargo build --release --locked --target-dir "$target"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 "$target/release/purrview" "$HOME/.local/bin/purrview"
install -Dm644 assets/purrview.png "$data/icons/hicolor/512x512/apps/purrview.png"
install -Dm644 assets/purrview.desktop "$data/applications/purrview.desktop"
