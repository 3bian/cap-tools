// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::process::{Command, Stdio};

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::page::Page;
use cap_common::window::store::Store;

const MARK: &str = "cap-child";

fn mode() -> Option<Vec<String>> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == MARK)?;
    Some(args[at + 1..].to_vec())
}

fn strip_header(out: Vec<u8>) -> Vec<u8> {
    let header = b"test child::child ... ";
    match out.windows(header.len()).position(|w| w == header) {
        Some(at) => out[at + header.len()..].to_vec(),
        None => out,
    }
}

pub struct Child {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub fn spawn_child(args: &[&str], input: &[u8], chunk: usize) -> Child {
    spawn_child_with(args, input, chunk, &[])
}

pub fn spawn_child_with(
    args: &[&str],
    input: &[u8],
    chunk: usize,
    environment: &[(&str, &str)],
) -> Child {
    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(exe)
        .args(["--exact", "child::child", "--test-threads=1", "--", MARK])
        .args(args)
        .envs(environment.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        if chunk == 0 {
            let _ = stdin.write_all(&data);
        } else {
            for piece in data.chunks(chunk) {
                if stdin.write_all(piece).is_err() {
                    break;
                }
                let _ = stdin.flush();
            }
        }
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    Child {
        status: output.status.code().unwrap_or(-1),
        stdout: strip_header(output.stdout),
        stderr: output.stderr,
    }
}

fn number(args: &[String], i: usize) -> u32 {
    args[i].parse().unwrap()
}

#[test]
fn child() {
    let Some(args) = mode() else {
        return;
    };
    let mut system = System::new();
    match args[0].as_str() {
        "exit" => system.exit(number(&args, 1) as i32),
        "temporaries" => {
            let dir = args[1].as_bytes();
            let codes = cap_common::report::codes::Codes::new(&mut system, dir);
            assert!(codes.is_ok());
            let file = system
                .open(dir, cap_common::system::access::Access::Temporary)
                .ok()
                .unwrap();
            system.write(file, b"left open").ok().unwrap();
            match args[2].as_str() {
                "exit" => system.exit(0),
                "error" => system.exit(1),
                "panic" => panic!("a planted panic"),
                "abort" => std::process::abort(),
                _ => {}
            }
        }
        "poll-input" => {
            let mut buffer = [0u8; 16];
            loop {
                let mut ready = [false];
                let n = system.poll(&[File::INPUT], &mut ready, 10_000_000_000);
                assert_eq!(n, Ok(1));
                let got = system.read(File::INPUT, &mut buffer).unwrap();
                if got == 0 {
                    break;
                }
                system.write(File::OUTPUT, &buffer[..got]).unwrap();
            }
            system.write(File::OUTPUT, b"[end]\n").unwrap();
            system.exit(0)
        }
        "raw" => {
            system.terminal_mode(File::INPUT, true).unwrap();
            match args[1].as_str() {
                "exit" => system.exit(0),
                "error" => system.exit(1),
                "panic" => panic!("a planted panic"),
                "restore" => {
                    system.terminal_mode(File::INPUT, false).unwrap();
                    system.exit(0)
                }
                _ => {}
            }
        }
        "copy" => {
            let pages = number(&args, 1);
            Page::reset_peak();
            let base = Page::in_use();
            let mut input = Input::new(&mut system, File::INPUT, None, pages)
                .ok()
                .unwrap();
            let mut output = Output::new(&mut system, File::OUTPUT, pages).ok().unwrap();
            let mut buffer = [0u8; 1];
            while let Ok(Some(b)) = input.next(&mut system) {
                buffer[0] = b;
                output.write(&mut system, &buffer).ok().unwrap();
            }
            output.finish(&mut system).ok().unwrap();
            input.finish();
            let peak = Page::peak() - base;
            let report = format!("peak {peak}\n");
            system.write(File::ERROR, report.as_bytes()).unwrap();
            system.exit(0)
        }
        "replay" => {
            let pages = number(&args, 1);
            let spill = args.get(2).map(|path| {
                system
                    .open(path.as_bytes(), cap_common::system::access::Access::Both)
                    .unwrap()
            });
            let mut input = Input::new(&mut system, File::INPUT, spill, pages)
                .ok()
                .unwrap();
            while let Ok(Some(_)) = input.next(&mut system) {}
            input.replay(0);
            let mut out = Output::new(&mut system, File::OUTPUT, 2).ok().unwrap();
            loop {
                match input.next(&mut system) {
                    Ok(Some(b)) => out.write(&mut system, &[b]).ok().unwrap(),
                    Ok(None) => break,
                    Err(e) => {
                        system.write(File::ERROR, e.code().as_bytes()).unwrap();
                        system.exit(1);
                    }
                }
            }
            out.finish(&mut system).ok().unwrap();
            system.exit(0)
        }
        "pool-hammer" => {
            let left = crate::window::pool_hammer();
            let report = format!("pages out {left}\n");
            system.write(File::ERROR, report.as_bytes()).unwrap();
            system.exit(0)
        }
        "store-16m" => {
            let peak = crate::stores::sixteen_million(args[1].as_bytes());
            let report = format!("peak {peak}\n");
            system.write(File::ERROR, report.as_bytes()).unwrap();
            system.exit(0)
        }
        "store-fail" => {
            let mut store = Store::new(&mut system, args[1].as_bytes(), 64, 2)
                .ok()
                .unwrap();
            let mut i = 0u64;
            while i < 1000 {
                store.add(&mut system, &i.to_le_bytes()).ok().unwrap();
                i += 1;
            }
            if args[2] == "panic" {
                panic!("forced");
            }
            system.exit(1)
        }
        "dump" => {
            let o = crate::lisp::read(&std::fs::read(&args[1]).unwrap());
            let mut text = String::new();
            for f in &o.plain {
                text.push_str(f);
                text.push('\n');
            }
            if let Some(e) = o.errors.first() {
                text = format!("error {}\n", e.0);
            }
            system.write(File::OUTPUT, text.as_bytes()).ok().unwrap();
            system.exit(0)
        }
        "corpus" => {
            let count = number(&args, 2);
            let mut i = 0;
            while i < count {
                let text = crate::reader::fuzz_input(i as u64);
                std::fs::write(format!("{}/fuzz-{i:04}.lisp", args[1]), text).unwrap();
                i += 1;
            }
            system.exit(0)
        }
        "report" => {
            use cap_common::report::codes::Codes;
            use cap_common::report::color::Color;
            use cap_common::report::diagnostic::Diagnostic;
            use cap_common::report::format::Format;
            use cap_common::report::reporter::Reporter;
            use cap_common::report::severity::Severity;
            let dir = std::env::temp_dir();
            let codes = Codes::new(&mut system, dir.to_str().unwrap().as_bytes())
                .ok()
                .unwrap();
            let span = cap_common::lisp::span::Span::new(
                0,
                cap_common::lisp::position::Position {
                    offset: 0,
                    line: 1,
                    column: 1,
                },
                1,
            );
            let d = Diagnostic::new(&codes, Severity::Error, b"L002", b"main.c", span).unwrap();
            let color = Color::parse(args[1].as_bytes()).unwrap();
            let mut r = Reporter::new(&mut system, File::ERROR, Format::Human, color);
            r.report(&mut system, &d, b"x");
            let status = r.status();
            system.exit(status)
        }
        "args" => {
            use cap_common::options::arguments::Arguments;
            use cap_common::options::common::Common;
            use cap_common::options::flag::Flag;
            use cap_common::options::takes::Takes;
            use cap_common::report::codes::Codes;
            use cap_common::report::diagnostic::Diagnostic;
            use cap_common::report::reporter::Reporter;
            use cap_common::report::severity::Severity;
            static FLAGS: [Flag; 2] = [
                Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
                Flag::new(
                    b"INPUT",
                    Takes::Position,
                    b"",
                    b"input file (default: standard input)",
                ),
            ];
            let mut arguments = Arguments::new(b"cap-example", b"Reads its input twice.", &FLAGS);
            arguments.index = 7;
            let mut common = Common::new();
            let dir = std::env::temp_dir();
            let codes = Codes::new(&mut system, dir.to_str().unwrap().as_bytes())
                .ok()
                .unwrap();
            loop {
                let problem = match arguments.next(&mut system) {
                    Ok(false) => break,
                    Ok(true) => common.parse(&arguments).err(),
                    Err(code) => Some(code),
                };
                if let Some(code) = problem {
                    let mut d = Diagnostic::bare(&codes, Severity::Error, code).unwrap();
                    d.detail(arguments.value());
                    let mut r =
                        Reporter::new(&mut system, File::ERROR, common.format, common.color);
                    r.report(&mut system, &d, b"");
                    system.exit(2);
                }
            }
            if common.help {
                arguments.help(&mut system, File::OUTPUT);
                system.exit(0);
            }
            if common.version {
                arguments.version(&mut system, File::OUTPUT);
                system.exit(0);
            }
            if common.help_lisp {
                arguments.help_lisp(&mut system, File::OUTPUT);
                system.exit(0);
            }
            let spill = common.spill().map(|path| {
                system
                    .open(path, cap_common::system::access::Access::Both)
                    .unwrap()
            });
            let mut input = Input::new(&mut system, File::INPUT, spill, common.window_pages)
                .ok()
                .unwrap();
            while let Ok(Some(_)) = input.next(&mut system) {}
            input.replay(0);
            let mut count = 0u64;
            loop {
                match input.next(&mut system) {
                    Ok(Some(_)) => count += 1,
                    Ok(None) => break,
                    Err(_) => {
                        let mut d = Diagnostic::bare(&codes, Severity::Error, b"C003").unwrap();
                        d.detail(b"give --spill FILE");
                        let mut r =
                            Reporter::new(&mut system, File::ERROR, common.format, common.color);
                        r.report(&mut system, &d, b"");
                        system.exit(r.status());
                    }
                }
            }
            system
                .write(File::OUTPUT, format!("{count}\n").as_bytes())
                .unwrap();
            system.exit(0)
        }
        "index-memory" => {
            crate::indexes::index_memory_child(&mut system, args[1].as_bytes());
            system.exit(0)
        }
        other => panic!("unknown child mode {other}"),
    }
}
