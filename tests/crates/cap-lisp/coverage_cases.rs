// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

#[test]
fn every_expression_checks_and_lowers() {
    let table = std::fs::read_to_string(root().join("tables/language/forms.lisp")).unwrap();
    let path = root().join("tests/crates/cap-lisp/data/coverage/expressions.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    let lines = table.lines().filter(|l| !l.ends_with(" generic)"));
    for line in lines.filter_map(|l| l.strip_prefix("(expression ")) {
        let name = line.split(' ').next().unwrap();
        let function = source
            .lines()
            .find(|l| l.starts_with(&format!("(defn x-{name} ")));
        let function = function.unwrap_or_else(|| panic!("no function x-{name}"));
        let rest = &function[name.len() + 10..];
        assert!(
            rest.contains(&format!("({name} ")) || rest.contains(&format!("({name})")),
            "{function}"
        );
    }
    let r = crate::lower::lower_with(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let golden = path.with_file_name("expressions.rv64imac.lowered");
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
}

#[test]
fn trap_n_is_t09() {
    let source = "(ns m)\n(defn stop [] never (trap 3))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lines: Vec<&str> = r.stdout.lines().collect();
    let at = lines.iter().position(|l| *l == "(li t1 3)").unwrap();
    assert_eq!(lines[at + 1], "(jal zero .Lstop.T09)");
    let block = lines
        .iter()
        .position(|l| *l == "(label .Lstop.T09)")
        .unwrap();
    assert_eq!(
        lines[block + 1..block + 3],
        ["(addi t0 zero 9)", "(ebreak)"]
    );
}

const CALLS: [(&str, &str); 40] = [
    ("cap-address", "[c (cap u8)] ptraddr (cap-address c)"),
    (
        "cap-with-address",
        "[c (cap u8), a ptraddr] (cap u8) (cap-with-address c a)",
    ),
    ("cap-add", "[c (cap u8), n usize] (cap u8) (cap-add c n)"),
    ("cap-base", "[c (cap u8)] ptraddr (cap-base c)"),
    ("cap-length", "[c (cap u8)] usize (cap-length c)"),
    ("cap-top", "[c (cap u8)] ptraddr (cap-top c)"),
    ("cap-valid?", "[c (cap u8)] bool (cap-valid? c)"),
    ("cap-perms", "[c (cap u8)] usize (cap-perms c)"),
    (
        "cap-restrict",
        "[c (cap u8)] (cap u8) (cap-restrict c (load))",
    ),
    (
        "cap-narrow",
        "[c (cap u8), n usize] (cap u8) (cap-narrow c n)",
    ),
    (
        "cap-narrow-round",
        "[c (cap u8), n usize] (cap u8) (cap-narrow-round c n)",
    ),
    (
        "representable-mask",
        "[n usize] usize (representable-mask n)",
    ),
    (
        "representable-length",
        "[n usize] usize (representable-length n)",
    ),
    (
        "cap-equal-exact",
        "[c (cap u8), d (cap u8)] bool (cap-equal-exact c d)",
    ),
    (
        "cap-subset?",
        "[c (cap u8), d (cap u8)] bool (cap-subset? c d)",
    ),
    ("cap-type", "[c (cap u8)] usize (cap-type c)"),
    (
        "cap-seal-entry",
        "[c (cap u8)] (sealed u8) (cap-seal-entry c)",
    ),
    (
        "cap-seal",
        "[c (cap u8), k (cap u8)] (sealed u8) (cap-seal c k)",
    ),
    (
        "cap-unseal",
        "[s (sealed u8), k (cap u8)] (cap u8) (cap-unseal s k)",
    ),
    (
        "cap-build",
        "[c (cap u8), d (cap u8)] (cap u8) (cap-build c d)",
    ),
    ("cap-load", "[p (cap (cap u8))] (cap u8) (cap-load p)"),
    (
        "cap-store",
        "[p (cap (cap u8)), c (cap u8)] unit (cap-store p c)",
    ),
    ("cap-move", "[c (cap u8)] (cap u8) (cap-move c)"),
    ("cap-clear-tag", "[c (cap u8)] (cap u8) (cap-clear-tag c)"),
    (
        "cap-and-perms",
        "[c (cap u8), n usize] (cap u8) (cap-and-perms c n)",
    ),
    ("cap-pcc", "[] (ptr u8) (cap-pcc)"),
    ("cap-csp", "[] (ptr u8) (cap-csp)"),
    (
        "cap-derive",
        "[r (cap u8)] (cap u8) (unsafe {:safety \"boot\"} (cap-derive r 0x1000 64 :privileged))",
    ),
    (
        "container-of",
        "[p (ptr (ptr item))] (ptr item) (container-of p item link)",
    ),
    ("cap-low-bits", "[r (cap u64)] usize (cap-low-bits r)"),
    ("cap-sentry-kind", "[c (cap u8)] usize (cap-sentry-kind c)"),
    ("cap-global?", "[c (cap u8)] bool (cap-global? c)"),
    ("cap-store-local?", "[c (cap u8)] bool (cap-store-local? c)"),
    ("cap-revoked?", "[c (cap u8)] bool (cap-revoked? c)"),
    ("cap-mode", "[c (cap u8)] usize (cap-mode c)"),
    (
        "cap-set-mode",
        "[c (cap u8), m usize] (cap u8) (cap-set-mode c m)",
    ),
    (
        "cap-seal-cond",
        "[c (cap u8), k (cap u8)] (sealed u8) (cap-seal-cond c k)",
    ),
    ("cap-ddc", "[] (ptr u8) (cap-ddc)"),
    ("cap-high-bits", "[c (cap u8)] usize (cap-high-bits c)"),
    (
        "cap-set-high-bits",
        "[c (cap u8), h usize] (cap u8) (cap-set-high-bits c h)",
    ),
];

const FLAVOURS: [(&str, &str, &str, &[&str]); 5] = [
    ("y", "rvy", "", &["rv64imacy"]),
    ("cheriot", "cheriot", "", &["rv32emc_xcheriot"]),
    ("soft-y", "soft", "rvy", &["rv64imac-softcaps"]),
    ("soft-cheriot", "soft", "cheriot", &["rv32imac-softcaps"]),
    ("none", "none", "", &["rv64imac"]),
];

fn entry<'a>(row: &'a str, key: &str) -> Vec<&'a str> {
    let open = format!(":{key} ");
    let at = row.find(&open).unwrap() + open.len();
    let end = at + row[at..].find([',', '}']).unwrap();
    row[at..end]
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split_whitespace()
        .collect()
}

#[test]
fn every_operation_on_every_flavour() {
    let table = std::fs::read_to_string(root().join("tables/capability/operations.lisp")).unwrap();
    let mut rows: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in table.lines() {
        if line.starts_with("(operation ") {
            if !current.is_empty() {
                rows.push(current);
            }
            current = line.to_string();
        } else if !current.is_empty() && (line.starts_with(' ') || line.starts_with('\t')) {
            current.push(' ');
            current.push_str(line.trim());
        } else if !current.is_empty() {
            rows.push(current);
            current = String::new();
        }
    }
    if !current.is_empty() {
        rows.push(current);
    }
    assert_eq!(rows.len(), CALLS.len());
    let mut failures = Vec::new();
    for row in &rows {
        let name = row.split(' ').nth(1).unwrap();
        let call = CALLS.iter().find(|c| c.0 == name).unwrap().1;
        let source = format!(
            "(ns m)\n(record item [v u32, link (ptr item) {{:no-subobject-bounds true}}, w u32])\n(defn f {call})\n"
        );
        for (flavour, key, follows, target) in FLAVOURS {
            let mut has = entry(row, key);
            if !follows.is_empty() && entry(row, follows).is_empty() {
                has.clear();
            }
            let mut args = vec!["check", "--target"];
            args.extend_from_slice(target);
            let checked = cap_lisp(&args, &source);
            let r = if checked.status == 0 {
                args[0] = "lower";
                cap_lisp(&args, &checked.stdout)
            } else {
                checked
            };
            let ok = if has.is_empty() {
                r.codes() == ["F004"]
            } else if r.status != 0 {
                false
            } else if follows.is_empty() && key != "none" {
                ["integer", "computed"].contains(&has[0])
                    || r.stdout.contains(&format!("\n({} ", has[0]))
            } else {
                true
            };
            if !ok {
                failures.push(format!("{name} on {flavour} ({has:?}): {}", r.stderr));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
