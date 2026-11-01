#[derive(Debug)]
pub struct Diagram {
    pub indent: String,
    pub line: usize,
    pub source: String,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub column: u32,
    pub line: u32,
    pub message: String,
}

pub fn transform<F>(text: &str, mut replace: F) -> (String, Vec<Diagnostic>)
where
    F: FnMut(&Diagram) -> Result<Vec<String>, Diagnostic>,
{
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = if eol == "\r\n" {
        text.split("\r\n").collect()
    } else {
        text.split('\n').collect()
    };

    let mut diagnostics = Vec::new();
    let mut output = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        let line = lines[index];

        let Some((indent, fence, fence_len, info)) = open_fence(line) else {
            output.push(line.to_string());
            index += 1;
            continue;
        };

        if fence == '`' && info.contains('`') {
            output.push(line.to_string());
            index += 1;
            continue;
        }

        let close = (index + 1..lines.len()).find(|&at| is_close(lines[at], fence, fence_len));

        let Some(close) = close else {
            output.extend(lines[index..].iter().map(|line| (*line).to_string()));
            break;
        };

        if info.split_whitespace().next() != Some("mermaid") {
            output.extend(lines[index..=close].iter().map(|line| (*line).to_string()));
            index = close + 1;
            continue;
        }

        let source = lines[index + 1..close]
            .iter()
            .map(|line| {
                let indent_len = indent.len().min(leading_spaces(line));
                &line[indent_len..]
            })
            .collect::<Vec<_>>()
            .join("\n");

        let diagram = Diagram {
            indent: indent.to_string(),
            line: index + 1,
            source,
        };

        match replace(&diagram) {
            Ok(lines) => {
                for line in lines {
                    output.push(format!("{}{line}", diagram.indent));
                }
            }
            Err(diagnostic) => {
                diagnostics.push(diagnostic);
                output.extend(lines[index..=close].iter().map(|line| (*line).to_string()));
            }
        }

        index = close + 1;
    }

    (output.join(eol), diagnostics)
}

fn open_fence(line: &str) -> Option<(&str, char, usize, &str)> {
    let indent_len = leading_spaces(line);
    let indent = &line[..indent_len];
    let rest = &line[indent_len..];
    let fence = rest.chars().next()?;

    if fence != '`' && fence != '~' {
        return None;
    }

    let fence_len = rest.chars().take_while(|&value| value == fence).count();
    if fence_len < 3 {
        return None;
    }

    Some((indent, fence, fence_len, rest[fence_len..].trim()))
}

fn is_close(line: &str, fence: char, fence_len: usize) -> bool {
    let rest = &line[leading_spaces(line)..];
    let close_len = rest.chars().take_while(|&value| value == fence).count();

    close_len >= fence_len && rest[close_len..].trim().is_empty()
}

fn leading_spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}
