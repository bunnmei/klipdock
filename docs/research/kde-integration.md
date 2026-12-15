# KDE 連携の調査メモ (Plasma 6.8.4)

- kglobalaccel は KWin 内で動く（libKGlobalAccelD）。D-Bus: org.kde.kglobalaccel /kglobalaccel。
- キーは Qt のキーコード。Meta+V = 0x10000056。gdbus の引数は `([code],)`、キー列は `[([code,0,0,0],)]`。
- Plasma 6 の Klipper は plasmashell コンポーネント。Meta+V は `show-on-mouse-pos` が既定で使う。
- KWin ルールの配置値: Centered=5、UnderMouse=7。ルール種別 Force=2。反映は org.kde.KWin.reconfigure。
- /dev/uinput は kdeconnect の udev ルール（uaccess）で一般ユーザーが使える場合がある。
- kwinrulesrc の一覧キーは Plasma 6.8 では `[General] Order=`。旧 `rules`/`count` で書くと KWin が Order に移す。
- ショートカットの発火テスト: gdbus call ... --object-path /component/klipdock_desktop --method org.kde.kglobalaccel.Component.invokeShortcut _launch
- setForeignShortcutKeys は割り当てだけ変え、アクションを present にしない。present でないとキーは捕まえられず、invokeShortcut（D-Bus）でしか動かない。
