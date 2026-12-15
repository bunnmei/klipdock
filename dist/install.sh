#!/bin/sh
# Build klipdock and install it for the current user (~/.local/bin).
set -eu
cd "$(dirname "$0")/.."
cargo build --release --workspace
BIN="$HOME/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$BIN" "$UNIT_DIR"
install -m 755 target/release/klipdockd target/release/klipdock "$BIN/"
sed "s|^ExecStart=.*|ExecStart=$BIN/klipdockd|" dist/klipdockd.service > "$UNIT_DIR/klipdockd.service"
systemctl --user daemon-reload
systemctl --user enable klipdockd.service
systemctl --user restart klipdockd.service
# setup enables and starts klipdockd, and registers the KDE shortcut.
"$BIN/klipdock" setup "$@" || true
STATUS=$("$BIN/klipdock" status 2>&1 || true)
case "$STATUS" in *"auto paste  ok"*) ;; *)
    echo
    echo "自動貼り付けには /dev/uinput へのアクセスが必要です:"
    echo "  sudo install -m 644 dist/60-klipdock-uinput.rules /etc/udev/rules.d/"
    echo "  sudo udevadm control --reload && sudo udevadm trigger /dev/uinput"
;; esac
echo "完了。ショートカットの変更や Klipper との競合解消は: klipdock settings"
