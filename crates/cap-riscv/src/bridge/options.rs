// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::text::number;

use crate::cli::similarity;
use crate::error::Error;

use super::BIASES;
use super::BridgeKind;
use super::COLORS;
use super::KINDS;
use super::NAME;
use super::NO_PIN;
use super::PINS;
use super::Pin;
use super::Text;
use super::find_line;
use super::find_pin;
use super::number_text;
use super::parse_pin;
use super::refused;
use super::unknown_option;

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

impl Options {
    pub fn input_pin(&self, line: u32) -> Option<u32> {
        find_line(&self.inputs, self.input_count, line)
    }

    pub fn output_line(&self, pin: u32) -> Option<u32> {
        find_pin(&self.outputs, self.output_count, pin)
    }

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
}
