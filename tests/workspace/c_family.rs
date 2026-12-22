// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

const LANGUAGES: [&str; 3] = [":c", ":cpp", ":rust"];

fn names(text: &str, kind: &str) -> Vec<String> {
    let open = format!("({kind} ");
    text.lines()
        .filter_map(|l| l.strip_prefix(&open))
        .map(|rest| {
            rest.split([' ', ')'])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

fn list<'a>(row: &'a str, key: &str) -> Option<Vec<&'a str>> {
    let open = format!("{key} [");
    let at = row.find(&open)? + open.len();
    let end = at + row[at..].find(']')?;
    Some(row[at..end].split_whitespace().collect())
}

fn word<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    let open = format!("{key} ");
    let at = row.find(&open)? + open.len();
    let end = at + row[at..].find([',', '}'])?;
    Some(row[at..end].trim())
}

fn rows(table: &str) -> Vec<(&str, &str)> {
    table
        .lines()
        .filter_map(|l| Some((l.strip_prefix("(construct ")?.split(' ').next()?, l)))
        .collect()
}

pub fn problems(forms: &str, operations: &str, table: &str) -> Vec<String> {
    let mut want = names(forms, "expression");
    want.extend(names(operations, "operation"));
    let have = names(table, "construct");
    let mut out = Vec::new();
    for name in &want {
        if !have.contains(name) {
            out.push(format!("c-family.lisp: no row for `{name}`"));
        }
    }
    for name in &have {
        if !want.contains(name) {
            out.push(format!(
                "c-family.lisp: `{name}` is neither an expression nor an operation"
            ));
        }
    }
    if out.is_empty() && want != have {
        out.push("c-family.lisp: rows not in the order of forms.lisp, then operations.lisp".into());
    }
    for row in table.lines().filter(|l| l.starts_with("(construct ")) {
        let languages = list(row, ":languages");
        let writers = list(row, ":written-by");
        let (Some(languages), Some(writers)) = (languages, writers) else {
            out.push(format!(
                "c-family.lisp: `:languages` or `:written-by` missing: {row}"
            ));
            continue;
        };
        if languages
            .iter()
            .chain(writers.iter())
            .any(|w| !LANGUAGES.contains(w))
        {
            out.push(format!(
                "c-family.lisp: a language other than :c, :cpp, :rust: {row}"
            ));
        }
        if let Some(trips) = list(row, ":round-trips")
            && trips
                .iter()
                .any(|t| (*t != ":c" && *t != ":rust") || !writers.contains(t))
        {
            out.push(format!(
                "c-family.lisp: `:round-trips` names other than writers of :c, :rust: {row}"
            ));
        }
        let form = match languages.len() {
            0 => ":form :cap",
            1 => ":form :extension",
            _ => ":form :shared",
        };
        if !row.contains(form) {
            out.push(format!("c-family.lisp: wants `{form}`: {row}"));
        }
        let lowers = word(row, ":lowers-to");
        if let Some(to) = lowers {
            let shared = rows(table)
                .iter()
                .any(|(h, r)| *h == to && r.contains(":form :shared"));
            if languages.len() != 1 || !shared {
                out.push(format!(
                    "c-family.lisp: `:lowers-to` on a row that is not an extension, or naming no shared row: {row}"
                ));
            }
        }
        if let Some(lowered) = list(row, ":lowered")
            && (lowers.is_none()
                || lowered
                    .iter()
                    .any(|w| (*w != ":c" && *w != ":rust") || languages.contains(w)))
        {
            out.push(format!(
                "c-family.lisp: `:lowered` without `:lowers-to`, or naming other than :c, :rust, or the row's own: {row}"
            ));
        }
    }
    out
}

pub fn check(root: &Path) -> Vec<String> {
    let read = |p: &str| fs::read_to_string(root.join(p)).unwrap_or_default();
    problems(
        &read("tables/language/forms.lisp"),
        &read("tables/capability/operations.lisp"),
        &read("tables/lisp/c-family.lisp"),
    )
}
