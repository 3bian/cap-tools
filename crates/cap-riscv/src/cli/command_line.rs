// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::runtime::StageDescription;

use super::DEFINITIONS;
use super::Definitions;
use super::ExitStatus;
use super::FLAGS;
use super::OptionDefinition;
use super::POSITIONALS;
use super::Page;
use super::TerminalStyle;
use super::VALUES;
use super::VALUE_BYTES;
use super::similarity;
use super::too_long;

pub struct CommandLine {
    pub(super) flags: [(&'static [u8], usize); FLAGS],
    pub(super) flag_count: usize,
    pub(super) values: [(&'static [u8], usize, usize); VALUES],
    pub(super) value_total: usize,
    pub(super) explicit_values: usize,
    pub(super) positionals: [(usize, usize); POSITIONALS],
    pub(super) positional_total: usize,
    pub(super) bytes: [u8; VALUE_BYTES],
    pub(super) used: usize,
}

impl CommandLine {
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

    pub fn flag(&self, long: &[u8]) -> bool {
        self.count(long) > 0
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

    pub fn integer(&self, long: &[u8]) -> Result<Option<u64>, Error> {
        match self.value(long) {
            Some(text) => match CommandLine::parse_integer(long, text) {
                Ok(value) => Ok(Some(value)),
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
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

    pub fn positional(&self, index: usize) -> &[u8] {
        if index >= self.positional_total {
            return b"";
        }
        let (start, length) = self.positionals[index];
        &self.bytes[start..start + length]
    }

    pub fn positional_count(&self) -> usize {
        self.positional_total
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

    pub fn usage(description: &StageDescription, colored: bool) -> Page {
        let mut page = Page::new();
        CommandLine::usage_into(&mut page, description, colored);
        page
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

    pub(super) fn add_positional(&mut self, text: &[u8]) -> Result<(), Error> {
        if self.positional_total >= POSITIONALS {
            return Err(too_long());
        }
        let place = self.store(text)?;
        self.positionals[self.positional_total] = place;
        self.positional_total += 1;
        Ok(())
    }

    pub(super) fn add_value(&mut self, long: &'static [u8], text: &[u8]) -> Result<(), Error> {
        if self.value_total >= VALUES {
            return Err(too_long());
        }
        let (start, length) = self.store(text)?;
        self.values[self.value_total] = (long, start, length);
        self.value_total += 1;
        Ok(())
    }

    pub(super) fn count_flag(&mut self, long: &'static [u8]) -> Result<(), Error> {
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

    pub(super) fn default_of(
        description: &StageDescription,
        definition: &OptionDefinition,
    ) -> Option<&'static [u8]> {
        match description.default_of(definition.long) {
            Some(value) => Some(value),
            None => definition.default,
        }
    }

    pub(super) fn option_left(page: &mut Page, option: &OptionDefinition, colored: bool) {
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

    pub(super) fn option_width(option: &OptionDefinition) -> usize {
        let mut width = 4 + 2 + option.long.len();
        if let Some(value_name) = option.value_name {
            width += 3 + value_name.len();
        }
        if option.repeated {
            width += 3;
        }
        width
    }

    pub(super) fn store(&mut self, text: &[u8]) -> Result<(usize, usize), Error> {
        if self.used + text.len() > VALUE_BYTES {
            return Err(too_long());
        }
        let start = self.used;
        self.bytes[start..start + text.len()].copy_from_slice(text);
        self.used += text.len();
        Ok((start, text.len()))
    }

    pub(super) fn usage_into(page: &mut Page, description: &StageDescription, colored: bool) {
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
}
