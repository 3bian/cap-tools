// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use super::Lower;
use crate::report::Report;
use crate::types::info::{Shape, Ty};
use crate::types::types::UNIT;

pub(super) const CHECKED: usize = 64;

const UNDECLARED: u8 = 1;
const SIGNATURE: u8 = 2;

impl Lower {
    pub(super) fn check_destructor(
        &mut self,
        system: &mut System,
        ty: Ty,
        name: &[u8],
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < self.destructors_checked.1 {
            if self.destructors_checked.0[i] == ty {
                return Ok(());
            }
            i += 1;
        }
        if self.destructors_checked.1 < CHECKED {
            self.destructors_checked.0[self.destructors_checked.1] = ty;
            self.destructors_checked.1 += 1;
        }
        let why = match self.check.declarations.value(system, name) {
            Ok(Some(v)) if v.function => {
                let one = if v.params == 1 && !v.variadic {
                    let p = self.check.types.field(system, v.first)?;
                    let info = self.info(system, p.ty)?;
                    info.element == ty
                        && (info.shape == Shape::Ptr
                            || info.shape == Shape::Lease && info.mode == crate::types::info::WRITE)
                } else {
                    false
                };
                if one && v.ty == UNIT { 0 } else { SIGNATURE }
            }
            Ok(_) => UNDECLARED,
            Err(e) => return Err(Error::Window(e)),
        };
        if why != 0 && self.destructor_fault.0 == 0 {
            self.destructor_fault = (why, ty);
        }
        Ok(())
    }

    pub(super) fn report_destructor(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        at: u32,
    ) -> Result<(), Error> {
        let (why, ty) = self.destructor_fault;
        if why == 0 {
            return Ok(());
        }
        self.destructor_fault = (0, 0);
        let mut w = [0u8; crate::shape::shape::NAME_BYTES];
        let wl = self.check.types.destructor(system, ty, &mut w)?;
        let mut r = [0u8; 512];
        let rl = self.check.types.text(system, ty, &mut r)?;
        let mut m = crate::shape::message::Message::new();
        m.put(b"`")
            .put(&w[..wl])
            .put(b"`, the {:destructor} of `")
            .put(&r[..rl]);
        if why == UNDECLARED {
            m.put(b"`, is not declared before the record's first drop");
            report.error(system, nodes, b"E003", at, m.get());
        } else {
            m.put(b"`, must take one (ptr ")
                .put(&r[..rl])
                .put(b") or (lease write ")
                .put(&r[..rl])
                .put(b") and return unit");
            report.error(system, nodes, b"E005", at, m.get());
        }
        Ok(())
    }
}
