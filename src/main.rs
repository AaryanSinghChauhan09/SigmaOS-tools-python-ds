#![forbid(unsafe_code)]
//! SigmaOS-tools-python-ds — notebook cell executor CLI.
//!
//! Commands:
//!   run <file> [--kernel CMD]   split on `# %% [markdown|code|raw]`
//!                               markers; code cells execute via the
//!                               kernel (default python3) capturing
//!                               stdout; prints cell report + summary
//!   info <file>                 cell listing without execution

use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use tools_python_ds::{CellType, ExecutionState, Notebook, NotebookCell};

fn parse_cells(text: &str) -> Vec<(CellType, String)> {
    let mut cells = Vec::new();
    let mut cur_type = CellType::Code;
    let mut cur = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# %%") {
            if !cur.trim().is_empty() || !cells.is_empty() {
                cells.push((cur_type.clone(), std::mem::take(&mut cur)));
            }
            let tag = rest.trim();
            cur_type = match tag {
                "[markdown]" | "markdown" => CellType::Markdown,
                "[raw]" | "raw" => CellType::Raw,
                _ => CellType::Code,
            };
        } else {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    if !cur.trim().is_empty() {
        cells.push((cur_type, cur));
    }
    cells
}

fn run_cell(source: &str, kernel: &str) -> Result<Vec<String>, String> {
    let child = Command::new(kernel)
        .arg("-c")
        .arg(source)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn {kernel}: {e}"))?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.to_string())
        .collect();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        lines.push(format!("[stderr] {}", err.trim()));
    }
    Ok(lines)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 || (args[0] != "run" && args[0] != "info") {
        eprintln!("usage: python-ds run|info <file> [--kernel CMD]");
        return ExitCode::from(2);
    }
    let kernel = args
        .iter()
        .position(|a| a == "--kernel")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "python3".to_string());
    let text = match std::fs::read_to_string(&args[1]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error reading {}: {e}", args[1]);
            return ExitCode::FAILURE;
        }
    };
    let mut nb = Notebook {
        kernel: kernel.clone(),
        cells: Vec::new(),
    };
    let mut exec_count = 0u32;
    for (i, (ctype, source)) in parse_cells(&text).into_iter().enumerate() {
        let mut cell = NotebookCell::new(i, ctype, source.trim_end());
        if args[0] == "run" && cell.is_code() {
            exec_count += 1;
            match run_cell(&cell.source, &kernel) {
                Ok(output) => cell.execute(output, exec_count),
                Err(e) => {
                    cell.state = ExecutionState::Error;
                    cell.output = vec![format!("[error] {e}")];
                }
            }
        }
        nb.add_cell(cell);
    }
    let out = std::io::stdout();
    let mut w = out.lock();
    for c in &nb.cells {
        let ty = match c.ctype {
            CellType::Code => "code",
            CellType::Markdown => "markdown",
            CellType::Raw => "raw",
        };
        let head: String = c
            .source
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(40)
            .collect();
        writeln!(
            w,
            "cell {} [{}] exec={:?} state={:?} {:?}",
            c.idx, ty, c.exec_count, c.state, head
        )
        .ok();
        for o in &c.output {
            writeln!(w, "    | {o}").ok();
        }
    }
    writeln!(
        w,
        "cells={} code={} executed={}",
        nb.cells.len(),
        nb.code_cell_count(),
        nb.executed_count()
    )
    .ok();
    ExitCode::SUCCESS
}
