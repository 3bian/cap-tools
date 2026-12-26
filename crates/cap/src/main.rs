// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_compat::words::Words;

use cap::command::Command;
use cap::error::{problem, report};
use cap::help;
use cap::options::{Options, PATH, table};
use cap::print::Print;
use cap::tool::Tool;
use cap_common::text::path::concat;

fn external(system: &mut System, tool: &Tool, name: &[u8]) -> i32 {
    let common = Common::new();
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
    if slash || pn == 0 || (!tool.exists(system, &pb[..pn]) && !cap::tool::is_linked(&pb[..pn])) {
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

fn fmt(system: &mut System, o: &Options) -> i32 {
    if o.inputs.count() != 1 {
        report(system, &o.common, b"C002", b"cap fmt takes one FILE");
        return 2;
    }
    let input = match system.open(o.inputs.get(0), Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", o.inputs.get(0));
            return 1;
        }
    };
    let output = if o.output_length > 0 {
        match system.open(o.output(), Access::Write) {
            Ok(f) => f,
            Err(_) => {
                report(system, &o.common, b"C006", o.output());
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let mut print = Print::new(output);
    let ok = match (o.clojure, o.pretty) {
        (true, true) => print.run_clojure_pretty(system, input),
        (true, false) => print.run_clojure(system, input),
        (false, true) => print.run_pretty(system, input),
        (false, false) => print.run(system, input),
    };
    if ok { 0 } else { 1 }
}

fn help(system: &mut System, o: &Options, tool: &Tool) -> i32 {
    if o.inputs.count() == 0 {
        help::main(system, File::OUTPUT, o.common.color);
        return 0;
    }
    let name = o.inputs.get(0);
    if let Some(c) = Command::parse(name) {
        help::command(system, c, o.common.color);
        return 0;
    }
    let mut pb = [0u8; PATH];
    if let Some(pn) = concat(&[b"cap-", name], &mut pb)
        && (tool.exists(system, &pb[..pn]) || cap::tool::is_linked(&pb[..pn]))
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
    problem(system, &o.common, b"C002", &[b"no command `", name, b"`"]);
    2
}

const STACK: usize = 64 << 20;

fn main() {
    let mut system = System::new();
    let status = system.run_with_stack(STACK, run);
    system.exit(status);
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
    if first_len == 0 {
        let color = top_color(system);
        help::main(system, File::ERROR, color);
        return 2;
    }
    let word = &first[..first_len];
    if word == b"--help" || word == b"-h" {
        let color = top_color(system);
        help::main(system, File::OUTPUT, color);
        return 0;
    }
    if word == b"--help-lisp" {
        help::lisp(system, File::OUTPUT);
        return 0;
    }
    if word == b"--version" || word == b"-V" {
        help::version(system);
        return 0;
    }
    if cmd_idx > 1 {
        let common = Common::new();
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
            return external(system, &tool, word);
        }
    };
    if command == Command::Query {
        return tool.run(system, b"cap-query", 2);
    }
    if command == Command::Test {
        return tool.run(system, b"cap-test", 2);
    }
    if command == Command::Make {
        return tool.run(system, b"cap-make", 2);
    }
    if command == Command::Infer {
        return tool.run(system, b"cap-infer", 2);
    }
    if command == Command::Prove {
        return tool.run(system, b"cap-prove", 2);
    }
    if command == Command::Policy {
        return tool.run(system, b"cap-policy", 2);
    }
    let (flags, program, summary) = table(command);
    let mut arguments = Arguments::new(program, summary, flags);
    let mut o = Options::new(command);
    if let Err(u) = o.parse(system, &mut arguments) {
        report(system, &o.common, u.code, u.text());
        return 2;
    }
    if o.common.help {
        help::command(system, command, o.common.color);
        return 0;
    }
    if o.common.version {
        help::version(system);
        return 0;
    }
    if o.common.help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    if command == Command::Build || command == Command::Check || command == Command::Convert {
        let mut directory = [0u8; PATH];
        let temp = o.common.temp_dir(b".");
        let dn = if temp.len() > PATH { PATH } else { temp.len() };
        directory[..dn].copy_from_slice(&temp[..dn]);
        if let Err(p) = o.target.check(system, &directory[..dn]) {
            report(system, &o.common, p.code, p.text());
            return 2;
        }
    }
    match command {
        Command::Build | Command::Check if o.watch => {
            cap::watch::run(system, &o, &tool, command == Command::Build)
        }
        Command::Build | Command::Check if o.crate_type_length > 0 => {
            cap::rust_crate::run(system, &o, &tool, command == Command::Build)
        }
        Command::Build => cap::build::run(system, &o, &tool, true),
        Command::Check => cap::build::run(system, &o, &tool, false),
        Command::Convert => cap::convert::run(system, &o, &tool),
        Command::Explain => cap::explain::run(system, &o),
        Command::Targets => cap::targets::run(system, &o),
        Command::Fmt => fmt(system, &o),
        Command::Help => help(system, &o, &tool),
        Command::Install => cap::install::run(system, &o, &tool),
        Command::Lint => cap::lint::run(system, &o, &tool),
        Command::Version => {
            help::version(system);
            0
        }
        Command::Query
        | Command::Test
        | Command::Make
        | Command::Infer
        | Command::Policy
        | Command::Prove => 0,
    }
}
