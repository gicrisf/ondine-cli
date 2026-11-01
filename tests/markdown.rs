use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ondine"))
        .args(args)
        .output()
        .expect("run ondine")
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, text).expect("write file");
}

#[test]
fn rewrites_fences_without_touching_source() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("content/page.md");
    let output = root.path().join("out/page.md");
    let markdown = "Before\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\nAfter\n";

    write(&source, markdown);

    let result = run(&[
        "markdown",
        source.parent().expect("parent").to_str().expect("utf8"),
        "--out-dir",
        root.path().join("out").to_str().expect("utf8"),
    ]);

    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read_to_string(&source).expect("source"), markdown);

    let transformed = fs::read_to_string(&output).expect("output");
    assert!(transformed.starts_with("Before\n\n<div class=\"mermaid-diagram\">\n<svg "));
    assert!(transformed.contains("</svg>\n</div>\n\nAfter\n"));
    assert!(!transformed.contains("```mermaid"));
}

#[test]
fn leaves_other_fences_untouched() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");
    let markdown = "```rust\nfn main() {}\n```\n";

    write(&source, markdown);

    let result = run(&["markdown", source.to_str().expect("utf8"), "--stdout"]);

    assert!(result.status.success());
    assert_eq!(String::from_utf8(result.stdout).expect("stdout"), markdown);
}

#[test]
fn check_detects_stale_output() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("content/page.md");
    let out_dir = root.path().join("out");
    let output = out_dir.join("page.md");

    write(&source, "```mermaid\nflowchart LR\n  A --> B\n```\n");

    let args = [
        "markdown",
        source.parent().expect("parent").to_str().expect("utf8"),
        "--out-dir",
        out_dir.to_str().expect("utf8"),
    ];

    assert!(run(&args).status.success());
    assert!(
        run(&[
            "markdown",
            source.parent().expect("parent").to_str().expect("utf8"),
            "--out-dir",
            out_dir.to_str().expect("utf8"),
            "--check"
        ])
        .status
        .success()
    );

    fs::write(&source, "```mermaid\nflowchart LR\n  A --> C\n```\n").expect("write source");

    let check = run(&[
        "markdown",
        source.parent().expect("parent").to_str().expect("utf8"),
        "--out-dir",
        out_dir.to_str().expect("utf8"),
        "--check",
    ]);

    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stderr).contains("is out of date"));
    assert!(fs::read_to_string(output).expect("output").contains("B"));
}

#[test]
fn reports_invalid_mermaid_with_markdown_location() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");

    write(&source, "Intro\n\n```mermaid\nflowchart LR\n  A -->\n```\n");

    let result = run(&[
        "markdown",
        source.to_str().expect("utf8"),
        "--out-dir",
        root.path().join("out").to_str().expect("utf8"),
    ]);

    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("page.md:"), "{stderr}");
    assert!(stderr.contains("Parse error"), "{stderr}");
}

#[test]
fn namespaces_generated_ids() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");
    let markdown = "```mermaid\nflowchart LR\n  accTitle: First\n  A --> B\n```\n\n```mermaid\nflowchart LR\n  accTitle: Second\n  C --> D\n```\n";

    write(&source, markdown);

    let result = run(&["markdown", source.to_str().expect("utf8"), "--stdout"]);

    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).expect("stdout");
    assert!(!stdout.contains("id=\"ondine-title\""));
    assert_eq!(stdout.matches("id=\"ondine-").count(), 2);
    assert_eq!(stdout.matches("aria-labelledby=\"ondine-").count(), 2);
}

#[test]
fn stdout_requires_one_file() {
    let root = tempfile::tempdir().expect("tempdir");

    let result = run(&["markdown", root.path().to_str().expect("utf8"), "--stdout"]);

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("requires one Markdown file"));
}

#[test]
fn renders_indented_fences() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");
    let markdown = "  ```mermaid\n  flowchart LR\n    A --> B\n  ```\n";

    write(&source, markdown);

    let result = run(&["markdown", source.to_str().expect("utf8"), "--stdout"]);

    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).expect("stdout");
    assert!(stdout.contains("  <div class=\"mermaid-diagram\">\n  <svg "));
    assert!(stdout.contains("\n  </div>\n"));
}

#[test]
fn renders_tilde_fences() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");

    write(&source, "~~~mermaid\nflowchart LR\n  A --> B\n~~~\n");

    let result = run(&["markdown", source.to_str().expect("utf8"), "--stdout"]);

    assert!(result.status.success());
    assert!(
        String::from_utf8(result.stdout)
            .expect("stdout")
            .contains("<svg ")
    );
}

#[test]
fn leaves_unclosed_fences_untouched() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("page.md");
    let markdown = "```mermaid\nflowchart LR\n  A --> B\n";

    write(&source, markdown);

    let result = run(&["markdown", source.to_str().expect("utf8"), "--stdout"]);

    assert!(result.status.success());
    assert_eq!(String::from_utf8(result.stdout).expect("stdout"), markdown);
}
