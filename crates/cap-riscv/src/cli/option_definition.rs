// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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

    #[must_use]
    pub const fn repeated(self) -> OptionDefinition {
        let mut definition = self;
        definition.repeated = true;
        definition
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
