# 決定事項

- 2026-12-15 / ショートカットは kglobalaccel の D-Bus（gdbus）で `clipv.desktop` / `_launch` に登録する / kglobalshortcutsrc を直接書くと kglobalaccel が実行中に上書きするため
- 2026-12-15 / clipv が変更した KDE 設定の元の値は ~/.config/clipv/kde-backup.json に残す / 「元に戻す」で正確に復元するため
- 2026-12-15 / ポップアップは 2 回目の起動で閉じ、フォーカスが外れても閉じる / Win+V と同じ使い勝手にするため
- 2026-12-15 / KWin ルール一覧は General/Order を読み書きする（旧 rules/count は残っていれば同期） / Plasma 6.8 では Order に移行しており、KWin が旧キーを書き換えるため
- 2026-12-15 / clipv のショートカット登録は setShortcutKeys(flags=SetPresent|NoAutoloading) で行う / setForeignShortcutKeys だけではアクションが無効のままで、キーを押しても起動しなかったため
- 2026-12-15 / 名前を klipdock（デーモン klipdockd）にする / clipv は同種の Linux ツールと crates.io で使用済み。klipdock は crates.io・GitHub・AUR・Debian・PyPI・npm で未使用
- 2026-12-15 / 配布は deb（Ubuntu 24.04 でビルド）と rpm（Fedora 44 コンテナでビルド）のみ。cargo-deb と cargo-generate-rpm を使う / 依頼が rpm と deb のみだったため
- 2026-12-15 / パッケージはデーモンを全ユーザーで自動有効化しない。各ユーザーが klipdock setup で有効化する / KDE の設定はユーザーごとで、Plasma 以外のセッションで勝手に動かさないため
- 2026-12-15 / ライセンスを 0BSD にする / 利用者の希望
