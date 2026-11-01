mod fence;
mod output;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::{compile, write_stdout};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Markdown files or directories.
    paths: Vec<PathBuf>,
    /// Directory for transformed Markdown files.
    #[arg(short, long, value_name = "DIR", conflicts_with = "stdout")]
    out_dir: Option<PathBuf>,
    /// Write nothing, and exit with 1 when output is missing or out of date.
    #[arg(long, conflicts_with = "stdout")]
    check: bool,
    /// Write one transformed file to standard output.
    #[arg(long)]
    stdout: bool,
}

struct Input {
    relative: PathBuf,
    source: PathBuf,
}

pub fn run(args: &Args, now: f64) -> ExitCode {
    if args.paths.is_empty() {
        eprintln!("ondine markdown: provide at least one Markdown file or directory");
        return ExitCode::FAILURE;
    }

    if args.stdout {
        if args.paths.len() != 1 {
            eprintln!("ondine markdown: --stdout requires exactly one Markdown file");
            return ExitCode::FAILURE;
        }

        return run_stdout(&args.paths[0], now);
    }

    let Some(out_dir) = &args.out_dir else {
        eprintln!("ondine markdown: provide --out-dir or --stdout");
        return ExitCode::FAILURE;
    };

    if args.check && !out_dir.exists() {
        eprintln!("ondine markdown: --check requires an existing --out-dir");
        return ExitCode::FAILURE;
    }

    let inputs = match collect_inputs(&args.paths) {
        Ok(inputs) => inputs,
        Err(message) => {
            eprintln!("ondine markdown: {message}");
            return ExitCode::FAILURE;
        }
    };

    let mut failed = false;

    for input in inputs {
        let source = match fs::read_to_string(&input.source) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{}: {error}", input.source.display());
                failed = true;
                continue;
            }
        };

        let label = input.relative.to_string_lossy();
        let (text, diagnostics) = render_markdown(&label, &source, now);
        if !diagnostics.is_empty() {
            for diagnostic in diagnostics {
                report(&input.source, &diagnostic);
            }
            failed = true;
            continue;
        }

        let output = out_dir.join(&input.relative);
        if !write_output(&input.source, &output, &text, args.check) {
            failed = true;
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run_stdout(path: &Path, now: f64) -> ExitCode {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    if !metadata.is_file() || !is_markdown(path) {
        eprintln!(
            "ondine markdown: --stdout requires one Markdown file, not {}",
            path.display()
        );
        return ExitCode::FAILURE;
    }

    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let label = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("stdin");
    let (text, diagnostics) = render_markdown(label, &source, now);
    if !diagnostics.is_empty() {
        for diagnostic in diagnostics {
            report(path, &diagnostic);
        }
        return ExitCode::FAILURE;
    }

    if write_stdout(&text) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn render_markdown(label: &str, source: &str, now: f64) -> (String, Vec<fence::Diagnostic>) {
    fence::transform(source, |diagram| {
        let namespace = namespace(label, diagram.line, &diagram.source);

        match compile(&diagram.source, now) {
            Ok(svg) => Ok(output::wrap(&svg, &namespace)),
            Err(error) => {
                let line = diagram.line as u32 + error.line;
                let column = if error.column > 0 {
                    error.column + diagram.indent.len() as u32
                } else {
                    0
                };

                Err(fence::Diagnostic {
                    column,
                    line,
                    message: error.message,
                })
            }
        }
    })
}

fn namespace(label: &str, line: usize, source: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;

    for bytes in [
        label.as_bytes(),
        b"\0",
        &line.to_le_bytes(),
        b"\0",
        source.as_bytes(),
    ] {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    format!("ondine-{hash:016x}")
}

fn report(path: &Path, diagnostic: &fence::Diagnostic) {
    if diagnostic.column > 0 {
        eprintln!(
            "{}:{}:{}: {}",
            path.display(),
            diagnostic.line,
            diagnostic.column,
            diagnostic.message
        );
    } else if diagnostic.line > 0 {
        eprintln!(
            "{}:{}: {}",
            path.display(),
            diagnostic.line,
            diagnostic.message
        );
    } else {
        eprintln!("{}: {}", path.display(), diagnostic.message);
    }
}

fn write_output(source: &Path, output: &Path, text: &str, check: bool) -> bool {
    if fs::read_to_string(output).is_ok_and(|current| current == text) {
        return true;
    }

    if check {
        eprintln!("{} is out of date", output.display());
        return false;
    }

    if let Some(parent) = output.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("{}: {error}", parent.display());
        return false;
    }

    if let Err(error) = fs::write(output, text) {
        eprintln!("{}: {error}", output.display());
        return false;
    }

    eprintln!("{} -> {}", source.display(), output.display());
    true
}

fn collect_inputs(paths: &[PathBuf]) -> Result<Vec<Input>, String> {
    let mut inputs = Vec::new();
    let mut seen = HashSet::new();

    for path in paths {
        let metadata =
            fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;

        if metadata.is_dir() {
            collect_dir(path, path, &mut inputs, &mut seen)?;
        } else if metadata.is_file() && is_markdown(path) {
            let Some(name) = path.file_name() else {
                return Err(format!("{}: not a Markdown file", path.display()));
            };
            let relative = PathBuf::from(name);

            if !seen.insert(relative.clone()) {
                return Err(format!("{}: duplicate output path", relative.display()));
            }

            inputs.push(Input {
                relative,
                source: path.clone(),
            });
        } else {
            return Err(format!("{}: not a Markdown file", path.display()));
        }
    }

    inputs.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(inputs)
}

fn collect_dir(
    root: &Path,
    directory: &Path,
    inputs: &mut Vec<Input>,
    seen: &mut HashSet<PathBuf>,
) -> Result<(), String> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{}: {error}", directory.display()))?;

    entries.sort_by_key(|entry| entry.path());

    for entry in entries {
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("{}: {error}", path.display()))?;

        if file_type.is_dir() {
            collect_dir(root, &path, inputs, seen)?;
        } else if file_type.is_file() && is_markdown(&path) {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| format!("{}: {error}", path.display()))?
                .to_path_buf();

            if !seen.insert(relative.clone()) {
                return Err(format!("{}: duplicate output path", relative.display()));
            }

            inputs.push(Input {
                relative,
                source: path,
            });
        }
    }

    Ok(())
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| {
            value.eq_ignore_ascii_case("md") || value.eq_ignore_ascii_case("markdown")
        })
}
