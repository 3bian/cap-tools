// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod argument_store;
pub mod command_line;
pub mod definitions;
pub mod exit_status;
pub mod option_definition;
pub mod page;
pub mod settings;
pub mod similarity;
pub mod status;
pub mod terminal_style;

use cap_common::report::color::Color;

pub use crate::cli::argument_store::ArgumentStore;
pub use crate::cli::command_line::CommandLine;
pub use crate::cli::definitions::Definitions;
pub use crate::cli::exit_status::ExitStatus;
pub use crate::cli::option_definition::OptionDefinition;
pub use crate::cli::page::Page;
pub use crate::cli::settings::Settings;
pub use crate::cli::status::Status;
pub use crate::cli::terminal_style::TerminalStyle;
use crate::error::Error;
use crate::runtime::StageDescription;

pub const ARGUMENTS: usize = 512;
pub const ARGUMENT_BYTES: usize = 64 * 1024;
pub const COMMON_OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"color", b"WHEN", b"Coloring: auto, always, never")
        .with_default(b"auto"),
    OptionDefinition::flag(b"quiet", b"Print nothing but errors").with_short(b'q'),
    OptionDefinition::flag(b"verbose", b"Print what is being done")
        .with_short(b'v')
        .repeated(),
    OptionDefinition::flag(b"version", b"Print version").with_short(b'V'),
    OptionDefinition::flag(b"help", b"Print help").with_short(b'h'),
];
pub const DEFINITIONS: usize = 64;
pub const FLAGS: usize = 64;
pub const HELP_WIDTH: usize = 80;
pub const PAGE: usize = 16 * 1024;
pub const POSITIONALS: usize = 16;
pub const VALUES: usize = 128;
pub const VALUE_BYTES: usize = 16 * 1024;
pub const VERSION: &[u8] = b"0.1.0";

pub fn colored(stream_is_terminal: bool) -> bool {
    stream_is_terminal
}

pub fn help_width(description: &StageDescription) -> usize {
    let help = CommandLine::help(description, false);
    let bytes = help.bytes();
    let mut widest = 0;
    let mut width = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        index += 1;
        if byte == b'\n' {
            width = 0;
            continue;
        }
        if byte & 0xc0 != 0x80 {
            width += 1;
            if width > widest {
                widest = width;
            }
        }
    }
    widest
}

pub fn plan_text(program: &[u8], settings: &Settings) -> Page {
    let mut page = Page::new();
    page.add(program);
    page.add(b" would run with:");
    let mut index = 0;
    while index < settings.count() {
        page.add(b"\n  ");
        page.add(settings.get(index));
        index += 1;
    }
    page.byte(b'\n');
    page
}

pub fn scan_color(arguments: &[&[u8]]) -> Color {
    let mut color = Color::Automatic;
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--" {
            break;
        }
        if argument == b"--color" {
            if index + 1 < arguments.len()
                && let Some(c) = Color::parse(arguments[index + 1])
            {
                color = c;
            }
            index += 2;
            continue;
        }
        if argument.starts_with(b"--color=")
            && let Some(c) = Color::parse(&argument[8..])
        {
            color = c;
        }
        index += 1;
    }
    color
}

fn less(a: &[u8], b: &[u8]) -> bool {
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] < b[index];
        }
        index += 1;
    }
    a.len() < b.len()
}

fn too_long() -> Error {
    Error::refused(b"the command line is too long")
        .with_help(b"a run takes at most 128 option values, 16 arguments and 16 KiB of values")
}
