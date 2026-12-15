# klipdock 状態

## 現在の状態
- 名前を clipv から klipdock（デーモン klipdockd）に変更。clipv は Linux 用の同種ツールと crates.io で使われていたため。
- GitHub Actions でテスト・clippy・deb（Ubuntu 24.04）・rpm（Fedora 44）を作り、v* タグで Release に添付する設定を追加。Actions で test・deb・rpm とも成功を確認済み。
- README（使い方・インストール・AI 用プロンプト）、LICENSE（0BSD）を追加。
- 本機は旧 clipv から klipdock へ移行済み（~/.local/bin、Meta+V、KWin ルール、履歴をコピー）。

## 次にやること
- 公開リポジトリ https://github.com/bunnmei/klipdock を作成済み。v0.1.0 をリリース。
- リリースの rpm を実際に dnf で入れて確認する（今は ~/.local/bin 版で動いている）。
- 旧 clipv の残りファイル（~/.local/bin/clipv・clipvd、~/.config/systemd/user/clipvd.service、~/.local/share/applications/clipv.desktop、~/.local/share/clipv）の片付けを決める。
