// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::analyze::inputs::PATH;
use crate::report::Report;
use crate::types::info::Ty;

use super::{Lower, Place, Value};

const LINE: usize = 64;

impl Lower {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn global_bytes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        at: u32,
        path: &[u8],
        count: u64,
        size: u64,
    ) -> Result<(), Error> {
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.close(system, out)?;
        if !self.read_included(system, nodes, out, report, at, path, count, None)? {
            return Ok(());
        }
        let mut left = size.saturating_sub(count);
        while left > 0 {
            let n = if left > LINE as u64 {
                LINE as u64
            } else {
                left
            };
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"bytes")?;
            self.emitter.open_vector(system, out)?;
            let mut i = 0;
            while i < n {
                self.emitter.number(system, out, 0)?;
                i += 1;
            }
            self.emitter.close(system, out)?;
            self.emitter.close(system, out)?;
            left -= n;
        }
        Ok(())
    }

    pub(super) fn include_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut path = [0u8; PATH];
        let pl = match self.included(system, nodes, index, &mut path)? {
            Some(n) => n,
            None => return Ok(Value::Unit),
        };
        let info = self.info(system, ty)?;
        let align = self.xlen;
        let dst = self.temporary(system, out, info.size, align)?;
        if !self.read_included(
            system,
            nodes,
            out,
            report,
            index,
            &path[..pl],
            info.size,
            Some(dst),
        )? {
            return Ok(Value::Unit);
        }
        self.load_place(system, out, Place::new(dst, 0, ty))
    }

    pub(super) fn included(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        path: &mut [u8; PATH],
    ) -> Result<Option<usize>, Error> {
        let v = nodes.get(system, index)?;
        if v.kind != Kind::List || v.first == NO_NODE {
            return Ok(None);
        }
        let h = nodes.get(system, v.first)?;
        if !nodes.is(system, &h, b"include-bytes")? || h.next == NO_NODE {
            return Ok(None);
        }
        let p = nodes.get(system, h.next)?;
        let n = nodes.text(system, &p, path)?;
        Ok(Some(n.min(PATH)))
    }

    #[allow(clippy::too_many_arguments)]
    fn read_included(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        at: u32,
        path: &[u8],
        count: u64,
        base: Option<u32>,
    ) -> Result<bool, Error> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                report.error(
                    system,
                    nodes,
                    b"C006",
                    at,
                    b"the included file cannot be read",
                );
                return Ok(false);
            }
        };
        let mut done = 0u64;
        let mut buffer = [0u8; LINE];
        let mut ok = true;
        loop {
            let n = match system.read(file, &mut buffer) {
                Ok(n) => n,
                Err(_) => {
                    ok = false;
                    break;
                }
            };
            if n == 0 {
                break;
            }
            if done + n as u64 > count {
                ok = false;
                break;
            }
            match base {
                None => {
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b"bytes")?;
                    self.emitter.open_vector(system, out)?;
                    let mut i = 0;
                    while i < n {
                        self.emitter.number(system, out, buffer[i] as i128)?;
                        i += 1;
                    }
                    self.emitter.close(system, out)?;
                    self.emitter.close(system, out)?;
                }
                Some(b) => {
                    let mut i = 0;
                    while i < n {
                        let mut unit = self.xlen as usize;
                        while unit > 1
                            && (i + unit > n || !(done as usize + i).is_multiple_of(unit))
                        {
                            unit /= 2;
                        }
                        let mut v = 0u64;
                        let mut k = 0;
                        while k < unit {
                            v |= (buffer[i + k] as u64) << (8 * k);
                            k += 1;
                        }
                        let signed = if unit == 8 {
                            v as i64 as i128
                        } else {
                            v as i128
                        };
                        let r = self.li(system, out, signed)?;
                        self.raw_store(system, out, unit as u64, r, b, done + i as u64)?;
                        i += unit;
                    }
                }
            }
            done += n as u64;
        }
        system.close(file);
        if !ok || done != count {
            report.error(
                system,
                nodes,
                b"C006",
                at,
                b"the included file changed after it was checked: its length is not its type's",
            );
            return Ok(false);
        }
        Ok(true)
    }
}
