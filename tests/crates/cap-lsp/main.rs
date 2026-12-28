// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::process::{Command, Stdio};

fn frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
}

fn run_lsp_session(input: &[u8]) -> (i32, String, String) {
    let bin = env!("CARGO_BIN_EXE_cap-lsp");
    let mut child = Command::new(bin)
        .args(["--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input);
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn help_and_cargo_coloring_work_without_ansi_on_never() {
    let bin = env!("CARGO_BIN_EXE_cap-lsp");
    let help_never = Command::new(bin)
        .args(["--color", "never", "--help"])
        .output()
        .unwrap();
    assert!(help_never.status.success());
    let text = String::from_utf8_lossy(&help_never.stdout);
    assert!(text.contains("cap-lsp"));
    assert!(!text.contains("\x1b["), "no ANSI escapes under --color never");

    let help_always = Command::new(bin)
        .args(["--color", "always", "--help"])
        .output()
        .unwrap();
    assert!(help_always.status.success());
    let colored = String::from_utf8_lossy(&help_always.stdout);
    assert!(
        colored.contains("\x1b["),
        "expected Cargo ANSI escapes under --color always:\n{colored}"
    );
}

#[test]
fn full_lsp_session_initialize_diagnostics_hover_definition_shutdown_exit() {
    let doc_text = "(ns demo)\\n(defn add_one {:total true, :pre [(>= x 0)], :post [(> result x)]} [x u32] u32 (add.trap x (the u32 1)))\\n(defn caller {:verdict :unproven} [n u32] u32 (add_one n))\\n";
    let mut session = String::new();
    session.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":null,"capabilities":{}}}"#,
    ));
    session.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
    ));
    session.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file:///demo.lisp","languageId":"lisp","version":1,"text":"{doc_text}"}}}}}}"#
    )));
    // Hover over `add_one` call on line 2, col 47!
    session.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///demo.lisp"},"position":{"line":2,"character":47}}}"#,
    ));
    // Go-to-definition for `add_one` call on line 2, col 47 -> should jump to line 1!
    session.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///demo.lisp"},"position":{"line":2,"character":47}}}"#,
    ));
    session.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":4,"method":"shutdown","params":null}"#,
    ));
    session.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

    let (code, stdout, stderr) = run_lsp_session(session.as_bytes());
    assert_eq!(code, 0, "LSP session exited {code}\nstdout={stdout}\nstderr={stderr}");
    // Strictly ZERO ANSI escapes on JSON-RPC stdout (`LSP-002`)!
    assert!(!stdout.contains("\x1b["), "ANSI leaked onto JSON-RPC stdout:\n{stdout}");
    // 1. Initialize response
    assert!(stdout.contains("\"hoverProvider\":true"), "{stdout}");
    assert!(stdout.contains("\"definitionProvider\":true"), "{stdout}");
    // 2. Live diagnostics published for `:unproven`
    assert!(stdout.contains("textDocument/publishDiagnostics"), "{stdout}");
    assert!(stdout.contains("\"code\":\"W036\""), "{stdout}");
    // 3. Hover response includes `defn add_one` and its contract signature
    assert!(stdout.contains("\"id\":2"), "{stdout}");
    assert!(stdout.contains("defn add_one"), "{stdout}");
    assert!(stdout.contains(":total true"), "{stdout}");
    // 4. Definition response jumps to `file:///demo.lisp` line 1!
    assert!(stdout.contains("\"id\":3"), "{stdout}");
    assert!(stdout.contains("\"uri\":\"file:///demo.lisp\""), "{stdout}");
    assert!(stdout.contains("\"start\":{\"line\":1,\"character\":0}"), "{stdout}");
    // 5. Shutdown response
    assert!(stdout.contains("\"id\":4,\"result\":null"), "{stdout}");
}

#[test]
fn adversarial_malformed_frames_and_corrupt_lisp_never_panic_or_hang() {
    // 1. Corrupt LISP triggers syntax diagnostic cleanly without crashing.
    let mut bad_lisp = String::new();
    bad_lisp.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    ));
    bad_lisp.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///bad.lisp","languageId":"lisp","version":1,"text":"(defn broken [x u32] ((((("}}}"#,
    ));
    bad_lisp.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}"#,
    ));
    bad_lisp.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));
    let (code, stdout, _) = run_lsp_session(bad_lisp.as_bytes());
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("textDocument/publishDiagnostics"), "{stdout}");
    assert!(stdout.contains("CAP LISP syntax error"), "{stdout}");

    // 2. Oversized, non-numeric, and truncated `Content-Length` frames exit cleanly without panicking.
    let hostile: [&[u8]; 4] = [
        b"Content-Length: 999999999\r\n\r\n{}",
        b"Content-Length: abc\r\n\r\n{}",
        b"Content-Length: 100\r\n\r\n{\"jsonrpc\":",
        b"Not-A-Header\r\n\r\n",
    ];
    for h in hostile {
        let (c, out, _) = run_lsp_session(h);
        assert!(
            c == 0 || c == 1 || c == 2,
            "hostile frame must exit cleanly without panic, got {c}"
        );
        assert!(!out.contains("\x1b["));
    }
}
