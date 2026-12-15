# 決定事項

- 2026-12-15 / ショートカットは kglobalaccel の D-Bus（gdbus）で `clipv.desktop` / `_launch` に登録する / kglobalshortcutsrc を直接書くと kglobalaccel が実行中に上書きするため
- 2026-12-15 / clipv が変更した KDE 設定の元の値は ~/.config/clipv/kde-backup.json に残す / 「元に戻す」で正確に復元するため
- 2026-12-15 / ポップアップは 2 回目の起動で閉じ、フォーカスが外れても閉じる / Win+V と同じ使い勝手にするため
- 2026-12-15 / KWin ルール一覧は General/Order を読み書きする（旧 rules/count は残っていれば同期） / Plasma 6.8 では Order に移行しており、KWin が旧キーを書き換えるため
- 2026-12-15 / clipv のショートカット登録は setShortcutKeys(flags=SetPresent|NoAutoloading) で行う / setForeignShortcutKeys だけではアクションが無効のままで、キーを押しても起動しなかったため
