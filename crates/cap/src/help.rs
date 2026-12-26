// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::COMMON;
use cap_common::report::color::{CYAN, Color, GREEN, PLACEHOLDER, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::command::{COMMANDS, Command, TOOL_NAMES};
use crate::options::table;
use cap_common::language::{EXTENSIONS, Language};

pub const SUMMARY: &[u8] = b"Build, check and convert Cap programs (specification section 13.1).";

const COLUMN: usize = 30;

struct Text {
    bytes: [u8; 16384],
    length: usize,
    column: usize,
    colored: bool,
}

impl Text {
    fn new(colored: bool) -> Text {
        Text {
            bytes: [0; 16384],
            length: 0,
            column: 0,
            colored,
        }
    }

    fn raw(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() && self.length < self.bytes.len() {
            self.bytes[self.length] = text[i];
            self.length += 1;
            i += 1;
        }
    }

    fn put(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() && self.length < self.bytes.len() {
            self.bytes[self.length] = text[i];
            self.length += 1;
            self.column = if text[i] == b'\n' { 0 } else { self.column + 1 };
            i += 1;
        }
    }

    fn styled(&mut self, ansi: &[u8], text: &[u8]) {
        if self.colored {
            self.raw(ansi);
        }
        self.put(text);
        if self.colored {
            self.raw(RESET);
        }
    }

    fn pad(&mut self, column: usize) {
        if self.column >= column {
            self.put(b" ");
        }
        while self.column < column {
            self.put(b" ");
        }
    }

    fn word(&mut self, word: &[u8], visible: usize, indent: usize) {
        if self.column + visible > 79 {
            self.put(b"\n");
            while self.column < indent {
                self.put(b" ");
            }
        }
        self.raw(word);
        self.column += visible;
    }

    fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub fn called(language: Language) -> &'static [u8] {
    match language {
        Language::C => b"C",
        Language::Cpp => b"C++",
        Language::Lisp => b"Cap LISP",
        Language::Rust => b"Rust",
        Language::Assembly => b"assembly LISP",
        Language::Gnu => b"GNU assembly",
        Language::GnuPreprocessed => b"preprocessed GNU assembly",
        Language::Object => b"objects",
    }
}

pub fn main(system: &mut System, file: File, color: Color) {
    let colored = color.enabled(system, file);
    let mut t = Text::new(colored);
    t.put(SUMMARY);
    t.put(b"\n\n");
    t.styled(GREEN, b"Usage:");
    t.put(b" ");
    t.styled(CYAN, b"cap");
    t.put(b" ");
    t.styled(PLACEHOLDER, b"[OPTIONS] <COMMAND>");
    t.put(b"\n\n");
    t.styled(GREEN, b"Workflow:");
    t.put(b"\n");
    let mut i = 0;
    while i < COMMANDS.len() {
        let c = COMMANDS[i].command;
        if c == Command::Build || c == Command::Check || c == Command::Convert {
            t.put(b"  ");
            t.styled(CYAN, COMMANDS[i].name);
            if !COMMANDS[i].arguments.is_empty() {
                t.put(b" ");
                t.styled(PLACEHOLDER, COMMANDS[i].arguments);
            }
            t.pad(COLUMN);
            t.put(COMMANDS[i].help);
            t.put(b"\n");
        }
        i += 1;
    }
    t.put(b"\n");
    t.styled(GREEN, b"Tools:");
    t.put(b" (dispatched to ");
    t.styled(CYAN, b"cap-<name>");
    t.put(b" beside cap)\n ");
    i = 0;
    while i < TOOL_NAMES.len() {
        let mut item = Text::new(colored);
        item.put(b" ");
        item.styled(CYAN, TOOL_NAMES[i]);
        if i + 1 < TOOL_NAMES.len() {
            item.put(b",");
        }
        t.word(item.get(), item.column, 1);
        i += 1;
    }
    t.put(b"\n  ");
    t.styled(PLACEHOLDER, b"NAME ARGUMENTS");
    t.pad(COLUMN);
    t.put(b"run any cap-NAME program beside cap\n\n");
    t.styled(GREEN, b"Utilities:");
    t.put(b"\n");
    i = 0;
    while i < COMMANDS.len() {
        let c = COMMANDS[i].command;
        if c == Command::Targets
            || c == Command::Explain
            || c == Command::Install
            || c == Command::Help
            || c == Command::Version
        {
            t.put(b"  ");
            t.styled(CYAN, COMMANDS[i].name);
            if !COMMANDS[i].arguments.is_empty() {
                t.put(b" ");
                t.styled(PLACEHOLDER, COMMANDS[i].arguments);
            }
            t.pad(COLUMN);
            t.put(COMMANDS[i].help);
            t.put(b"\n");
        }
        i += 1;
    }
    t.put(b"\n");
    t.styled(GREEN, b"Options:");
    i = 0;
    while i < COMMON.len() {
        let f = COMMON[i];
        let paired = (f.name == b"-h" && i + 1 < COMMON.len() && COMMON[i + 1].name == b"--help")
            || (f.name == b"-V" && i + 1 < COMMON.len() && COMMON[i + 1].name == b"--version");
        let mut flag = Text::new(colored);
        flag.put(b" ");
        flag.styled(CYAN, f.name);
        if paired {
            flag.put(b", ");
            flag.styled(CYAN, COMMON[i + 1].name);
            i += 1;
        }
        t.word(flag.get(), flag.column, 8);
        i += 1;
    }
    t.put(b"\n");
    t.styled(GREEN, b"Files:");
    let mut group = Text::new(colored);
    i = 0;
    while i < EXTENSIONS.len() {
        group.put(b" ");
        group.styled(CYAN, EXTENSIONS[i].0);
        if i + 1 == EXTENSIONS.len() || EXTENSIONS[i + 1].1 != EXTENSIONS[i].1 {
            group.put(b" ");
            group.put(called(EXTENSIONS[i].1));
            if i + 1 < EXTENSIONS.len() {
                group.put(b",");
            }
            t.word(group.get(), group.column, 6);
            group = Text::new(colored);
        }
        i += 1;
    }
    t.put(b"\nSee '");
    t.styled(CYAN, b"cap help <command>");
    t.put(b"' for more information on a specific command.\n");
    let _ = system.write(file, t.get());
}

fn string(t: &mut Text, text: &[u8]) {
    t.put(b"\"");
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'"' || text[i] == b'\\' {
            t.put(b"\\");
        }
        t.put(&text[i..i + 1]);
        i += 1;
    }
    t.put(b"\"");
}

pub fn lisp(system: &mut System, file: File) {
    let mut t = Text::new(false);
    t.put(b"(program cap ");
    string(&mut t, SUMMARY);
    t.put(b")\n");
    let mut i = 0;
    while i < COMMANDS.len() {
        t.put(b"(command ");
        t.put(COMMANDS[i].name);
        t.put(b" ");
        string(&mut t, COMMANDS[i].arguments);
        t.put(b" ");
        string(&mut t, COMMANDS[i].help);
        t.put(b")\n");
        i += 1;
    }
    t.put(b"(command NAME \"ARGUMENTS\" \"run the program cap-NAME beside cap\")\n");
    let _ = system.write(file, t.get());
    i = 0;
    while i < COMMANDS.len() {
        let (flags, program, summary) = table(COMMANDS[i].command);
        if !flags.is_empty() {
            Arguments::new(program, summary, flags).help_lisp(system, file);
        }
        i += 1;
    }
}

pub fn command(system: &mut System, command: Command, color: Color) {
    let (flags, program, summary) = table(command);
    if let Some(bin) = command.tool_bin() {
        let mut t = Text::new(color.enabled(system, File::OUTPUT));
        t.put(summary);
        t.put(b"\n\n");
        t.styled(GREEN, b"Usage:");
        t.put(b" ");
        t.styled(CYAN, program);
        t.put(b" ");
        t.styled(PLACEHOLDER, b"[OPTIONS] [ARGUMENTS...]");
        t.put(b"\n\nArguments are passed unchanged to ");
        t.styled(CYAN, bin);
        t.put(b"; see `");
        t.styled(CYAN, bin);
        t.put(b" --help`.\n");
        let _ = system.write(File::OUTPUT, t.get());
        return;
    }
    let mut args = Arguments::new(program, summary, flags);
    args.set_color(color);
    args.help(system, File::OUTPUT);
}

pub fn version(system: &mut System) {
    let _ = system.write(File::OUTPUT, b"cap ");
    let _ = system.write(File::OUTPUT, crate::VERSION);
    let _ = system.write(File::OUTPUT, b"\n");
}
