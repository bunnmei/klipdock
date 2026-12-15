//! klipdock - clipboard history popup, settings window and CLI for klipdockd.

mod daemon;
mod gvariant;
mod kde;
mod keys;
mod popup;
mod settings;

slint::include_modules!();

use klipdock_common::{request, Kind, Request, Response};

const HELP: &str = "\
使い方: klipdock [コマンド]

  (なし) / popup     履歴ポップアップを開く（開いていれば閉じる）
  settings           設定ウィンドウを開く
  list [--json]      履歴を表示
  get <id>           テキスト項目の全文を標準出力へ
  copy <id>          項目をクリップボードに置く
  paste <id>         項目をクリップボードに置き、自動貼り付けする
  pin <id>           ピン留めを切り替える
  delete <id>        項目を削除
  clear              ピン留め以外を削除
  status             デーモンの状態
  setup [--take-over]  デーモンの自動起動と、KDE のショートカット・ウィンドウルールを登録
                     （--take-over: 同じキーを使う他の機能から外して使う）
  restore-kde        klipdock が変更した KDE の設定を元に戻す
  reload             デーモンに設定を再読込させる
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        None | Some("popup") => popup::run(),
        Some("settings") => settings::run(),
        Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            Ok(())
        }
        Some("-V" | "--version") => {
            println!("klipdock {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(cmd) => cli(cmd, &args[1..]),
    };
    if let Err(e) = r {
        eprintln!("klipdock: {e}");
        std::process::exit(1);
    }
}

fn id_arg(rest: &[String]) -> Result<u64, String> {
    rest.first().and_then(|s| s.parse().ok()).ok_or_else(|| "id を指定してください".to_string())
}

fn simple(req: Request) -> Result<(), String> {
    match request(&req).map_err(|e| format!("デーモンに接続できません: {e}"))? {
        Response::Error(e) => Err(e),
        _ => Ok(()),
    }
}

fn cli(cmd: &str, rest: &[String]) -> Result<(), String> {
    match cmd {
        "list" => {
            let list = daemon::list()?;
            if rest.iter().any(|a| a == "--json") {
                let v: Vec<_> = list
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "id": e.id,
                            "kind": if e.kind == Kind::Text { "text" } else { "image" },
                            "preview": e.preview,
                            "pinned": e.pinned,
                            "ts": e.ts,
                            "size": e.size,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else {
                for e in list {
                    let one: String = e.preview.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(70).collect();
                    println!("{:>5} {} {}", e.id, if e.pinned { "★" } else { " " }, one);
                }
            }
            Ok(())
        }
        "get" => match request(&Request::GetText(id_arg(rest)?)).map_err(|e| e.to_string())? {
            Response::Text(t) => {
                print!("{t}");
                Ok(())
            }
            Response::Error(e) => Err(e),
            _ => Err("unexpected response".into()),
        },
        "copy" => simple(Request::Copy(id_arg(rest)?)),
        "paste" => simple(Request::Paste(id_arg(rest)?)),
        "pin" => simple(Request::TogglePin(id_arg(rest)?)),
        "delete" => simple(Request::Delete(id_arg(rest)?)),
        "clear" => simple(Request::ClearUnpinned),
        "reload" => simple(Request::ReloadConfig),
        "status" => {
            let s = daemon::status()?;
            println!("klipdockd {}", s.version);
            println!("protocol    {}", s.protocol);
            println!("entries     {}", s.entries);
            println!("images      {} KB", s.image_bytes / 1024);
            println!("rss         {} KB", s.rss_kb);
            match s.uinput_error {
                None => println!("auto paste  ok"),
                Some(e) => println!("auto paste  unavailable: {e}"),
            }
            println!("shortcut    {}", kde::klipdock_keys().map(|k| kde::format_seqs(&k)).unwrap_or_else(|e| e));
            Ok(())
        }
        "setup" => {
            let cfg = klipdock_common::Config::load();
            let code = keys::parse(&cfg.shortcut).ok_or_else(|| format!("ショートカット「{}」は読み取れません", cfg.shortcut))?;
            daemon::set_autostart(true).map_err(|e| format!("klipdockd を自動起動に登録できません: {e}"))?;
            println!("klipdockd をログイン時に起動するようにしました");
            kde::apply_popup_position(cfg.popup_position)?;
            let r = if rest.iter().any(|a| a == "--take-over") {
                kde::take_over(code).map(|n| if n > 0 { println!("{n} 件の割り当てを外しました") })
            } else {
                kde::set_klipdock_shortcut(code)
            };
            match r {
                Ok(()) => println!("{} を klipdock に割り当てました", keys::format(code)),
                Err(e) => {
                    eprintln!("{e}");
                    eprintln!("`klipdock setup --take-over` か `klipdock settings` で割り当てを外して使えます");
                }
            }
            Ok(())
        }
        "restore-kde" => {
            println!("{}", kde::restore_all()?);
            Ok(())
        }
        _ => Err(format!("不明なコマンド: {cmd}\n\n{HELP}")),
    }
}
