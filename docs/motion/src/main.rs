//! Refaz os GIFs do README. `capture` salva as telas da TUI em SVG; `gif` anima e grava.

mod capture;
mod render;

use std::path::PathBuf;

use anyhow::{Context, bail};

const USAGE: &str = "Uso: motion capture | motion gif <tui|mcp> [--stills t1,t2,...]";

fn main() -> anyhow::Result<()> {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["capture"] => capture::run(&here.join("build")),
        ["gif", name @ ("tui" | "mcp")] => render::run(&here, name, &[]),
        ["gif", name @ ("tui" | "mcp"), "--stills", times] => {
            let times: Result<Vec<f64>, _> = times.split(',').map(str::parse).collect();
            render::run(&here, name, &times.context(USAGE)?)
        }
        _ => bail!(USAGE),
    }
}
