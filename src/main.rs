//! An unofficial LinkedIn extension for KDCode, for macOS. Without arguments it
//! is the MCP server KDCode runs.
#[cfg(not(target_os = "macos"))]
compile_error!("This extension only works on a Mac so far.");

mod mcp;
mod place;
mod store;
mod tools;
mod web;
mod window;

use anyhow::{Context, Result, anyhow, bail};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn home() -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("KD_LINKEDIN_HOME").filter(|h| !h.is_empty()) {
        return Ok(home.into());
    }
    Ok(PathBuf::from(std::env::var_os("HOME").context("there is no home folder")?).join("Library/Application Support/kd-linkedin"))
}

/// Two programs would get in the way of each other's sign-in and drafts.
fn only_one(home: &std::path::Path) -> Result<std::fs::File> {
    let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(home.join("lock"))?;
    for _ in 0..50 {
        if file.try_lock().is_ok() {
            return Ok(file);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    bail!("The LinkedIn extension is already running, perhaps in another KDCode. Close that one first.")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => serve(),
        Some("--version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("window") if args.len() == 2 => window::run(&args[1]),
        Some("forget") if args.len() == 2 => window::forget(&args[1]),
        _ => Err(anyhow!("KDCode starts this program. It takes no arguments.")),
    };
    if let Err(e) = result {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

fn serve() -> Result<()> {
    let home = home()?;
    std::fs::create_dir_all(&home)?;
    let _lock = only_one(&home)?;
    let store = Arc::new(store::Store::open(&home)?);
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    runtime.block_on(async { mcp::serve(tools::App::new(store)).await });
    runtime.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}
