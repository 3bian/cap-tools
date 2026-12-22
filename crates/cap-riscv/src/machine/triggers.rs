// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod trigger;

use crate::isa::Privilege;
use crate::isa::Xlen;
use crate::machine::addresses as address;
use crate::machine::status;
use crate::machine::trap::DebugCause;
use crate::machine::trap::ExceptionCause;
use crate::machine::trap::Trap;
use crate::machine::trap::TrapCause;
use crate::machine::triggers::trigger::Trigger;
use crate::machine::triggers::trigger::TriggerExtra;

pub const COUNT: usize = 16;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Triggers {
    actions: [u64; COUNT],
    pub debug_mode: bool,
    dmodes: [bool; COUNT],
    pub machine_trigger_enable: bool,
    pub mcontext: u64,
    previous_machine_trigger_enable: bool,
    pub scontext: u64,
    sdext: bool,
    supervisor: bool,
    pub triggers: [Trigger; COUNT],
    pub tselect: u64,
    user: bool,
    pub uses_tcontrol: bool,
    written: Option<(usize, u16)>,
    xlen: Xlen,
}

impl Triggers {
    pub const MAXIMUM_CHAIN_LENGTH: usize = 4;
    pub const ETRIGGER_EXCEPTIONS: u64 = 0x000d_bbff;
    pub const ITRIGGER_INTERRUPTS: u64 = 0x3eee;
    pub const VERSION: u64 = 1;

    pub fn fire_before(&mut self) {
        let mut index = 0;
        while index < COUNT {
            if let Trigger::Mcontrol6 {
                chain,
                hit,
                match_information,
                ..
            } = &mut self.triggers[index]
                && let Some((_, matched)) = *match_information
            {
                if !*chain && matched == Trigger::HIT_BEFORE {
                    *hit = matched;
                }
                *match_information = None;
            }
            index += 1;
        }
    }

    pub fn match_after(
        &mut self,
        payload: TriggerPayload,
        privilege: Privilege,
        context: TriggerContext,
    ) {
        self.match_memory(payload, privilege, context, Trigger::HIT_AFTER_IMMEDIATELY);
    }

    pub fn match_before(
        &mut self,
        payload: TriggerPayload,
        privilege: Privilege,
        context: TriggerContext,
    ) -> TriggerFiring {
        self.match_memory(payload, privilege, context, Trigger::HIT_BEFORE)
    }

    pub fn match_exception(
        &mut self,
        code: u64,
        from: Privilege,
        to: Privilege,
        context: TriggerContext,
    ) {
        let prevented = context.is_prevented(to);
        let (mcontext, scontext, xlen) = (self.mcontext, self.scontext, self.xlen);
        let mut index = 0;
        while index < COUNT {
            let action = self.actions[index];
            if let Trigger::Etrigger {
                hit,
                m,
                pending,
                s,
                tdata2,
                textra,
                u,
            } = &mut self.triggers[index]
                && !(prevented && action == TriggerFiring::BREAKPOINT)
                && textra.is_matched(mcontext, scontext, context.asid, xlen)
                && Triggers::is_privilege_enabled(from, *m, *s, *u)
                && (*tdata2 >> code) & 1 != 0
            {
                *pending = true;
                *hit = true;
            }
            index += 1;
        }
    }

    pub fn match_instructions(
        &mut self,
        privilege: Privilege,
        prevented: bool,
        context: TriggerContext,
    ) {
        let (mcontext, scontext, xlen) = (self.mcontext, self.scontext, self.xlen);
        let mut index = 0;
        while index < COUNT {
            let action = self.actions[index];
            if let Trigger::Icount {
                active: true,
                count,
                m,
                pending,
                s,
                textra,
                u,
                ..
            } = &mut self.triggers[index]
                && !(prevented && action == TriggerFiring::BREAKPOINT)
                && textra.is_matched(mcontext, scontext, context.asid, xlen)
                && Triggers::is_privilege_enabled(privilege, *m, *s, *u)
            {
                match *count {
                    0 => {}
                    1 => {
                        *count = 0;
                        *pending = true;
                    }
                    _ => *count -= 1,
                }
            }
            index += 1;
        }
    }

    pub fn match_interrupt(
        &mut self,
        code: u64,
        from: Privilege,
        to: Privilege,
        context: TriggerContext,
    ) {
        let prevented = context.is_prevented(to);
        let (mcontext, scontext, xlen) = (self.mcontext, self.scontext, self.xlen);
        let mut index = 0;
        while index < COUNT {
            let action = self.actions[index];
            if let Trigger::Itrigger {
                hit,
                m,
                pending,
                s,
                tdata2,
                textra,
                u,
                ..
            } = &mut self.triggers[index]
                && !(prevented && action == TriggerFiring::BREAKPOINT)
                && textra.is_matched(mcontext, scontext, context.asid, xlen)
                && Triggers::is_privilege_enabled(from, *m, *s, *u)
                && (*tdata2 >> code) & 1 != 0
            {
                *pending = true;
                *hit = true;
            }
            index += 1;
        }
    }

    pub fn new(xlen: Xlen, supervisor: bool, user: bool, sdext: bool) -> Triggers {
        let empty = Trigger::new(0, 0, TriggerExtra::new(0, xlen, supervisor), xlen);
        Triggers {
            actions: [TriggerFiring::BREAKPOINT; COUNT],
            debug_mode: false,
            dmodes: [false; COUNT],
            machine_trigger_enable: false,
            mcontext: 0,
            previous_machine_trigger_enable: false,
            scontext: 0,
            sdext,
            supervisor,
            triggers: [empty; COUNT],
            tselect: 0,
            user,
            uses_tcontrol: false,
            written: None,
            xlen,
        }
    }

    pub fn pending(&mut self, privilege: Privilege, context: TriggerContext) -> TriggerFiring {
        let (mcontext, scontext, xlen) = (self.mcontext, self.scontext, self.xlen);
        let mut found = TriggerFiring::NONE;
        let mut index = 0;
        while index < COUNT {
            let action = self.actions[index];
            let prevented = action == TriggerFiring::BREAKPOINT && context.is_prevented(privilege);
            match &mut self.triggers[index] {
                Trigger::Icount {
                    hit,
                    m,
                    pending,
                    s,
                    textra,
                    u,
                    ..
                } if *pending
                    && !prevented
                    && textra.is_matched(mcontext, scontext, context.asid, xlen)
                    && Triggers::is_privilege_enabled(privilege, *m, *s, *u) =>
                {
                    *pending = false;
                    *hit = true;
                    found.add(action, 0);
                }
                Trigger::Etrigger { pending, .. } | Trigger::Itrigger { pending, .. }
                    if *pending && !prevented =>
                {
                    *pending = false;
                    found.add(action, 0);
                }
                Trigger::Mcontrol6 {
                    chain,
                    hit,
                    match_information,
                    ..
                } => {
                    if let Some((value, _)) = match_information.take()
                        && !*chain
                    {
                        *hit = Trigger::HIT_AFTER_IMMEDIATELY;
                        found.add(action, value);
                    }
                }
                _ => {}
            }
            index += 1;
        }
        found
    }

    pub fn read(&self, csr: u16) -> Option<u64> {
        let selected = &self.triggers[self.selected()];
        let value = match csr {
            address::MCONTEXT => self.mcontext,
            address::SCONTEXT => self.scontext,
            address::TCONTROL if self.uses_tcontrol => {
                (u64::from(self.previous_machine_trigger_enable) << 7)
                    | (u64::from(self.machine_trigger_enable) << 3)
            }
            address::TDATA1 => self.tdata1(self.selected()),
            address::TDATA2 => selected.tdata2(),
            address::TDATA3 => selected.textra().bits(self.xlen),
            address::TINFO => Triggers::information(),
            address::TSELECT => self.tselect,
            _ => return None,
        };
        Some(value)
    }

    pub fn return_from_machine(&mut self) {
        if self.uses_tcontrol {
            self.machine_trigger_enable = self.previous_machine_trigger_enable;
        }
    }

    pub fn trap_into_machine(&mut self) {
        if self.uses_tcontrol {
            self.previous_machine_trigger_enable = self.machine_trigger_enable;
            self.machine_trigger_enable = false;
        }
    }

    pub fn update(&mut self) {
        if let Some((index, address::TDATA1)) = self.written
            && let Trigger::Icount {
                active,
                count,
                new_count,
                ..
            } = &mut self.triggers[index]
            && let Some(value) = new_count.take()
        {
            *count = value;
            *active = true;
        }
        self.written = None;
        let mut state = match self.triggers[COUNT - 1] {
            Trigger::Mcontrol6 { chain: true, .. } => ChainState::InChainWithoutMatch,
            Trigger::Mcontrol6 {
                match_information, ..
            } => Triggers::chain_state_after(match_information),
            _ => ChainState::NotInChain,
        };
        let mut index = COUNT;
        while index > 0 {
            index -= 1;
            if let Trigger::Mcontrol6 {
                chain,
                match_information,
                ..
            } = &mut self.triggers[index]
            {
                match (state, *chain) {
                    (ChainState::InChainWithoutMatch, true) => *match_information = None,
                    (ChainState::InChainWithMatch, true) => {}
                    (ChainState::NotInChain, true) => {
                        *match_information = None;
                        state = ChainState::InChainWithoutMatch;
                    }
                    (_, false) => state = Triggers::chain_state_after(*match_information),
                }
            } else {
                state = ChainState::NotInChain;
            }
        }
    }

    pub fn write(&mut self, csr: u16, value: u64) -> bool {
        let index = self.selected();
        let locked = self.dmodes[index] && !self.debug_mode;
        match csr {
            address::TDATA1 | address::TDATA2 | address::TDATA3 if locked => {}
            address::TCONTROL if self.uses_tcontrol => {
                self.previous_machine_trigger_enable = value & (1 << 7) != 0;
                self.machine_trigger_enable = value & (1 << 3) != 0;
            }
            address::MCONTEXT => {
                let width = match self.xlen {
                    Xlen::Rv32 => 7,
                    Xlen::Rv64 => 14,
                };
                self.mcontext = value & ((1 << width) - 1);
            }
            address::SCONTEXT => {
                let width = match self.xlen {
                    Xlen::Rv32 => 16,
                    Xlen::Rv64 => 32,
                };
                self.scontext = value & ((1 << width) - 1);
            }
            address::TDATA1 => {
                let created = match self.triggers[index] {
                    Trigger::Disabled { .. } => true,
                    _ => false,
                };
                self.triggers[index] = self.write_tdata1(index, value);
                let value = self.xlen.unsigned(value);
                let top = self.xlen.bits();
                let kind = value >> (top - 4);
                self.dmodes[index] =
                    self.sdext && self.debug_mode && kind != 0 && (value >> (top - 5)) & 1 != 0;
                match self.triggers[index] {
                    Trigger::Disabled { .. } => self.actions[index] = TriggerFiring::BREAKPOINT,
                    _ if created => self.actions[index] = Triggers::action_of(kind, value),
                    _ => {}
                }
                self.written = Some((index, csr));
            }
            address::TDATA2 => {
                self.triggers[index] = self.write_tdata2(self.triggers[index], value);
                self.written = Some((index, csr));
            }
            address::TDATA3 => {
                let textra = TriggerExtra::new(value, self.xlen, self.supervisor);
                self.triggers[index] = self.triggers[index].with_textra(textra);
                self.written = Some((index, csr));
            }
            address::TINFO => {}
            address::TSELECT => {
                self.tselect = value.min(COUNT as u64 - 1);
            }
            _ => return false,
        }
        true
    }

    fn action_of(kind: u64, value: u64) -> u64 {
        if kind == Trigger::MCONTROL6 {
            (value >> 12) & 0xf
        } else {
            value & 0x3f
        }
    }

    fn chain_state_after(match_information: Option<(u64, u64)>) -> ChainState {
        if match_information.is_some() {
            ChainState::InChainWithMatch
        } else {
            ChainState::InChainWithoutMatch
        }
    }

    fn compare_address(
        &self,
        comparison: u64,
        address: u64,
        width: u64,
        tdata2: u64,
    ) -> Option<u64> {
        let negative = match comparison {
            8 | 9 | 12 | 13 => true,
            _ => false,
        };
        let positive = if negative {
            Triggers::negated(comparison)
        } else {
            comparison
        };
        let mut matched = None;
        let mut offset = 0;
        while offset < width {
            let candidate = self.xlen.unsigned(address.wrapping_add(offset));
            if self.compare_value(positive, candidate, tdata2) {
                if !negative {
                    return Some(candidate);
                }
                matched = Some(candidate);
            }
            offset += 1;
        }
        match (negative, matched) {
            (false, _) | (true, Some(_)) => None,
            (true, None) => Some(address),
        }
    }

    fn compare_data(
        &self,
        comparison: u64,
        size: u64,
        value: u64,
        width: u64,
        tdata2: u64,
    ) -> bool {
        width <= u64::from(self.xlen.bits() / 8)
            && Triggers::is_size_matched(size, width)
            && self.compare_value(comparison, value, tdata2)
    }

    fn compare_napot(&self, value: u64, tdata2: u64) -> bool {
        let lowest_zero = (!tdata2).trailing_zeros();
        if lowest_zero >= self.xlen.bits() - 1 {
            return false;
        }
        let ignored = lowest_zero + 1;
        value >> ignored == tdata2 >> ignored
    }

    fn compare_value(&self, comparison: u64, value: u64, tdata2: u64) -> bool {
        match comparison {
            0 => value == tdata2,
            1 => self.compare_napot(value, tdata2),
            2 => value >= tdata2,
            3 => value < tdata2,
            4 => self.masked(value, tdata2, false),
            5 => self.masked(value, tdata2, true),
            8 => value != tdata2,
            9 => !self.compare_napot(value, tdata2),
            12 => !self.masked(value, tdata2, false),
            13 => !self.masked(value, tdata2, true),
            _ => false,
        }
    }

    fn masked(&self, value: u64, tdata2: u64, high: bool) -> bool {
        let half = self.xlen.bits() / 2;
        let half_mask = (1u64 << half) - 1;
        let tested = (if high { value >> half } else { value }) & half_mask;
        (tested & (tdata2 >> half) & half_mask) == (tdata2 & half_mask)
    }

    fn create(&self, index: usize, value: u64, tdata2: u64, textra: TriggerExtra) -> Trigger {
        let top = self.xlen.bits();
        let kind = value >> (top - 4);
        let disabled = Trigger::new(value, tdata2, textra, self.xlen);
        match kind {
            Trigger::ICOUNT if self.is_action_supported(value) => Trigger::Icount {
                active: false,
                count: (value >> 10) & 0x3fff,
                hit: bit_of(value, 24),
                m: bit_of(value, 9),
                new_count: Some((value >> 10) & 0x3fff),
                pending: bit_of(value, 8),
                s: self.supervisor && bit_of(value, 7),
                tdata2,
                textra,
                u: self.user && bit_of(value, 6),
            },
            Trigger::ITRIGGER
                if self.is_action_supported(value)
                    && tdata2 & Triggers::ITRIGGER_INTERRUPTS == tdata2 =>
            {
                Trigger::Itrigger {
                    hit: bit_of(value, top - 6),
                    m: bit_of(value, 9),
                    nmi: bit_of(value, 10),
                    pending: false,
                    s: self.supervisor && bit_of(value, 7),
                    tdata2,
                    textra,
                    u: self.user && bit_of(value, 6),
                }
            }
            Trigger::ETRIGGER
                if self.is_action_supported(value)
                    && tdata2 & Triggers::ETRIGGER_EXCEPTIONS == tdata2 =>
            {
                Trigger::Etrigger {
                    hit: bit_of(value, top - 6),
                    m: bit_of(value, 9),
                    pending: false,
                    s: self.supervisor && bit_of(value, 7),
                    tdata2,
                    textra,
                    u: self.user && bit_of(value, 6),
                }
            }
            Trigger::MCONTROL6 => {
                let select_data = bit_of(value, 21);
                let size = (value >> 16) & 7;
                let comparison = (value >> 7) & 0xf;
                let napot = Triggers::is_napot_comparison(comparison);
                let known = match comparison {
                    0..=5 | 8 | 9 | 12 | 13 => true,
                    _ => false,
                };
                let valid = self.is_action_supported(value)
                    && self.is_size_supported(size, select_data)
                    && known
                    && (!napot || self.is_napot_valid(tdata2));
                if !valid {
                    return disabled;
                }
                Trigger::Mcontrol6 {
                    chain: bit_of(value, 11) && self.is_chain_allowed(index),
                    comparison,
                    execute: bit_of(value, 2),
                    hit: 0,
                    load: bit_of(value, 0),
                    m: bit_of(value, 6),
                    match_information: None,
                    s: self.supervisor && bit_of(value, 4),
                    select_data,
                    size,
                    store: bit_of(value, 1),
                    tdata2,
                    textra,
                    u: self.user && bit_of(value, 3),
                }
            }
            _ => disabled,
        }
    }

    fn information() -> u64 {
        let types = [
            Trigger::DISABLED,
            Trigger::ETRIGGER,
            Trigger::ICOUNT,
            Trigger::ITRIGGER,
            Trigger::MCONTROL6,
        ];
        let mut information = 0;
        let mut index = 0;
        while index < types.len() {
            information |= 1 << types[index];
            index += 1;
        }
        (Triggers::VERSION << 24) | information
    }

    fn is_napot_comparison(comparison: u64) -> bool {
        match comparison {
            1 | 9 => true,
            _ => false,
        }
    }

    fn is_action_supported(&self, value: u64) -> bool {
        let top = self.xlen.bits();
        match Triggers::action_of(value >> (top - 4), value) {
            TriggerFiring::BREAKPOINT
            | TriggerFiring::EXTERNAL_FIRST
            | TriggerFiring::EXTERNAL_SECOND => true,
            TriggerFiring::DEBUG_MODE => {
                self.sdext && self.debug_mode && (value >> (top - 5)) & 1 != 0
            }
            _ => false,
        }
    }

    fn is_chain_allowed(&self, index: usize) -> bool {
        let mut before = 0;
        while before < index && self.triggers[index - 1 - before].is_in_chain() {
            before += 1;
        }
        let mut after = 0;
        let mut next = index + 1;
        while next < COUNT {
            after += 1;
            if !self.triggers[next].is_in_chain() {
                break;
            }
            next += 1;
        }
        before + 1 + after <= Triggers::MAXIMUM_CHAIN_LENGTH
    }

    fn is_napot_valid(&self, tdata2: u64) -> bool {
        let lowest_zero = (!self.xlen.unsigned(tdata2)).trailing_zeros();
        lowest_zero < self.xlen.bits() - 1
    }

    fn is_privilege_enabled(privilege: Privilege, m: bool, s: bool, u: bool) -> bool {
        match privilege {
            Privilege::Machine => m,
            Privilege::Supervisor => s,
            Privilege::User => u,
        }
    }

    fn is_size_matched(size: u64, width: u64) -> bool {
        size == 0 || Triggers::size_bits(size) == 8 * width
    }

    fn is_size_supported(&self, size: u64, select_data: bool) -> bool {
        match (size, select_data) {
            (7, _) | (6, true) => false,
            (4 | 5, true) => self.xlen == Xlen::Rv64,
            _ => true,
        }
    }

    fn match_mcontrol6(
        &self,
        index: usize,
        privilege: Privilege,
        context: TriggerContext,
        payload: TriggerPayload,
    ) -> Option<u64> {
        let (comparison, execute, load, m, s, select_data, size, store, tdata2, textra, u) =
            match self.triggers[index] {
                Trigger::Mcontrol6 {
                    comparison,
                    execute,
                    load,
                    m,
                    s,
                    select_data,
                    size,
                    store,
                    tdata2,
                    textra,
                    u,
                    ..
                } => (
                    comparison,
                    execute,
                    load,
                    m,
                    s,
                    select_data,
                    size,
                    store,
                    tdata2,
                    textra,
                    u,
                ),
                _ => return None,
            };
        let prevented =
            self.actions[index] == TriggerFiring::BREAKPOINT && context.is_prevented(privilege);
        let enabled = !prevented
            && textra.is_matched(self.mcontext, self.scontext, context.asid, self.xlen)
            && Triggers::is_privilege_enabled(privilege, m, s, u);
        if !enabled {
            return None;
        }
        let by_address = !select_data;
        match payload {
            TriggerPayload::FetchAddress { address } => some_if(
                execute
                    && by_address
                    && size == 0
                    && self.compare_value(comparison, address, tdata2),
                address,
            ),
            TriggerPayload::FetchInstruction {
                address,
                bits,
                width,
            } => {
                let by_address_matched = by_address
                    && Triggers::is_size_matched(size, width)
                    && self.compare_value(comparison, address, tdata2);
                let by_data_matched =
                    select_data && self.compare_data(comparison, size, bits, width, tdata2);
                some_if(execute && (by_address_matched || by_data_matched), address)
            }
            TriggerPayload::Address {
                address,
                load: loads,
                store: stores,
                width,
            } => {
                if (load && loads || store && stores)
                    && Triggers::is_size_matched(size, width)
                    && by_address
                {
                    self.compare_address(comparison, address, width, tdata2)
                } else {
                    None
                }
            }
            TriggerPayload::Store {
                address,
                data,
                width,
            } => {
                if !store {
                    None
                } else if by_address && Triggers::is_size_matched(size, width) {
                    self.compare_address(comparison, address, width, tdata2)
                } else {
                    some_if(
                        select_data && self.compare_data(comparison, size, data, width, tdata2),
                        address,
                    )
                }
            }
            TriggerPayload::LoadData {
                address,
                data,
                width,
            } => some_if(
                load && select_data && self.compare_data(comparison, size, data, width, tdata2),
                address,
            ),
            TriggerPayload::AmoData {
                address,
                loaded,
                stored,
                width,
            } => {
                let loaded_matched =
                    load && self.compare_data(comparison, size, loaded, width, tdata2);
                let stored_matched =
                    store && self.compare_data(comparison, size, stored, width, tdata2);
                some_if(select_data && (loaded_matched || stored_matched), address)
            }
        }
    }

    fn match_memory(
        &mut self,
        payload: TriggerPayload,
        privilege: Privilege,
        context: TriggerContext,
        hit: u64,
    ) -> TriggerFiring {
        let mut state = if self.triggers[0].is_in_chain() {
            ChainState::InChainWithMatch
        } else {
            ChainState::NotInChain
        };
        let mut found = TriggerFiring::NONE;
        let mut index = 0;
        while index < COUNT {
            let (chain, match_information) = match self.triggers[index] {
                Trigger::Mcontrol6 {
                    chain,
                    match_information,
                    ..
                } => (chain, match_information),
                _ => {
                    state = ChainState::NotInChain;
                    index += 1;
                    continue;
                }
            };
            let result = if match_information.is_none() && state != ChainState::InChainWithoutMatch
            {
                match self.match_mcontrol6(index, privilege, context, payload) {
                    Some(value) => Some((value, hit)),
                    None => None,
                }
            } else {
                match_information
            };
            if let Trigger::Mcontrol6 {
                match_information, ..
            } = &mut self.triggers[index]
            {
                *match_information = result;
            }
            match (state, chain) {
                (ChainState::NotInChain | ChainState::InChainWithMatch, true) => {
                    if result.is_none() {
                        state = ChainState::InChainWithoutMatch;
                    } else if state == ChainState::NotInChain {
                        state = ChainState::InChainWithMatch;
                    }
                }
                (ChainState::InChainWithoutMatch, true) => {}
                (ChainState::InChainWithoutMatch, false) => state = ChainState::NotInChain,
                (_, false) => {
                    state = ChainState::NotInChain;
                    if let Some((value, _)) = result {
                        found.add(self.actions[index], value);
                    }
                }
            }
            index += 1;
        }
        found
    }

    fn negated(comparison: u64) -> u64 {
        match comparison {
            8 => 0,
            9 => 1,
            12 => 4,
            13 => 5,
            other => other,
        }
    }

    fn selected(&self) -> usize {
        (self.tselect as usize).min(COUNT - 1)
    }

    fn size_bits(size: u64) -> u64 {
        match size {
            1 => 8,
            2 => 16,
            3 => 32,
            4 => 48,
            5 => 64,
            6 => 128,
            _ => 0,
        }
    }

    fn tdata1(&self, index: usize) -> u64 {
        let trigger = &self.triggers[index];
        let top = self.xlen.bits();
        let value = trigger.tdata1(self.xlen) | (u64::from(self.dmodes[index]) << (top - 5));
        let action = self.actions[index];
        match trigger {
            Trigger::Disabled { .. } => value,
            Trigger::Mcontrol6 { .. } => value | (action << 12),
            _ => value | action,
        }
    }

    fn write_tdata1(&self, index: usize, value: u64) -> Trigger {
        let value = self.xlen.unsigned(value);
        let top = self.xlen.bits();
        let current = self.triggers[index];
        if value == 0 || value >> (top - 4) == Trigger::DISABLED {
            return Trigger::new(value, current.tdata2(), current.textra(), self.xlen);
        }
        match current {
            Trigger::Disabled { tdata2, textra, .. } => self.create(index, value, tdata2, textra),
            Trigger::Icount {
                active,
                count,
                m,
                s,
                tdata2,
                textra,
                u,
                ..
            } => Trigger::Icount {
                active,
                count,
                hit: bit_of(value, 24),
                m,
                new_count: Some((value >> 10) & 0x3fff),
                pending: bit_of(value, 8),
                s,
                tdata2,
                textra,
                u,
            },
            Trigger::Etrigger { .. } | Trigger::Itrigger { .. } | Trigger::Mcontrol6 { .. } => {
                let mut updated = current;
                match &mut updated {
                    Trigger::Etrigger { hit, .. } | Trigger::Itrigger { hit, .. } => {
                        *hit = bit_of(value, top - 6);
                    }
                    Trigger::Mcontrol6 { hit, .. } => {
                        *hit = (u64::from(bit_of(value, 25)) << 1) | u64::from(bit_of(value, 22));
                    }
                    _ => {}
                }
                updated
            }
        }
    }

    fn write_tdata2(&self, trigger: Trigger, value: u64) -> Trigger {
        let value = self.xlen.unsigned(value);
        let mut updated = trigger;
        match &mut updated {
            Trigger::Disabled { tdata2, .. } => *tdata2 = value,
            Trigger::Mcontrol6 {
                comparison, tdata2, ..
            } => {
                *tdata2 =
                    if Triggers::is_napot_comparison(*comparison) && !self.is_napot_valid(value) {
                        value & !(1 << (self.xlen.bits() - 2))
                    } else {
                        value
                    };
            }
            Trigger::Itrigger { tdata2, .. } => *tdata2 = value & Triggers::ITRIGGER_INTERRUPTS,
            Trigger::Etrigger { tdata2, .. } => *tdata2 = value & Triggers::ETRIGGER_EXCEPTIONS,
            Trigger::Icount { .. } => {}
        }
        updated
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TriggerContext {
    pub asid: u64,
    pub machine_trigger_enable: bool,
    pub medeleg: u64,
    pub mstatus: u64,
    pub uses_tcontrol: bool,
}

impl TriggerContext {
    pub fn is_prevented(&self, privilege: Privilege) -> bool {
        if self.uses_tcontrol {
            return privilege == Privilege::Machine && !self.machine_trigger_enable;
        }
        match privilege {
            Privilege::Machine => self.mstatus & status::MIE == 0,
            Privilege::Supervisor => {
                self.medeleg & (1 << ExceptionCause::Breakpoint.code()) != 0
                    && self.mstatus & status::SIE == 0
            }
            Privilege::User => false,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TriggerFiring {
    pub breakpoint: Option<u64>,
    pub debug: bool,
    pub outputs: u64,
}

impl TriggerFiring {
    pub const NONE: TriggerFiring = TriggerFiring {
        breakpoint: None,
        debug: false,
        outputs: 0,
    };

    pub const BREAKPOINT: u64 = 0;
    pub const DEBUG_MODE: u64 = 1;
    pub const EXTERNAL_FIRST: u64 = 8;
    pub const EXTERNAL_SECOND: u64 = 9;

    pub fn add(&mut self, action: u64, value: u64) {
        match action {
            TriggerFiring::DEBUG_MODE => self.debug = true,
            TriggerFiring::EXTERNAL_FIRST | TriggerFiring::EXTERNAL_SECOND => {
                let output = action - TriggerFiring::EXTERNAL_FIRST;
                self.outputs |= 1u64 << output;
            }
            _ => self.breakpoint = Some(value),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.breakpoint.is_none() && !self.debug && self.outputs == 0
    }

    pub fn trap(&self) -> Option<Trap> {
        if self.debug {
            return Some(Trap {
                cause: TrapCause::Debug(DebugCause::Trigger),
                value: 0,
            });
        }
        match self.breakpoint {
            Some(value) => Some(Trap::exception(ExceptionCause::Breakpoint, value)),
            None => None,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TriggerPayload {
    Address {
        address: u64,
        load: bool,
        store: bool,
        width: u64,
    },
    AmoData {
        address: u64,
        loaded: u64,
        stored: u64,
        width: u64,
    },
    FetchAddress {
        address: u64,
    },
    FetchInstruction {
        address: u64,
        bits: u64,
        width: u64,
    },
    LoadData {
        address: u64,
        data: u64,
        width: u64,
    },
    Store {
        address: u64,
        data: u64,
        width: u64,
    },
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ChainState {
    InChainWithMatch,
    InChainWithoutMatch,
    NotInChain,
}

fn bit_of(value: u64, position: u32) -> bool {
    (value >> position) & 1 != 0
}

fn some_if(matched: bool, value: u64) -> Option<u64> {
    if matched { Some(value) } else { None }
}
