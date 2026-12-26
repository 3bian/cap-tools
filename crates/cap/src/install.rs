// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::compat_names::COMPAT_NAMES;
use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::build::status;
use crate::error::report;
use crate::options::{Options, PATH};
use crate::tool::Tool;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;

pub static PROGRAMS: [(&[u8], &[u8]); 27] = [
    (b"cap", b"cap"),
    (b"cap-fmt", b"cap-fmt"),
    (b"cap-lint", b"cap-lint"),
    (b"cap-lisp", b"cap-lisp"),
    (b"cap-infer", b"cap-infer"),
    (b"cap-kernel", b"cap-kernel"),
    (b"cap-policy", b"cap-policy"),
    (b"cap-prove", b"cap-prove"),
    (b"cap-make", b"cap-make"),
    (b"cap-lang-asm", b"cap-lang-asm"),
    (b"cap-lang-cc", b"cap-lang-cc"),
    (b"cap-lang-cc", b"cap-lang-c++"),
    (b"cap-lang-rustc", b"cap-lang-rustc"),
    (b"cap-compat", b"cap-cc"),
    (b"cap-compat", b"cap-c++"),
    (b"cap-compat", b"cap-rustc"),
    (b"cap-as", b"cap-as"),
    (b"cap-as", b"cap-as-riscv"),
    (b"cap-as", b"cap-as-riscv-y"),
    (b"cap-as", b"cap-as-riscv-cheriot"),
    (b"cap-ld", b"cap-ld"),
    (b"cap-opt", b"cap-opt"),
    (b"cap-query", b"cap-query"),
    (b"cap-riscv", b"cap-riscv"),
    (b"cap-riscv-bridge", b"cap-riscv-bridge"),
    (b"cap-test", b"cap-test"),
    (b"cap-compat", b"cap-compat"),
];

const CHUNK: usize = 65536;

fn same(system: &mut System, a: &[u8], b: &[u8]) -> bool {
    let fa = match system.open(a, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let fb = match system.open(b, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            system.close(fa);
            return false;
        }
    };
    let mut x = [0u8; CHUNK];
    let mut y = [0u8; CHUNK];
    let mut equal = true;
    loop {
        let (n, m) = match (system.read(fa, &mut x), system.read(fb, &mut y)) {
            (Ok(n), Ok(m)) => (n, m),
            _ => {
                equal = false;
                break;
            }
        };
        if n != m || x[..n] != y[..m] {
            equal = false;
            break;
        }
        if n == 0 {
            break;
        }
    }
    system.close(fa);
    system.close(fb);
    equal
}

fn copy(system: &mut System, from: &[u8], to: &[u8]) -> Option<bool> {
    let source = match system.open(from, Access::Read) {
        Ok(f) => f,
        Err(_) => return Some(false),
    };
    let sink = match system.open(to, Access::Executable) {
        Ok(f) => f,
        Err(_) => {
            system.close(source);
            return Some(true);
        }
    };
    let mut buffer = [0u8; CHUNK];
    let mut ok = true;
    loop {
        match system.read(source, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(sink, &buffer[..n]).is_err() {
                    ok = false;
                    break;
                }
            }
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    system.close(source);
    system.close(sink);
    if ok { None } else { Some(true) }
}

fn install(system: &mut System, o: &Options, tool: &Tool, program: &[u8], name: &[u8]) -> bool {
    let mut fb = [0u8; PATH];
    let mut tb = [0u8; PATH];
    let fnn = match tool.path(program, &mut fb) {
        Some(n) => n,
        None => return false,
    };
    let tn = match concat(&[o.inputs.get(0), b"/", name], &mut tb) {
        Some(n) => n,
        None => return false,
    };
    if program != name {
        let _ = system.remove(&tb[..tn]);
        if system.symlink(program, &tb[..tn]).is_ok() {
            return true;
        }
    }
    if same(system, &fb[..fnn], &tb[..tn]) {
        return true;
    }
    match copy(system, &fb[..fnn], &tb[..tn]) {
        None => true,
        Some(false) => {
            report(system, &o.common, b"C006", &fb[..fnn]);
            false
        }
        Some(true) => {
            report(system, &o.common, b"C006", &tb[..tn]);
            false
        }
    }
}

static HEADERS: [(&[u8], &[u8]); 2] = [
    (
        b"cheriintrin.h",
        b"/* SPDX-License-Identifier: MIT */\n\
#ifndef _CAP_CHERIINTRIN_H\n\
#define _CAP_CHERIINTRIN_H\n\
\n\
typedef unsigned int cheri_perms_t;\n\
\n\
#define cheri_address_get(x) __builtin_cheri_address_get(x)\n\
#define cheri_address_set(x, y) __builtin_cheri_address_set(x, y)\n\
#define cheri_base_get(x) __builtin_cheri_base_get(x)\n\
#define cheri_top_get(x) __builtin_cheri_top_get(x)\n\
#define cheri_length_get(x) __builtin_cheri_length_get(x)\n\
#define cheri_offset_get(x) __builtin_cheri_offset_get(x)\n\
#define cheri_offset_set(x, y) __builtin_cheri_offset_set(x, y)\n\
#define cheri_offset_increment(x, y) __builtin_cheri_offset_increment(x, y)\n\
#define cheri_bounds_set(x, y) __builtin_cheri_bounds_set(x, y)\n\
#define cheri_bounds_set_exact(x, y) __builtin_cheri_bounds_set_exact(x, y)\n\
#define cheri_perms_get(x) ((cheri_perms_t)__builtin_cheri_perms_get(x))\n\
#define cheri_perms_and(x, y) __builtin_cheri_perms_and(x, y)\n\
#define cheri_perms_clear(x, y) __builtin_cheri_perms_and(x, ~(cheri_perms_t)(y))\n\
#define cheri_tag_get(x) __builtin_cheri_tag_get(x)\n\
#define cheri_tag_clear(x) __builtin_cheri_tag_clear(x)\n\
#define cheri_type_get(x) __builtin_cheri_type_get(x)\n\
#define cheri_is_valid(x) ((_Bool)__builtin_cheri_tag_get(x))\n\
#define cheri_is_invalid(x) (!__builtin_cheri_tag_get(x))\n\
#define cheri_is_sealed(x) (__builtin_cheri_type_get(x) != 0)\n\
#define cheri_is_unsealed(x) (__builtin_cheri_type_get(x) == 0)\n\
#define cheri_is_sentry(x) (__builtin_cheri_type_get(x) == 1)\n\
#define cheri_sentry_create(x) __builtin_cheri_seal_entry(x)\n\
#define cheri_seal(x, y) __builtin_cheri_seal(x, y)\n\
#define cheri_unseal(x, y) __builtin_cheri_unseal(x, y)\n\
#define cheri_equal_exact(x, y) __builtin_cheri_equal_exact(x, y)\n\
#define cheri_is_subset(x, y) __builtin_cheri_subset_test(x, y)\n\
#define cheri_cap_build(x, y) __builtin_cheri_cap_build(x, y)\n\
#define cheri_representable_alignment_mask(x) __builtin_cheri_representable_alignment_mask(x)\n\
#define cheri_representable_length(x) __builtin_cheri_round_representable_length(x)\n\
#define cheri_high_get(x) __builtin_cheri_high_get(x)\n\
#define cheri_high_set(x, y) __builtin_cheri_high_set(x, y)\n\
#define cheri_pcc_get() __builtin_cheri_program_counter_get()\n\
#define cheri_csp_get() __builtin_cheri_stack_get()\n\
\n\
#endif /* _CAP_CHERIINTRIN_H */\n",
    ),
    (
        b"cheri_init_globals_bw.h",
        b"/* SPDX-License-Identifier: MIT */\n\
#ifndef _CAP_CHERI_INIT_GLOBALS_BW_H\n\
#define _CAP_CHERI_INIT_GLOBALS_BW_H\n\
\n\
#include \"cheriintrin.h\"\n\
\n\
struct capreloc {\n\
    unsigned long capability_location;\n\
    unsigned long object;\n\
    unsigned long offset;\n\
    unsigned long size;\n\
    unsigned long permissions;\n\
};\n\
\n\
#define CHERI_CAPRELOC_PERM_FUNCTION (1UL << 63)\n\
#define CHERI_CAPRELOC_PERM_CONSTANT (1UL << 62)\n\
\n\
extern const struct capreloc __start___cap_relocs[] __attribute__((weak));\n\
extern const struct capreloc __stop___cap_relocs[] __attribute__((weak));\n\
\n\
static __always_inline void\n\
cheri_init_globals_impl(const struct capreloc *start_relocs,\n\
                        const struct capreloc *stop_relocs,\n\
                        void * __capability data_cap,\n\
                        const void * __capability code_cap,\n\
                        const void * __capability rodata_cap,\n\
                        _Bool tight_code_bounds,\n\
                        unsigned long base_addr)\n\
{\n\
    const struct capreloc *reloc;\n\
    (void)tight_code_bounds;\n\
    for (reloc = start_relocs; reloc < stop_relocs; reloc++) {\n\
        void * __capability * __capability dest;\n\
        void * __capability src;\n\
        unsigned long loc = reloc->capability_location + base_addr;\n\
        unsigned long obj = reloc->object;\n\
        dest = (void * __capability * __capability)cheri_address_set(data_cap, loc);\n\
        if (obj == 0) {\n\
            *dest = (void * __capability)(unsigned long)0;\n\
            continue;\n\
        }\n\
        obj += base_addr;\n\
        if (reloc->permissions & CHERI_CAPRELOC_PERM_FUNCTION) {\n\
            src = cheri_address_set((void * __capability)code_cap, obj + reloc->offset);\n\
            src = cheri_sentry_create(src);\n\
        } else {\n\
            void * __capability root = (reloc->permissions & CHERI_CAPRELOC_PERM_CONSTANT)\n\
                ? (void * __capability)rodata_cap\n\
                : data_cap;\n\
            src = cheri_address_set(root, obj);\n\
            if (reloc->size != 0)\n\
                src = cheri_bounds_set(src, reloc->size);\n\
            src = cheri_address_set(src, obj + reloc->offset);\n\
        }\n\
        *dest = src;\n\
    }\n\
}\n\
\n\
#endif /* _CAP_CHERI_INIT_GLOBALS_BW_H */\n",
    ),
];

fn install_headers(system: &mut System, o: &Options) -> bool {
    let mut dir = [0u8; PATH];
    let dn = match concat(&[o.inputs.get(0), b"/include"], &mut dir) {
        Some(n) => n,
        None => return false,
    };
    let _ = system.make_directory(&dir[..dn]);
    let mut i = 0;
    while i < HEADERS.len() {
        let mut path = [0u8; PATH];
        let pn = match concat(&[&dir[..dn], b"/", HEADERS[i].0], &mut path) {
            Some(n) => n,
            None => return false,
        };
        let sink = match system.open(&path[..pn], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                report(system, &o.common, b"C006", &path[..pn]);
                return false;
            }
        };
        let ok = system.write(sink, HEADERS[i].1).is_ok();
        system.close(sink);
        if !ok {
            report(system, &o.common, b"C006", &path[..pn]);
            return false;
        }
        i += 1;
    }
    true
}

pub fn run(system: &mut System, o: &Options, tool: &Tool) -> i32 {
    if o.inputs.count() != 1 {
        report(system, &o.common, b"C002", b"cap install takes one DIR");
        return 2;
    }
    let mut count = 0u64;
    let mut i = 0;
    while i < PROGRAMS.len() {
        if !install(system, o, tool, PROGRAMS[i].0, PROGRAMS[i].1) {
            return 1;
        }
        count += 1;
        i += 1;
    }
    i = 0;
    while i < COMPAT_NAMES.len() {
        let mut nb = [0u8; PATH];
        let nn = match concat(&[b"cap-compat-", COMPAT_NAMES[i]], &mut nb) {
            Some(n) => n,
            None => return 1,
        };
        if !install(system, o, tool, b"cap-compat", &nb[..nn]) {
            return 1;
        }
        count += 1;
        i += 1;
    }
    if !install_headers(system, o) {
        return 1;
    }
    let mut number = [0u8; 20];
    let n = decimal(count, &mut number);
    status(
        system,
        o,
        b"Installed",
        &[&number[..n], b" programs in ", o.inputs.get(0)],
    );
    0
}
