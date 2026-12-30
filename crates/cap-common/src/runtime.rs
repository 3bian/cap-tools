// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod part;

pub use crate::runtime::part::Part;

pub static RUST_RV64: [Part; 3] = [
    Part {
        name: b"rustlib",
        text: include_bytes!("../../../tables/lib/rust.lisp"),
    },
    Part {
        name: b"rustsys",
        text: include_bytes!("../../../tables/runtime/src/rust-system-rv64.lisp"),
    },
    Part {
        name: b"pool",
        text: include_bytes!("../../../tables/runtime/src/pool-rv64.lisp"),
    },
];
pub static RUST_RV64_Y: [Part; 3] = [
    Part {
        name: b"rustlib",
        text: include_bytes!("../../../tables/lib/rust.lisp"),
    },
    Part {
        name: b"rustsys",
        text: include_bytes!("../../../tables/runtime/src/rust-system-y.lisp"),
    },
    Part {
        name: b"pool",
        text: include_bytes!("../../../tables/runtime/src/pool-y.lisp"),
    },
];
pub static RV32: [Part; 5] = [
    Part {
        name: b"start",
        text: include_bytes!("../../../tables/runtime/linux-user/start-rv32.lisp"),
    },
    Part {
        name: b"system",
        text: include_bytes!("../../../tables/runtime/linux-user/system-rv32.lisp"),
    },
    Part {
        name: b"alloc",
        text: include_bytes!("../../../tables/runtime/alloc/none-rv32.lisp"),
    },
    Part {
        name: b"int64",
        text: include_bytes!("../../../tables/runtime/support/int64-rv32.lisp"),
    },
    Part {
        name: b"int128",
        text: include_bytes!("../../../tables/runtime/support/int128-rv32.lisp"),
    },
];
pub static RV32_SOFT_CHERIOT: [Part; 6] = [
    Part {
        name: b"start",
        text: include_bytes!("../../../tables/runtime/linux-user/start-soft-cheriot.lisp"),
    },
    Part {
        name: b"system",
        text: include_bytes!("../../../tables/runtime/linux-user/system-rv32.lisp"),
    },
    Part {
        name: b"soft",
        text: include_bytes!("../../../tables/runtime/soft/soft-cheriot.lisp"),
    },
    Part {
        name: b"alloc",
        text: include_bytes!("../../../tables/runtime/alloc/soft-cheriot.lisp"),
    },
    Part {
        name: b"int64",
        text: include_bytes!("../../../tables/runtime/support/int64-rv32.lisp"),
    },
    Part {
        name: b"int128",
        text: include_bytes!("../../../tables/runtime/support/int128-rv32.lisp"),
    },
];
pub static RV64: [Part; 4] = [
    Part {
        name: b"start",
        text: include_bytes!("../../../tables/runtime/linux-user/start-rv64.lisp"),
    },
    Part {
        name: b"system",
        text: include_bytes!("../../../tables/runtime/linux-user/system-rv64.lisp"),
    },
    Part {
        name: b"alloc",
        text: include_bytes!("../../../tables/runtime/alloc/none-rv64.lisp"),
    },
    Part {
        name: b"int128",
        text: include_bytes!("../../../tables/runtime/support/int128-rv64.lisp"),
    },
];
pub static RV64_SOFT_Y: [Part; 5] = [
    Part {
        name: b"start",
        text: include_bytes!("../../../tables/runtime/linux-user/start-soft-y.lisp"),
    },
    Part {
        name: b"system",
        text: include_bytes!("../../../tables/runtime/linux-user/system-rv64.lisp"),
    },
    Part {
        name: b"soft",
        text: include_bytes!("../../../tables/runtime/soft/soft-y.lisp"),
    },
    Part {
        name: b"alloc",
        text: include_bytes!("../../../tables/runtime/alloc/soft-y.lisp"),
    },
    Part {
        name: b"int128",
        text: include_bytes!("../../../tables/runtime/support/int128-rv64.lisp"),
    },
];
pub static RV64_Y: [Part; 4] = [
    Part {
        name: b"start",
        text: include_bytes!("../../../tables/runtime/linux-user/start-y.lisp"),
    },
    Part {
        name: b"system",
        text: include_bytes!("../../../tables/runtime/linux-user/system-y.lisp"),
    },
    Part {
        name: b"alloc",
        text: include_bytes!("../../../tables/runtime/alloc/y.lisp"),
    },
    Part {
        name: b"int128",
        text: include_bytes!("../../../tables/runtime/support/int128-y.lisp"),
    },
];

static CONTRACT_POOL: &[u8] = include_bytes!("../../../tables/contracts/pool.lisp");
static CONTRACT_REGION: &[u8] = include_bytes!("../../../tables/contracts/region.lisp");
static CONTRACT_SYSTEM: &[u8] = include_bytes!("../../../tables/contracts/system.lisp");

pub fn parts(bits: u32) -> &'static [Part] {
    if bits == 32 { &RV32 } else { &RV64 }
}

pub fn parts_for_target(target: &crate::target::target::Target) -> &'static [Part] {
    if target.has(b"soft-caps") {
        if target.base.bits() == 32 {
            &RV32_SOFT_CHERIOT
        } else {
            &RV64_SOFT_Y
        }
    } else if target.has(b"cheri") && target.base.bits() == 64 {
        &RV64_Y
    } else {
        parts(target.base.bits())
    }
}

pub fn rust_parts_for_target(target: &crate::target::target::Target) -> &'static [Part] {
    if !target.has(b"soft-caps") && target.base.bits() == 64 {
        if target.has(b"cheri") {
            &RUST_RV64_Y
        } else {
            &RUST_RV64
        }
    } else {
        &[]
    }
}

pub fn system_shim_contract(module: &[u8]) -> Option<&'static [u8]> {
    if module == b"cap_common.system.system" {
        Some(CONTRACT_SYSTEM)
    } else if module == b"cap_common.system.pool" {
        Some(CONTRACT_POOL)
    } else if module == b"cap_common.system.region" {
        Some(CONTRACT_REGION)
    } else {
        None
    }
}
