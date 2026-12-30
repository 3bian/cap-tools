// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::output::Output;

use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{READ, Shape, Ty, UNKNOWN};
use crate::types::types::{Parsed, U8, USIZE};

use super::{Lower, linker, text};

const IMAGE: usize = 65536;
const LINE: usize = 64;
pub(super) const PARTS: usize = 512;
const PART_SYMBOLS: usize = 8;
type PartSymbol = ([u8; NAME_BYTES], usize, [u8; NAME_BYTES], usize, u64, u64);
const RELOCS: usize = 1024;

pub(super) struct Image {
    bytes: [u8; IMAGE],
    relocs: [Reloc; RELOCS],
    self_name: [u8; NAME_BYTES],
    self_name_length: usize,
    self_ty: Ty,
    read_only: bool,
    reloc_count: usize,
    parts: [PartSymbol; PART_SYMBOLS],
    part_count: usize,
    pub(super) bad: u32,
    pub(super) why: &'static [u8],
}

#[derive(Clone, Copy)]
struct Reloc {
    offset: u64,
    name: [u8; NAME_BYTES],
    name_length: usize,
    read_only: bool,
    is_cap: bool,
    addend: u64,
}

impl Image {
    fn fail(&mut self, at: u32, why: &'static [u8]) -> bool {
        if self.bad == NO_NODE {
            self.bad = at;
            self.why = why;
        }
        false
    }

    fn new() -> Image {
        Image {
            bytes: [0; IMAGE],
            relocs: [Reloc::EMPTY; RELOCS],
            self_name: [0; NAME_BYTES],
            self_name_length: 0,
            self_ty: UNKNOWN,
            read_only: false,
            reloc_count: 0,
            parts: [([0; NAME_BYTES], 0, [0; NAME_BYTES], 0, 0, 0); PART_SYMBOLS],
            part_count: 0,
            bad: NO_NODE,
            why: b"",
        }
    }
}

impl Lower {
    fn address_fits(&self, info: &crate::types::info::Info) -> bool {
        if self.capability_words() {
            (info.caps && info.size == self.check.types.cap)
                || (!info.caps && info.integral() && info.size == self.xlen)
        } else {
            info.size == self.xlen && !self.check.types.purecap && !info.caps
        }
    }

    fn address_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &Image,
        index: u32,
    ) -> Result<Option<(u32, Ty, u64, bool)>, Error> {
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &n, &mut w)?;
            if let Ok(Some(v)) = self.check.declarations.value(system, &w[..wl]) {
                return Ok(Some((index, v.ty, 0, false)));
            }
            if image.self_name_length > 0 && w[..wl] == image.self_name[..image.self_name_length] {
                return Ok(Some((index, image.self_ty, 0, false)));
            }
            return Ok(None);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let h = nodes.get(system, n.first)?;
        if nodes.is(system, &h, b"addr-of")? && n.children == 2 {
            if let Some((sym, ity, ioff, _)) = self.address_offset(system, nodes, image, n.last)? {
                return Ok(Some((sym, ity, ioff, true)));
            }
            return Ok(None);
        }
        if nodes.is(system, &h, b"deref")? && n.children == 2 {
            if let Some((sym, ity, ioff, true)) =
                self.address_offset(system, nodes, image, n.last)?
            {
                return Ok(Some((sym, ity, ioff, false)));
            }
            return Ok(None);
        }
        if (nodes.is(system, &h, b"cast")? || nodes.is(system, &h, b"the")?) && n.children == 3 {
            return self.address_offset(system, nodes, image, n.last);
        }
        if nodes.is(system, &h, b"index")? && n.children == 3 {
            let (sym, bty, boff, is_ptr) =
                match self.address_offset(system, nodes, image, h.next)? {
                    Some(x) => x,
                    None => return Ok(None),
                };
            let binfo = self.info(system, bty)?;
            let (elem_ty, stride) = if is_ptr {
                (bty, binfo.size)
            } else if binfo.shape == Shape::Array {
                let einfo = self.info(system, binfo.element)?;
                (binfo.element, einfo.size)
            } else {
                return Ok(None);
            };
            if let Some(kv) = self.const_int_expr(system, nodes, n.last)? {
                let off = (boff as i128).wrapping_add(kv.wrapping_mul(stride as i128)) as u64;
                return Ok(Some((sym, elem_ty, off, false)));
            }
            return Ok(None);
        }
        if nodes.is(system, &h, b"field")? && n.children == 3 {
            let (sym, bty, boff, _) = match self.address_offset(system, nodes, image, h.next)? {
                Some(x) => x,
                None => return Ok(None),
            };
            let binfo = self.info(system, bty)?;
            if binfo.shape != Shape::Record && binfo.shape != Shape::Union {
                return Ok(None);
            }
            let fn_node = nodes.get(system, n.last)?;
            let mut fw = [0u8; NAME_BYTES];
            let fl = text(system, nodes, &fn_node, &mut fw)?;
            let want = self.check.types.word(system, &fw[..fl])?;
            let mut i = 0u64;
            while i < binfo.fields as u64 {
                let f = self.check.types.field(system, binfo.first + i)?;
                if f.name == want {
                    return Ok(Some((sym, f.ty, boff + f.offset / 8, false)));
                }
                i += 1;
            }
            return Ok(None);
        }
        Ok(None)
    }

    pub(super) fn address_width(&self) -> u64 {
        if self.capability_words() {
            self.check.types.cap
        } else {
            self.xlen
        }
    }

    fn capability_words(&self) -> bool {
        self.check.realisation.hardware() && self.check.types.purecap
    }

    fn const_addr_target(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &mut Image,
        index: u32,
    ) -> Result<Option<(u32, u64)>, Error> {
        let mut cur = index;
        let mut depth = 0;
        while depth < 12 && cur != NO_NODE {
            depth += 1;
            let n = nodes.get(system, cur)?;
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(None);
            }
            let h = nodes.get(system, n.first)?;
            let mut ht = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &h, &mut ht)?;
            match &ht[..hl] {
                b"the" | b"cast" if n.children == 3 => {
                    cur = n.last;
                }
                b"addr-of" if n.children == 2 => {
                    let target = nodes.get(system, n.last)?;
                    if target.kind == Kind::Symbol {
                        return Ok(Some((n.last, 0)));
                    }
                    if let Some((at, _, addend, _)) =
                        self.address_offset(system, nodes, image, n.last)?
                    {
                        return Ok(Some((at, addend)));
                    }
                    let at = self.element_zero(system, nodes, n.last)?;
                    if at != NO_NODE {
                        return Ok(Some((at, 0)));
                    }
                    return Ok(None);
                }
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    fn const_array_element(
        &self,
        system: &mut System,
        store: &mut Nodes,
        root: u32,
        k: u64,
    ) -> Result<Option<u32>, Error> {
        let mut cur = root;
        let mut steps = 0;
        while steps < 4 && cur != NO_NODE {
            steps += 1;
            let n = store.get(system, cur)?;
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(None);
            }
            let h = store.get(system, n.first)?;
            if store.is(system, &h, b"the")? && n.children == 3 {
                cur = n.last;
                continue;
            }
            if store.is(system, &h, b"repeat")? && n.children == 3 {
                return Ok(Some(n.last));
            }
            if store.is(system, &h, b"make")? && h.next != NO_NODE {
                let mut at = store.get(system, h.next)?.next;
                if at != NO_NODE {
                    let first = store.get(system, at)?;
                    if crate::shape::shape::is_vector(&first) && first.next == NO_NODE {
                        at = first.first;
                    }
                }
                let mut i = 0u64;
                while at != NO_NODE {
                    if i == k {
                        return Ok(Some(at));
                    }
                    i += 1;
                    at = store.get(system, at)?.next;
                }
            }
            return Ok(None);
        }
        Ok(None)
    }

    fn const_index_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.children != 3 || n.first == NO_NODE {
            return Ok(None);
        }
        let h = nodes.get(system, n.first)?;
        if !nodes.is(system, &h, b"index")? {
            return Ok(None);
        }
        let mut stride = 1i128;
        let mut base_idx = h.next;
        let mut depth = 0;
        let base_val = loop {
            if depth > 8 {
                return Ok(None);
            }
            depth += 1;
            let bn = nodes.get(system, base_idx)?;
            if bn.kind == Kind::Integer {
                break if bn.negative {
                    -(bn.value as i128)
                } else {
                    bn.value as i128
                };
            }
            if bn.kind == Kind::List && bn.children == 3 && bn.first != NO_NODE {
                let bh = nodes.get(system, bn.first)?;
                if nodes.is(system, &bh, b"cap-with-address")? {
                    let mut cbase = nodes.get(system, bh.next)?;
                    while cbase.kind == Kind::List && cbase.children == 3 && cbase.first != NO_NODE
                    {
                        let ch = nodes.get(system, cbase.first)?;
                        if nodes.is(system, &ch, b"cast")? || nodes.is(system, &ch, b"the")? {
                            if let Parsed::Type(pt) =
                                self.check.types.parse(system, nodes, ch.next)?
                            {
                                let pinfo = self.info(system, pt)?;
                                if pinfo.shape == Shape::Ptr && pinfo.element != UNKNOWN {
                                    let einfo = self.info(system, pinfo.element)?;
                                    if einfo.size > 0 {
                                        stride = einfo.size as i128;
                                    }
                                }
                            }
                            cbase = nodes.get(system, cbase.last)?;
                        } else {
                            break;
                        }
                    }
                    if cbase.kind == Kind::Symbol && nodes.is(system, &cbase, b"nil")? {
                        base_idx = bn.last;
                        continue;
                    }
                }
                if nodes.is(system, &bh, b"cast")? || nodes.is(system, &bh, b"the")? {
                    if let Parsed::Type(pt) = self.check.types.parse(system, nodes, bh.next)? {
                        let pinfo = self.info(system, pt)?;
                        if pinfo.shape == Shape::Ptr && pinfo.element != UNKNOWN {
                            let einfo = self.info(system, pinfo.element)?;
                            if einfo.size > 0 {
                                stride = einfo.size as i128;
                            }
                        }
                    }
                    base_idx = bn.last;
                    continue;
                }
            }
            return Ok(None);
        };
        let mut k = nodes.get(system, n.last)?;
        let mut kd = 0;
        while kd < 8 && k.kind == Kind::List && k.children == 3 && k.first != NO_NODE {
            let kh = nodes.get(system, k.first)?;
            if nodes.is(system, &kh, b"the")? || nodes.is(system, &kh, b"cast")? {
                k = nodes.get(system, k.last)?;
                kd += 1;
            } else {
                break;
            }
        }
        if k.kind != Kind::Integer {
            return Ok(None);
        }
        let kv = if k.negative {
            -(k.value as i128)
        } else {
            k.value as i128
        };
        Ok(Some(base_val.wrapping_add(kv.wrapping_mul(stride))))
    }

    fn const_int_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Error> {
        let mut cur = index;
        let mut depth = 0;
        while depth < 12 && cur != NO_NODE {
            depth += 1;
            let n = nodes.get(system, cur)?;
            if n.kind == Kind::Integer {
                return Ok(Some(if n.negative {
                    -(n.value as i128)
                } else {
                    n.value as i128
                }));
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(None);
            }
            let h = nodes.get(system, n.first)?;
            let mut ht = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &h, &mut ht)?;
            match &ht[..hl] {
                b"the" | b"cast" if n.children == 3 => {
                    cur = n.last;
                }
                b"cap-with-address" if n.children == 3 => {
                    cur = n.last;
                }
                b"sizeof" | b"alignof" | b"offsetof" => {
                    return Ok(match self.layout_value(system, nodes, cur, &ht[..hl])? {
                        Some(v) => Some(v as i128),
                        None => None,
                    });
                }
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    fn element_zero(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.children != 3 {
            return Ok(NO_NODE);
        }
        let h = nodes.get(system, n.first)?;
        if !nodes.is(system, &h, b"index")? || nodes.get(system, h.next)?.kind != Kind::Symbol {
            return Ok(NO_NODE);
        }
        let mut k = nodes.get(system, n.last)?;
        if k.kind == Kind::List && k.children == 3 {
            let kh = nodes.get(system, k.first)?;
            if nodes.is(system, &kh, b"the")? {
                k = nodes.get(system, k.last)?;
            }
        }
        if k.kind == Kind::Integer && k.value == 0 {
            Ok(h.next)
        } else {
            Ok(NO_NODE)
        }
    }

    fn emit_image_bytes(
        &mut self,
        system: &mut System,
        out: &mut Output,
        image: &Image,
        size: u64,
    ) -> Result<(), Error> {
        let mut at = 0u64;
        let mut r = 0;
        while at < size {
            let next = if r < image.reloc_count {
                image.relocs[r].offset
            } else {
                size
            };
            if at == next && r < image.reloc_count {
                let rel = image.relocs[r];
                let word: &[u8] = if rel.is_cap {
                    b"capability"
                } else {
                    b"address"
                };
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, word)?;
                if rel.addend != 0 {
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b"+")?;
                    self.emitter
                        .atom(system, out, linker(&rel.name[..rel.name_length]))?;
                    self.emitter.number(system, out, rel.addend as i128)?;
                    self.emitter.close(system, out)?;
                } else {
                    self.emitter
                        .atom(system, out, linker(&rel.name[..rel.name_length]))?;
                }
                if rel.read_only && rel.is_cap {
                    self.emitter.atom(system, out, b"read-only")?;
                }
                self.emitter.close(system, out)?;
                at += if rel.is_cap {
                    self.check.types.cap
                } else {
                    self.xlen
                };
                r += 1;
                continue;
            }
            let end = if next - at > LINE as u64 {
                at + LINE as u64
            } else {
                next
            };
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"bytes")?;
            self.emitter.open_vector(system, out)?;
            while at < end {
                self.emitter
                    .number(system, out, image.bytes[at as usize] as i128)?;
                at += 1;
            }
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_large_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        index: u32,
        ty: Ty,
        size: u64,
    ) -> Result<bool, Error> {
        if size == 0 {
            return Ok(true);
        }
        if self.large_is_zero(system, nodes, index, ty)? {
            self.emit_zero_bytes(system, out, size)?;
            return Ok(true);
        }
        if size as usize <= IMAGE {
            let mut image = Image::new();
            image.read_only = self.read_only_part;
            if !self.lay_out(system, nodes, &mut image, index, ty, 0)? {
                let bad = if image.bad == NO_NODE {
                    index
                } else {
                    image.bad
                };
                let why = image.why;
                self.unsupported(system, nodes, report, bad, why)?;
                return Ok(false);
            }
            self.emit_image_bytes(system, out, &image, size)?;
            return Ok(true);
        }
        let v = nodes.get(system, index)?;
        let info = self.info(system, ty)?;
        if v.kind == Kind::List && v.first != NO_NODE {
            let hnode = nodes.get(system, v.first)?;
            let mut head = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &hnode, &mut head)?;
            let h = &head[..hl];
            if (h == b"the" || h == b"cast" || h == b"compound-lit") && v.children == 3 {
                return self.emit_large_value(system, nodes, out, report, v.last, ty, size);
            }
            if h == b"make" && v.children == 2 {
                self.emit_zero_bytes(system, out, size)?;
                return Ok(true);
            }
            if h == b"make" && v.children > 2 && info.shape == Shape::Array {
                let e = self.info(system, info.element)?;
                if e.size == 0 {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        index,
                        b"a global's array element of zero size",
                    )?;
                    return Ok(false);
                }
                let ty_at = nodes.get(system, v.first)?.next;
                let mut at = nodes.get(system, ty_at)?.next;
                if at != NO_NODE {
                    let first = nodes.get(system, at)?;
                    if crate::shape::shape::is_vector(&first) && first.next == NO_NODE {
                        at = first.first;
                    }
                }
                let mut emitted = 0u64;
                while at != NO_NODE && emitted < info.count {
                    if !self.emit_large_value(
                        system,
                        nodes,
                        out,
                        report,
                        at,
                        info.element,
                        e.size,
                    )? {
                        return Ok(false);
                    }
                    emitted += 1;
                    at = nodes.get(system, at)?.next;
                }
                let data = emitted * e.size;
                if data < size {
                    self.emit_zero_bytes(system, out, size - data)?;
                }
                return Ok(true);
            }
            if h == b"repeat" && v.children == 3 && info.shape == Shape::Array {
                let e = self.info(system, info.element)?;
                if e.size == 0 {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        index,
                        b"a global's repeated element of zero size",
                    )?;
                    return Ok(false);
                }
                if e.size as usize <= IMAGE {
                    let mut image = Image::new();
                    image.read_only = self.read_only_part;
                    if !self.lay_out(system, nodes, &mut image, v.last, info.element, 0)? {
                        let bad = if image.bad == NO_NODE {
                            index
                        } else {
                            image.bad
                        };
                        let why = image.why;
                        self.unsupported(system, nodes, report, bad, why)?;
                        return Ok(false);
                    }
                    let mut k = 0u64;
                    while k < info.count {
                        self.emit_image_bytes(system, out, &image, e.size)?;
                        k += 1;
                    }
                } else {
                    let mut k = 0u64;
                    while k < info.count {
                        if !self.emit_large_value(
                            system,
                            nodes,
                            out,
                            report,
                            v.last,
                            info.element,
                            e.size,
                        )? {
                            return Ok(false);
                        }
                        k += 1;
                    }
                }
                let data = info.count * e.size;
                if data < size {
                    self.emit_zero_bytes(system, out, size - data)?;
                }
                return Ok(true);
            }
            if h == b"make" && v.children > 2 && info.shape == Shape::Record {
                let ty_at = nodes.get(system, v.first)?.next;
                let at = nodes.get(system, ty_at)?.next;
                if at == NO_NODE {
                    self.emit_zero_bytes(system, out, size)?;
                    return Ok(true);
                }
                let map = nodes.get(system, at)?;
                if !crate::shape::shape::is_map(&map) {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        at,
                        b"a record's value is a map {:field value, ...}",
                    )?;
                    return Ok(false);
                }
                let mut cursor = 0u64;
                let mut fi = 0u64;
                while fi < info.fields as u64 {
                    let f = self.check.types.field(system, info.first + fi)?;
                    if f.bitfield {
                        self.unsupported(
                            system,
                            nodes,
                            report,
                            index,
                            b"a bit-field in a large global record",
                        )?;
                        return Ok(false);
                    }
                    let f_off = f.offset / 8;
                    let f_info = self.info(system, f.ty)?;
                    if f_off > cursor {
                        self.emit_zero_bytes(system, out, f_off - cursor)?;
                    }
                    let mut found = NO_NODE;
                    let mut k = map.first;
                    while k != NO_NODE {
                        let kn = nodes.get(system, k)?;
                        if kn.next == NO_NODE {
                            break;
                        }
                        let mut t = [0u8; NAME_BYTES];
                        let tl = text(system, nodes, &kn, &mut t)?;
                        let name = if tl > 0 && t[0] == b':' {
                            &t[1..tl]
                        } else {
                            &t[..tl]
                        };
                        if f.name == self.check.types.find_word(system, name)? {
                            found = kn.next;
                            break;
                        }
                        k = nodes.get(system, kn.next)?.next;
                    }
                    if found != NO_NODE {
                        if !self.emit_large_value(
                            system,
                            nodes,
                            out,
                            report,
                            found,
                            f.ty,
                            f_info.size,
                        )? {
                            return Ok(false);
                        }
                    } else {
                        self.emit_zero_bytes(system, out, f_info.size)?;
                    }
                    cursor = f_off + f_info.size;
                    fi += 1;
                }
                if cursor < size {
                    self.emit_zero_bytes(system, out, size - cursor)?;
                }
                return Ok(true);
            }
        }
        self.unsupported(
            system,
            nodes,
            report,
            index,
            b"a global's value larger than 8192 bytes other than (make T) or (repeat n E)",
        )?;
        Ok(false)
    }

    fn emit_zero_bytes(
        &mut self,
        system: &mut System,
        out: &mut Output,
        count: u64,
    ) -> Result<(), Error> {
        let mut at = 0u64;
        while at < count {
            let end = (at + LINE as u64).min(count);
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"bytes")?;
            self.emitter.open_vector(system, out)?;
            while at < end {
                self.emitter.number(system, out, 0)?;
                at += 1;
            }
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
        }
        Ok(())
    }

    pub(super) fn expand_const_aggregates(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if index == NO_NODE || depth >= 16 {
            return Ok(());
        }
        let v = nodes.get(system, index)?;
        if v.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &v, &mut w)?;
            if let Some(root) = self.find_const_expr(system, nodes, index, &w[..wl], report)?
                && let Some(mut store) = self.inlines.take()
            {
                let r = Lower::replace_node_from(system, &mut store, nodes, index, root);
                self.inlines = Some(store);
                r?;
                return self.expand_const_aggregates(system, nodes, index, depth + 1, report);
            }
            return Ok(());
        }
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(());
        }
        if crate::shape::shape::is_vector(&v) {
            let mut child = v.first;
            while child != NO_NODE {
                self.expand_const_aggregates(system, nodes, child, depth + 1, report)?;
                child = nodes.get(system, child)?.next;
            }
            return Ok(());
        }
        let head = nodes.get(system, v.first)?;
        if nodes.is(system, &head, b"index")? && v.children == 3 {
            let arr_node = nodes.get(system, head.next)?;
            let idx_node = nodes.get(system, v.last)?;
            if arr_node.kind == Kind::Symbol {
                let mut w = [0u8; NAME_BYTES];
                let wl = text(system, nodes, &arr_node, &mut w)?;
                let k_opt = if idx_node.kind == Kind::Integer && !idx_node.negative {
                    Some(idx_node.value as u64)
                } else if idx_node.kind == Kind::Symbol {
                    let mut kw = [0u8; NAME_BYTES];
                    let kwl = text(system, nodes, &idx_node, &mut kw)?;
                    match self.named_constant(system, &kw[..kwl])? {
                        Some((_, x)) if x >= 0 => Some(x as u64),
                        _ => None,
                    }
                } else {
                    None
                };
                if let (Some(root), Some(k)) = (
                    self.find_const_expr(system, nodes, head.next, &w[..wl], report)?,
                    k_opt,
                )
                    && let Some(mut store) = self.inlines.take()
                {
                    let elem = self.const_array_element(system, &mut store, root, k);
                    let res = match elem {
                        Ok(Some(e)) => {
                            match Lower::replace_node_from(system, &mut store, nodes, index, e) {
                                Ok(()) => Ok(true),
                                Err(err) => Err(err),
                            }
                        }
                        Ok(None) => Ok(false),
                        Err(e) => Err(e),
                    };
                    self.inlines = Some(store);
                    if res? {
                        return self
                            .expand_const_aggregates(system, nodes, index, depth + 1, report);
                    }
                }
            }
        }
        let skip_bare_sym = ((nodes.is(system, &head, b"addr-of")?
            || nodes.is(system, &head, b"borrow")?)
            && v.children == 2
            && nodes.get(system, v.last)?.kind == Kind::Symbol)
            || (nodes.is(system, &head, b"subslice")?
                && head.next != NO_NODE
                && nodes.get(system, head.next)?.kind == Kind::Symbol);
        if skip_bare_sym {
            return Ok(());
        }
        let mut child = head.next;
        while child != NO_NODE {
            self.expand_const_aggregates(system, nodes, child, depth + 1, report)?;
            child = nodes.get(system, child)?.next;
        }
        Ok(())
    }

    pub(super) fn fam_extra_bytes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: Ty,
    ) -> Result<u64, Error> {
        let info = self.info(system, ty)?;
        if info.shape != Shape::Record || info.fields == 0 {
            return Ok(0);
        }
        let last_f = self
            .check
            .types
            .field(system, info.first + info.fields as u64 - 1)?;
        let finfo = self.info(system, last_f.ty)?;
        if finfo.shape != Shape::Array || finfo.count != 0 || finfo.element == UNKNOWN {
            return Ok(0);
        }
        let einfo = self.info(system, finfo.element)?;
        if einfo.size == 0 {
            return Ok(0);
        }
        let v = nodes.get(system, init)?;
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(0);
        }
        let h = nodes.get(system, v.first)?;
        if !nodes.is(system, &h, b"make")? {
            return Ok(0);
        }
        let ty_at = h.next;
        if ty_at == NO_NODE {
            return Ok(0);
        }
        let map_at = nodes.get(system, ty_at)?.next;
        if map_at == NO_NODE {
            return Ok(0);
        }
        let map = nodes.get(system, map_at)?;
        if !crate::shape::shape::is_map(&map) {
            return Ok(0);
        }
        let mut k = map.first;
        while k != NO_NODE {
            let kn = nodes.get(system, k)?;
            if kn.next == NO_NODE {
                break;
            }
            let mut tb = [0u8; NAME_BYTES];
            let tl = text(system, nodes, &kn, &mut tb)?;
            let name = if tl > 0 && tb[0] == b':' {
                &tb[1..tl]
            } else {
                &tb[..tl]
            };
            if self.check.types.find_word(system, name)? == last_f.name {
                let fv = nodes.get(system, kn.next)?;
                if fv.kind == Kind::List && fv.children > 2 && fv.first != NO_NODE {
                    let fh = nodes.get(system, fv.first)?;
                    if nodes.is(system, &fh, b"make")? {
                        return Ok((fv.children as u64 - 2) * einfo.size);
                    }
                }
            }
            k = nodes.get(system, kn.next)?.next;
        }
        Ok(0)
    }

    fn find_const_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &[u8],
        report: &mut Report,
    ) -> Result<Option<u32>, Error> {
        let word = self.check.spell(system, name)?;
        let mut i = 0;
        while i < self.const_expr_count {
            if self.const_exprs[i].0 == word {
                return Ok(Some(self.const_exprs[i].1));
            }
            i += 1;
        }
        self.load_const_expr(system, nodes, index, name, word, report)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn global_data(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        init: u32,
        ty: Ty,
        size: u64,
    ) -> Result<(), Error> {
        self.global_data_named(system, nodes, out, report, b"", init, ty, size)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn global_data_named(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        self_name: &[u8],
        init: u32,
        ty: Ty,
        size: u64,
    ) -> Result<(), Error> {
        let mut inc_path = [0u8; crate::analyze::inputs::PATH];
        if let Some(pl) = self.included(system, nodes, init, &mut inc_path)? {
            let info = self.info(system, ty)?;
            return self.global_bytes(
                system,
                nodes,
                out,
                report,
                init,
                &inc_path[..pl],
                info.size,
                size,
            );
        }
        if size as usize > IMAGE {
            return self.large_global(system, nodes, out, report, init, ty, size);
        }
        let mut image = Image::new();
        image.read_only = self.read_only_part;
        let sn = self_name.len().min(NAME_BYTES);
        image.self_name[..sn].copy_from_slice(&self_name[..sn]);
        image.self_name_length = sn;
        image.self_ty = ty;
        if !self.lay_out(system, nodes, &mut image, init, ty, 0)? {
            self.emitter.close(system, out)?;
            let at = if image.bad == NO_NODE {
                init
            } else {
                image.bad
            };
            let why = image.why;
            return self.unsupported(system, nodes, report, at, why);
        }
        if !self.read_only_part && image.reloc_count == 0 && image.part_count == 0 && size > 0 {
            let mut all_zero = true;
            let mut i = 0usize;
            while i < size as usize {
                if image.bytes[i] != 0 {
                    all_zero = false;
                    break;
                }
                i += 1;
            }
            if all_zero {
                self.emitter.atom(system, out, b"zero")?;
                return self.emitter.close(system, out);
            }
        }
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.close(system, out)?;
        self.emit_image_bytes(system, out, &image, size)?;
        let mut p = 0;
        while p < image.part_count {
            let (name, nl, array, al, offset, length) = image.parts[p];
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"part")?;
            self.emitter.atom(system, out, linker(&name[..nl]))?;
            self.emitter.atom(system, out, linker(&array[..al]))?;
            self.emitter.number(system, out, offset as i128)?;
            self.emitter.number(system, out, length as i128)?;
            self.emitter.close(system, out)?;
            p += 1;
        }
        Ok(())
    }

    pub(super) fn global_parts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        index: u32,
        name: &[u8],
        read: bool,
    ) -> Result<(), Error> {
        let v = nodes.get(system, index)?;
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, v.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut h)?;
        let h = &h[..hl];
        let read = read || h == b"borrow";
        let target =
            if (h == b"borrow" || h == b"addr-of" || h == b"subslice") && head.next != NO_NODE {
                head.next
            } else {
                NO_NODE
            };
        let mut at = head.next;
        while at != NO_NODE {
            self.global_parts(system, nodes, out, report, at, name, read)?;
            at = nodes.get(system, at)?.next;
        }
        if target == NO_NODE || self.part_count == PARTS {
            return Ok(());
        }
        let t = nodes.get(system, target)?;
        if t.kind == Kind::Symbol {
            return Ok(());
        }
        let mut layout_target = target;
        if t.kind == Kind::List && t.first != NO_NODE {
            let th = nodes.get(system, t.first)?;
            if nodes.is(system, &th, b"field")? {
                return Ok(());
            }
            if nodes.is(system, &th, b"index")? {
                let arr_node = th.next;
                let idx_node = if arr_node != NO_NODE {
                    nodes.get(system, arr_node)?.next
                } else {
                    NO_NODE
                };
                let is_zero = idx_node != NO_NODE
                    && nodes.get(system, idx_node)?.kind == Kind::Integer
                    && nodes.get(system, idx_node)?.value == 0;
                let is_cl = arr_node != NO_NODE && {
                    let an = nodes.get(system, arr_node)?;
                    if an.kind == Kind::List && an.first != NO_NODE {
                        let af = nodes.get(system, an.first)?;
                        nodes.is(system, &af, b"compound-lit")?
                    } else {
                        false
                    }
                };
                if is_zero && is_cl {
                    layout_target = arr_node;
                } else {
                    return Ok(());
                }
            }
        }
        let ty = self.type_of(system, nodes, layout_target, UNKNOWN, report)?;
        if ty == UNKNOWN {
            return Ok(());
        }
        let info = self.info(system, ty)?;
        if name.len() + 4 > NAME_BYTES {
            return self.unsupported(
                system,
                nodes,
                report,
                target,
                b"a part of a global whose name is longer than 257 bytes (its symbol would be longer than 260)",
            );
        }
        let mut part = [0u8; NAME_BYTES];
        let n = name.len();
        part[..n].copy_from_slice(&name[..n]);
        part[n] = b'.';
        let pl = n + 1 + decimal((self.part_count + 1) as u64, &mut part[n + 1..]);
        let (size, align) = self.padded(info.size, info.align);
        let read_only = read && self.holds_no_address(system, nodes, layout_target, ty)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"global")?;
        self.emitter.atom(system, out, linker(&part[..pl]))?;
        self.emitter.open_map(system, out)?;
        if read_only {
            self.emitter.atom(system, out, b":read-only")?;
            self.emitter.atom(system, out, b"true")?;
        }
        self.private_entry(system, out)?;
        self.emitter.close(system, out)?;
        self.emitter.number(system, out, size as i128)?;
        self.emitter.number(system, out, align as i128)?;
        self.read_only_part = read;
        let r = self.global_data(system, nodes, out, report, layout_target, ty, size);
        self.read_only_part = false;
        r?;
        self.parts[self.part_count] = (target, part, pl, ty);
        self.part_count += 1;
        Ok(())
    }

    pub(super) fn holds_no_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN {
            return Ok(false);
        }
        let v = nodes.get(system, index)?;
        if v.kind == Kind::Integer
            || v.kind == Kind::Boolean
            || v.kind == Kind::Character
            || v.kind == Kind::Decimal
            || v.kind == Kind::Text
        {
            return Ok(true);
        }
        if v.kind == Kind::Symbol
            && (nodes.is(system, &v, b"nil")? || nodes.is(system, &v, b"unit")?)
        {
            return Ok(true);
        }
        let info = self.info(system, ty)?;
        if info.size as usize > IMAGE {
            return Ok(false);
        }
        let mut path = [0u8; crate::analyze::inputs::PATH];
        if self.included(system, nodes, index, &mut path)?.is_some() {
            return Ok(true);
        }
        let symbols = self.part_symbols;
        let mut image = Image::new();
        let laid = self.lay_out(system, nodes, &mut image, index, ty, 0)?;
        self.part_symbols = symbols;
        Ok(laid && image.reloc_count == 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn large_global(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        init: u32,
        ty: Ty,
        size: u64,
    ) -> Result<(), Error> {
        if self.large_is_zero(system, nodes, init, ty)? {
            self.emitter.atom(system, out, b"zero")?;
            return self.emitter.close(system, out);
        }
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.close(system, out)?;
        let _ = self.emit_large_value(system, nodes, out, report, init, ty, size)?;
        Ok(())
    }

    fn large_is_zero(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
    ) -> Result<bool, Error> {
        let v = nodes.get(system, index)?;
        if v.kind == Kind::Integer || v.kind == Kind::Boolean || v.kind == Kind::Character {
            return Ok(v.value == 0);
        }
        if v.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &v, &mut w)?;
            let word = &w[..wl];
            if word == b"nil" || word == b"unit" {
                return Ok(true);
            }
            if let Some((_, x)) = self.named_constant(system, word)? {
                return Ok(x == 0);
            }
            return Ok(false);
        }
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        let hnode = nodes.get(system, v.first)?;
        let mut head = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &hnode, &mut head)?;
        let h = &head[..hl];
        if (h == b"the" || h == b"cast" || h == b"compound-lit") && v.children == 3 {
            return self.large_is_zero(system, nodes, v.last, ty);
        }
        if h == b"make" && v.children == 2 {
            return Ok(true);
        }
        if h == b"repeat" && v.children == 3 && info.shape == Shape::Array {
            return self.large_is_zero(system, nodes, v.last, info.element);
        }
        if h == b"make" && v.children > 2 && info.shape == Shape::Array {
            let ty_at = nodes.get(system, v.first)?.next;
            let mut at = nodes.get(system, ty_at)?.next;
            if at != NO_NODE {
                let first = nodes.get(system, at)?;
                if crate::shape::shape::is_vector(&first) && first.next == NO_NODE {
                    at = first.first;
                }
            }
            while at != NO_NODE {
                if !self.large_is_zero(system, nodes, at, info.element)? {
                    return Ok(false);
                }
                at = nodes.get(system, at)?.next;
            }
            return Ok(true);
        }
        if h == b"make"
            && v.children > 2
            && (info.shape == Shape::Record || info.shape == Shape::Union)
        {
            let ty_at = nodes.get(system, v.first)?.next;
            let at = nodes.get(system, ty_at)?.next;
            if at == NO_NODE {
                return Ok(true);
            }
            let map = nodes.get(system, at)?;
            if !crate::shape::shape::is_map(&map) {
                return Ok(false);
            }
            let mut k = map.first;
            while k != NO_NODE {
                let kn = nodes.get(system, k)?;
                if kn.next == NO_NODE {
                    break;
                }
                let mut t = [0u8; NAME_BYTES];
                let tl = text(system, nodes, &kn, &mut t)?;
                let name = if tl > 0 && t[0] == b':' {
                    &t[1..tl]
                } else {
                    &t[..tl]
                };
                let field = match self.check.types.select(system, ty, name)? {
                    Some((_, f)) => f,
                    None => return Ok(false),
                };
                if !self.large_is_zero(system, nodes, kn.next, field.ty)? {
                    return Ok(false);
                }
                k = nodes.get(system, kn.next)?.next;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn lay_out(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &mut Image,
        index: u32,
        ty: Ty,
        offset: u64,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN {
            return Ok(image.fail(index, b"a global's value of unknown type"));
        }
        let info = self.info(system, ty)?;
        if offset + info.size > IMAGE as u64 {
            return Ok(image.fail(index, b"a global's value larger than 4096 bytes"));
        }
        let v = nodes.get(system, index)?;
        match v.kind {
            Kind::Integer | Kind::Boolean | Kind::Character => {
                if info.shape == Shape::Ptr || info.shape == Shape::Cap || info.shape == Shape::Fn {
                    let n = if v.negative {
                        -(v.value as i128)
                    } else {
                        v.value as i128
                    };
                    put(image, offset, n, self.xlen);
                    return Ok(true);
                }
                if info.shape == Shape::Float
                    && (info.size == 4 || info.size == 8 || info.size == 16)
                {
                    let bits = Lower::float_bits(v.value, v.negative, (info.size * 8) as u32) as i128;
                    put(image, offset, bits, info.size);
                    return Ok(true);
                }
                if !info.integral()
                    && info.shape != Shape::Bool
                    && info.shape != Shape::Char
                    && info.shape != Shape::Enum
                {
                    return Ok(image.fail(
                        index,
                        b"a number in a global's value where its type is not a number",
                    ));
                }
                let n = self.canonical(system, &v, ty)?;
                put(image, offset, n, info.size);
                return Ok(true);
            }
            Kind::Decimal => {
                if info.shape != Shape::Float
                    || (info.size != 4 && info.size != 8 && info.size != 16)
                {
                    return Ok(image.fail(
                        index,
                        b"a decimal in a global's value where its type is not f32, f64, or f128",
                    ));
                }
                let mut t = [0u8; 1024];
                let n = nodes.text(system, &v, &mut t)?;
                let num = cap_common::lisp::atom::Atom::number_part(&t[..n]);
                let parsed = if info.size == 16 {
                    crate::emit::decimal::bits128(num)
                } else {
                    match crate::emit::decimal::bits(num, info.bits >= 64) {
                        Ok(b) => Ok(b as u128),
                        Err(e) => Err(e),
                    }
                };
                match parsed {
                    Ok(b) => {
                        put(image, offset, b as i128, info.size);
                        return Ok(true);
                    }
                    Err(_) => {
                        return Ok(image.fail(
                            index,
                            b"a decimal literal that does not fit its float type",
                        ));
                    }
                }
            }
            Kind::Text | Kind::Bytes => {
                if info.shape != Shape::Array || info.element != U8 {
                    return Ok(image.fail(
                        index,
                        b"a string in a global's value where its type is not (array u8 n)",
                    ));
                }
                if v.text_length > info.size {
                    return Ok(image.fail(index, b"a string longer than its array"));
                }
                let mut i = 0;
                while i < v.text_length {
                    image.bytes[(offset + i) as usize] = nodes.value(system, &v, i)?;
                    i += 1;
                }
                return Ok(true);
            }
            Kind::Symbol => {
                return self.lay_out_name(system, nodes, image, index, &info, offset, false, 0);
            }
            Kind::List => {}
        }
        if v.first == NO_NODE {
            return Ok(image.fail(index, b"a global's value that is not constant"));
        }
        let head = nodes.get(system, v.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut h)?;
        match &h[..hl] {
            b"the" | b"cast" | b"compound-lit" if v.children == 3 => {
                self.lay_out(system, nodes, image, v.last, ty, offset)
            }
            b"bytes" if v.children == 2 => self.lay_out(system, nodes, image, v.last, ty, offset),
            b"byte-array"
                if v.children == 2 && info.shape == Shape::Array && info.element == U8 =>
            {
                let vec = nodes.get(system, v.last)?;
                let mut at = vec.first;
                let mut i = 0u64;
                while at != NO_NODE {
                    if i >= info.size {
                        return Ok(image.fail(at, b"more elements than the array holds"));
                    }
                    let elem = nodes.get(system, at)?;
                    if elem.kind != Kind::Integer {
                        return Ok(image.fail(at, b"a global's value that is not constant"));
                    }
                    image.bytes[(offset + i) as usize] = elem.value as u8;
                    i += 1;
                    at = elem.next;
                }
                Ok(true)
            }
            b"make" => self.lay_out_make(system, nodes, image, index, offset),
            b"sizeof" | b"alignof" | b"offsetof"
                if info.integral() || (!self.check.types.purecap && info.shape == Shape::Ptr) =>
            {
                match self.layout_value(system, nodes, index, &h[..hl])? {
                    Some(n) => {
                        put(image, offset, n as i128, info.size);
                        Ok(true)
                    }
                    None => Ok(image.fail(index, b"a global's value that is not constant")),
                }
            }
            b"subslice" if info.shape == Shape::Slice && v.children >= 3 => {
                let x = head.next;
                self.lay_out_subslice(system, nodes, image, index, x, &info, offset)
            }
            b"borrow" | b"addr-of"
                if v.children == 2 && {
                    let mut w = [0u8; NAME_BYTES];
                    self.part_name(v.last, &mut w).0 > 0
                } =>
            {
                let mut w = [0u8; NAME_BYTES];
                let wl = self.part_name(v.last, &mut w).0;
                if !self.address_fits(&info) {
                    return Ok(image.fail(
                        index,
                        b"an address in a global's value where pointers are capabilities",
                    ));
                }
                Ok(self.relocate(image, index, offset, &w[..wl], info.mode == READ))
            }
            b"repeat" if v.children == 3 && info.shape == Shape::Array => {
                let e = self.info(system, info.element)?;
                let mut i = 0;
                while i < info.count {
                    if !self.lay_out(
                        system,
                        nodes,
                        image,
                        v.last,
                        info.element,
                        offset + i * e.size,
                    )? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            b"cap-with-address" if v.children == 3 => {
                let mut base = nodes.get(system, head.next)?;
                while base.kind == Kind::List && base.children == 3 {
                    let bh = nodes.get(system, base.first)?;
                    if nodes.is(system, &bh, b"cast")? || nodes.is(system, &bh, b"the")? {
                        base = nodes.get(system, base.last)?;
                    } else {
                        break;
                    }
                }
                if base.kind == Kind::Symbol && nodes.is(system, &base, b"nil")? {
                    return self.lay_out(system, nodes, image, v.last, USIZE, offset);
                }
                Ok(image.fail(index, b"a global's value that is not constant"))
            }
            b"addr-of" if v.children == 2 && nodes.get(system, v.last)?.kind == Kind::Symbol => {
                self.lay_out_name(system, nodes, image, v.last, &info, offset, true, 0)
            }
            b"addr-of" if v.children == 2 => {
                if let Some(const_addr) = self.const_index_address(system, nodes, v.last)? {
                    let w = if info.shape == Shape::Ptr
                        || info.shape == Shape::Cap
                        || info.shape == Shape::Fn
                    {
                        self.xlen
                    } else {
                        info.size
                    };
                    put(image, offset, const_addr, w);
                    return Ok(true);
                }
                if let Some((at, _, addend, _)) =
                    self.address_offset(system, nodes, image, v.last)?
                {
                    return self
                        .lay_out_name(system, nodes, image, at, &info, offset, true, addend);
                }
                let at = self.element_zero(system, nodes, v.last)?;
                if at == NO_NODE {
                    return Ok(image.fail(index, b"an address in a global's value other than of a function, a global or its element 0"));
                }
                self.lay_out_name(system, nodes, image, at, &info, offset, true, 0)
            }
            b"add.wrap" | b"add.trap" | b"sub.wrap" | b"sub.trap" if v.children == 3 => {
                let is_sub = h[0] == b's';
                let a = head.next;
                let b = v.last;
                let ka = self.const_int_expr(system, nodes, a)?;
                let kb = self.const_int_expr(system, nodes, b)?;
                if let (Some(va), Some(vb)) = (ka, kb) {
                    let res = if is_sub {
                        va.wrapping_sub(vb)
                    } else {
                        va.wrapping_add(vb)
                    };
                    put(image, offset, res, info.size);
                    return Ok(true);
                }
                let (addr_node, delta) = if let Some(va) = ka
                    && !is_sub
                {
                    (b, va)
                } else if let Some(vb) = kb {
                    (a, if is_sub { vb.wrapping_neg() } else { vb })
                } else {
                    return Ok(image.fail(index, b"a global's value that is not constant"));
                };
                if let Some((sym_node, base_addend)) =
                    self.const_addr_target(system, nodes, image, addr_node)?
                {
                    let total = base_addend.wrapping_add(delta as u64);
                    return self
                        .lay_out_name(system, nodes, image, sym_node, &info, offset, true, total);
                }
                Ok(image.fail(index, b"a global's value that is not constant"))
            }
            _ => {
                if info.shape == Shape::Record
                    && head.kind == Kind::Symbol
                    && v.children as u64 == 1 + info.fields as u64
                    && self
                        .check
                        .declarations
                        .find(system, &h[..hl])
                        .map_err(Error::Window)?
                        == Some(crate::analyze::declarations::FUNCTION)
                {
                    let mut at = head.next;
                    let mut i = 0u64;
                    while at != NO_NODE && i < info.fields as u64 {
                        let f = self.check.types.field(system, info.first + i)?;
                        if !self.lay_out(system, nodes, image, at, f.ty, offset + f.offset / 8)? {
                            return Ok(false);
                        }
                        at = nodes.get(system, at)?.next;
                        i += 1;
                    }
                    return Ok(true);
                }
                if info.integral()
                    && let Some(val) = self.check.amount(system, nodes, index)?
                {
                    put(image, offset, val as i128, info.size);
                    return Ok(true);
                }
                Ok(image.fail(index, b"a global's value that is not constant"))
            }
        }
    }

    fn lay_out_make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &mut Image,
        index: u32,
        offset: u64,
    ) -> Result<bool, Error> {
        let v = nodes.get(system, index)?;
        if v.children == 2 {
            return Ok(true);
        }
        let head = nodes.get(system, v.first)?;
        let ty_at = head.next;
        if ty_at == NO_NODE {
            return Ok(image.fail(index, b"a global's value that is not constant"));
        }
        let made = match self.check.types.parse(system, nodes, ty_at)? {
            Parsed::Type(t) => t,
            Parsed::Bad(_) => return Ok(image.fail(index, b"a global's value of unknown type")),
        };
        let info = self.info(system, made)?;
        let mut at = nodes.get(system, ty_at)?.next;
        match info.shape {
            Shape::Record | Shape::Union => {
                if at == NO_NODE {
                    return Ok(true);
                }
                let map = nodes.get(system, at)?;
                if !crate::shape::shape::is_map(&map) {
                    return Ok(image.fail(at, b"a record's value is a map {:field value, ...}"));
                }
                let mut k = map.first;
                while k != NO_NODE {
                    let kn = nodes.get(system, k)?;
                    if kn.next == NO_NODE {
                        break;
                    }
                    let mut t = [0u8; NAME_BYTES];
                    let tl = text(system, nodes, &kn, &mut t)?;
                    let name = if tl > 0 && t[0] == b':' {
                        &t[1..tl]
                    } else {
                        &t[..tl]
                    };
                    let field = match self.check.types.select(system, made, name)? {
                        Some((_, f)) => f,
                        None => return Ok(image.fail(k, b"no such field")),
                    };
                    if field.bitfield {
                        let mut vn = nodes.get(system, kn.next)?;
                        while vn.kind == Kind::List && vn.children == 3 {
                            let vh = nodes.get(system, vn.first)?;
                            if nodes.is(system, &vh, b"the")? || nodes.is(system, &vh, b"cast")? {
                                vn = nodes.get(system, vn.last)?;
                            } else {
                                break;
                            }
                        }
                        let raw: u64 = match vn.kind {
                            Kind::Integer => {
                                if vn.negative {
                                    (vn.value as u64).wrapping_neg()
                                } else {
                                    vn.value as u64
                                }
                            }
                            Kind::Boolean => {
                                if vn.value != 0 {
                                    1
                                } else {
                                    0
                                }
                            }
                            _ => {
                                return Ok(image.fail(k, b"a bit-field in a global's value"));
                            }
                        };
                        let mut bi = 0u64;
                        while bi < field.width as u64 {
                            if ((raw >> bi) & 1) != 0 {
                                let bit_pos = offset * 8 + field.offset + bi;
                                image.bytes[(bit_pos / 8) as usize] |= 1u8 << (bit_pos % 8);
                            }
                            bi += 1;
                        }
                        k = nodes.get(system, kn.next)?.next;
                        continue;
                    }
                    if !self.lay_out(
                        system,
                        nodes,
                        image,
                        kn.next,
                        field.ty,
                        offset + field.offset / 8,
                    )? {
                        return Ok(false);
                    }
                    k = nodes.get(system, kn.next)?.next;
                }
                Ok(true)
            }
            Shape::Array => {
                let element = info.element;
                let size = self.info(system, element)?.size;
                if at != NO_NODE {
                    let first = nodes.get(system, at)?;
                    if crate::shape::shape::is_vector(&first) && first.next == NO_NODE {
                        at = first.first;
                    }
                }
                let mut i = 0u64;
                while at != NO_NODE {
                    if info.count != 0 && i >= info.count {
                        return Ok(image.fail(at, b"more elements than the array holds"));
                    }
                    if !self.lay_out(system, nodes, image, at, element, offset + i * size)? {
                        return Ok(false);
                    }
                    i += 1;
                    at = nodes.get(system, at)?.next;
                }
                Ok(true)
            }
            Shape::Tuple => {
                let mut i = 0u64;
                while at != NO_NODE {
                    let mut t = [0u8; 12];
                    let d = decimal(i, &mut t);
                    let f = match self.check.types.select(system, made, &t[..d])? {
                        Some((_, f)) => f,
                        None => return Ok(image.fail(at, b"more elements than the tuple holds")),
                    };
                    if !self.lay_out(system, nodes, image, at, f.ty, offset + f.offset / 8)? {
                        return Ok(false);
                    }
                    i += 1;
                    at = nodes.get(system, at)?.next;
                }
                Ok(true)
            }
            Shape::Option => {
                if at == NO_NODE {
                    return Ok(true);
                }
                let e = self.info(system, info.element)?;
                let val_off = if info.size == e.size {
                    offset
                } else {
                    put(image, offset, 1, 1);
                    offset + if e.align < 1 { 1 } else { e.align }
                };
                self.lay_out(system, nodes, image, at, info.element, val_off)
            }
            Shape::Variant => {
                if at == NO_NODE {
                    return Ok(true);
                }
                let vector = nodes.get(system, at)?;
                if vector.first == NO_NODE {
                    return Ok(image.fail(at, b"empty variant constructor in global"));
                }
                let case_node = nodes.get(system, vector.first)?;
                let mut t = [0u8; NAME_BYTES];
                let n = text(system, nodes, &case_node, &mut t)?;
                if n < 2 || t[0] != b':' {
                    return Ok(image.fail(at, b"variant case name expected"));
                }
                let (number, case_at, width) =
                    match self.check.types.variant_case(system, made, &t[1..n])? {
                        Some(c) => c,
                        None => return Ok(image.fail(at, b"unknown variant case")),
                    };
                if number != 0 {
                    put(
                        image,
                        offset,
                        number as i128,
                        crate::types::types::tag_bytes(info.count),
                    );
                }
                let first = info.first + case_at + 1;
                let values = case_node.next;
                let map = if values == NO_NODE {
                    None
                } else {
                    let vn = nodes.get(system, values)?;
                    if cap_common::lisp::shape::is_map(&vn) && width > 0 {
                        Some(vn)
                    } else {
                        None
                    }
                };
                let mut j = 0u64;
                let mut value = match map {
                    Some(m) => m.first,
                    None => values,
                };
                while value != NO_NODE {
                    let mut f = None;
                    if map.is_some() {
                        let key = nodes.get(system, value)?;
                        let mut k = [0u8; NAME_BYTES];
                        let kl = text(system, nodes, &key, &mut k)?;
                        let mut i = 0u64;
                        while i < width as u64 {
                            let field = self.check.types.case(system, first + i)?;
                            if kl > 1
                                && field.name == self.check.types.find_word(system, &k[1..kl])?
                            {
                                f = Some(field);
                                break;
                            }
                            i += 1;
                        }
                        value = key.next;
                        if value == NO_NODE {
                            break;
                        }
                    } else if j < width as u64 {
                        f = Some(self.check.types.case(system, first + j)?);
                    }
                    if let Some(field) = f
                        && !self.lay_out(
                            system,
                            nodes,
                            image,
                            value,
                            field.ty,
                            offset + field.offset / 8,
                        )?
                    {
                        return Ok(false);
                    }
                    j += 1;
                    value = nodes.get(system, value)?.next;
                }
                Ok(true)
            }
            _ => Ok(image.fail(
                index,
                b"a global's value made of a type other than a record or array",
            )),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &mut Image,
        index: u32,
        info: &crate::types::info::Info,
        offset: u64,
        address_of: bool,
        addend: u64,
    ) -> Result<bool, Error> {
        let v = nodes.get(system, index)?;
        let mut w = [0u8; NAME_BYTES];
        let wl = text(system, nodes, &v, &mut w)?;
        let word = &w[..wl];
        if word == b"nil" && !address_of {
            return Ok(true);
        }
        if !address_of && let Some((_, x)) = self.named_constant(system, word)? {
            put(image, offset, x, info.size);
            return Ok(true);
        }
        let kind = match self.check.declarations.find(system, word) {
            Ok(k) => k,
            Err(e) => return Err(Error::Window(e)),
        };
        let addressable = kind == Some(crate::analyze::declarations::FUNCTION)
            || (address_of && kind == Some(crate::analyze::declarations::GLOBAL))
            || (kind.is_none() && (address_of || info.shape == Shape::Fn));
        if !addressable {
            return Ok(image.fail(index, b"a name in a global's value that is not a constant or a function, or (addr-of global)"));
        }
        if !self.address_fits(info) {
            return Ok(image.fail(
                index,
                b"an address in a global's value where pointers are capabilities",
            ));
        }
        let is_cap = self.capability_words() && info.caps;
        let mut real = [0u8; NAME_BYTES];
        let rl = self.link_name(system, word, &mut real)?;
        Ok(self.relocate_ext(
            image,
            index,
            offset,
            &real[..rl],
            info.mode == READ,
            is_cap,
            addend,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out_subslice(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        image: &mut Image,
        index: u32,
        x: u32,
        info: &crate::types::info::Info,
        offset: u64,
    ) -> Result<bool, Error> {
        if !self.capability_words() && (info.caps || self.check.types.purecap) {
            return Ok(image.fail(
                index,
                b"an address in a global's value where pointers are capabilities",
            ));
        }
        let mut w = [0u8; NAME_BYTES];
        let xn = nodes.get(system, x)?;
        let (mut wl, mut xt) = self.part_name(x, &mut w);
        if wl == 0 && xn.kind == Kind::Symbol {
            wl = text(system, nodes, &xn, &mut w)?;
            let kind = match self.check.declarations.find(system, &w[..wl]) {
                Ok(k) => k,
                Err(e) => return Err(Error::Window(e)),
            };
            let value = match self.check.declarations.value(system, &w[..wl]) {
                Ok(v) => v,
                Err(e) => return Err(Error::Window(e)),
            };
            match value {
                Some(v) if kind == Some(crate::analyze::declarations::GLOBAL) => {
                    xt = v.ty;
                    let mut real = [0u8; NAME_BYTES];
                    let rl = self.link_name(system, &w[..wl], &mut real)?;
                    w[..rl].copy_from_slice(&real[..rl]);
                    wl = rl;
                }
                _ => wl = 0,
            }
        }
        let count = if xt == UNKNOWN {
            None
        } else {
            let a = self.info(system, xt)?;
            if a.shape == Shape::Array {
                Some(a.count)
            } else {
                None
            }
        };
        let a_at = xn.next;
        let b_at = if a_at == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, a_at)?.next
        };
        let a = if a_at == NO_NODE {
            None
        } else {
            self.check.amount(system, nodes, a_at)?
        };
        let b = if b_at == NO_NODE {
            match count {
                Some(c) => Some(c as u128),
                None => None,
            }
        } else {
            self.check.amount(system, nodes, b_at)?
        };
        if self.capability_words()
            && let (Some(c), Some(a), Some(b)) = (count, a, b)
            && wl > 0
            && a <= b
            && b <= c as u128
            && (a > 0 || b < c as u128)
        {
            return self.part_symbol(
                system,
                image,
                index,
                &w[..wl],
                xt,
                a as u64,
                b as u64,
                offset,
            );
        }
        let b = match (count, a, b) {
            (Some(c), Some(0), Some(b)) if wl > 0 && b <= c as u128 => b,
            _ => {
                return Ok(image.fail(
                    index,
                    b"a sub-slice in a global's value other than (subslice x 0 [b]) of a global or constant array",
                ));
            }
        };
        if !self.relocate(image, index, offset, &w[..wl], false) {
            return Ok(false);
        }
        put(image, offset + self.address_width(), b as i128, self.xlen);
        Ok(true)
    }

    fn lend_string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        lend: bool,
    ) -> Result<(), Error> {
        let s = nodes.get(system, index)?;
        let mut list = Node::new(Kind::List, s.parent, s.id, s.start);
        list.next = s.next;
        list.synthetic = true;
        nodes.set(system, index, &list)?;
        let sub_at = if lend {
            let mut borrow = Node::new(Kind::Symbol, index, s.id, s.start);
            borrow.synthetic = true;
            borrow.text = nodes.add_value(system, b"borrow")?;
            borrow.text_length = 6;
            nodes.add(system, &borrow)?;
            let mut sub = Node::new(Kind::List, index, s.id, s.start);
            sub.synthetic = true;
            nodes.add(system, &sub)?
        } else {
            index
        };
        let mut word = Node::new(Kind::Symbol, sub_at, s.id, s.start);
        word.synthetic = true;
        word.text = nodes.add_value(system, b"subslice")?;
        word.text_length = 8;
        nodes.add(system, &word)?;
        let mut string = s;
        string.kind = Kind::Bytes;
        string.parent = sub_at;
        string.next = NO_NODE;
        nodes.add(system, &string)?;
        let mut zero = Node::new(Kind::Integer, sub_at, s.id, s.start);
        zero.synthetic = true;
        nodes.add(system, &zero)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn load_const_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &[u8],
        word: u32,
        report: &mut Report,
    ) -> Result<Option<u32>, Error> {
        if self.const_expr_count >= super::CONST_EXPRS {
            return Ok(None);
        }
        let mut kind = match self.check.declarations.find(system, name) {
            Ok(k) => k,
            Err(e) => return Err(Error::Window(e)),
        };
        if kind.is_none() && name.contains(&b'.') {
            let _ = self
                .check
                .find_member(system, nodes, index, name, true, report)?;
            kind = match self.check.declarations.find(system, name) {
                Ok(k) => k,
                Err(e) => return Err(Error::Window(e)),
            };
        }
        if kind != Some(crate::analyze::declarations::CONSTANT) {
            return Ok(None);
        }
        let mut link = [0u8; NAME_BYTES];
        let ll = match self.check.link_find(system, name, &mut link)? {
            Some(l) => l,
            None => return Ok(None),
        };
        let mut sep = 0usize;
        while sep + 1 < ll {
            if link[sep] == b'_' && link[sep + 1] == b'_' {
                break;
            }
            sep += 1;
        }
        if sep == 0 || sep + 2 >= ll {
            return Ok(None);
        }
        let from = match self.check.scope_of(system, &link[..sep])? {
            Some(s) => s,
            None => return Ok(None),
        };
        let own = &link[sep + 2..ll];
        let mut o = match self.check.enter(system, from, report)? {
            Some(o) => o,
            None => return Ok(None),
        };
        let mut found_root: Option<u32> = None;
        let mut result: Result<(), Error> = Ok(());
        loop {
            match o.filter.next(system) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            let root = match o.filter.nodes.get(system, 0) {
                Ok(r) => r,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            if root.kind != Kind::List || root.first == NO_NODE {
                continue;
            }
            let head = match o.filter.nodes.get(system, root.first) {
                Ok(h) => h,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            let mut hb = [0u8; NAME_BYTES];
            let hl = match text(system, &mut o.filter.nodes, &head, &mut hb) {
                Ok(l) => l,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            let is_const = &hb[..hl] == b"defconst"
                || (&hb[..hl] == b"def"
                    && match crate::shape::shape::is_const_def(system, &mut o.filter.nodes, 0) {
                        Ok(c) => c,
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    });
            if !is_const {
                continue;
            }
            let head = match o.filter.nodes.get(system, root.first) {
                Ok(h) => h,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            if head.next == NO_NODE {
                continue;
            }
            let nn = match o.filter.nodes.get(system, head.next) {
                Ok(n) => n,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            let mut nb = [0u8; NAME_BYTES];
            let nl = match text(system, &mut o.filter.nodes, &nn, &mut nb) {
                Ok(l) => l,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            if &nb[..nl] != own || nn.next == NO_NODE {
                continue;
            }
            let ty_n = match o.filter.nodes.get(system, nn.next) {
                Ok(t) => t,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            if ty_n.next == NO_NODE {
                break;
            }
            let init = ty_n.next;
            if let Some(mut store) = self.inlines.take() {
                let copied = Lower::copy_tree(system, &mut o.filter.nodes, &mut store, init, NO_NODE);
                self.inlines = Some(store);
                match copied {
                    Ok(r) => {
                        self.const_exprs[self.const_expr_count] = (word, r);
                        self.const_expr_count += 1;
                        found_root = Some(r);
                    }
                    Err(e) => result = Err(e),
                }
            }
            break;
        }
        self.check.leave(system, o, report);
        result?;
        Ok(found_root)
    }

    fn part_name(&self, index: u32, out: &mut [u8; NAME_BYTES]) -> (usize, Ty) {
        let mut i = 0;
        while i < self.part_count {
            if self.parts[i].0 == index {
                let (_, name, nl, ty) = self.parts[i];
                out[..nl].copy_from_slice(&name[..nl]);
                return (nl, ty);
            }
            i += 1;
        }
        (0, UNKNOWN)
    }

    #[allow(clippy::too_many_arguments)]
    fn part_symbol(
        &mut self,
        system: &mut System,
        image: &mut Image,
        index: u32,
        array: &[u8],
        xt: Ty,
        a: u64,
        b: u64,
        offset: u64,
    ) -> Result<bool, Error> {
        let x = self.info(system, xt)?;
        let e = self.info(system, x.element)?;
        let start = a * e.size;
        let length = (b - a) * e.size;
        let r = self.check.realisation;
        let exact = crate::emit::capabilities::representable_length(r, length) == length;
        let need = 1u64
            << (!crate::emit::capabilities::representable_mask(r, length))
                .trailing_ones()
                .min(63);
        let (_, base_align) = self.padded(x.size, x.align);
        if !exact || need > base_align || !start.is_multiple_of(need) {
            return Ok(image.fail(
                index,
                b"a sub-slice in a global's value whose capability bounds would not be exact",
            ));
        }
        if image.part_count == PART_SYMBOLS {
            return Ok(image.fail(
                index,
                b"more than 8 sub-slices of parts in a global's value",
            ));
        }
        self.part_symbols += 1;
        let mut name = [0u8; NAME_BYTES];
        let n = self.top_name_length.min(NAME_BYTES - 10);
        name[..n].copy_from_slice(&self.top_name[..n]);
        let suffix = b".part.";
        name[n..n + suffix.len()].copy_from_slice(suffix);
        let mut nl = n + suffix.len();
        nl += decimal(self.part_symbols as u64, &mut name[nl..]);
        let mut array_name = [0u8; NAME_BYTES];
        array_name[..array.len()].copy_from_slice(array);
        image.parts[image.part_count] = (name, nl, array_name, array.len(), start, length);
        image.part_count += 1;
        if !self.relocate(image, index, offset, &name[..nl], false) {
            return Ok(false);
        }
        put(
            image,
            offset + self.address_width(),
            (b - a) as i128,
            self.xlen,
        );
        Ok(true)
    }

    pub(super) fn record_const_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name_node: &Node,
        init: u32,
    ) -> Result<(), Error> {
        if init == NO_NODE || self.const_expr_count >= super::CONST_EXPRS {
            return Ok(());
        }
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, name_node, &mut t)?;
        let word = self.check.spell(system, &t[..l])?;
        let mut store = match self.inlines.take() {
            Some(s) => s,
            None => return Ok(()),
        };
        let copied = Lower::copy_tree(system, nodes, &mut store, init, NO_NODE);
        self.inlines = Some(store);
        let root = copied?;
        let mut i = 0;
        while i < self.const_expr_count {
            if self.const_exprs[i].0 == word {
                self.const_exprs[i].1 = root;
                return Ok(());
            }
            i += 1;
        }
        self.const_exprs[self.const_expr_count] = (word, root);
        self.const_expr_count += 1;
        Ok(())
    }

    fn relocate(
        &mut self,
        image: &mut Image,
        index: u32,
        offset: u64,
        word: &[u8],
        read: bool,
    ) -> bool {
        self.relocate_ext(image, index, offset, word, read, self.capability_words(), 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn relocate_ext(
        &mut self,
        image: &mut Image,
        index: u32,
        offset: u64,
        word: &[u8],
        read: bool,
        is_cap: bool,
        addend: u64,
    ) -> bool {
        if image.reloc_count == RELOCS {
            return image.fail(index, b"more than 1024 addresses in a global's value");
        }
        let mut entry = Reloc {
            offset,
            name: [0u8; NAME_BYTES],
            name_length: word.len(),
            read_only: read || image.read_only,
            is_cap,
            addend,
        };
        entry.name[..word.len()].copy_from_slice(word);
        image.relocs[image.reloc_count] = entry;
        image.reloc_count += 1;
        let mut k = image.reloc_count - 1;
        while k > 0 && image.relocs[k - 1].offset > image.relocs[k].offset {
            image.relocs.swap(k - 1, k);
            k -= 1;
        }
        true
    }

    fn replace_node_from(
        system: &mut System,
        store: &mut Nodes,
        nodes: &mut Nodes,
        index: u32,
        src_root: u32,
    ) -> Result<(), Error> {
        let old = nodes.get(system, index)?;
        let src = store.get(system, src_root)?;
        let mut repl = src;
        repl.parent = old.parent;
        repl.next = old.next;
        repl.first = NO_NODE;
        repl.last = NO_NODE;
        repl.children = 0;
        repl.synthetic = true;
        repl.length = 0;
        if src.text_length > 0 {
            let mut i = 0u64;
            let mut chunk = [0u8; 256];
            let mut start = None;
            while i < src.text_length {
                let mut k = 0;
                while k < 256 && i < src.text_length {
                    chunk[k] = store.value(system, &src, i)?;
                    k += 1;
                    i += 1;
                }
                let at = nodes.add_value(system, &chunk[..k])?;
                if start.is_none() {
                    start = Some(at);
                }
            }
            repl.text = start.unwrap_or(0);
        }
        nodes.set(system, index, &repl)?;
        let mut child = src.first;
        while child != NO_NODE {
            Lower::copy_tree(system, store, nodes, child, index)?;
            child = store.get(system, child)?.next;
        }
        Ok(())
    }

    pub(super) fn strings_to_slices(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        ty: Ty,
        depth: u32,
    ) -> Result<(), Error> {
        if ty == UNKNOWN || index == NO_NODE || depth == 64 {
            return Ok(());
        }
        let v = nodes.get(system, index)?;
        let info = self.info(system, ty)?;
        if v.kind == Kind::Text || v.kind == Kind::Bytes {
            if info.shape == Shape::Lease {
                let s = self.info(system, info.element)?;
                if s.shape == Shape::Slice && s.element == U8 {
                    self.lend_string(system, nodes, index, true)?;
                }
            } else if info.shape == Shape::Slice && info.element == U8 {
                self.lend_string(system, nodes, index, false)?;
            }
            return Ok(());
        }
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, v.first)?;
        if nodes.is(system, &head, b"the")? && v.children == 3 {
            return self.strings_to_slices(system, nodes, v.last, ty, depth + 1);
        }
        if nodes.is(system, &head, b"bytes")? && v.children == 2 {
            return self.strings_to_slices(system, nodes, v.last, ty, depth + 1);
        }
        if !nodes.is(system, &head, b"make")? || head.next == NO_NODE {
            if info.shape == Shape::Record
                && head.kind == Kind::Symbol
                && v.children as u64 == 1 + info.fields as u64
            {
                let mut at = head.next;
                let mut i = 0u64;
                while at != NO_NODE && i < info.fields as u64 {
                    let f = self.check.types.field(system, info.first + i)?;
                    self.strings_to_slices(system, nodes, at, f.ty, depth + 1)?;
                    at = nodes.get(system, at)?.next;
                    i += 1;
                }
            }
            return Ok(());
        }
        let made = match self.check.types.parse(system, nodes, head.next)? {
            Parsed::Type(t) => t,
            Parsed::Bad(_) => return Ok(()),
        };
        let m = self.info(system, made)?;
        let mut at = nodes.get(system, head.next)?.next;
        match m.shape {
            Shape::Record if at != NO_NODE => {
                let map = nodes.get(system, at)?;
                let mut k = map.first;
                while k != NO_NODE {
                    let kn = nodes.get(system, k)?;
                    if kn.next == NO_NODE {
                        break;
                    }
                    let mut t = [0u8; NAME_BYTES];
                    let tl = text(system, nodes, &kn, &mut t)?;
                    let name = if tl > 0 && t[0] == b':' {
                        &t[1..tl]
                    } else {
                        &t[..tl]
                    };
                    if let Some((_, f)) = self.check.types.select(system, made, name)? {
                        self.strings_to_slices(system, nodes, kn.next, f.ty, depth + 1)?;
                    }
                    k = nodes.get(system, kn.next)?.next;
                }
            }
            Shape::Array | Shape::Option => {
                while at != NO_NODE {
                    self.strings_to_slices(system, nodes, at, m.element, depth + 1)?;
                    at = nodes.get(system, at)?.next;
                }
            }
            Shape::Tuple => {
                let mut i = 0u32;
                while at != NO_NODE {
                    let mut t = [0u8; 12];
                    let d = decimal(i as u64, &mut t);
                    if let Some((_, f)) = self.check.types.select(system, made, &t[..d])? {
                        self.strings_to_slices(system, nodes, at, f.ty, depth + 1)?;
                    }
                    at = nodes.get(system, at)?.next;
                    i += 1;
                }
            }
            Shape::Variant if at != NO_NODE => {
                let vector = nodes.get(system, at)?;
                if vector.first != NO_NODE {
                    let case_node = nodes.get(system, vector.first)?;
                    let mut t = [0u8; NAME_BYTES];
                    let n = text(system, nodes, &case_node, &mut t)?;
                    if n >= 2
                        && t[0] == b':'
                        && let Some((_, case_at, width)) =
                            self.check.types.variant_case(system, made, &t[1..n])?
                    {
                        let first = m.first + case_at + 1;
                        let values = case_node.next;
                        let map = if values == NO_NODE {
                            None
                        } else {
                            let vn = nodes.get(system, values)?;
                            if cap_common::lisp::shape::is_map(&vn) && width > 0 {
                                Some(vn)
                            } else {
                                None
                            }
                        };
                        let mut j = 0u64;
                        let mut value = match map {
                            Some(mp) => mp.first,
                            None => values,
                        };
                        while value != NO_NODE {
                            let mut f = None;
                            if map.is_some() {
                                let key = nodes.get(system, value)?;
                                let mut k = [0u8; NAME_BYTES];
                                let kl = text(system, nodes, &key, &mut k)?;
                                let mut i = 0u64;
                                while i < width as u64 {
                                    let field = self.check.types.case(system, first + i)?;
                                    if kl > 1
                                        && field.name
                                            == self.check.types.find_word(system, &k[1..kl])?
                                    {
                                        f = Some(field);
                                        break;
                                    }
                                    i += 1;
                                }
                                value = key.next;
                                if value == NO_NODE {
                                    break;
                                }
                            } else if j < width as u64 {
                                f = Some(self.check.types.case(system, first + j)?);
                            }
                            if let Some(field) = f {
                                self.strings_to_slices(system, nodes, value, field.ty, depth + 1)?;
                            }
                            j += 1;
                            value = nodes.get(system, value)?.next;
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Reloc {
    const EMPTY: Reloc = Reloc {
        offset: 0,
        name: [0; NAME_BYTES],
        name_length: 0,
        read_only: false,
        is_cap: false,
        addend: 0,
    };
}

fn put(image: &mut Image, offset: u64, n: i128, size: u64) {
    let u = n as u128;
    let mut i = 0;
    while i < size && i < 16 {
        image.bytes[(offset + i) as usize] = (u >> (8 * i)) as u8;
        i += 1;
    }
}
