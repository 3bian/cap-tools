// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap::command::{Command, Route};
use cap::error::{problem, report};
use cap::help;
use cap_common::command::tool::{PATH, Tool};
use cap_common::command::words::Words;
use cap_common::options::common::Common;
use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::concat;

const STACK: usize = 64 << 20;

fn external(system: &mut System, tool: &Tool, name: &[u8], color: Color) -> i32 {
    let mut common = Common::new();
    common.color = color;
    if name.is_empty() || name[0] == b'-' {
        report(system, &common, b"C001", name);
        return 2;
    }
    let mut slash = false;
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'/' {
            slash = true;
        }
        i += 1;
    }
    let mut pb = [0u8; PATH];
    let pn = concat(&[b"cap-", name], &mut pb).unwrap_or_default();
    if slash || pn == 0 || !tool.exists(system, &pb[..pn]) {
        problem(
            system,
            &common,
            b"C002",
            &[
                b"no command `",
                name,
                b"`: it is not built in, and there is no cap-",
                name,
                b" beside cap",
            ],
        );
        return 2;
    }
    tool.run(system, &pb[..pn], 2)
}

fn main() {
    let mut system = System::new();
    let status = system.run_with_stack(STACK, run);
    system.exit(status);
}

fn run(system: &mut System) -> i32 {
    let mut first = [0u8; PATH];
    let mut cmd_idx = 1usize;
    let mut first_len = 0usize;
    while let Some(n) = system.arguments(cmd_idx, &mut first) {
        let len = n.min(PATH);
        let a = &first[..len];
        if a == b"--color" {
            cmd_idx += 2;
            continue;
        }
        if a.starts_with(b"--color=") {
            cmd_idx += 1;
            continue;
        }
        first_len = len;
        break;
    }
    let color = top_color(system);
    if first_len == 0 {
        help::main(system, File::ERROR, color);
        return 2;
    }
    let word = &first[..first_len];
    if word == b"--help" || word == b"-h" {
        help::main(system, File::OUTPUT, color);
        return 0;
    }
    if word == b"--help-lisp" {
        let tool = Tool::find(system);
        help::lisp(system, File::OUTPUT, tool.as_ref());
        return 0;
    }
    if word == b"--version" || word == b"-V" {
        help::version(system);
        return 0;
    }
    if cmd_idx > 1 {
        let mut common = Common::new();
        common.color = color;
        report(system, &common, b"C001", b"--color");
        return 2;
    }
    let tool = match Tool::find(system) {
        Some(t) => t,
        None => {
            let _ = system.write(
                File::ERROR,
                b"cap: cannot tell which folder it was run from\n",
            );
            return 1;
        }
    };
    let command = match Command::parse(word) {
        Some(c) => c,
        None => {
            return external(system, &tool, word, color);
        }
    };
    match command.route() {
        Route::MakeDriver(sub) => tool.run_with_prefix(system, b"cap-make", &[b"--driver", sub], 2),
        Route::Inspect(sub) => tool.run_with_prefix(system, b"cap-inspect", &[sub], 2),
        Route::Tool(bin) => tool.run(system, bin, 2),
        Route::BuiltIn => match command {
            Command::Help => run_help(system, &tool, color),
            Command::Version => run_version(system, &tool, color),
            _ => 0,
        },
    }
}

fn run_help(system: &mut System, tool: &Tool, color: Color) -> i32 {
    let mut target = [0u8; PATH];
    let mut target_len = 0usize;
    let mut cur_color = color;
    let mut arg = [0u8; PATH];
    let mut i = 2usize;
    while let Some(n) = system.arguments(i, &mut arg) {
        let len = n.min(PATH);
        let a = &arg[..len];
        if a == b"--help" || a == b"-h" {
            return help::command(system, tool, Command::Help, cur_color);
        }
        if a == b"--version" || a == b"-V" {
            help::version(system);
            return 0;
        }
        if a == b"--color" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(c) = Color::parse(&arg[..vn.min(PATH)])
            {
                cur_color = c;
            }
            i += 1;
            continue;
        }
        if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                cur_color = c;
            }
            i += 1;
            continue;
        }
        if a.starts_with(b"-") {
            let mut common = Common::new();
            common.color = cur_color;
            report(system, &common, b"C001", a);
            return 2;
        }
        if target_len == 0 {
            target[..len].copy_from_slice(a);
            target_len = len;
        } else {
            let mut common = Common::new();
            common.color = cur_color;
            report(system, &common, b"C002", a);
            return 2;
        }
        i += 1;
    }
    if target_len == 0 {
        help::main(system, File::OUTPUT, cur_color);
        return 0;
    }
    let name = &target[..target_len];
    if let Some(c) = Command::parse(name) {
        return help::command(system, tool, c, cur_color);
    }
    let mut pb = [0u8; PATH];
    if let Some(pn) = concat(&[b"cap-", name], &mut pb)
        && tool.exists(system, &pb[..pn])
    {
        let mut line = Words::new();
        let _ = line.add_joined(&[
            b"cap ",
            name,
            b" runs cap-",
            name,
            b" beside cap; see cap-",
            name,
            b" --help.\n",
        ]);
        let _ = system.write(File::OUTPUT, line.get(0));
        return 0;
    }
    let mut common = Common::new();
    common.color = cur_color;
    problem(system, &common, b"C002", &[b"no command `", name, b"`"]);
    2
}

fn run_version(system: &mut System, tool: &Tool, color: Color) -> i32 {
    let mut arg = [0u8; PATH];
    let mut i = 2usize;
    let mut cur_color = color;
    while let Some(n) = system.arguments(i, &mut arg) {
        let len = n.min(PATH);
        let a = &arg[..len];
        if a == b"--help" || a == b"-h" {
            return help::command(system, tool, Command::Version, cur_color);
        }
        if a == b"--version" || a == b"-V" {
            i += 1;
            continue;
        }
        if a == b"--color" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(c) = Color::parse(&arg[..vn.min(PATH)])
            {
                cur_color = c;
            }
            i += 1;
            continue;
        }
        if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                cur_color = c;
            }
            i += 1;
            continue;
        }
        let mut common = Common::new();
        common.color = cur_color;
        report(system, &common, b"C001", a);
        return 2;
    }
    help::version(system);
    0
}

fn top_color(system: &mut System) -> Color {
    let mut color = Color::Automatic;
    let mut i = 1usize;
    let mut arg = [0u8; PATH];
    while let Some(n) = system.arguments(i, &mut arg) {
        let a = &arg[..n.min(PATH)];
        if a == b"--color" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(c) = Color::parse(&arg[..vn.min(PATH)])
            {
                color = c;
            }
        } else if a.starts_with(b"--color=")
            && let Some(c) = Color::parse(&a[8..])
        {
            color = c;
        }
        i += 1;
    }
    color
}
