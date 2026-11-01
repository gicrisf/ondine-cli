pub fn wrap(svg: &str, namespace: &str) -> Vec<String> {
    let svg = namespace_ids(svg, namespace);
    let mut lines = vec!["<div class=\"mermaid-diagram\">".to_string()];
    lines.extend(svg.lines().map(ToOwned::to_owned));
    lines.push("</div>".to_string());
    lines
}

fn namespace_ids(svg: &str, namespace: &str) -> String {
    let title = format!("{namespace}-title");
    let desc = format!("{namespace}-desc");

    svg.replace("id=\"ondine-title\"", &format!("id=\"{title}\""))
        .replace(
            "aria-labelledby=\"ondine-title\"",
            &format!("aria-labelledby=\"{title}\""),
        )
        .replace("id=\"ondine-desc\"", &format!("id=\"{desc}\""))
        .replace(
            "aria-describedby=\"ondine-desc\"",
            &format!("aria-describedby=\"{desc}\""),
        )
}
