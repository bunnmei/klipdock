# clipv 状態

## 現在の状態
- clipvd（デーモン）・clipv（ポップアップ／設定／CLI）とも実装済み。テスト 15 件と clippy は通過。
- ポップアップ表示・画像サムネイル・トグル動作と設定画面の表示を KDE Plasma 6.8 (Wayland) で確認済み。
- `dist/` に systemd ユニット、uinput 用 udev ルール、install.sh を用意。
- 2026-12-15 に install.sh --take-over で本機へ導入済み。Meta+V → clipv、Klipper の Meta+V は外した（バックアップあり）。

## 次にやること
- Meta+V で起動することは仮想キー入力で確認済み。再ログイン後も効くか、貼り付けまでの通しを確認する。
- 設定画面の操作（Klipper の最小化・元に戻す）を実機で確認する。
- 検索はプレビュー（先頭 300 文字）だけが対象。全文を検索したいかどうか決める。
