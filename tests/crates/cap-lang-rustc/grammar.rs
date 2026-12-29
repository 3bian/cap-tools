// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

const GRAMMAR_FILES: [&str; 5] = [
    "parser/items.rs",
    "parser/types.rs",
    "parser/statements.rs",
    "parser/expressions.rs",
    "parser/patterns.rs",
];

fn source() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn productions(ebnf: &str) -> Vec<(String, String)> {
    let mut plain = String::new();
    let b = ebnf.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'(' && i + 1 < b.len() && b[i + 1] == b'*' {
            let end = ebnf[i..].find("*)").unwrap();
            i += end + 2;
            continue;
        }
        plain.push(b[i] as char);
        i += 1;
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for c in plain.chars() {
        current.push(c);
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ';' => {
                let text = normal(&current);
                let name = text.split('=').next().unwrap().trim().to_string();
                out.push((name, text));
                current.clear();
            }
            None => {}
        }
    }
    out
}

pub fn functions(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("pub fn ").or_else(|| t.strip_prefix("fn ")) else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let mut start = n;
        while start > 0 && lines[start - 1].trim_start().starts_with("///") {
            start -= 1;
        }
        let mut doc = String::new();
        for l in &lines[start..n] {
            let l = l.trim_start().trim_start_matches("///").trim();
            if l.is_empty() {
                break;
            }
            doc.push(' ');
            doc.push_str(l);
        }
        let doc = normal(doc.trim().trim_start_matches('`').trim_end_matches('`'));
        out.push((name, doc));
    }
    out
}

pub fn mismatches(ebnf: &str, sources: &[String]) -> Vec<String> {
    let rules = productions(ebnf);
    let mut found = Vec::new();
    for s in sources {
        found.extend(functions(s));
    }
    let mut problems = Vec::new();
    for (name, text) in &rules {
        let rust = name.replace('-', "_");
        match found.iter().filter(|f| f.0 == rust).count() {
            0 => problems.push(format!("production `{name}` has no function `{rust}`")),
            1 => {}
            _ => problems.push(format!("production `{name}` has more than one function")),
        }
        if let Some(f) = found.iter().find(|f| f.0 == rust)
            && &f.1 != text
        {
            problems.push(format!(
                "function `{rust}` documents\n  {}\nbut the grammar says\n  {text}",
                f.1
            ));
        }
    }
    for (name, _) in &found {
        if !rules.iter().any(|r| &r.0.replace('-', "_") == name) {
            problems.push(format!("function `{name}` is not a production"));
        }
    }
    problems
}

fn sources() -> Vec<String> {
    GRAMMAR_FILES
        .iter()
        .map(|f| std::fs::read_to_string(source().join(f)).unwrap())
        .collect()
}

#[test]
fn every_production_is_one_function() {
    let ebnf = std::fs::read_to_string(source().join("grammar.ebnf")).unwrap();
    let rules = productions(&ebnf);
    assert!(rules.len() > 90, "only {} productions read", rules.len());
    let problems = mismatches(&ebnf, &sources());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_check_finds_planted_mismatches() {
    let ebnf = std::fs::read_to_string(source().join("grammar.ebnf")).unwrap();
    let extra = format!("{ebnf}\nextra-rule = \"x\" ;\n");
    assert!(
        mismatches(&extra, &sources())
            .iter()
            .any(|p| p.contains("`extra_rule`"))
    );
    let mut planted = sources();
    planted[0].push_str("\n    /// `helper = \"x\" ;`\n    pub fn helper() {}\n");
    planted[1] = planted[1].replace("`pointer_type = \"*\"", "`pointer_type = \"&\"");
    let problems = mismatches(&ebnf, &planted);
    assert!(problems.iter().any(|p| p.contains("`helper` is not")));
    assert!(
        problems
            .iter()
            .any(|p| p.contains("`pointer_type` documents"))
    );
}
