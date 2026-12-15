#!/bin/sh
# Build clipv and install it for the current user (~/.local/bin).
set -eu
cd "$(dirname "$0")/.."
cargo build --release
BIN="$HOME/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$BIN" "$UNIT_DIR"
install -m 755 target/release/clipvd target/release/clipv "$BIN/"
install -m 644 dist/clipvd.service "$UNIT_DIR/"
systemctl --user daemon-reload
systemctl --user enable clipvd.service
systemctl --user restart clipvd.service
"$BIN/clipv" setup "$@" || true
STATUS=$("$BIN/clipv" status 2>&1 || true)
case "$STATUS" in *"auto paste  ok"*) ;; *)
    echo
    echo "自動貼り付けには /dev/uinput へのアクセスが必要です:"
    echo "  sudo install -m 644 dist/60-clipv-uinput.rules /etc/udev/rules.d/"
    echo "  sudo udevadm control --reload && sudo udevadm trigger /dev/uinput"
;; esac
echo "完了。ショートカットの変更や Klipper との競合解消は: clipv settings"
