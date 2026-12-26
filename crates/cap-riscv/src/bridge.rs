// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number;

use crate::cli;
use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::cli::similarity;
use crate::error::Error;
use crate::error::Phrase;
use crate::error::codes;
use crate::protocol::message::Messages;
use crate::protocol::message::PAYLOAD;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::stream;
use crate::protocol::stream::Line;
use crate::protocol::stream::MessageDecoder;

pub const PROGRAM: &[u8] = b"cap-riscv bridge";

pub const NAME: usize = 128;
pub const PINS: usize = 32;
pub const COMMAND_ARGUMENTS: usize = 320;
pub const COMMAND_BYTES: usize = 4096;
pub const I2C_BYTES: usize = 256;
pub const SPI_BURST: usize = PAYLOAD;
pub const SPI_BLOCK: usize = 4096;

pub const STACK: usize = 8 << 20;

pub const WATCH_SCRIPT: &[u8] = b"stdbuf -oL gpiomon \"$@\" & p=$!; read -r _; kill $p; wait $p";
pub const SET_SCRIPT: &[u8] = b"p=; while read -r v; do if [ -n \"$p\" ]; then kill $p; wait $p; fi; gpioset \"$@\" $v & p=$!; done; if [ -n \"$p\" ]; then kill $p; wait $p; fi";

pub const HELP: &[u8] = b"Connect a cap-riscv device to host GPIO, I2C or SPI\n\
\n\
Usage: cap-riscv bridge gpio CHIP [--out PIN=LINE]... [--in PIN=LINE]...\n\
                        [--bias BIAS] --channel NAME\n\
       cap-riscv bridge i2c BUS --channel NAME\n\
       cap-riscv bridge spi DEVICE --channel NAME\n\
\n\
cap-riscv starts it from a `program:` transport and adds `--channel NAME`:\n\
  --device gpio,io=program:cap-riscv bridge gpio gpiochip0 --out 0=17 --in 1=27\n\
  --device i2c,target=0x48,io=program:cap-riscv bridge i2c 1\n\
  --device spi,chip-select=0,io=program:cap-riscv bridge spi /dev/spidev0.0\n\
\n\
Options:\n\
      --out PIN=LINE   The guest's output pin PIN drives host line LINE\n\
      --in PIN=LINE    Host line LINE is the guest's input pin PIN\n\
      --bias BIAS      Input bias: as-is, disabled, pull-up, pull-down\n\
      --channel NAME   The device's channel (given by cap-riscv)\n\
      --color WHEN     Coloring: auto, always, never [default: auto]\n\
  -h, --help           Print help\n\
  -V, --version        Print version\n\
\n\
It runs gpioset, gpioget and gpiomon (libgpiod v2), i2ctransfer (i2c-tools),\n\
spi-config and spi-pipe (spi-tools), and stdbuf.\n";

const KINDS: &[&[u8]] = &[b"gpio", b"i2c", b"spi"];
const BIASES: &[&[u8]] = &[b"as-is", b"disabled", b"pull-up", b"pull-down"];
const OPTIONS: &[&[u8]] = &[
    b"--bias",
    b"--channel",
    b"--color",
    b"--help",
    b"--in",
    b"--out",
    b"--version",
];
const COLORS: &[&[u8]] = &[b"auto", b"always", b"never"];

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum BridgeKind {
    Gpio,
    I2c,
    Spi,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Pin {
    pub pin: u32,
    pub line: u32,
}

const NO_PIN: Pin = Pin { pin: 0, line: 0 };

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Text {
    bytes: [u8; NAME],
    length: usize,
}

impl Text {
    pub const EMPTY: Text = Text {
        bytes: [0; NAME],
        length: 0,
    };

    pub fn of(text: &[u8]) -> Text {
        let mut out = Text::EMPTY;
        while out.length < text.len() && out.length < NAME {
            out.bytes[out.length] = text[out.length];
            out.length += 1;
        }
        out
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Options {
    pub kind: BridgeKind,
    pub channel: Text,
    pub host: Text,
    pub outputs: [Pin; PINS],
    pub output_count: usize,
    pub inputs: [Pin; PINS],
    pub input_count: usize,
    pub bias: &'static [u8],
    pub color: Color,
    pub help: bool,
    pub version: bool,
}

fn refused(parts: &[&[u8]]) -> Error {
    Error::of(ExitStatus::Refused, parts)
}

fn unknown_option(given: &[u8]) -> Error {
    let error =
        refused(&[b"unexpected argument '", given, b"' found"]).with_code(codes::UNKNOWN_FLAG);
    match similarity::suggest(given, OPTIONS) {
        Some(option) => {
            error.with_help(Phrase::of(&[b"a similar argument exists: '", option, b"'"]).bytes())
        }
        None => error,
    }
}

pub fn parse_pin(option: &[u8], text: &[u8]) -> Result<Pin, Error> {
    let mut at = 0;
    while at < text.len() && text[at] != b'=' {
        at += 1;
    }
    let pin = if at < text.len() {
        number::parse_decimal(&text[..at], (PINS - 1) as u64)
    } else {
        None
    };
    let line = if at < text.len() {
        number::parse_decimal(&text[at + 1..], u32::MAX as u64)
    } else {
        None
    };
    match (pin, line) {
        (Some(pin), Some(line)) => Ok(Pin { pin: pin as u32, line: line as u32 }),
        _ => Err(refused(&[b"invalid value '", text, b"' for '", option, b" PIN=LINE'"])
            .with_help(b"PIN is the guest's pin, 0 to 31, and LINE the host line's offset, as `--out 0=17`")),
    }
}

fn find_pin(pins: &[Pin; PINS], count: usize, pin: u32) -> Option<u32> {
    let mut index = 0;
    while index < count {
        if pins[index].pin == pin {
            return Some(pins[index].line);
        }
        index += 1;
    }
    None
}

fn find_line(pins: &[Pin; PINS], count: usize, line: u32) -> Option<u32> {
    let mut index = 0;
    while index < count {
        if pins[index].line == line {
            return Some(pins[index].pin);
        }
        index += 1;
    }
    None
}

impl Options {
    pub fn parse(arguments: &[&[u8]]) -> Result<Options, Error> {
        let mut options = Options {
            kind: BridgeKind::Gpio,
            channel: Text::EMPTY,
            host: Text::EMPTY,
            outputs: [NO_PIN; PINS],
            output_count: 0,
            inputs: [NO_PIN; PINS],
            input_count: 0,
            bias: b"as-is",
            color: Color::Automatic,
            help: false,
            version: false,
        };
        let mut kind: Option<&[u8]> = None;
        let mut host: Option<&[u8]> = None;
        let mut channel: Option<&[u8]> = None;
        let mut index = 0;
        while index < arguments.len() {
            let argument = arguments[index];
            index += 1;
            if argument == b"-h" || argument == b"--help" {
                options.help = true;
                continue;
            }
            if argument == b"-V" || argument == b"--version" {
                options.version = true;
                continue;
            }
            if argument.starts_with(b"-") {
                let mut at = 0;
                while at < argument.len() && argument[at] != b'=' {
                    at += 1;
                }
                let name = &argument[..at];
                if name != b"--out"
                    && name != b"--in"
                    && name != b"--bias"
                    && name != b"--channel"
                    && name != b"--color"
                {
                    return Err(unknown_option(name));
                }
                let value: &[u8] = if at < argument.len() {
                    &argument[at + 1..]
                } else if index < arguments.len() {
                    index += 1;
                    arguments[index - 1]
                } else {
                    return Err(refused(&[
                        b"a value is required for '",
                        name,
                        b"' but none was supplied",
                    ]));
                };
                if name == b"--channel" {
                    channel = Some(value);
                } else if name == b"--color" {
                    match Color::parse(value) {
                        Some(c) => options.color = c,
                        None => return Err(similarity::refuse_value(b"color", value, COLORS)),
                    }
                } else if name == b"--bias" {
                    let mut found: Option<&'static [u8]> = None;
                    let mut choice = 0;
                    while choice < BIASES.len() {
                        if BIASES[choice] == value {
                            found = Some(BIASES[choice]);
                        }
                        choice += 1;
                    }
                    match found {
                        Some(bias) => options.bias = bias,
                        None => return Err(similarity::refuse_value(b"bias", value, BIASES)),
                    }
                } else {
                    let pin = parse_pin(name, value)?;
                    let taken = find_pin(&options.outputs, options.output_count, pin.pin).is_some()
                        || find_pin(&options.inputs, options.input_count, pin.pin).is_some();
                    let busy = find_line(&options.outputs, options.output_count, pin.line)
                        .is_some()
                        || find_line(&options.inputs, options.input_count, pin.line).is_some();
                    if taken {
                        return Err(refused(&[
                            b"pin ",
                            number_text(pin.pin as u64).bytes(),
                            b" is mapped twice",
                        ]));
                    }
                    if busy {
                        return Err(refused(&[b"host line ", number_text(pin.line as u64).bytes(), b" is mapped twice"])
                            .with_help(b"a host line is either an output (`--out`) or an input (`--in`), as only one tool can hold it"));
                    }
                    if name == b"--out" {
                        if options.output_count == PINS {
                            return Err(refused(&[b"too many `--out` pins"]));
                        }
                        options.outputs[options.output_count] = pin;
                        options.output_count += 1;
                    } else {
                        if options.input_count == PINS {
                            return Err(refused(&[b"too many `--in` pins"]));
                        }
                        options.inputs[options.input_count] = pin;
                        options.input_count += 1;
                    }
                }
                continue;
            }
            if kind.is_none() {
                kind = Some(argument);
            } else if host.is_none() {
                host = Some(argument);
            } else {
                return Err(refused(&[b"unexpected argument '", argument, b"' found"]));
            }
        }
        if options.help || options.version {
            return Ok(options);
        }
        let kind = match kind {
            Some(kind) => kind,
            None => {
                return Err(refused(&[b"the device kind is missing"])
                    .with_help(b"give `gpio CHIP`, `i2c BUS` or `spi DEVICE`"));
            }
        };
        options.kind = if kind == b"gpio" {
            BridgeKind::Gpio
        } else if kind == b"i2c" {
            BridgeKind::I2c
        } else if kind == b"spi" {
            BridgeKind::Spi
        } else {
            return Err(similarity::refuse_value(b"kind", kind, KINDS));
        };
        let host = match host {
            Some(host) => host,
            None => {
                let what: &[u8] = match options.kind {
                    BridgeKind::Gpio => b"the GPIO chip (as `gpiochip0`) is missing",
                    BridgeKind::I2c => b"the I2C bus (as `1` or `/dev/i2c-1`) is missing",
                    BridgeKind::Spi => b"the SPI device (as `/dev/spidev0.0`) is missing",
                };
                return Err(refused(&[what]));
            }
        };
        if host.len() > NAME {
            return Err(refused(&[b"`", host, b"` is too long"]));
        }
        let prefix: &[u8] = b"/dev/i2c-";
        options.host = if options.kind == BridgeKind::I2c && host.starts_with(prefix) {
            Text::of(&host[prefix.len()..])
        } else {
            Text::of(host)
        };
        if options.kind == BridgeKind::I2c
            && number::parse_decimal(options.host.bytes(), u32::MAX as u64).is_none()
        {
            return Err(refused(&[b"`", host, b"` is not an I2C bus"])
                .with_help(b"give its number, as `1`, or `/dev/i2c-1`"));
        }
        let pins = options.output_count + options.input_count;
        if options.kind == BridgeKind::Gpio && pins == 0 {
            return Err(refused(&[b"no pin is mapped"])
                .with_help(b"give `--out PIN=LINE` or `--in PIN=LINE`"));
        }
        if options.kind != BridgeKind::Gpio && pins > 0 {
            return Err(refused(&[b"`--out` and `--in` are for `gpio`"]));
        }
        let channel = match channel {
            Some(channel) => channel,
            None => {
                return Err(refused(&[b"`--channel NAME` is missing"])
                    .with_help(b"cap-riscv adds it when it starts the bridge from `program:`"));
            }
        };
        if channel.is_empty() || channel.len() > NAME {
            return Err(refused(&[b"`--channel` needs a name of 1 to 128 bytes"]));
        }
        options.channel = Text::of(channel);
        Ok(options)
    }

    pub fn output_line(&self, pin: u32) -> Option<u32> {
        find_pin(&self.outputs, self.output_count, pin)
    }

    pub fn input_pin(&self, line: u32) -> Option<u32> {
        find_line(&self.inputs, self.input_count, line)
    }
}

fn number_text(value: u64) -> crate::error::Number {
    crate::error::Number::of(value)
}

#[derive(Clone, Copy)]
pub struct Command {
    bytes: [u8; COMMAND_BYTES],
    ends: [usize; COMMAND_ARGUMENTS],
    count: usize,
    pub overflowed: bool,
}

impl Command {
    pub fn new(program: &[u8]) -> Command {
        let mut command = Command {
            bytes: [0; COMMAND_BYTES],
            ends: [0; COMMAND_ARGUMENTS],
            count: 0,
            overflowed: false,
        };
        command.push(program);
        command
    }

    pub fn push(&mut self, argument: &[u8]) {
        self.push_parts(&[argument]);
    }

    pub fn push_parts(&mut self, parts: &[&[u8]]) {
        if self.count == COMMAND_ARGUMENTS {
            self.overflowed = true;
            return;
        }
        let mut end = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        };
        let mut part = 0;
        while part < parts.len() {
            let text = parts[part];
            if end + text.len() > COMMAND_BYTES {
                self.overflowed = true;
                return;
            }
            let mut index = 0;
            while index < text.len() {
                self.bytes[end] = text[index];
                end += 1;
                index += 1;
            }
            part += 1;
        }
        self.ends[self.count] = end;
        self.count += 1;
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start..self.ends[index]]
    }

    pub fn program(&self) -> &[u8] {
        self.get(0)
    }

    pub fn arguments<'a>(&'a self, list: &mut [&'a [u8]; COMMAND_ARGUMENTS]) -> usize {
        let mut index = 1;
        while index < self.count {
            list[index - 1] = self.get(index);
            index += 1;
        }
        if self.count == 0 { 0 } else { self.count - 1 }
    }

    pub fn is(&self, expected: &[&[u8]]) -> bool {
        if expected.len() != self.count {
            return false;
        }
        let mut index = 0;
        while index < self.count {
            if self.get(index) != expected[index] {
                return false;
            }
            index += 1;
        }
        true
    }
}

pub fn hex_byte(value: u8, out: &mut [u8; 4]) -> &[u8] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    out[0] = b'0';
    out[1] = b'x';
    out[2] = DIGITS[(value >> 4) as usize];
    out[3] = DIGITS[(value & 15) as usize];
    &out[..]
}

fn decimal_into(value: u64, out: &mut [u8; 24]) -> &[u8] {
    let length = number::decimal(value, out);
    &out[..length]
}

pub fn gpio_set_command(options: &Options) -> Command {
    let mut command = Command::new(b"sh");
    command.push(b"-c");
    command.push(SET_SCRIPT);
    command.push(b"sh");
    command.push(b"-c");
    command.push(options.host.bytes());
    command
}

pub fn gpio_levels_line(options: &Options, levels: u32, out: &mut Phrase) {
    out.clear();
    let mut index = 0;
    while index < options.output_count {
        let pin = options.outputs[index];
        if index > 0 {
            out.byte(b' ');
        }
        out.decimal(pin.line as u64);
        out.byte(b'=');
        out.byte(if (levels >> pin.pin) & 1 == 1 {
            b'1'
        } else {
            b'0'
        });
        index += 1;
    }
    out.byte(b'\n');
}

pub fn gpio_out(options: &Options, messages: &Messages, slot: u16, levels: &mut u32) -> bool {
    if !messages.kind(slot).is(b"out") {
        return false;
    }
    let before = *levels;
    let count = messages.count(slot);
    let mut index = 0;
    while index < count {
        let field = messages.field(slot, index);
        index += 1;
        let pin = match number::parse_decimal(field.name.as_bytes(), (PINS - 1) as u64) {
            Some(pin) => pin as u32,
            None => continue,
        };
        if options.output_line(pin).is_none() {
            continue;
        }
        let high = match field.value {
            Value::Integer(level) => level != 0,
            Value::Boolean(level) => level,
            _ => continue,
        };
        if high {
            *levels |= 1 << pin;
        } else {
            *levels &= !(1 << pin);
        }
    }
    *levels != before
}

pub fn gpio_get_command(options: &Options) -> Command {
    let mut command = Command::new(b"gpioget");
    command.push(b"--numeric");
    command.push(b"-c");
    command.push(options.host.bytes());
    if options.bias != b"as-is" {
        command.push(b"-b");
        command.push(options.bias);
    }
    let mut digits = [0u8; 24];
    let mut index = 0;
    while index < options.input_count {
        command.push(decimal_into(options.inputs[index].line as u64, &mut digits));
        index += 1;
    }
    command
}

pub fn gpio_watch_command(options: &Options) -> Command {
    let mut command = Command::new(b"sh");
    command.push(b"-c");
    command.push(WATCH_SCRIPT);
    command.push(b"sh");
    command.push(b"-c");
    command.push(options.host.bytes());
    command.push(b"-e");
    command.push(b"both");
    if options.bias != b"as-is" {
        command.push(b"-b");
        command.push(options.bias);
    }
    command.push(b"-F");
    command.push(b"%o %e");
    let mut digits = [0u8; 24];
    let mut index = 0;
    while index < options.input_count {
        command.push(decimal_into(options.inputs[index].line as u64, &mut digits));
        index += 1;
    }
    command
}

pub fn parse_gpioget(options: &Options, text: &[u8]) -> Option<u32> {
    let mut levels = 0u32;
    let mut seen = 0;
    let mut at = 0;
    while at < text.len() {
        let byte = text[at];
        at += 1;
        if byte == b' ' || byte == b'\t' || byte == b'\n' || byte == b'\r' {
            continue;
        }
        if seen == options.input_count || (byte != b'0' && byte != b'1') {
            return None;
        }
        if at < text.len()
            && text[at] != b' '
            && text[at] != b'\t'
            && text[at] != b'\n'
            && text[at] != b'\r'
        {
            return None;
        }
        if byte == b'1' {
            levels |= 1 << options.inputs[seen].pin;
        }
        seen += 1;
    }
    if seen == options.input_count {
        Some(levels)
    } else {
        None
    }
}

pub fn parse_gpiomon_line(text: &[u8]) -> Option<(u32, bool)> {
    let mut end = text.len();
    while end > 0 && (text[end - 1] == b'\r' || text[end - 1] == b' ') {
        end -= 1;
    }
    let text = &text[..end];
    let mut at = 0;
    while at < text.len() && text[at] != b' ' {
        at += 1;
    }
    if at + 1 >= text.len() {
        return None;
    }
    let line = number::parse_decimal(&text[..at], u32::MAX as u64)?;
    let edge = &text[at + 1..];
    if edge == b"1" {
        Some((line as u32, true))
    } else if edge == b"2" {
        Some((line as u32, false))
    } else {
        None
    }
}

pub fn gpio_in(options: &Options, messages: &mut Messages, levels: u32, mask: u32) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Next, options.channel.bytes(), b"in");
    let mut names: [[u8; 2]; PINS] = [[0; 2]; PINS];
    let mut lengths = [0usize; PINS];
    let mut pins = [0u32; PINS];
    let mut count = 0;
    let mut pin = 0u32;
    while (pin as usize) < PINS {
        if mask & (1 << pin) != 0 {
            let mut digits = [0u8; 24];
            let length = number::decimal(pin as u64, &mut digits);
            names[count][0] = digits[0];
            names[count][1] = digits[1];
            lengths[count] = length;
            pins[count] = pin;
            count += 1;
        }
        pin += 1;
    }
    let mut index = 1;
    while index < count {
        let mut at = index;
        while at > 0 && greater(&names[at - 1][..lengths[at - 1]], &names[at][..lengths[at]]) {
            names.swap(at - 1, at);
            lengths.swap(at - 1, at);
            pins.swap(at - 1, at);
            at -= 1;
        }
        index += 1;
    }
    let mut index = 0;
    while index < count {
        let level = ((levels >> pins[index]) & 1) as u64;
        messages.integer(slot, &names[index][..lengths[index]], level);
        index += 1;
    }
    slot
}

fn greater(a: &[u8], b: &[u8]) -> bool {
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] > b[index];
        }
        index += 1;
    }
    a.len() > b.len()
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct I2cRequest {
    pub target: u16,
    pub read: usize,
}

pub fn i2c_target(channel: &[u8]) -> Result<u16, Error> {
    let mut at = channel.len();
    while at >= 3 {
        if &channel[at - 3..at] == b"/0x" {
            break;
        }
        at -= 1;
    }
    if at < 3 {
        return Err(Error::message(
            Phrase::of(&[b"`", channel, b"` names no I2C target (`CHANNEL/0xNN`)"]).bytes(),
        ));
    }
    let digits = &channel[at..];
    if digits.len() == 3 {
        return Err(Error::not_built(b"a 10-bit I2C target through i2ctransfer"));
    }
    if digits.len() != 2 {
        return Err(Error::message(
            Phrase::of(&[b"`", channel, b"` names no I2C target (`CHANNEL/0xNN`)"]).bytes(),
        ));
    }
    let mut target: u16 = 0;
    let mut index = 0;
    while index < 2 {
        let byte = digits[index];
        let value = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => {
                return Err(Error::message(
                    Phrase::of(&[b"`", channel, b"` names no I2C target"]).bytes(),
                ));
            }
        };
        target = (target << 4) | value as u16;
        index += 1;
    }
    Ok(target)
}

pub fn i2c_command(
    options: &Options,
    messages: &Messages,
    slot: u16,
    command: &mut Command,
) -> Result<Option<I2cRequest>, Error> {
    let kind = messages.kind(slot);
    let writes = kind.is(b"write") || kind.is(b"write-read");
    let reads = kind.is(b"read") || kind.is(b"write-read");
    if !writes && !reads {
        return Ok(None);
    }
    let channel = messages.channel(slot);
    let target = i2c_target(channel.as_bytes())?;
    let mut bytes = [0u8; I2C_BYTES];
    let mut length = 0;
    if writes {
        let given = match messages.length_of(slot, b"bytes") {
            Some(given) => given,
            None => {
                return Err(Error::message(
                    Phrase::of(&[
                        b"`",
                        kind.as_bytes(),
                        b"` on `",
                        channel.as_bytes(),
                        b"` has no `:bytes`",
                    ])
                    .bytes(),
                ));
            }
        };
        if given > I2C_BYTES {
            return Err(Error::message(
                Phrase::of(&[
                    b"an I2C write of ",
                    number_text(given as u64).bytes(),
                    b" bytes is over the bridge's 256",
                ])
                .bytes(),
            ));
        }
        length = match messages.bytes_of(slot, b"bytes", &mut bytes) {
            Some(length) => length,
            None => 0,
        };
    }
    let mut count = 0;
    if reads {
        count = match messages.integer_of(slot, b"count") {
            Some(count) => count as usize,
            None => {
                return Err(Error::message(
                    Phrase::of(&[
                        b"`",
                        kind.as_bytes(),
                        b"` on `",
                        channel.as_bytes(),
                        b"` has no `:count`",
                    ])
                    .bytes(),
                ));
            }
        };
        if count > I2C_BYTES {
            return Err(Error::message(
                Phrase::of(&[
                    b"an I2C read of ",
                    number_text(count as u64).bytes(),
                    b" bytes is over the bridge's 256",
                ])
                .bytes(),
            ));
        }
    }
    *command = Command::new(b"i2ctransfer");
    command.push(b"-y");
    command.push(options.host.bytes());
    let mut address = [0u8; 4];
    let address = hex_byte(target as u8, &mut address);
    let mut digits = [0u8; 24];
    if writes {
        command.push_parts(&[
            b"w",
            decimal_into(length as u64, &mut digits),
            b"@",
            address,
        ]);
        let mut index = 0;
        while index < length {
            let mut text = [0u8; 4];
            command.push(hex_byte(bytes[index], &mut text));
            index += 1;
        }
        if reads {
            command.push_parts(&[b"r", decimal_into(count as u64, &mut digits)]);
        }
    } else {
        command.push_parts(&[b"r", decimal_into(count as u64, &mut digits), b"@", address]);
    }
    Ok(Some(I2cRequest {
        target,
        read: count,
    }))
}

pub fn parse_i2ctransfer(text: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    let mut count = 0;
    let mut at = 0;
    while at < text.len() {
        let byte = text[at];
        if byte == b' ' || byte == b'\t' || byte == b'\n' || byte == b'\r' {
            at += 1;
            continue;
        }
        let start = at;
        while at < text.len()
            && text[at] != b' '
            && text[at] != b'\t'
            && text[at] != b'\n'
            && text[at] != b'\r'
        {
            at += 1;
        }
        let word = &text[start..at];
        let value = if word.len() == 4 && word[0] == b'0' && (word[1] == b'x' || word[1] == b'X') {
            match (hex_digit(word[2]), hex_digit(word[3])) {
                (Some(high), Some(low)) => Some(high << 4 | low),
                _ => None,
            }
        } else {
            None
        };
        let value = match value {
            Some(value) => value,
            None => {
                return Err(Error::message(
                    Phrase::of(&[b"i2ctransfer printed `", word, b"`, not a byte as `0x1f`"])
                        .bytes(),
                ));
            }
        };
        if count == out.len() {
            return Err(Error::message(
                b"i2ctransfer printed more bytes than were read",
            ));
        }
        out[count] = value;
        count += 1;
    }
    Ok(count)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn answer(messages: &mut Messages, channel: &[u8], kind: &[u8], bytes: Option<&[u8]>) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Next, channel, kind);
    if let Some(bytes) = bytes {
        messages.bytes(slot, b"bytes", bytes);
    }
    slot
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct SpiSettings {
    pub mode: u64,
    pub least_significant_first: bool,
    pub speed: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum SpiStep {
    Nothing,
    Send,
    Answer { tail: usize },
}

pub struct SpiBurst {
    pub bytes: [u8; SPI_BURST],
    pub length: usize,
    pub wanted: SpiSettings,
    pub applied: Option<SpiSettings>,
}

fn flag(messages: &Messages, slot: u16, name: &[u8]) -> Option<bool> {
    match messages.find(slot, name) {
        Some(Value::Integer(value)) => Some(value != 0),
        Some(Value::Boolean(value)) => Some(value),
        _ => None,
    }
}

impl SpiBurst {
    pub fn new() -> SpiBurst {
        SpiBurst {
            bytes: [0; SPI_BURST],
            length: 0,
            wanted: SpiSettings {
                mode: 0,
                least_significant_first: false,
                speed: 0,
            },
            applied: None,
        }
    }

    pub fn would_overflow(&self, more: usize) -> bool {
        self.length > 0 && self.length + more > SPI_BURST
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) -> Result<SpiStep, Error> {
        let kind = messages.kind(slot);
        if kind.is(b"select") {
            let active = match flag(messages, slot, b"active") {
                Some(active) => active,
                None => return Err(Error::message(b"an SPI `select` has no `:active`")),
            };
            if active {
                if let Some(mode) = messages.integer_of(slot, b"mode") {
                    self.wanted.mode = mode & 3;
                }
                if let Some(first) = flag(messages, slot, b"least-significant-first") {
                    self.wanted.least_significant_first = first;
                }
                if let Some(speed) = messages.integer_of(slot, b"speed") {
                    self.wanted.speed = speed;
                }
                return Ok(SpiStep::Nothing);
            }
            return Ok(if self.length > 0 {
                SpiStep::Send
            } else {
                SpiStep::Nothing
            });
        }
        if !kind.is(b"data") {
            return Ok(SpiStep::Nothing);
        }
        let (start, length) = match messages.find(slot, b"bytes") {
            Some(Value::Bytes { start, length }) => (start, length as usize),
            _ => return Err(Error::message(b"an SPI `data` has no `:bytes`")),
        };
        if self.length + length > SPI_BURST {
            return Err(Error::message(b"an SPI burst over the bridge's buffer"));
        }
        let got = messages.payload(
            slot,
            start,
            length as u32,
            0,
            &mut self.bytes[self.length..],
        );
        self.length += got;
        let reply = match flag(messages, slot, b"reply") {
            Some(reply) => reply,
            None => false,
        };
        Ok(if reply {
            SpiStep::Answer { tail: got }
        } else {
            SpiStep::Nothing
        })
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn config_command(&self, options: &Options) -> Option<Command> {
        if self.applied == Some(self.wanted) {
            return None;
        }
        let mut command = Command::new(b"spi-config");
        command.push(b"-d");
        command.push(options.host.bytes());
        let mut digits = [0u8; 24];
        command.push(b"-m");
        command.push(decimal_into(self.wanted.mode, &mut digits));
        command.push(b"-l");
        command.push(if self.wanted.least_significant_first {
            b"1"
        } else {
            b"0"
        });
        if self.wanted.speed > 0 {
            command.push(b"-s");
            command.push(decimal_into(self.wanted.speed, &mut digits));
        }
        Some(command)
    }
}

pub fn spi_block(length: usize) -> usize {
    if length <= SPI_BLOCK {
        return length;
    }
    let mut block = SPI_BLOCK;
    while block > 1 && !length.is_multiple_of(block) {
        block -= 1;
    }
    block
}

pub fn spi_pipe_command(options: &Options, length: usize) -> Command {
    let block = spi_block(length);
    let mut command = Command::new(b"spi-pipe");
    command.push(b"-d");
    command.push(options.host.bytes());
    let mut digits = [0u8; 24];
    command.push(b"-b");
    command.push(decimal_into(block as u64, &mut digits));
    command.push(b"-n");
    command.push(decimal_into((length / block) as u64, &mut digits));
    command
}

fn run_child(
    system: &mut System,
    command: &Command,
    input: &[u8],
    output: &mut [u8],
) -> Result<(i32, usize), Error> {
    if command.overflowed {
        return Err(Error::internal(
            Phrase::of(&[
                b"the command line for `",
                command.program(),
                b"` is too long",
            ])
            .bytes(),
        ));
    }
    let mut list: [&[u8]; COMMAND_ARGUMENTS] = [b""; COMMAND_ARGUMENTS];
    let count = command.arguments(&mut list);
    let file = match system.spawn_piped(command.program(), &list[..count], &[]) {
        Ok(file) => file,
        Err(code) => return Err(started(command.program(), code)),
    };
    if !input.is_empty()
        && let Err(code) = system.write(file, input)
    {
        let _ = system.finish_child(file);
        return Err(Error::from_output(code));
    }
    let mut got = 0;
    while got < output.len() {
        match system.read(file, &mut output[got..]) {
            Ok(0) => break,
            Ok(read) => got += read,
            Err(_) => break,
        }
    }
    match system.finish_child(file) {
        Ok(status) => Ok((status, got)),
        Err(code) => Err(started(command.program(), code)),
    }
}

fn start_child(system: &mut System, command: &Command) -> Result<File, Error> {
    let mut list: [&[u8]; COMMAND_ARGUMENTS] = [b""; COMMAND_ARGUMENTS];
    let count = command.arguments(&mut list);
    match system.spawn_piped(command.program(), &list[..count], &[]) {
        Ok(file) => Ok(file),
        Err(code) => Err(started(command.program(), code)),
    }
}

fn started(program: &[u8], code: i32) -> Error {
    let mut number = crate::error::Number::new();
    number.signed(i64::from(code));
    Error::input(
        Phrase::of(&[
            b"`",
            program,
            b"` could not be run (error ",
            number.bytes(),
            b")",
        ])
        .bytes(),
    )
    .with_help(b"the bridge needs libgpiod v2's tools, i2c-tools or spi-tools on PATH")
}

fn send(
    system: &mut System,
    messages: &mut Messages,
    line: &mut Line,
    slot: u16,
) -> Result<(), Error> {
    line.clear();
    stream::encode(messages, slot, line);
    messages.free(slot);
    let mut chunk = [0u8; 4096];
    let mut at = 0;
    loop {
        let got = line.read(at, &mut chunk);
        if got == 0 {
            return Ok(());
        }
        if let Err(code) = system.write(File::OUTPUT, &chunk[..got]) {
            return Err(Error::from_output(code));
        }
        at += got;
    }
}

struct Bridge {
    options: Options,
    messages: Messages,
    line: Line,
    levels: u32,
    setter: Option<File>,
    watcher: Option<File>,
    watched: [u8; 256],
    watched_length: usize,
    inputs: u32,
}

fn write_help(system: &mut System, colored: bool) {
    if !colored {
        let _ = system.write(File::OUTPUT, HELP);
        return;
    }
    let mut page = cli::Page::new();
    page.add(b"Connect a cap-riscv device to host GPIO, I2C or SPI\n\n");
    cli::TerminalStyle::Header.paint(&mut page, b"Usage:", true);
    page.add(b" ");
    cli::TerminalStyle::Literal.paint(&mut page, b"cap-riscv bridge", true);
    page.add(
        b" gpio CHIP [--out PIN=LINE]... [--in PIN=LINE]...\n                        [--bias BIAS] --channel NAME\n       ",
    );
    cli::TerminalStyle::Literal.paint(&mut page, b"cap-riscv bridge", true);
    page.add(b" i2c BUS --channel NAME\n       ");
    cli::TerminalStyle::Literal.paint(&mut page, b"cap-riscv bridge", true);
    page.add(b" spi DEVICE --channel NAME\n\ncap-riscv starts it from a `program:` transport and adds `--channel NAME`:\n  --device gpio,io=program:cap-riscv bridge gpio gpiochip0 --out 0=17 --in 1=27\n  --device i2c,target=0x48,io=program:cap-riscv bridge i2c 1\n  --device spi,chip-select=0,io=program:cap-riscv bridge spi /dev/spidev0.0\n\n");
    cli::TerminalStyle::Header.paint(&mut page, b"Options:", true);
    page.add(b"\n      ");
    cli::TerminalStyle::Literal.paint(&mut page, b"--out", true);
    page.add(b" PIN=LINE   The guest's output pin PIN drives host line LINE\n      ");
    cli::TerminalStyle::Literal.paint(&mut page, b"--in", true);
    page.add(b" PIN=LINE    Host line LINE is the guest's input pin PIN\n      ");
    cli::TerminalStyle::Literal.paint(&mut page, b"--bias", true);
    page.add(b" BIAS      Input bias: as-is, disabled, pull-up, pull-down\n      ");
    cli::TerminalStyle::Literal.paint(&mut page, b"--channel", true);
    page.add(b" NAME   The device's channel (given by cap-riscv)\n      ");
    cli::TerminalStyle::Literal.paint(&mut page, b"--color", true);
    page.add(b" WHEN     Coloring: auto, always, never [default: auto]\n  ");
    cli::TerminalStyle::Literal.paint(&mut page, b"-h, --help", true);
    page.add(b"           Print help\n  ");
    cli::TerminalStyle::Literal.paint(&mut page, b"-V, --version", true);
    page.add(b"        Print version\n\nIt runs gpioset, gpioget and gpiomon (libgpiod v2), i2ctransfer (i2c-tools),\nspi-config and spi-pipe (spi-tools), and stdbuf.\n");
    let _ = system.write(File::OUTPUT, page.bytes());
}

pub fn run(system: &mut System, arguments: &[&[u8]]) -> i32 {
    let color = cli::scan_color(arguments);
    let printer = Status::with_color(system, false, false, color);
    let options = match Options::parse(arguments) {
        Ok(options) => options,
        Err(error) => {
            printer.usage_error(
                system,
                &error,
                b"Usage: cap-riscv bridge gpio|i2c|spi HOST [OPTIONS] --channel NAME",
            );
            return i32::from(error.status.code());
        }
    };
    if options.help {
        write_help(system, options.color.enabled(system, File::OUTPUT));
        return 0;
    }
    if options.version {
        let line = Phrase::of(&[PROGRAM, b" ", cli::VERSION, b"\n"]);
        let _ = system.write(File::OUTPUT, line.bytes());
        return 0;
    }
    match serve(system, &printer, options) {
        Ok(()) => 0,
        Err(error) => {
            printer.error(system, &error);
            i32::from(error.status.code())
        }
    }
}

pub fn main(system: &mut System) -> i32 {
    let mut store = cli::ArgumentStore::new();
    store.load(system);
    let mut list: [&[u8]; cli::ARGUMENTS] = [b""; cli::ARGUMENTS];
    let count = store.list(&mut list);
    run(system, &list[..count])
}

fn serve(system: &mut System, printer: &Status, options: Options) -> Result<(), Error> {
    let mut bridge = Bridge {
        options,
        messages: Messages::create()?,
        line: Line::create()?,
        levels: 0,
        setter: None,
        watcher: None,
        watched: [0; 256],
        watched_length: 0,
        inputs: 0,
    };
    let mut decoder = MessageDecoder::create()?;
    let mut burst = SpiBurst::new();
    let outcome = serve_with(system, printer, &mut bridge, &mut decoder, &mut burst);
    if let Some(file) = bridge.setter {
        system.close(file);
    }
    if let Some(file) = bridge.watcher {
        system.close(file);
    }
    decoder.release();
    bridge.line.release();
    bridge.messages.release();
    outcome
}

fn serve_with(
    system: &mut System,
    printer: &Status,
    bridge: &mut Bridge,
    decoder: &mut MessageDecoder,
    burst: &mut SpiBurst,
) -> Result<(), Error> {
    if bridge.options.kind == BridgeKind::Gpio {
        start_gpio(system, bridge)?;
    }
    let mut chunk = [0u8; 4096];
    loop {
        let mut files = [File::INPUT; 2];
        let mut count = 1;
        if let Some(watcher) = bridge.watcher {
            files[1] = watcher;
            count = 2;
        }
        let mut ready = [false; 2];
        if let Err(code) = system.poll(&files[..count], &mut ready, u64::MAX) {
            return Err(Error::from_input(code));
        }
        if count == 2 && ready[1] {
            watch(system, printer, bridge)?;
        }
        if !ready[0] {
            continue;
        }
        let got = match system.read(File::INPUT, &mut chunk) {
            Ok(got) => got,
            Err(code) => return Err(Error::from_input(code)),
        };
        if got > 0
            && let Err(error) = decoder.push(&chunk[..got])
        {
            printer.error(system, &error);
            decoder.restart();
        }
        loop {
            let next = if got == 0 {
                decoder.finish(&mut bridge.messages)
            } else {
                decoder.next(&mut bridge.messages)
            };
            match next {
                Ok(Some(slot)) => {
                    let handled = handle(system, printer, bridge, burst, slot);
                    bridge.messages.free(slot);
                    handled?;
                }
                Ok(None) => break,
                Err(error) => printer.error(system, &error),
            }
        }
        if got == 0 {
            if bridge.options.kind == BridgeKind::Spi && burst.length > 0 {
                spi_send(system, printer, bridge, burst, None)?;
            }
            return Ok(());
        }
    }
}

fn start_gpio(system: &mut System, bridge: &mut Bridge) -> Result<(), Error> {
    if bridge.options.output_count > 0 {
        let file = start_child(system, &gpio_set_command(&bridge.options))?;
        bridge.setter = Some(file);
        let mut text = Phrase::new();
        gpio_levels_line(&bridge.options, 0, &mut text);
        if let Err(code) = system.write(file, text.bytes()) {
            return Err(Error::from_output(code));
        }
    }
    if bridge.options.input_count > 0 {
        let mut output = [0u8; 512];
        let (status, got) =
            run_child(system, &gpio_get_command(&bridge.options), b"", &mut output)?;
        if status != 0 {
            return Err(Error::input(b"gpioget could not read the input lines")
                .with_help(b"its own message above says why"));
        }
        let levels = match parse_gpioget(&bridge.options, &output[..got]) {
            Some(levels) => levels,
            None => {
                return Err(Error::message(
                    Phrase::of(&[
                        b"gpioget printed `",
                        trimmed(&output[..got]),
                        b"`, not one 0 or 1 per line",
                    ])
                    .bytes(),
                ));
            }
        };
        bridge.inputs = levels;
        let mut mask = 0u32;
        let mut index = 0;
        while index < bridge.options.input_count {
            mask |= 1 << bridge.options.inputs[index].pin;
            index += 1;
        }
        let slot = gpio_in(&bridge.options, &mut bridge.messages, levels, mask);
        send(system, &mut bridge.messages, &mut bridge.line, slot)?;
        bridge.watcher = Some(start_child(system, &gpio_watch_command(&bridge.options))?);
    }
    Ok(())
}

fn trimmed(text: &[u8]) -> &[u8] {
    let mut end = text.len();
    while end > 0 && (text[end - 1] == b'\n' || text[end - 1] == b'\r' || text[end - 1] == b' ') {
        end -= 1;
    }
    if end > 80 { &text[..80] } else { &text[..end] }
}

fn watch(system: &mut System, printer: &Status, bridge: &mut Bridge) -> Result<(), Error> {
    let file = match bridge.watcher {
        Some(file) => file,
        None => return Ok(()),
    };
    if bridge.watched_length == bridge.watched.len() {
        bridge.watched_length = 0;
    }
    let got = match system.read(file, &mut bridge.watched[bridge.watched_length..]) {
        Ok(got) => got,
        Err(code) => return Err(Error::from_input(code)),
    };
    if got == 0 {
        bridge.watcher = None;
        system.close(file);
        printer.error(
            system,
            &Error::input(b"gpiomon ended: the input lines are no longer watched"),
        );
        return Ok(());
    }
    bridge.watched_length += got;
    loop {
        let mut end = 0;
        while end < bridge.watched_length && bridge.watched[end] != b'\n' {
            end += 1;
        }
        if end == bridge.watched_length {
            return Ok(());
        }
        match parse_gpiomon_line(&bridge.watched[..end]) {
            Some((line, rising)) => {
                if let Some(pin) = bridge.options.input_pin(line) {
                    let bit = 1u32 << pin;
                    if rising {
                        bridge.inputs |= bit;
                    } else {
                        bridge.inputs &= !bit;
                    }
                    let slot = gpio_in(&bridge.options, &mut bridge.messages, bridge.inputs, bit);
                    send(system, &mut bridge.messages, &mut bridge.line, slot)?;
                }
            }
            None => {
                let text = Phrase::of(&[
                    b"gpiomon printed `",
                    trimmed(&bridge.watched[..end]),
                    b"`, not `OFFSET 1` or `OFFSET 2`",
                ]);
                printer.error(system, &Error::message(text.bytes()));
            }
        }
        let mut index = end + 1;
        while index < bridge.watched_length {
            bridge.watched[index - end - 1] = bridge.watched[index];
            index += 1;
        }
        bridge.watched_length -= end + 1;
    }
}

fn handle(
    system: &mut System,
    printer: &Status,
    bridge: &mut Bridge,
    burst: &mut SpiBurst,
    slot: u16,
) -> Result<(), Error> {
    match bridge.options.kind {
        BridgeKind::Gpio => {
            if gpio_out(&bridge.options, &bridge.messages, slot, &mut bridge.levels) {
                let mut text = Phrase::new();
                gpio_levels_line(&bridge.options, bridge.levels, &mut text);
                if let Some(file) = bridge.setter
                    && let Err(code) = system.write(file, text.bytes())
                {
                    return Err(Error::from_output(code));
                }
            }
            Ok(())
        }
        BridgeKind::I2c => i2c(system, printer, bridge, slot),
        BridgeKind::Spi => {
            let channel = Text::of(bridge.messages.channel(slot).as_bytes());
            if let Some(more) = bridge.messages.length_of(slot, b"bytes")
                && bridge.messages.kind(slot).is(b"data")
                && burst.would_overflow(more)
            {
                spi_send(system, printer, bridge, burst, None)?;
            }
            match burst.receive(&bridge.messages, slot) {
                Ok(SpiStep::Nothing) => Ok(()),
                Ok(SpiStep::Send) => spi_send(system, printer, bridge, burst, None),
                Ok(SpiStep::Answer { tail }) => {
                    spi_send(system, printer, bridge, burst, Some((channel, tail)))
                }
                Err(error) => {
                    printer.error(system, &error);
                    Ok(())
                }
            }
        }
    }
}

fn i2c(system: &mut System, printer: &Status, bridge: &mut Bridge, slot: u16) -> Result<(), Error> {
    let channel = Text::of(bridge.messages.channel(slot).as_bytes());
    let mut command = Command::new(b"");
    let request = match i2c_command(&bridge.options, &bridge.messages, slot, &mut command) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(()),
        Err(error) => {
            printer.error(system, &error);
            let answer_slot = answer(&mut bridge.messages, channel.bytes(), b"nack", None);
            return send(system, &mut bridge.messages, &mut bridge.line, answer_slot);
        }
    };
    let mut output = [0u8; 8 * I2C_BYTES];
    let outcome = run_child(system, &command, b"", &mut output);
    let mut read = [0u8; I2C_BYTES];
    let answer_slot = match outcome {
        Ok((status, _)) if status != 0 => {
            answer(&mut bridge.messages, channel.bytes(), b"nack", None)
        }
        Ok(_) if request.read == 0 => answer(&mut bridge.messages, channel.bytes(), b"ack", None),
        Ok((_, got)) => match parse_i2ctransfer(&output[..got], &mut read) {
            Ok(count) if count == request.read => answer(
                &mut bridge.messages,
                channel.bytes(),
                b"data",
                Some(&read[..count]),
            ),
            Ok(_) => {
                printer.error(
                    system,
                    &Error::message(
                        b"i2ctransfer printed a different number of bytes than were read",
                    ),
                );
                answer(&mut bridge.messages, channel.bytes(), b"nack", None)
            }
            Err(error) => {
                printer.error(system, &error);
                answer(&mut bridge.messages, channel.bytes(), b"nack", None)
            }
        },
        Err(error) => {
            printer.error(system, &error);
            answer(&mut bridge.messages, channel.bytes(), b"nack", None)
        }
    };
    send(system, &mut bridge.messages, &mut bridge.line, answer_slot)
}

fn spi_send(
    system: &mut System,
    printer: &Status,
    bridge: &mut Bridge,
    burst: &mut SpiBurst,
    answer_to: Option<(Text, usize)>,
) -> Result<(), Error> {
    let length = burst.length;
    let mut reply = [0xffu8; SPI_BURST];
    let mut configured = true;
    if let Some(command) = burst.config_command(&bridge.options) {
        let mut output = [0u8; 256];
        match run_child(system, &command, b"", &mut output) {
            Ok((0, _)) => burst.applied = Some(burst.wanted),
            Ok(_) => {
                configured = false;
                printer.error(
                    system,
                    &Error::input(b"spi-config could not set the mode, bit order and speed"),
                );
            }
            Err(error) => {
                configured = false;
                printer.error(system, &error);
            }
        }
    }
    if configured && length > 0 {
        let command = spi_pipe_command(&bridge.options, length);
        match run_child(
            system,
            &command,
            &burst.bytes[..length],
            &mut reply[..length],
        ) {
            Ok((0, got)) if got == length => {}
            Ok((_, got)) => {
                let mut index = got;
                while index < length {
                    reply[index] = 0xff;
                    index += 1;
                }
                printer.error(
                    system,
                    &Error::input(b"spi-pipe did not send the whole burst"),
                );
            }
            Err(error) => printer.error(system, &error),
        }
    }
    burst.clear();
    if let Some((channel, tail)) = answer_to {
        let tail = if tail > length { length } else { tail };
        let slot = answer(
            &mut bridge.messages,
            channel.bytes(),
            b"data",
            Some(&reply[length - tail..length]),
        );
        send(system, &mut bridge.messages, &mut bridge.line, slot)?;
    }
    Ok(())
}
