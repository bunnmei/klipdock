# klipdock

KDE Plasma (Wayland) で使える、Windows の **Win+V** のようなクリップボード履歴です。
**Meta+V**（Windows キー + V）でポップアップを開き、過去にコピーしたテキストや画像を選んで貼り付けられます。

<p align="center">
  <img src="docs/images/popup.png" alt="klipdock のポップアップ" width="380">
</p>

- テキストと画像の履歴（重複はまとめて先頭へ）
- 検索、ピン留め、削除、すべてクリア
- 選んだ項目をそのまま元のアプリに自動で貼り付け（仮想キーボードを使用）
- パスワードマネージャーがコピーした内容は記録しない
- 履歴はメモリ中心。ピン留めしていない画像はディスクに書かず、テキストもまとめて書き込む（SSD に優しい）
- デーモン `klipdockd` は数 MB のメモリで常駐

## 動作環境

| 項目 | 必要なもの |
|---|---|
| デスクトップ | **KDE Plasma 6（Wayland セッション）** |
| ディストリビューション | rpm: Fedora 44 以降 / deb: Ubuntu 24.04 以降・Debian 13 以降 |
| 自動貼り付け | `/dev/uinput` へのアクセス（パッケージに udev ルールが入っています） |

> Plasma 以外の Wayland 環境（sway, Hyprland など）でも、`ext-data-control-v1` か `wlr-data-control` があれば履歴の記録と CLI は動きます。
> ショートカットの自動登録と Klipper との調整は KDE Plasma 専用です。

## インストール

### 1. パッケージを入れる

[Releases](https://github.com/bunnmei/klipdock/releases/latest) から、使っているディストリビューションに合うファイルをダウンロードします。

**Fedora など（rpm）**

```sh
sudo dnf install ./klipdock-*.x86_64.rpm
```

**Ubuntu / Debian など（deb）**

```sh
sudo apt install ./klipdock_*_amd64.deb
```

### 2. 自分のユーザーで初期設定する（sudo なし）

```sh
klipdock setup --take-over
```

これで次のことが行われます。

- デーモン `klipdockd` を起動し、ログイン時に自動で起動するよう登録
- Meta+V を klipdock に割り当て（`--take-over` を付けると、Meta+V を使っている Klipper の割り当てを外して引き継ぎます）
- ポップアップをマウスの位置に出す KWin のウィンドウルールを登録

変更前の KDE の設定は `~/.config/klipdock/kde-backup.json` に控えられ、いつでも元に戻せます（[アンインストール](#アンインストール)を参照）。

### 3. 確認する

```sh
klipdock status
```

`auto paste  ok` と `shortcut    Meta+V` が出ていれば完了です。
`auto paste  unavailable` と出る場合は、一度ログアウトしてログインし直してください（udev ルールが反映されます）。

### ソースから入れる場合

Rust（stable）と `fontconfig` の開発パッケージが必要です。`~/.local/bin` に入ります。

```sh
git clone https://github.com/bunnmei/klipdock.git
cd klipdock
./dist/install.sh --take-over
```

自動貼り付けが使えない場合は、表示される手順で udev ルールを入れてください。

## 使い方

何かをコピーしてから **Meta+V** を押すとポップアップが開きます。もう一度 Meta+V を押すか、ほかのウィンドウをクリックすると閉じます。

| キー | 動作 |
|---|---|
| 文字を入力 | 履歴を検索 |
| ↑ / ↓、Tab / Shift+Tab、PageUp / PageDown | 項目を選ぶ |
| Enter（またはクリック） | 選んだ項目を貼り付け |
| Ctrl+P | ピン留めの切り替え（ピン留めした項目は件数制限で消えず、ディスクにも保存されます） |
| Delete | 項目を削除（検索欄が空のとき。入力中は Ctrl+Delete） |
| Ctrl+, | 設定を開く |
| Esc | 閉じる |

ターミナルなど Ctrl+V で貼り付けられないアプリでは、設定の「貼り付けに使うキー」を **Ctrl+Shift+V** にしてください。

### 設定

アプリメニューの「klipdock 設定」か、次のコマンドで開きます。

```sh
klipdock settings
```

<p align="center">
  <img src="docs/images/settings.png" alt="klipdock の設定画面" width="520">
</p>

- **一般**: 自動貼り付けの有無と使うキー、待ち時間、パスワードマネージャーの除外、ログイン時の起動
- **履歴**: 件数、画像に使うメモリの上限、テキストをディスクに保存するか、書き込み間隔
- **ショートカットと KDE**: ショートカットの変更（競合があれば表示して外せます）、Klipper のショートカットや履歴の調整、ポップアップの位置、KDE の設定を元に戻す

設定ファイルは `~/.config/klipdock/config.toml`、履歴は `~/.local/share/klipdock/history.bin`（権限 0600）です。

### コマンド

```text
klipdock                    ポップアップを開く（開いていれば閉じる）
klipdock settings           設定ウィンドウを開く
klipdock list [--json]      履歴を表示
klipdock get <id>           テキスト項目の全文を出力
klipdock copy <id>          項目をクリップボードに置く
klipdock paste <id>         項目をクリップボードに置いて自動貼り付け
klipdock pin <id>           ピン留めの切り替え
klipdock delete <id>        項目を削除
klipdock clear              ピン留め以外を削除
klipdock status             デーモンの状態
klipdock setup [--take-over]  初期設定（上記）
klipdock restore-kde        klipdock が変更した KDE の設定を元に戻す
```

## トラブルシューティング

| 症状 | 対処 |
|---|---|
| Meta+V を押しても何も出ない | `klipdock status` の `shortcut` を確認し、空なら `klipdock setup --take-over` を実行。Klipper の履歴が出る場合も同じです |
| 履歴が増えない | `systemctl --user status klipdockd` でデーモンが動いているか確認 |
| 選んでも貼り付けられない | `klipdock status` が `auto paste  ok` か確認。アプリによっては「貼り付けに使うキー」を変える、または「待ち時間」を 150〜300ms に増やす |
| ポップアップの位置が変 | 設定の「ポップアップの位置」を変えて保存 |

デーモンのログは `journalctl --user -u klipdockd` で見られます。

## アンインストール

```sh
klipdock restore-kde                          # Klipper のショートカットやウィンドウルールを元に戻す
systemctl --user disable --now klipdockd      # 自動起動をやめる
sudo dnf remove klipdock                      # または: sudo apt remove klipdock
```

履歴と設定を消す場合は `~/.local/share/klipdock` と `~/.config/klipdock` も削除してください。

## AI に設定を任せる

Claude Code などのターミナルで動く AI エージェントに、下のプロンプトをそのまま貼り付けると、インストールから確認までを任せられます。
AI は sudo を使う前と KDE の設定を変える前に確認を求めるよう指示してあります。

```text
KDE Plasma 用のクリップボード履歴ツール klipdock（https://github.com/bunnmei/klipdock）を、このPCにインストールして設定してください。手順は次のとおりです。

1. 環境を確認する
   - `cat /etc/os-release`、`echo $XDG_CURRENT_DESKTOP $XDG_SESSION_TYPE`、`plasmashell --version` を実行する。
   - KDE Plasma 6 の Wayland セッションでなければ、作業を止めて私に報告する。

2. パッケージを入れる
   - GitHub の最新リリース（https://github.com/bunnmei/klipdock/releases/latest）から、
     Fedora 系なら .rpm、Debian/Ubuntu 系なら .deb を、作業用の空ディレクトリにダウンロードする（`gh release download` か curl）。
   - SHA256SUMS があれば `sha256sum -c --ignore-missing` で検証する。
   - sudo を使う前に、実行するコマンドを示して私の許可をもらう。
     許可が出たら `sudo dnf install ./klipdock-*.rpm` または `sudo apt install ./klipdock_*.deb` を実行する。

3. 初期設定する（sudo は使わない）
   - `klipdock setup --take-over` を実行する前に、
     「Meta+V を KDE 標準の Klipper から klipdock に切り替えます。元の設定は klipdock restore-kde で戻せます」と伝えて確認をもらう。
   - 断られたら `klipdock setup`（--take-over なし）にする。

4. 確認して報告する
   - `klipdock status` を実行し、`auto paste  ok` と `shortcut    Meta+V` が出ているか確認する。
   - `auto paste  unavailable` なら、再ログインが必要だと伝える。
   - `echo klipdock-test | wl-copy` のあと `klipdock list` を実行し、履歴に記録されることを確かめる。
   - 最後に、何をしたか・確認の結果・私が手でやること（Meta+V を押して試す、必要なら再ログイン）を短くまとめる。

注意: 上に書いた以外のシステム設定は変えないこと。エラーが出たら推測で回避せず、出力を添えて報告すること。
```

## ビルドとリリース（開発者向け）

```sh
cargo test --workspace
cargo build --release --workspace
```

GitHub Actions（`.github/workflows/build.yml`）が push のたびにテストし、deb と rpm を作ります（Actions のページの Artifacts から取れます）。
`v` で始まるタグを push すると、それらを添付した Release が作られます。

```sh
git tag v0.1.0
git push origin v0.1.0
```

手元でパッケージを作る場合:

```sh
cargo install cargo-deb cargo-generate-rpm
cargo build --release --workspace
cargo deb -p klipdock --no-build          # target/debian/*.deb
cargo generate-rpm -p crates/ui           # target/generate-rpm/*.rpm
```

## ライセンス

[0BSD](LICENSE)
