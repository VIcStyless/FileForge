//! Command-line front end for the same engine the apps use.
//!
//! fileforge-cli info
//! fileforge-cli <op> [--opt key=value]... [--out-dir DIR] [--output FILE] INPUT...

use fileforge_engine::{jobs, ops};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        eprintln!("uso: fileforge-cli info | <op> [--opt k=v]... [--out-dir DIR] [--output FILE] ENTRADAS...\n");
        for (id, label) in ops::OPS {
            eprintln!("  {id:18} {label}");
        }
        std::process::exit(2);
    }
    if args[0] == "info" {
        let p = fileforge_engine::ffi::ff_info();
        let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().to_string();
        unsafe { fileforge_engine::ffi::ff_free(p) };
        println!("{s}");
        return;
    }
    let mut req = serde_json::json!({ "op": args[0], "inputs": [], "options": {} });
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out-dir" => req["output_dir"] = it.next().cloned().unwrap_or_default().into(),
            "--output" => req["output"] = it.next().cloned().unwrap_or_default().into(),
            "--opt" => {
                let kv = it.next().cloned().unwrap_or_default();
                let (k, v) = kv.split_once('=').unwrap_or((&kv, "true"));
                let val = serde_json::from_str(v).unwrap_or(serde_json::Value::String(v.into()));
                req["options"][k] = val;
            }
            _ => req["inputs"].as_array_mut().unwrap().push(a.clone().into()),
        }
    }
    let req: ops::Request = serde_json::from_value(req).expect("petición");
    let id = match jobs::submit(req) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    let s = jobs::wait(id, |s| {
        eprint!("\r[{:>5.1}%] {:<60}", s.progress * 100.0, s.message.chars().take(60).collect::<String>());
        let _ = std::io::stderr().flush();
    })
    .unwrap();
    eprintln!();
    println!("{}", serde_json::to_string_pretty(&s).unwrap());
    std::process::exit(if matches!(s.state, jobs::State::Done) { 0 } else { 1 });
}
