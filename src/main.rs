//! Native command-line renderer for Ondine Mermaid diagrams.
//!
//! The command reads Mermaid source from files or standard input. It writes SVG to a file or
//! standard output, or prints ASCII text to standard output. The compiler crate owns preprocessing,
//! parsing, layout, and SVG emission.

mod ascii;
mod markdown;

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "ondine",
    version,
    about,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    render: RenderArgs,
}

#[derive(Debug, Args)]
struct RenderArgs {
    /// Mermaid source files. With none, reads standard input.
    files: Vec<PathBuf>,
    /// Print diagrams as ASCII text instead of writing SVG files.
    #[arg(short, long)]
    ascii: bool,
    /// Directory for rendered files. Defaults to each source file's directory.
    #[arg(short, long, value_name = "DIR")]
    out_dir: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Render Mermaid fences in Markdown into a separate output tree.
    Markdown(markdown::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let now = now_millis();

    match cli.command {
        Some(Command::Markdown(args)) => markdown::run(&args, now),
        None => run_render(cli.render, now),
    }
}

fn run_render(cli: RenderArgs, now: f64) -> ExitCode {
    if cli.files.is_empty() {
        return render_stdin(cli.ascii);
    }

    if !cli.ascii
        && let Some(directory) = &cli.out_dir
        && let Err(error) = fs::create_dir_all(directory)
    {
        eprintln!("{}: {error}", directory.display());
        return ExitCode::FAILURE;
    }

    let mut failed = false;
    for file in &cli.files {
        if !render_file(file, cli.out_dir.as_deref(), now, cli.ascii) {
            failed = true;
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Renders standard input to standard output.
fn render_stdin(ascii: bool) -> ExitCode {
    let mut source = String::new();
    if let Err(error) = io::stdin().read_to_string(&mut source) {
        eprintln!("<stdin>: {error}");
        return ExitCode::FAILURE;
    }

    let Some(svg) = render(&source, "<stdin>", now_millis()) else {
        return ExitCode::FAILURE;
    };
    let output = if ascii { ascii::from_svg(&svg) } else { svg };

    if write_stdout(&output) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Renders one file and writes the SVG beside it or into `out_dir`. Returns whether it succeeded.
fn render_file(file: &Path, out_dir: Option<&Path>, now: f64, ascii: bool) -> bool {
    let source = match fs::read_to_string(file) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{}: {error}", file.display());
            return false;
        }
    };

    let name = file.display().to_string();
    let Some(svg) = render(&source, &name, now) else {
        return false;
    };

    if ascii {
        return write_stdout(&ascii::from_svg(&svg));
    }

    let output = output_path(file, out_dir);
    if let Err(error) = fs::write(&output, svg) {
        eprintln!("{}: {error}", output.display());
        return false;
    }

    eprintln!("{} -> {}", file.display(), output.display());
    true
}

/// Renders `source` and reports a compiler error against `name`.
fn render(source: &str, name: &str, now: f64) -> Option<String> {
    match compile(source, now) {
        Ok(svg) => Some(svg),
        Err(error) => {
            if error.line > 0 {
                eprintln!("{name}:{}:{}: {}", error.line, error.column, error.message);
            } else {
                eprintln!("{name}: {}", error.message);
            }
            None
        }
    }
}

pub(crate) struct CompileError {
    pub(crate) column: u32,
    pub(crate) line: u32,
    pub(crate) message: String,
}

pub(crate) fn compile(source: &str, now: f64) -> Result<String, CompileError> {
    ondine_compiler::render(source, "", now)
        .map(|rendered| rendered.svg)
        .map_err(|error| CompileError {
            column: error.column,
            line: error.line,
            message: error.message,
        })
}

/// Writes `text` to standard output and returns whether it succeeded.
pub(crate) fn write_stdout(text: &str) -> bool {
    let mut stdout = io::stdout();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => true,
        Err(error) => {
            eprintln!("<stdout>: {error}");
            false
        }
    }
}

/// Returns the SVG path, replacing only a `.mmd` or `.mermaid` suffix.
fn output_path(file: &Path, out_dir: Option<&Path>) -> PathBuf {
    let mut name = file.file_name().map_or_else(OsString::new, OsString::from);

    let extension = file.extension().and_then(|value| value.to_str());
    if extension.is_some_and(|value| {
        value.eq_ignore_ascii_case("mmd") || value.eq_ignore_ascii_case("mermaid")
    }) && let Some(stem) = file.file_stem()
    {
        name = stem.to_os_string();
    }
    name.push(".svg");

    match out_dir {
        Some(directory) => directory.join(name),
        None => file.with_file_name(name),
    }
}

/// Returns the current time in milliseconds since the epoch, as gantt charts expect.
fn now_millis() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64() * 1000.0)
}
