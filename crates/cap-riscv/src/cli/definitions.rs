// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::runtime::StageDescription;

use super::DEFINITIONS;
use super::OptionDefinition;
use super::less;

pub struct Definitions {
    pub(super) list: [OptionDefinition; DEFINITIONS],
    pub(super) count: usize,
}

impl Definitions {
    pub fn count(&self) -> usize {
        self.count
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

    pub fn get(&self, index: usize) -> &OptionDefinition {
        &self.list[index]
    }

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

    pub(super) fn before(a: &OptionDefinition, b: &OptionDefinition) -> bool {
        let a_help = a.long == b"help";
        let b_help = b.long == b"help";
        if a_help != b_help {
            return b_help;
        }
        less(a.long, b.long)
    }
}
