// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod similarity;

use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::runtime::StageDescription;

pub const VERSION: &[u8] = b"0.1.0";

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

pub const HELP_WIDTH: usize = 80;

pub const ARGUMENTS: usize = 512;
pub const ARGUMENT_BYTES: usize = 64 * 1024;

pub const DEFINITIONS: usize = 64;
pub const VALUES: usize = 128;
pub const VALUE_BYTES: usize = 16 * 1024;
pub const FLAGS: usize = 64;
pub const POSITIONALS: usize = 16;

pub const PAGE: usize = 16 * 1024;

pub fn colored(stream_is_terminal: bool) -> bool {
    stream_is_terminal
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

pub struct Page {
    bytes: [u8; PAGE],
    length: usize,
    overflowed: bool,
}

impl Page {
    pub fn new() -> Page {
        Page {
            bytes: [0; PAGE],
            length: 0,
            overflowed: false,
        }
    }

    pub fn add(&mut self, text: &[u8]) {
        let mut index = 0;
        while index < text.len() {
            if self.length >= PAGE {
                self.overflowed = true;
                return;
            }
            self.bytes[self.length] = text[index];
            self.length += 1;
            index += 1;
        }
    }

    pub fn byte(&mut self, byte: u8) {
        self.add(&[byte]);
    }

    pub fn spaces(&mut self, count: usize) {
        let mut index = 0;
        while index < count {
            self.byte(b' ');
            index += 1;
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }
}

pub struct ArgumentStore {
    bytes: [u8; ARGUMENT_BYTES],
    ends: [usize; ARGUMENTS],
    count: usize,
    overflowed: bool,
}

impl ArgumentStore {
    pub fn new() -> ArgumentStore {
        ArgumentStore {
            bytes: [0; ARGUMENT_BYTES],
            ends: [0; ARGUMENTS],
            count: 0,
            overflowed: false,
        }
    }

    pub fn load(&mut self, system: &mut System) {
        self.count = 0;
        self.overflowed = false;
        let mut index = 1;
        loop {
            let start = if self.count == 0 {
                0
            } else {
                self.ends[self.count - 1]
            };
            let length = match system.arguments(index, &mut self.bytes[start..]) {
                Some(length) => length,
                None => return,
            };
            if self.count >= ARGUMENTS || start + length > ARGUMENT_BYTES {
                self.overflowed = true;
                return;
            }
            self.ends[self.count] = start + length;
            self.count += 1;
            index += 1;
        }
    }

    pub fn list<'a>(&'a self, list: &mut [&'a [u8]; ARGUMENTS]) -> usize {
        let mut index = 0;
        while index < self.count {
            let start = if index == 0 { 0 } else { self.ends[index - 1] };
            list[index] = &self.bytes[start..self.ends[index]];
            index += 1;
        }
        self.count
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }
}

pub struct Settings {
    bytes: [u8; 4096],
    ends: [usize; 128],
    count: usize,
}

impl Settings {
    pub fn new() -> Settings {
        Settings {
            bytes: [0; 4096],
            ends: [0; 128],
            count: 0,
        }
    }

    pub fn add(&mut self, text: &[u8]) {
        self.add_parts(&[text]);
    }

    pub fn add_parts(&mut self, parts: &[&[u8]]) {
        let start = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        };
        let mut length = 0;
        let mut index = 0;
        while index < parts.len() {
            length += parts[index].len();
            index += 1;
        }
        if self.count >= self.ends.len() || start + length > self.bytes.len() {
            return;
        }
        let mut at = start;
        let mut index = 0;
        while index < parts.len() {
            let part = parts[index];
            self.bytes[at..at + part.len()].copy_from_slice(part);
            at += part.len();
            index += 1;
        }
        self.ends[self.count] = at;
        self.count += 1;
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        if index >= self.count {
            return b"";
        }
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start..self.ends[index]]
    }

    pub fn joined(&self) -> Page {
        let mut page = Page::new();
        let mut index = 0;
        while index < self.count {
            if index > 0 {
                page.byte(b' ');
            }
            page.add(self.get(index));
            index += 1;
        }
        page
    }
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

pub struct Definitions {
    list: [OptionDefinition; DEFINITIONS],
    count: usize,
}

impl Definitions {
    pub fn of(description: &StageDescription) -> Definitions {
        let mut definitions = Definitions {
            list: [OptionDefinition::BLANK; DEFINITIONS],
            count: 0,
        };
        let mut group = 0;
        while group < description.group_count {
            let options = description.groups[group];
            let mut index = 0;
            while index < options.len() && definitions.count < DEFINITIONS {
                definitions.list[definitions.count] = options[index];
                definitions.count += 1;
                index += 1;
            }
            group += 1;
        }
        let mut index = 1;
        while index < definitions.count {
            let mut at = index;
            while at > 0 && Definitions::before(&definitions.list[at], &definitions.list[at - 1]) {
                definitions.list.swap(at - 1, at);
                at -= 1;
            }
            index += 1;
        }
        definitions
    }

    fn before(a: &OptionDefinition, b: &OptionDefinition) -> bool {
        let a_help = a.long == b"help";
        let b_help = b.long == b"help";
        if a_help != b_help {
            return b_help;
        }
        less(a.long, b.long)
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &OptionDefinition {
        &self.list[index]
    }

    pub fn find(&self, long: &[u8]) -> Option<&OptionDefinition> {
        let mut index = 0;
        while index < self.count {
            if self.list[index].long == long {
                return Some(&self.list[index]);
            }
            index += 1;
        }
        None
    }

    pub fn find_short(&self, short: u8) -> Option<&OptionDefinition> {
        let mut index = 0;
        while index < self.count {
            if self.list[index].short == Some(short) {
                return Some(&self.list[index]);
            }
            index += 1;
        }
        None
    }
}

pub struct CommandLine {
    flags: [(&'static [u8], usize); FLAGS],
    flag_count: usize,
    values: [(&'static [u8], usize, usize); VALUES],
    value_total: usize,
    explicit_values: usize,
    positionals: [(usize, usize); POSITIONALS],
    positional_total: usize,
    bytes: [u8; VALUE_BYTES],
    used: usize,
}

fn too_long() -> Error {
    Error::refused(b"the command line is too long")
        .with_help(b"a run takes at most 128 option values, 16 arguments and 16 KiB of values")
}

impl CommandLine {
    pub fn new() -> CommandLine {
        CommandLine {
            flags: [(b"", 0); FLAGS],
            flag_count: 0,
            values: [(b"", 0, 0); VALUES],
            value_total: 0,
            explicit_values: 0,
            positionals: [(0, 0); POSITIONALS],
            positional_total: 0,
            bytes: [0; VALUE_BYTES],
            used: 0,
        }
    }

    fn store(&mut self, text: &[u8]) -> Result<(usize, usize), Error> {
        if self.used + text.len() > VALUE_BYTES {
            return Err(too_long());
        }
        let start = self.used;
        self.bytes[start..start + text.len()].copy_from_slice(text);
        self.used += text.len();
        Ok((start, text.len()))
    }

    fn add_positional(&mut self, text: &[u8]) -> Result<(), Error> {
        if self.positional_total >= POSITIONALS {
            return Err(too_long());
        }
        let place = self.store(text)?;
        self.positionals[self.positional_total] = place;
        self.positional_total += 1;
        Ok(())
    }

    fn add_value(&mut self, long: &'static [u8], text: &[u8]) -> Result<(), Error> {
        if self.value_total >= VALUES {
            return Err(too_long());
        }
        let (start, length) = self.store(text)?;
        self.values[self.value_total] = (long, start, length);
        self.value_total += 1;
        Ok(())
    }

    fn count_flag(&mut self, long: &'static [u8]) -> Result<(), Error> {
        let mut index = 0;
        while index < self.flag_count {
            if self.flags[index].0 == long {
                self.flags[index].1 += 1;
                return Ok(());
            }
            index += 1;
        }
        if self.flag_count >= FLAGS {
            return Err(too_long());
        }
        self.flags[self.flag_count] = (long, 1);
        self.flag_count += 1;
        Ok(())
    }

    pub fn count(&self, long: &[u8]) -> usize {
        let mut index = 0;
        while index < self.flag_count {
            if self.flags[index].0 == long {
                return self.flags[index].1;
            }
            index += 1;
        }
        0
    }

    pub fn flag(&self, long: &[u8]) -> bool {
        self.count(long) > 0
    }

    pub fn value(&self, long: &[u8]) -> Option<&[u8]> {
        let mut index = self.value_total;
        while index > 0 {
            index -= 1;
            let (name, start, length) = self.values[index];
            if name == long {
                return Some(&self.bytes[start..start + length]);
            }
        }
        None
    }

    pub fn value_count(&self, long: &[u8]) -> usize {
        let mut count = 0;
        let mut index = 0;
        while index < self.value_total {
            if self.values[index].0 == long {
                count += 1;
            }
            index += 1;
        }
        count
    }

    pub fn is_given(&self, long: &[u8]) -> bool {
        let mut index = 0;
        while index < self.explicit_values {
            if self.values[index].0 == long {
                return true;
            }
            index += 1;
        }
        false
    }

    pub fn value_at(&self, long: &[u8], at: usize) -> &[u8] {
        let mut seen = 0;
        let mut index = 0;
        while index < self.value_total {
            let (name, start, length) = self.values[index];
            if name == long {
                if seen == at {
                    return &self.bytes[start..start + length];
                }
                seen += 1;
            }
            index += 1;
        }
        b""
    }

    pub fn positional_count(&self) -> usize {
        self.positional_total
    }

    pub fn positional(&self, index: usize) -> &[u8] {
        if index >= self.positional_total {
            return b"";
        }
        let (start, length) = self.positionals[index];
        &self.bytes[start..start + length]
    }

    pub fn integer(&self, long: &[u8]) -> Result<Option<u64>, Error> {
        match self.value(long) {
            Some(text) => match CommandLine::parse_integer(long, text) {
                Ok(value) => Ok(Some(value)),
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
    }

    pub fn size(&self, long: &[u8]) -> Result<Option<u64>, Error> {
        match self.value(long) {
            Some(text) => match crate::size::parse(text) {
                Ok(value) => Ok(Some(value)),
                Err(error) => {
                    Err(error.prefixed(Phrase::of(&[b"`--", long, b" ", text, b"`: "]).bytes()))
                }
            },
            None => Ok(None),
        }
    }

    pub fn duration(&self, long: &[u8]) -> Result<Option<u64>, Error> {
        match self.value(long) {
            Some(text) => match crate::duration::parse(text) {
                Ok(value) => Ok(Some(value)),
                Err(error) => {
                    Err(error.prefixed(Phrase::of(&[b"`--", long, b" ", text, b"`: "]).bytes()))
                }
            },
            None => Ok(None),
        }
    }

    pub fn parse_integer(long: &[u8], text: &[u8]) -> Result<u64, Error> {
        let refusal = Error::of(
            ExitStatus::Refused,
            &[b"`--", long, b" ", text, b"` is not a number"],
        );
        let mut cleaned = [0u8; 64];
        let mut length = 0;
        let mut index = 0;
        while index < text.len() {
            if text[index] != b'_' {
                if length >= cleaned.len() {
                    return Err(refusal);
                }
                cleaned[length] = text[index];
                length += 1;
            }
            index += 1;
        }
        let mut multiplier: u64 = 1;
        if length > 0 {
            let last = cleaned[length - 1];
            if last == b'K' {
                multiplier = 1 << 10;
            } else if last == b'M' {
                multiplier = 1 << 20;
            } else if last == b'G' {
                multiplier = 1 << 30;
            }
            if multiplier != 1 {
                length -= 1;
            }
        }
        let mut digits: &[u8] = &cleaned[..length];
        let mut radix: u64 = 10;
        if digits.len() >= 2 && digits[0] == b'0' && digits[1] == b'x' {
            digits = &digits[2..];
            radix = 16;
        }
        if digits.is_empty() {
            return Err(refusal);
        }
        let mut value: u64 = 0;
        let mut index = 0;
        while index < digits.len() {
            let byte = digits[index];
            let digit = if byte.is_ascii_digit() {
                (byte - b'0') as u64
            } else if radix == 16 && byte >= b'a' && byte <= b'f' {
                (byte - b'a' + 10) as u64
            } else if radix == 16 && byte >= b'A' && byte <= b'F' {
                (byte - b'A' + 10) as u64
            } else {
                return Err(refusal);
            };
            if value > (u64::MAX - digit) / radix {
                return Err(refusal);
            }
            value = value * radix + digit;
            index += 1;
        }
        if value > u64::MAX / multiplier {
            return Err(refusal);
        }
        Ok(value * multiplier)
    }

    fn default_of(
        description: &StageDescription,
        definition: &OptionDefinition,
    ) -> Option<&'static [u8]> {
        match description.default_of(definition.long) {
            Some(value) => Some(value),
            None => definition.default,
        }
    }

    pub fn parse(
        description: &StageDescription,
        arguments: &[&[u8]],
    ) -> Result<CommandLine, Error> {
        let mut command_line = CommandLine::new();
        let definitions = Definitions::of(description);
        let mut index = 0;
        let mut only_positionals = false;
        while index < arguments.len() {
            let argument = arguments[index];
            index += 1;
            if only_positionals || argument == b"-" || argument.is_empty() || argument[0] != b'-' {
                command_line.add_positional(argument)?;
                continue;
            }
            if argument == b"--" {
                only_positionals = true;
                continue;
            }
            if argument[1] != b'-' {
                let mut at = 1;
                while at < argument.len() {
                    let short = argument[at];
                    match definitions.find_short(short) {
                        Some(definition) => command_line.count_flag(definition.long)?,
                        None => {
                            return Err(Error::of(
                                ExitStatus::Refused,
                                &[b"unexpected argument '-", &[short], b"' found"],
                            ));
                        }
                    }
                    at += 1;
                }
                continue;
            }
            let body = &argument[2..];
            let mut equals = 0;
            while equals < body.len() && body[equals] != b'=' {
                equals += 1;
            }
            let long = &body[..equals];
            let inline_value: Option<&[u8]> = if equals < body.len() {
                Some(&body[equals + 1..])
            } else {
                None
            };
            let definition = match definitions.find(long) {
                Some(definition) => *definition,
                None => {
                    let error = Error::of(
                        ExitStatus::Refused,
                        &[b"unexpected argument '--", long, b"' found"],
                    )
                    .with_code(codes::UNKNOWN_FLAG);
                    let mut longs: [&[u8]; DEFINITIONS] = [b""; DEFINITIONS];
                    let mut at = 0;
                    while at < definitions.count() {
                        longs[at] = definitions.get(at).long;
                        at += 1;
                    }
                    return Err(
                        match similarity::suggest(long, &longs[..definitions.count()]) {
                            Some(nearest) => error.with_help(
                                Phrase::of(&[b"a similar argument exists: '--", nearest, b"'"])
                                    .bytes(),
                            ),
                            None => error,
                        },
                    );
                }
            };
            let value_name: &[u8] = match definition.value_name {
                Some(name) => name,
                None => {
                    if let Some(value) = inline_value {
                        return Err(Error::of(
                            ExitStatus::Refused,
                            &[
                                b"unexpected value '",
                                value,
                                b"' for '--",
                                long,
                                b"' found; no more were expected",
                            ],
                        ));
                    }
                    command_line.count_flag(definition.long)?;
                    continue;
                }
            };
            let value = match inline_value {
                Some(value) => value,
                None => {
                    if index >= arguments.len() {
                        return Err(Error::of(
                            ExitStatus::Refused,
                            &[
                                b"a value is required for '--",
                                long,
                                b" <",
                                value_name,
                                b">' but none was supplied",
                            ],
                        ));
                    }
                    index += 1;
                    arguments[index - 1]
                }
            };
            if command_line.value_count(definition.long) > 0 && !definition.repeated {
                return Err(Error::of(
                    ExitStatus::Refused,
                    &[
                        b"the argument '--",
                        long,
                        b" <",
                        value_name,
                        b">' cannot be used multiple times",
                    ],
                ));
            }
            command_line.add_value(definition.long, value)?;
        }
        command_line.explicit_values = command_line.value_total;
        let mut at = 0;
        while at < definitions.count() {
            let definition = definitions.get(at);
            at += 1;
            if definition.value_name.is_none() || command_line.value_count(definition.long) > 0 {
                continue;
            }
            if let Some(default) = CommandLine::default_of(description, definition) {
                command_line.add_value(definition.long, default)?;
            }
        }
        if description.arguments.is_none() && command_line.positional_total > 0 {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"unexpected argument '",
                    command_line.positional(0),
                    b"' found",
                ],
            ));
        }
        Ok(command_line)
    }

    pub fn usage(description: &StageDescription, colored: bool) -> Page {
        let mut page = Page::new();
        CommandLine::usage_into(&mut page, description, colored);
        page
    }

    fn usage_into(page: &mut Page, description: &StageDescription, colored: bool) {
        TerminalStyle::Header.paint(page, b"Usage:", colored);
        page.byte(b' ');
        TerminalStyle::Literal.paint(page, description.name, colored);
        page.byte(b' ');
        TerminalStyle::Placeholder.paint(page, b"[OPTIONS]", colored);
        if let Some((value_name, _)) = description.arguments {
            page.byte(b' ');
            TerminalStyle::Placeholder.paint(
                page,
                Phrase::of(&[b"[", value_name, b"]"]).bytes(),
                colored,
            );
        }
    }

    pub fn help(description: &StageDescription, colored: bool) -> Page {
        let mut page = Page::new();
        page.add(description.about);
        page.add(b"\n\n");
        CommandLine::usage_into(&mut page, description, colored);
        page.byte(b'\n');
        if let Some((value_name, help)) = description.arguments {
            page.byte(b'\n');
            TerminalStyle::Header.paint(&mut page, b"Arguments:", colored);
            page.add(b"\n  ");
            TerminalStyle::Placeholder.paint(
                &mut page,
                Phrase::of(&[b"[", value_name, b"]"]).bytes(),
                colored,
            );
            page.add(b"  ");
            page.add(help);
            page.byte(b'\n');
        }
        let definitions = Definitions::of(description);
        let mut width = 0;
        let mut index = 0;
        while index < definitions.count() {
            let plain = CommandLine::option_width(definitions.get(index));
            if plain > width {
                width = plain;
            }
            index += 1;
        }
        page.byte(b'\n');
        TerminalStyle::Header.paint(&mut page, b"Options:", colored);
        page.byte(b'\n');
        let mut index = 0;
        while index < definitions.count() {
            let option = definitions.get(index);
            index += 1;
            page.add(b"  ");
            CommandLine::option_left(&mut page, option, colored);
            page.spaces(width - CommandLine::option_width(option));
            page.add(b"  ");
            page.add(option.help);
            if let Some(default) = CommandLine::default_of(description, option) {
                page.add(b" [default: ");
                page.add(default);
                page.byte(b']');
            }
            page.byte(b'\n');
        }
        if let Some(after) = description.after_help {
            page.byte(b'\n');
            page.add(after);
            page.byte(b'\n');
        }
        page
    }

    fn option_width(option: &OptionDefinition) -> usize {
        let mut width = 4 + 2 + option.long.len();
        if let Some(value_name) = option.value_name {
            width += 3 + value_name.len();
        }
        if option.repeated {
            width += 3;
        }
        width
    }

    fn option_left(page: &mut Page, option: &OptionDefinition, colored: bool) {
        match option.short {
            Some(short) => {
                TerminalStyle::Literal.paint(page, &[b'-', short], colored);
                page.add(b", ");
            }
            None => page.add(b"    "),
        }
        TerminalStyle::Literal.paint(page, Phrase::of(&[b"--", option.long]).bytes(), colored);
        if let Some(value_name) = option.value_name {
            page.byte(b' ');
            TerminalStyle::Placeholder.paint(
                page,
                Phrase::of(&[b"<", value_name, b">"]).bytes(),
                colored,
            );
        }
        if option.repeated {
            TerminalStyle::Literal.paint(page, b"...", colored);
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct OptionDefinition {
    pub default: Option<&'static [u8]>,
    pub help: &'static [u8],
    pub long: &'static [u8],
    pub repeated: bool,
    pub short: Option<u8>,
    pub value_name: Option<&'static [u8]>,
}

impl OptionDefinition {
    pub const BLANK: OptionDefinition = OptionDefinition::flag(b"", b"");

    pub const fn flag(long: &'static [u8], help: &'static [u8]) -> OptionDefinition {
        OptionDefinition {
            default: None,
            help,
            long,
            repeated: false,
            short: None,
            value_name: None,
        }
    }

    pub const fn value(
        long: &'static [u8],
        value_name: &'static [u8],
        help: &'static [u8],
    ) -> OptionDefinition {
        OptionDefinition {
            default: None,
            help,
            long,
            repeated: false,
            short: None,
            value_name: Some(value_name),
        }
    }

    #[must_use]
    pub const fn repeated(self) -> OptionDefinition {
        let mut definition = self;
        definition.repeated = true;
        definition
    }

    #[must_use]
    pub const fn with_default(self, default: &'static [u8]) -> OptionDefinition {
        let mut definition = self;
        definition.default = Some(default);
        definition
    }

    #[must_use]
    pub const fn with_short(self, short: u8) -> OptionDefinition {
        let mut definition = self;
        definition.short = Some(short);
        definition
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TerminalStyle {
    Emphasis,
    Error,
    Good,
    Header,
    Help,
    Literal,
    Note,
    Placeholder,
    Transient,
    Warning,
}

impl TerminalStyle {
    pub fn paint(self, page: &mut Page, text: &[u8], colored: bool) {
        if !colored || text.is_empty() {
            page.add(text);
            return;
        }
        page.add(self.select_graphic_rendition());
        page.add(text);
        page.add(b"\x1b[0m");
    }

    pub fn select_graphic_rendition(self) -> &'static [u8] {
        match self {
            TerminalStyle::Emphasis => b"\x1b[1m",
            TerminalStyle::Error => b"\x1b[1m\x1b[91m",
            TerminalStyle::Good | TerminalStyle::Header | TerminalStyle::Note => b"\x1b[1m\x1b[92m",
            TerminalStyle::Help | TerminalStyle::Literal | TerminalStyle::Transient => {
                b"\x1b[1m\x1b[96m"
            }
            TerminalStyle::Placeholder => b"\x1b[36m",
            TerminalStyle::Warning => b"\x1b[1m\x1b[33m",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Status {
    colored: bool,
    quiet: bool,
    verbose: bool,
}

impl Status {
    pub fn new(system: &System, quiet: bool, verbose: bool) -> Status {
        Status::with_color(system, quiet, verbose, Color::Automatic)
    }

    pub fn with_color(system: &System, quiet: bool, verbose: bool, color: Color) -> Status {
        Status {
            colored: color.enabled(system, File::ERROR),
            quiet,
            verbose,
        }
    }

    pub fn is_colored(&self) -> bool {
        self.colored
    }

    pub fn is_verbose(&self) -> bool {
        self.verbose
    }

    fn code(&self, page: &mut Page, error: &Error) {
        TerminalStyle::Error.paint(
            page,
            Phrase::of(&[b"error[", error.code, b"]"]).bytes(),
            self.colored,
        );
        page.add(b": ");
    }

    pub fn error(&self, system: &mut System, error: &Error) {
        let mut page = Page::new();
        self.code(&mut page, error);
        self.emphasize(&mut page, error.text());
        if let Some(help) = error.help() {
            page.add(b"\n  ");
            TerminalStyle::Help.paint(&mut page, b"help", self.colored);
            page.add(b": ");
            self.emphasize(&mut page, help);
        }
        Status::emit(system, &mut page);
    }

    pub fn usage_error(&self, system: &mut System, error: &Error, usage: &[u8]) {
        let mut page = Page::new();
        self.code(&mut page, error);
        page.add(error.text());
        page.byte(b'\n');
        if let Some(help) = error.help() {
            page.add(b"\n  ");
            TerminalStyle::Good.paint(&mut page, b"tip", self.colored);
            page.add(b": ");
            page.add(help);
            page.byte(b'\n');
        }
        page.byte(b'\n');
        page.add(usage);
        page.add(b"\n\nFor more information, try '");
        TerminalStyle::Literal.paint(&mut page, b"--help", self.colored);
        page.add(b"'.");
        Status::emit(system, &mut page);
    }

    pub fn plain(&self, system: &mut System, text: &[u8]) {
        let mut page = Page::new();
        page.add(text);
        Status::emit(system, &mut page);
    }

    pub fn status(&self, system: &mut System, verb: &[u8], text: &[u8]) {
        if self.verbose {
            self.line(system, TerminalStyle::Good, verb, text);
        }
    }

    pub fn waiting(&self, system: &mut System, text: &[u8]) {
        if self.verbose {
            self.line(system, TerminalStyle::Transient, b"Waiting", text);
        }
    }

    pub fn warning(&self, system: &mut System, text: &[u8]) {
        if !self.quiet {
            let mut page = Page::new();
            TerminalStyle::Warning.paint(&mut page, b"warning", self.colored);
            page.add(b": ");
            self.emphasize(&mut page, text);
            Status::emit(system, &mut page);
        }
    }

    fn line(&self, system: &mut System, style: TerminalStyle, verb: &[u8], text: &[u8]) {
        let mut padded = Phrase::new();
        let mut pad = verb.len();
        while pad < 12 {
            padded.byte(b' ');
            pad += 1;
        }
        padded.add(verb);
        let mut page = Page::new();
        style.paint(&mut page, padded.bytes(), self.colored);
        page.byte(b' ');
        page.add(text);
        Status::emit(system, &mut page);
    }

    fn emit(system: &mut System, page: &mut Page) {
        page.byte(b'\n');
        let _ = system.write(File::ERROR, page.bytes());
    }

    fn emphasize(&self, page: &mut Page, text: &[u8]) {
        if !self.colored {
            page.add(text);
            return;
        }
        let mut start = 0;
        let mut part = 0;
        let mut index = 0;
        while index <= text.len() {
            if index == text.len() || text[index] == b'`' {
                let piece = &text[start..index];
                if part % 2 == 1 {
                    TerminalStyle::Emphasis.paint(
                        page,
                        Phrase::of(&[b"`", piece, b"`"]).bytes(),
                        true,
                    );
                } else {
                    page.add(piece);
                }
                part += 1;
                start = index + 1;
            }
            index += 1;
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ExitStatus {
    TrapLoop,
    Firmware(u8),
    InputOutputFailed,
    Limit,
    InternalError,
    Refused,
    Success,
}

impl ExitStatus {
    pub fn code(&self) -> u8 {
        match self {
            ExitStatus::TrapLoop => 122,
            ExitStatus::Firmware(code) => {
                if *code > 120 {
                    120
                } else {
                    *code
                }
            }
            ExitStatus::InputOutputFailed => 123,
            ExitStatus::Limit => 121,
            ExitStatus::InternalError => 125,
            ExitStatus::Refused => 2,
            ExitStatus::Success => 0,
        }
    }
}
