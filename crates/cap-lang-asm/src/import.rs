// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_as::assembler::{Assembler, Source};
use cap_as::syntax::gnu::Gnu;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common_riscv::flavour::Flavour;

pub fn import_gnu(
    target: Target,
    module_name: &[u8],
    input_path: &[u8],
    out_path: &[u8],
    directory: &[u8],
    search_dirs: &[u8],
) -> Result<(), cap_common::window::error::Error> {
    let flavour = Flavour::from_target(&target);
    let mut asm = match Assembler::new(System::new(), target, flavour, directory, 4) {
        Ok(a) => a,
        Err(_) => return Err(cap_common::window::error::Error::System(5)),
    };
    let src_file = if input_path.is_empty() || input_path == b"-" {
        File::INPUT
    } else {
        match asm.system.open(input_path, Access::Read) {
            Ok(f) => f,
            Err(e) => {
                asm.finish();
                return Err(cap_common::window::error::Error::System(e));
            }
        }
    };
    let dst_file = if out_path.is_empty() || out_path == b"-" {
        File::OUTPUT
    } else {
        match asm.system.open(out_path, Access::Write) {
            Ok(f) => f,
            Err(e) => {
                if src_file != File::INPUT {
                    asm.system.close(src_file);
                }
                asm.finish();
                return Err(cap_common::window::error::Error::System(e));
            }
        }
    };
    let spill = if asm.system.seek(src_file, 0).is_err() {
        match asm.system.open(directory, Access::Temporary) {
            Ok(f) => Some(f),
            Err(e) => {
                if dst_file != File::OUTPUT {
                    asm.system.close(dst_file);
                }
                if src_file != File::INPUT {
                    asm.system.close(src_file);
                }
                asm.finish();
                return Err(cap_common::window::error::Error::System(e));
            }
        }
    } else {
        None
    };
    let input = match Input::new(&mut asm.system, src_file, spill, 4) {
        Ok(inp) => inp,
        Err(e) => {
            if let Some(f) = spill {
                asm.system.close(f);
            }
            if dst_file != File::OUTPUT {
                asm.system.close(dst_file);
            }
            if src_file != File::INPUT {
                asm.system.close(src_file);
            }
            asm.finish();
            return Err(e);
        }
    };
    let mut gnu = Gnu::new();
    gnu.open(input);
    if !gnu.search(directory, search_dirs) {
        if let Some(f) = spill {
            asm.system.close(f);
        }
        if dst_file != File::OUTPUT {
            asm.system.close(dst_file);
        }
        if src_file != File::INPUT {
            asm.system.close(src_file);
        }
        asm.finish();
        return Err(cap_common::window::error::Error::System(5));
    }
    let mut src = Source {
        lisp: None,
        gnu,
        gnu_input: true,
        replayable: true,
        window: 4 * 4096,
    };
    let mut out = Output::new(&mut asm.system, dst_file, 4)?;
    out.write(&mut asm.system, b"(ns ")?;
    out.write(&mut asm.system, module_name)?;
    out.write(&mut asm.system, b" {:language :asm})\n")?;
    asm.lisp_out = Some(out);

    let res = asm.assemble(&mut src);
    let failed = res.is_err() || asm.fault_count > 0;
    if let Err(f) = res {
        asm.fault(f);
    }
    if failed {
        let mut i = 0;
        while i < asm.fault_count {
            let f = asm.faults[i];
            let _ = asm.system.write(File::ERROR, b"error[");
            let _ = asm.system.write(File::ERROR, f.code());
            let _ = asm.system.write(File::ERROR, b"]: ");
            let _ = asm.system.write(File::ERROR, f.text());
            let _ = asm.system.write(File::ERROR, b"\n");
            i += 1;
        }
    }
    let mut finish_err = false;
    if let Some(mut o) = asm.lisp_out.take()
        && o.finish(&mut asm.system).is_err()
    {
        finish_err = true;
    }
    src.finish(&mut asm.system);
    if let Some(f) = spill {
        asm.system.close(f);
    }
    if dst_file != File::OUTPUT {
        asm.system.close(dst_file);
    }
    if src_file != File::INPUT {
        asm.system.close(src_file);
    }
    asm.finish();
    if failed || finish_err {
        Err(cap_common::window::error::Error::System(5))
    } else {
        Ok(())
    }
}
