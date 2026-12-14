#[path = "mcp/mod.rs"]
mod mcp;
use anyhow::{Context, Result, bail, ensure};
use layerink::{agent::*, project::*};
use serde_json::{Value as V, json};
use std::path::Path;
fn run() -> Result<V> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let arg = |i: usize| args.get(i).map(String::as_str).context("参数不完整");
    let command = arg(0).unwrap_or("help");
    if command == "sessions" {
        return Ok(json!(sessions()));
    }
    if command == "live" {
        return live(arg(1)?, &read(Path::new(arg(2)?))?);
    }
    if command == "help" {
        return Ok(json!([
            "mcp [--read-only]",
            "sessions",
            "live SESSION REQUEST.json",
            "inspect SOURCE [ID]",
            "init SOURCE NEW.svg",
            "apply SOURCE NEW.svg REQUEST.json",
            "render SOURCE NEW.png"
        ]));
    }
    let path = Path::new(arg(1)?);
    let mut p = load(path)?;
    if command == "inspect" {
        let id = args.get(2).map(|v| v.parse()).transpose()?;
        return Ok(describe(&p.doc, &p.art, path, id.is_some(), id));
    }
    let dest = Path::new(arg(2)?);
    ensure!(!dest.exists(), "目标已存在，请指定新文件");
    match command {
        "init" | "apply" => {
            if command == "apply" {
                p.doc = apply(&p.doc, &read(Path::new(arg(3)?))?)?
            }
            thumbnail(&mut p.art)?;
            save(dest, &p.art, &p.doc, None)?;
            let check = load(dest)?;
            ensure!(check.doc.layers.len() == p.doc.layers.len(), "写入核验失败")
        }
        "render" => {
            ensure!(
                dest.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png")),
                "输出须为 PNG"
            );
            export(dest, &p.art, &p.doc)?
        }
        _ => bail!("未知命令"),
    }
    Ok(json!({"ok":true,"path":dest,"count":p.doc.layers.len()}))
}
fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("mcp") {
        let read_only = match (args.next().as_deref(), args.next()) {
            (None, None) => false,
            (Some("--read-only"), None) => true,
            _ => {
                eprintln!("mcp [--read-only]");
                std::process::exit(2)
            }
        };
        if let Err(e) = mcp::serve(read_only) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    match run() {
        Ok(v) => {
            println!("{}", v);
            if v.get("error").is_some() {
                std::process::exit(1)
            }
        }
        Err(e) => {
            eprintln!("{}", json!({"error":e.to_string()}));
            std::process::exit(1)
        }
    }
}
