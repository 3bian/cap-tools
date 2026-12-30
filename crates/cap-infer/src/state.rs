// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::aliases::{Aliases, VARS};
use crate::exposure::{Exposure, SITES};
use crate::length::{Known, Length, NONE};
use crate::reason::Reason;
use crate::relations::Relations;

pub const ABSENT: u8 = 0;
pub const FREED: u8 = 2;
pub const LIVE: u8 = 1;
pub const MAYBE: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub dead: bool,
    pub site: [u8; SITES],
    pub exposure: Exposure,
    pub aliases: Aliases,
    pub length: [Length; VARS],
    pub behind: [Length; VARS],
    pub from: [u8; VARS],
    pub known: Known,
    pub rel: Relations,
    pub object: [u8; VARS],
    pub zt: [bool; VARS],
    pub byte_scaled: [bool; VARS],
    pub zt_src: [u8; VARS],
    pub zt_off: [Length; VARS],
    pub zt_nz: u128,
}

impl State {
    pub fn dead() -> State {
        let mut s = State::new();
        s.dead = true;
        s
    }

    pub fn join(&self, other: &State) -> State {
        let mut s = *self;
        s.join_from(other);
        s
    }

    pub fn join_from(&mut self, other: &State) {
        if other.dead {
            return;
        }
        if self.dead {
            *self = *other;
            return;
        }
        let mut i = 0;
        while i < SITES {
            let (a, b) = (self.site[i], other.site[i]);
            self.site[i] = if a == b || b == ABSENT {
                a
            } else if a == ABSENT {
                b
            } else {
                MAYBE
            };
            i += 1;
        }
        self.exposure = self.exposure.join(&other.exposure);
        self.aliases = self.aliases.join(&other.aliases);
        i = 0;
        while i < VARS {
            self.length[i] = self.length[i].join(other.length[i]);
            self.behind[i] = self.behind[i].join(other.behind[i]);
            if self.object[i] != other.object[i] {
                self.object[i] = NONE;
            }
            self.zt[i] = self.zt[i] && other.zt[i];
            if self.byte_scaled[i] != other.byte_scaled[i] {
                self.byte_scaled[i] = false;
            }
            if self.zt_src[i] != other.zt_src[i] || self.zt_off[i] != other.zt_off[i] {
                self.zt_src[i] = NONE;
                self.zt_off[i] = Length::unknown(Reason::MissingBound);
            }
            if self.from[i] != other.from[i] {
                self.from[i] = NONE;
            }
            i += 1;
        }
        self.zt_nz &= other.zt_nz;
        self.known = self.known.join(&other.known);
        self.rel = self.rel.join(&other.rel);
    }

    pub fn new() -> State {
        State {
            dead: false,
            site: [ABSENT; SITES],
            exposure: Exposure::new(),
            aliases: Aliases::new(),
            length: [Length::unknown(Reason::MissingBound); VARS],
            behind: [Length::unknown(Reason::MissingBound); VARS],
            from: [NONE; VARS],
            known: Known::new(),
            rel: Relations::new(),
            object: [NONE; VARS],
            zt: [false; VARS],
            byte_scaled: [false; VARS],
            zt_src: [NONE; VARS],
            zt_off: [Length::unknown(Reason::MissingBound); VARS],
            zt_nz: 0,
        }
    }
}
