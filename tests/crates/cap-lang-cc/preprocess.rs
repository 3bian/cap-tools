// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, expand, lisp, scratch};

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn golden(source: &str, expected: &str) {
    let got = expand(&[], source);
    assert_eq!(squeeze(&got), squeeze(expected), "{source}\ngave\n{got}");
}

#[test]
fn c11_example_3() {
    golden(
        "#define x 3
#define f(a) f(x * (a))
#undef x
#define x 2
#define g f
#define z z[0]
#define h g(~
#define m(a) a(w)
#define w 0,1
#define t(a) a
#define p() int
#define q(x) x
#define r(x,y) x ## y
#define str(x) # x
f(y+1) + f(f(z)) % t(t(g)(0) + t)(1);
g(x+(3,4)-w) | h 5) & m
(f)^m(m);
p() i[q()] = { q(1), r(2,3), r(4,), r(,5), r(,) };
char c[2][6] = { str(hello), str() };
",
        "f(2 * (y+1)) + f(2 * (f(2 * (z[0])))) % f(2 * (0)) + t(1);
f(2 * (2+(3,4)-0,1)) | f(2 * (~ 5)) & f(2 * (0,1))^m(0,1);
int i[] = { 1, 23, 4, 5, };
char c[2][6] = { \"hello\", \"\" };",
    );
}

#[test]
fn c11_example_4() {
    let got = expand(
        &[],
        "#define str(s) # s
#define xstr(s) str(s)
#define debug(s, t) printf(\"x\" # s \"= %d, x\" # t \"= %s\", \\
 x ## s, x ## t)
#define INCFILE(n) vers ## n
#define glue(a, b) a ## b
#define xglue(a, b) glue(a, b)
#define HIGHLOW \"hello\"
#define LOW LOW \", world\"
debug(1, 2);
fputs(str(strncmp(\"abc\\0d\", \"abc\", '\\4') // this goes away
 == 0) str(: @\\n), s);
glue(HIGH, LOW);
xglue(HIGH, LOW)
",
    );
    let got = got.replace('\n', " ");
    for expected in [
        "printf(\"x\" \"1\" \"= %d, x\" \"2\" \"= %s\", x1, x2);",
        "fputs(\"strncmp(\\\"abc\\\\0d\\\", \\\"abc\\\", '\\\\4') == 0\" \": @\\n\", s);",
        "\"hello\";",
        "\"hello\" \", world\"",
    ] {
        assert!(got.contains(expected), "{expected}\nnot in\n{got}");
    }
}

#[test]
fn c11_example_5_placemarkers() {
    golden(
        "#define t(x,y,z) x ## y ## z
int j[] = { t(1,2,3), t(,4,5), t(6,,7), t(8,9,),
 t(10,,), t(,11,), t(,,12), t(,,) };
",
        "int j[] = { 123, 45, 67, 89, 10, 11, 12, };",
    );
}

#[test]
fn c11_example_7_variadic() {
    let got = expand(
        &[],
        "#define debug(...) fprintf(stderr, __VA_ARGS__)
#define showlist(...) puts(#__VA_ARGS__)
#define report(test, ...) ((test)?puts(#test): printf(__VA_ARGS__))
debug(\"Flag\");
debug(\"X = %d\\n\", x);
showlist(The first, second, and third items.);
report(x>y, \"x is %d but y is %d\", x, y);
",
    );
    assert_eq!(
        squeeze(&got),
        squeeze(
            "fprintf(stderr, \"Flag\");
fprintf(stderr, \"X = %d\\n\", x);
puts(\"The first, second, and third items.\");
((x>y)?puts(\"x>y\"): printf(\"x is %d but y is %d\", x, y));"
        )
    );
    assert!(
        got.contains("puts(\"The first, second, and third items.\")"),
        "{got}"
    );
}

#[test]
fn gnu_comma_paste_drops_the_comma_without_arguments() {
    golden(
        "#define e(fmt, ...) f(fmt, ## __VA_ARGS__)
e(\"a\") e(\"b\", 1, 2) e(\"c\",)
",
        "f(\"a\") f(\"b\", 1, 2) f(\"c\",)",
    );
}

#[test]
fn builtin_macros() {
    let got = expand(
        &[],
        "__LINE__ __COUNTER__ __COUNTER__ __FILE__ __INCLUDE_LEVEL__\n#line 100 \"x.c\"\n__LINE__ __FILE__\n",
    );
    assert_eq!(squeeze(&got), squeeze("1 0 1 \"<stdin>\" 0\n100 \"x.c\""));
    assert_eq!(
        expand(&[], "__DATE__ __TIME__\n").trim(),
        "\"Jan  1 1970\" \"00:00:00\""
    );
}

#[test]
fn conditionals() {
    golden(
        "#define A 2
#if A * 3 == 6 && !defined B && (1 ? 1 : 1 / 0)
yes1
#elif 1
no
#else
no
#endif
#ifdef B
no
#elif A > 1
yes2
#endif
#if 0
#if 1
no
#else
no
#endif
#elif -1 < 0u
no
#else
yes3
#endif
#ifndef A
no
#endif
",
        "yes1 yes2 yes3",
    );
}

#[test]
fn has_attribute_and_has_builtin() {
    golden(
        "#if __has_attribute(aligned) && __has_attribute(__aligned__)
aligned
#endif
#if !__has_attribute(no_such_attr) && !__has_attribute(cold)
none
#endif
#if __has_c_attribute(gnu::noreturn) && __has_builtin(__builtin_expect) && !__has_builtin(__builtin_nothing)
more
#endif
",
        "aligned none more",
    );
}

#[test]
fn defines_and_undefines_from_the_command_line() {
    assert_eq!(
        expand(&["-D", "A", "-D", "B=x+1", "-U", "linux"], "A B linux\n").trim(),
        "1 x+1 linux"
    );
    assert_eq!(
        expand(&["--gcc-version", "14.2.0"], "__GNUC__ __GNUC_MINOR__\n").trim(),
        "14 2"
    );
    assert_eq!(expand(&[], "__GNUC__\n").trim(), "__GNUC__");
}

#[test]
fn target_predefines() {
    let got = expand(
        &[],
        "__riscv __riscv_xlen __SIZEOF_POINTER__ __LP64__ __riscv_mul __riscv_float_abi_soft __CHAR_UNSIGNED__\n",
    );
    assert_eq!(got.trim(), "1 64 8 1 1 1 1");
    let got = expand(
        &["--target", "rv32imafd", "--abi", "ilp32d"],
        "__riscv_xlen __SIZEOF_LONG__ __ILP32__ __riscv_flen __riscv_float_abi_double\n",
    );
    assert_eq!(got.trim(), "32 4 1 64 1");
    let got = expand(&[], "__riscv_a __riscv_zaamo __riscv_zalrsc\n");
    assert_eq!(got.trim(), "2001000 1000000 1000000");
    let got = expand(&["--target", "rv64imc"], "__riscv_zaamo __riscv_zalrsc\n");
    assert_eq!(got.trim(), "__riscv_zaamo __riscv_zalrsc");
    let got = expand(
        &["--environment", "freestanding"],
        "__STDC_HOSTED__ __linux__\n",
    );
    assert_eq!(got.trim(), "0 __linux__");
}

#[test]
fn the_include_path() {
    let dir = scratch("include");
    std::fs::create_dir_all(dir.join("one")).unwrap();
    std::fs::create_dir_all(dir.join("two")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("one/a.h"), "one_a\n#include_next <a.h>\n").unwrap();
    std::fs::write(dir.join("two/a.h"), "two_a\n").unwrap();
    std::fs::write(dir.join("two/b.h"), "#pragma once\ntwo_b\n").unwrap();
    std::fs::write(dir.join("src/local.h"), "local __INCLUDE_LEVEL__\n").unwrap();
    std::fs::write(dir.join("src/b.h"), "src_b\n").unwrap();
    std::fs::write(
        dir.join("src/main.c"),
        "#include \"local.h\"\n#include <a.h>\n#include <b.h>\n#include <b.h>\n#define H \"b.h\"\n#include H\n\
         #if __has_include(<a.h>) && !__has_include(<nothing.h>)\nfound\n#endif\n",
    )
    .unwrap();
    let one = dir.join("one");
    let two = dir.join("two");
    let main = dir.join("src/main.c");
    let r = cc(
        &[
            "-E",
            "-I",
            one.to_str().unwrap(),
            "-I",
            two.to_str().unwrap(),
            main.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        squeeze(&r.stdout),
        squeeze("local 1 one_a two_a two_b src_b found")
    );
    let r = cc(&["-E", main.to_str().unwrap()], "");
    assert_eq!(r.codes(), ["X007"], "{}", r.stderr);
    assert!(r.stderr.contains("a.h: no such file"), "{}", r.stderr);
}

#[test]
fn macro_origins_are_facts() {
    let dir = scratch("origins");
    std::fs::write(dir.join("h.h"), "#define HDR 7\n").unwrap();
    let main = dir.join("m.c");
    std::fs::write(
        &main,
        "#define SQ(x) ((x) * (x))\n#include \"h.h\"\nint a = SQ(HDR);\n",
    )
    .unwrap();
    let facts = dir.join("m.facts");
    let r = cc(
        &["--facts", facts.to_str().unwrap(), main.to_str().unwrap()],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = std::fs::read_to_string(&facts).unwrap();
    let mut files = std::collections::HashMap::new();
    let mut origins = std::collections::HashMap::new();
    for line in text.lines() {
        if let Some(row) = line.strip_prefix("(facts file [") {
            let mut f = row.trim_end_matches("])").splitn(3, ' ');
            let id: u64 = f.next().unwrap().parse().unwrap();
            let path = f.next().unwrap().trim_matches('"').to_string();
            files.insert(id, path);
        }
        if let Some(row) = line.strip_prefix("(facts origin [") {
            let f: Vec<&str> = row.trim_end_matches("])").split(' ').collect();
            let id: u64 = f[1].parse().unwrap();
            let file: u64 = f[4].parse().unwrap();
            let start: usize = f[5].parse().unwrap();
            let end: usize = f[6].parse().unwrap();
            origins.insert(
                id,
                (
                    f[2].to_string(),
                    f[3].parse::<u64>().unwrap(),
                    file,
                    start,
                    end,
                    f[7].trim_matches('"').to_string(),
                ),
            );
        }
    }
    let place = |file: u64, start: usize, end: usize| -> (String, usize, String) {
        let path = &files[&file];
        let source = std::fs::read_to_string(path).unwrap();
        let line = source[..start].matches('\n').count() + 1;
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        (name, line, source[start..end].to_string())
    };
    let mut macros: Vec<_> = origins.values().filter(|o| o.0 == "c-macro").collect();
    macros.sort_by_key(|o| o.5.clone());
    assert_eq!(macros.len(), 2, "{text}");
    let mut seen = Vec::new();
    for (_, parent, file, start, end, name) in macros {
        let defined = place(*file, *start, *end);
        let used = &origins[parent];
        assert_eq!(used.0, "file-span");
        let site = place(used.2, used.3, used.4);
        seen.push((name.clone(), defined, site));
    }
    assert_eq!(
        seen,
        [
            (
                "HDR".to_string(),
                ("h.h".to_string(), 1, "HDR".to_string()),
                ("m.c".to_string(), 3, "HDR".to_string())
            ),
            (
                "SQ".to_string(),
                ("m.c".to_string(), 1, "SQ".to_string()),
                ("m.c".to_string(), 3, "SQ".to_string())
            ),
        ]
    );
    let includes: Vec<_> = origins.values().filter(|o| o.0 == "include").collect();
    assert_eq!(includes.len(), 1, "{text}");
    let (_, parent, file, _, _, _) = includes[0];
    assert!(files[file].ends_with("h.h"));
    let site = &origins[parent];
    assert_eq!(place(site.2, site.3, site.4).1, 2);
}

#[test]
fn an_error_inside_a_macro_names_it() {
    let r = cc(&[], "#define BAD(x) (x +)\nint a = BAD(1);\n");
    assert_eq!(r.codes(), ["X006"], "{}", r.stderr);
    assert!(
        r.stderr
            .contains("in the expansion of macro `BAD`, defined on line 1, used on line 2"),
        "{}",
        r.stderr
    );
}

#[test]
fn preprocessor_errors_are_x007() {
    let cases = [
        "/* never closed\n",
        "#error stop here\n",
        "#frobnicate\n",
        "#if 1\nx\n",
        "#endif\n",
        "#else\n",
        "#if 1\n#else\n#else\n#endif\n",
        "#define F(a) a\nF(1\n",
        "#define F(a, b) a\nF(1)\n",
        "#define P(a, b) a ## b\nP(+, /)\n",
        "#define\n",
        "#define 3 x\n",
        "#define F(a) # b\n",
        "#define F(a) ## a\n",
        "#include <nothing.h>\n",
        "#include nothing\n",
        "#if 1 +\n#endif\n",
        "#if 1 / 0\n#endif\n",
        "#if 1.0\n#endif\n",
        "#if (1\n#endif\n",
        "#line x\n",
        "'unterminated\n",
        "#if defined\n#endif\n",
    ];
    for source in cases {
        let r = cc(&["-E"], source);
        assert_eq!(
            (r.status, r.codes()),
            (1, vec!["X007".to_string()]),
            "{source}\n{}",
            r.stderr
        );
    }
}

#[test]
fn skipped_groups_are_not_lexed_as_c() {
    golden("#if 0\ndon't\n#endif\nok\n", "ok");
}

#[test]
fn pragma_operator() {
    let dir = scratch("pragma");
    std::fs::write(dir.join("once.h"), "_Pragma(\"once\") inside\n").unwrap();
    let main = dir.join("m.c");
    std::fs::write(&main, "#include \"once.h\"\n#include \"once.h\"\nend\n").unwrap();
    let r = cc(&["-E", main.to_str().unwrap()], "");
    assert_eq!(squeeze(&r.stdout), "insideend", "{}", r.stderr);
}

#[test]
fn expanded_code_parses() {
    assert_eq!(
        lisp(
            &[],
            "#define MAX(a, b) ((a) > (b) ? (a) : (b))\nint m = MAX(1, 2);\n"
        ),
        "(def m int (if (gt (the int 1) (the int 2)) (the int 1) (the int 2)))"
    );
}

#[test]
fn warning_and_ident_are_passed_over() {
    golden(
        "#warning careful\n#ident \"v1\"\n#sccs \"v2\"\n#\nok\n",
        "ok",
    );
}

#[test]
fn has_attribute_knows_the_cheriot_attributes() {
    let out = expand(
        &[],
        "#if __has_attribute(cheriot_compartment) && __has_attribute(cheri_libcall) && __has_attribute(cheriot_minimum_stack)\nyes\n#else\nno\n#endif\n\
         #if __has_attribute(cheriot_no_such_thing)\nbad\n#endif\n",
    );
    assert!(
        out.contains("yes") && !out.contains("no\n") && !out.contains("bad"),
        "{out}"
    );
}

#[test]
fn parameter_initial_macro_preserves_leading_newline() {
    let source = "\
#define ID(x) x
#define EMPTY(x)
#define WRAP(op) ID(op a); ID(op b)
#define AFTER_EMPTY(a, b) a b
#define OP ly
.text
WRAP(OP)
#if 0
ignored
#endif
AFTER_EMPTY(EMPTY(1), ID(ret))
";
    let r = cc(&["-E"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lines: Vec<&str> = r
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines, [".text", "ly a; ly b", "ret"], "{}", r.stdout);
}

#[test]
fn assembler_paste_allows_juxtaposed_non_c_tokens() {
    let source = "\
#define INIT_CALLS_LEVEL(level) *(.initcall##level##.init) *(.initcall##level##s.init)
INIT_CALLS_LEVEL(0)
";
    let r = cc(&["-E", "--assembler"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout.trim(),
        "*(.initcall0.init) *(.initcall0s.init)",
        "{}",
        r.stdout
    );
}

#[test]
fn has_builtin_knows_the_cheri_builtins() {
    let out = expand(
        &[],
        "#if __has_builtin(__builtin_cheri_tag_get) && __has_builtin(__builtin_cheri_bounds_set)\nyes\n#endif\n#if __has_builtin(__builtin_cheri_no_such)\nbad\n#endif\n",
    );
    assert!(out.contains("yes") && !out.contains("bad"), "{out}");
}

#[test]
fn compartment_names_the_unit() {
    let out = expand(&["--compartment", "pool"], "__CHERI_COMPARTMENT__\n");
    assert!(out.contains("pool"), "{out}");
}
