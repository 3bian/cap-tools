// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn names(text: &str, head: &str) -> Vec<String> {
    let needle = format!("({head} ");
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(&needle) {
            let word: String = rest
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != ')')
                .collect();
            out.push(word);
        }
    }
    out
}

pub fn codes(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let register = match fs::read_to_string(root.join("tables/codes.lisp")) {
        Ok(t) => t,
        Err(_) => return vec!["tables/codes.lisp is missing".to_string()],
    };
    let listed = names(&register, "code");
    let listed_set: BTreeSet<String> = listed.iter().cloned().collect();
    if listed_set.len() != listed.len() {
        problems.push("tables/codes.lisp lists a code twice".to_string());
    }
    let mut explained = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(root.join("tables/explain")) {
        for entry in entries {
            let path = entry.unwrap().path();
            let letter = path.file_stem().unwrap().to_string_lossy().to_string();
            for name in names(&fs::read_to_string(&path).unwrap(), "explain") {
                if !name.starts_with(&letter) {
                    problems.push(format!("{name} is explained in {letter}.lisp"));
                }
                if !explained.insert(name.clone()) {
                    problems.push(format!("{name} is explained twice"));
                }
            }
        }
    }
    for name in listed_set.difference(&explained) {
        problems.push(format!("{name} is listed but has no explain text"));
    }
    for name in explained.difference(&listed_set) {
        problems.push(format!("{name} has explain text but is not listed"));
    }
    problems
}
