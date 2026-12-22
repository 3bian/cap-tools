// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parse::dialect::Dialect;
use cap_common::target::abi::Abi;
use cap_common::target::capabilities::Format;
use cap_common::target::environment::Environment;
use cap_common::target::extensions::Extensions;
use cap_common::target::model::Model;
use cap_common::target::target::Target;

pub const TEXT: usize = 65536;

pub const TABLE: &[u8] = include_bytes!("../../../../tables/cpp/predefines.lisp");

#[derive(Clone, Copy)]
pub struct Switches {
    pub short_wchar: bool,
    pub signed_char: bool,
}

#[derive(Clone, Copy)]
pub struct Conditions {
    cheriot: bool,
    pub capabilities: bool,
    sixty_four: bool,
    linux: bool,
    hosted: bool,
    short_wchar: bool,
    gnu: bool,
    signed_char: bool,
    medany: bool,
    float_double: bool,
    float_single: bool,
    rve: bool,
    extensions: Extensions,
}

impl super::preprocessor::Preprocessor {
    pub fn short_wchar(&self) -> bool {
        match &self.has_conditions {
            Some(c) => c.short_wchar,
            None => false,
        }
    }
}

impl Conditions {
    pub fn new(dialect: &Dialect, target: &Target, switches: Switches) -> Conditions {
        let abi = match target.abi {
            Some(a) => a,
            None => Abi::Lp64,
        };
        let caps = target.capabilities;
        let cheriot = caps.cheriot_hardware() && caps.purecap();
        Conditions {
            cheriot,
            capabilities: caps.exist(),
            sixty_four: abi.bits() == 64,
            linux: target.environment != Environment::Freestanding && !cheriot,
            hosted: target.environment == Environment::Hosted,
            short_wchar: switches.short_wchar,
            gnu: dialect.gnu,
            signed_char: switches.signed_char,
            medany: target.model == Model::Medany,
            float_double: abi.float() == Some(b"d"),
            float_single: abi.float() == Some(b"f"),
            rve: abi.embedded(),
            extensions: target.isa.extensions,
        }
    }

    pub fn hold(&self, list: &[u8]) -> bool {
        let mut at = 0;
        while at < list.len() {
            while at < list.len() && (list[at] == b' ' || list[at] == b':') {
                at += 1;
            }
            let start = at;
            while at < list.len() && list[at] != b' ' {
                at += 1;
            }
            if start == at {
                break;
            }
            let word = &list[start..at];
            let (negated, fact) = if word.starts_with(b"no-") {
                (true, &word[3..])
            } else {
                (false, word)
            };
            if self.fact(fact) == negated {
                return false;
            }
        }
        true
    }

    fn fact(&self, fact: &[u8]) -> bool {
        match fact {
            b"cheriot" => self.cheriot,
            b"64" => self.sixty_four,
            b"linux" => self.linux,
            b"hosted" => self.hosted,
            b"short-wchar" => self.short_wchar,
            b"gnu" => self.gnu,
            b"signed-char" => self.signed_char,
            b"medany" => self.medany,
            b"float-double" => self.float_double,
            b"float-single" => self.float_single,
            b"rve" => self.rve,
            _ => fact.starts_with(b"x/") && self.extensions.has(&fact[2..]),
        }
    }
}

pub struct Row {
    pub head: &'static [u8],
    pub name: &'static [u8],
    pub conditions: &'static [u8],
    pub rest: &'static [u8],
    pub next: usize,
}

pub fn next_row(table: &'static [u8], mut at: usize) -> Option<Row> {
    while at < table.len() {
        let mut end = at;
        while end < table.len() && table[end] != b'\n' {
            end += 1;
        }
        let line: &'static [u8] = &table[at..end];
        at = end + 1;
        if line.first() != Some(&b'(') {
            continue;
        }
        let mut space = 1;
        while space < line.len() && line[space] != b' ' {
            space += 1;
        }
        if space + 1 >= line.len() || line[space + 1] != b'"' {
            continue;
        }
        let (name, after) = quoted(line, space + 1);
        let mut open = after;
        while open < line.len() && line[open] != b'[' {
            open += 1;
        }
        let mut close = open;
        while close < line.len() && line[close] != b']' {
            close += 1;
        }
        if close >= line.len() {
            continue;
        }
        return Some(Row {
            head: &line[1..space],
            name,
            conditions: &line[open + 1..close],
            rest: &line[close + 1..],
            next: at,
        });
    }
    None
}

pub const ATTRIBUTES: [&[u8]; 11] = [
    b"alias",
    b"aligned",
    b"always_inline",
    b"fallthrough",
    b"naked",
    b"noinline",
    b"noreturn",
    b"packed",
    b"section",
    b"used",
    b"weak",
];

pub const BUILTINS: [&[u8]; 25] = [
    b"__builtin_abort",
    b"__builtin_alloca",
    b"__builtin_choose_expr",
    b"__builtin_COLUMN",
    b"__builtin_complex",
    b"__builtin_constant_p",
    b"__builtin_expect",
    b"__builtin_FILE",
    b"__builtin_FUNCTION",
    b"__builtin_isinf",
    b"__builtin_isnan",
    b"__builtin_LINE",
    b"__builtin_memcmp",
    b"__builtin_memcpy",
    b"__builtin_memmove",
    b"__builtin_memset",
    b"__builtin_offsetof",
    b"__builtin_prefetch",
    b"__builtin_strlen",
    b"__builtin_trap",
    b"__builtin_types_compatible_p",
    b"__builtin_unreachable",
    b"__builtin_va_copy",
    b"__builtin_va_end",
    b"__builtin_va_start",
];

pub struct Predefined {
    pub text: [u8; TEXT],
    pub length: usize,
    pub overflow: bool,
}

impl Predefined {
    pub fn new() -> Predefined {
        Predefined {
            text: [0; TEXT],
            length: 0,
            overflow: false,
        }
    }

    pub fn put(&mut self, parts: &[&[u8]]) {
        let mut i = 0;
        while i < parts.len() {
            let p = parts[i];
            if self.length + p.len() > TEXT {
                self.overflow = true;
                return;
            }
            self.text[self.length..self.length + p.len()].copy_from_slice(p);
            self.length += p.len();
            i += 1;
        }
    }

    fn define(&mut self, name: &[u8], value: &[u8]) {
        self.put(&[b"#define ", name, b" ", value, b"\n"]);
    }

    pub fn command_define(&mut self, given: &[u8]) {
        let mut eq = 0;
        while eq < given.len() && given[eq] != b'=' {
            eq += 1;
        }
        if eq == given.len() {
            self.define(given, b"1");
        } else {
            self.define(&given[..eq], &given[eq + 1..]);
        }
    }

    pub fn command_undefine(&mut self, name: &[u8]) {
        self.put(&[b"#undef ", name, b"\n"]);
    }

    fn redefine(&mut self, name: &[u8], value: &[u8]) {
        self.command_undefine(name);
        self.define(name, value);
    }

    pub fn standard(
        &mut self,
        dialect: &Dialect,
        target: &Target,
        gcc: &[u8],
        clang: &[u8],
        switches: Switches,
    ) {
        if dialect.cpp {
            let conditions = Conditions::new(dialect, target, switches);
            self.table(&conditions);
            self.extensions(target, true);
            if !conditions.fact(b"cheriot") {
                self.capabilities(target);
                let caps = target.capabilities;
                if caps.hardware() && caps.purecap() {
                    self.redefine(b"__SIZEOF_POINTER__", b"16");
                }
            }
        } else if Conditions::new(dialect, target, switches).fact(b"cheriot") {
            let conditions = Conditions::new(dialect, target, switches);
            self.table_for(&conditions, false);
            self.define(b"__STDC_VERSION__", dialect.version);
            self.define(b"__GNUC_STDC_INLINE__", b"1");
            if !dialect.gnu {
                self.define(b"__STRICT_ANSI__", b"1");
            }
            if !dialect.c11 {
                self.define(b"__STDC_NO_ATOMICS__", b"1");
            }
            self.define(b"__STDC_NO_THREADS__", b"1");
        } else {
            self.c_standard(dialect, target);
            if switches.short_wchar {
                self.redefine(b"__WCHAR_TYPE__", b"short unsigned int");
                self.redefine(b"__SIZEOF_WCHAR_T__", b"2");
            }
        }
        if !gcc.is_empty() {
            let parts = version_parts(gcc);
            self.redefine(b"__GNUC__", parts[0]);
            self.redefine(b"__GNUC_MINOR__", parts[1]);
            self.redefine(b"__GNUC_PATCHLEVEL__", parts[2]);
        }
        if !clang.is_empty() {
            let parts = version_parts(clang);
            self.redefine(b"__clang__", b"1");
            self.redefine(b"__clang_major__", parts[0]);
            self.redefine(b"__clang_minor__", parts[1]);
            self.redefine(b"__clang_patchlevel__", parts[2]);
        }
    }

    fn table(&mut self, conditions: &Conditions) {
        self.table_for(conditions, true);
    }

    fn table_for(&mut self, conditions: &Conditions, cpp: bool) {
        let mut last: &[u8] = b"";
        let mut at = 0;
        while let Some(row) = next_row(TABLE, at) {
            at = row.next;
            if row.name == last || !conditions.hold(row.conditions) {
                continue;
            }
            last = row.name;
            if !cpp && cxx_only(row.name) {
                continue;
            }
            let mut value = 0;
            while value < row.rest.len() && row.rest[value] != b'"' {
                value += 1;
            }
            self.put(&[b"#define "]);
            self.unescaped(row.name);
            self.put(&[b" "]);
            self.unescaped(quoted(row.rest, value).0);
            self.put(&[b"\n"]);
        }
    }

    fn unescaped(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() {
            if text[i] == b'\\' && i + 1 < text.len() {
                i += 1;
            }
            self.put(&[&text[i..i + 1]]);
            i += 1;
        }
    }

    fn c_standard(&mut self, dialect: &Dialect, target: &Target) {
        self.define(b"__STDC__", b"1");
        if dialect.cpp {
            self.define(b"__cplusplus", dialect.version);
        } else {
            self.define(b"__STDC_VERSION__", dialect.version);
        }
        let hosted = target.environment == Environment::Hosted;
        self.define(b"__STDC_HOSTED__", if hosted { b"1" } else { b"0" });
        self.define(b"__STDC_UTF_16__", b"1");
        self.define(b"__STDC_UTF_32__", b"1");
        if !dialect.gnu {
            self.define(b"__STRICT_ANSI__", b"1");
        }
        if !dialect.c11 {
            self.define(b"__STDC_NO_ATOMICS__", b"1");
        }
        self.define(b"__STDC_NO_THREADS__", b"1");
        self.target(dialect, target);
    }

    fn extensions(&mut self, target: &Target, beside_table: bool) {
        let mut i = 0;
        while i < target.isa.extensions.length() {
            let e = target.isa.extensions.get(i);
            i += 1;
            let mut name = [0u8; 48];
            let prefix = b"__riscv_";
            name[..prefix.len()].copy_from_slice(prefix);
            let n = if e.len() < 40 { e.len() } else { 0 };
            name[prefix.len()..prefix.len() + n].copy_from_slice(&e[..n]);
            let name = &name[..prefix.len() + n];
            if beside_table && in_table(name) {
                continue;
            }
            let version: &[u8] = match e {
                b"i" | b"a" => b"2001000",
                b"f" | b"d" => b"2002000",
                b"zaamo" | b"zalrsc" => b"1000000",
                _ => b"2000000",
            };
            self.define(name, version);
        }
    }

    fn capabilities(&mut self, target: &Target) {
        let caps = target.capabilities;
        if caps.exist() {
            self.define(b"__CHERI__", b"1");
            self.define(
                b"__SIZEOF_CHERI_CAPABILITY__",
                if caps.format == Format::Cheriot {
                    b"8"
                } else {
                    b"16"
                },
            );
            if caps.purecap() {
                self.define(b"__CHERI_PURE_CAPABILITY__", b"2");
            }
            if caps.y_hardware() && caps.purecap() {
                self.define(b"__riscv_zcheripurecap", b"1");
                self.define(b"__CHERI_CAP_PERMISSION_WRITE__", b"0x1");
                self.define(b"__CHERI_CAP_PERMISSION_LOAD_MUTABLE__", b"0x2");
                self.define(b"__CHERI_CAP_PERMISSION_CAPABILITY__", b"0x20");
                self.define(
                    b"__CHERI_CAP_PERMISSION_ACCESS_SYSTEM_REGISTERS__",
                    b"0x10000",
                );
                self.define(b"__CHERI_CAP_PERMISSION_EXECUTE__", b"0x20000");
                self.define(b"__CHERI_CAP_PERMISSION_READ__", b"0x40000");
            }
            if caps.cheriot_hardware() {
                self.define(b"__CHERIOT__", b"20260806");
                let perms: [(&[u8], &[u8]); 11] = [
                    (b"GLOBAL", b"1"),
                    (b"LOAD_GLOBAL", b"2"),
                    (b"STORE", b"4"),
                    (b"LOAD_MUTABLE", b"8"),
                    (b"STORE_LOCAL", b"16"),
                    (b"LOAD", b"32"),
                    (b"LOAD_STORE_CAPABILITY", b"64"),
                    (b"ACCESS_SYSTEM_REGISTERS", b"128"),
                    (b"EXECUTE", b"256"),
                    (b"UNSEAL", b"512"),
                    (b"SEAL", b"1024"),
                ];
                let mut pi = 0;
                while pi < perms.len() {
                    let (name, value) = perms[pi];
                    let mut m = [0u8; 64];
                    let p = b"__CHERIOT_PERMISSION_";
                    m[..p.len()].copy_from_slice(p);
                    m[p.len()..p.len() + name.len()].copy_from_slice(name);
                    let n = p.len() + name.len();
                    m[n..n + 2].copy_from_slice(b"__");
                    self.define(&m[..n + 2], value);
                    pi += 1;
                }
                self.define(b"__CHERIOT_PERMISSION_USER_PERM0", b"2048");
            }
        }
    }

    fn target(&mut self, dialect: &Dialect, target: &Target) {
        let abi = match target.abi {
            Some(a) => a,
            None => Abi::Lp64,
        };
        let long64 = abi.bits() == 64;
        let caps = target.capabilities;
        let capability = caps.hardware() && caps.purecap();
        self.define(b"__riscv", b"1");
        self.define(
            b"__riscv_xlen",
            if target.isa.bits == 64 { b"64" } else { b"32" },
        );
        self.define(b"__CHAR_BIT__", b"8");
        self.define(b"__CHAR_UNSIGNED__", b"1");
        self.define(b"__SIZEOF_SHORT__", b"2");
        self.define(b"__SIZEOF_INT__", b"4");
        self.define(b"__SIZEOF_LONG__", if long64 { b"8" } else { b"4" });
        self.define(b"__SIZEOF_LONG_LONG__", b"8");
        self.define(b"__SIZEOF_FLOAT__", b"4");
        self.define(b"__SIZEOF_DOUBLE__", b"8");
        self.define(b"__SIZEOF_LONG_DOUBLE__", b"16");
        if long64 {
            self.define(b"__SIZEOF_INT128__", b"16");
            self.define(b"__LP64__", b"1");
            self.define(b"_LP64", b"1");
        } else {
            self.define(b"__ILP32__", b"1");
            self.define(b"_ILP32", b"1");
        }
        let pointer: &[u8] = if capability {
            if caps.format == Format::Cheriot {
                b"8"
            } else {
                b"16"
            }
        } else if long64 {
            b"8"
        } else {
            b"4"
        };
        self.define(b"__SIZEOF_POINTER__", pointer);
        self.define(b"__SIZEOF_SIZE_T__", if long64 { b"8" } else { b"4" });
        self.define(b"__SIZEOF_PTRDIFF_T__", if long64 { b"8" } else { b"4" });
        self.define(b"__SIZEOF_WCHAR_T__", b"4");
        self.define(b"__SIZEOF_WINT_T__", b"4");
        self.define(
            b"__SIZE_TYPE__",
            if long64 {
                b"long unsigned int"
            } else {
                b"unsigned int"
            },
        );
        self.define(
            b"__PTRDIFF_TYPE__",
            if long64 { b"long int" } else { b"int" },
        );
        self.define(b"__WCHAR_TYPE__", b"int");
        self.define(b"__WINT_TYPE__", b"unsigned int");
        self.define(
            b"__INTMAX_TYPE__",
            if long64 {
                b"long int"
            } else {
                b"long long int"
            },
        );
        self.define(
            b"__UINTMAX_TYPE__",
            if long64 {
                b"long unsigned int"
            } else {
                b"long long unsigned int"
            },
        );
        self.define(
            b"__INTPTR_TYPE__",
            if capability {
                b"__intcap"
            } else if long64 {
                b"long int"
            } else {
                b"int"
            },
        );
        self.define(
            b"__UINTPTR_TYPE__",
            if capability {
                b"unsigned __intcap"
            } else if long64 {
                b"long unsigned int"
            } else {
                b"unsigned int"
            },
        );
        self.define(b"__SIZEOF_INTPTR__", pointer);
        if capability {
            self.define(
                b"__PTRADDR_TYPE__",
                if long64 {
                    b"long unsigned int"
                } else {
                    b"unsigned int"
                },
            );
            self.define(b"__SIZEOF_PTRADDR__", if long64 { b"8" } else { b"4" });
            self.define(
                b"__CHERI_CAPABILITY_WIDTH__",
                if caps.format == Format::Cheriot {
                    b"64"
                } else {
                    b"128"
                },
            );
            self.define(
                b"__CHERI_ADDRESS_BITS__",
                if long64 { b"64" } else { b"32" },
            );
        }
        self.define(b"__INT_MAX__", b"0x7fffffff");
        self.define(
            b"__LONG_MAX__",
            if long64 {
                b"0x7fffffffffffffffL"
            } else {
                b"0x7fffffffL"
            },
        );
        self.define(b"__LONG_LONG_MAX__", b"0x7fffffffffffffffLL");
        self.define(b"__SCHAR_MAX__", b"0x7f");
        self.define(b"__SHRT_MAX__", b"0x7fff");
        let i64_ty: &[u8] = if long64 {
            b"long int"
        } else {
            b"long long int"
        };
        let u64_ty: &[u8] = if long64 {
            b"long unsigned int"
        } else {
            b"long long unsigned int"
        };
        let i64_max: &[u8] = if long64 {
            b"0x7fffffffffffffffL"
        } else {
            b"0x7fffffffffffffffLL"
        };
        let u64_max: &[u8] = if long64 {
            b"0xffffffffffffffffUL"
        } else {
            b"0xffffffffffffffffULL"
        };
        let ptr_max: &[u8] = if long64 {
            b"0x7fffffffffffffffL"
        } else {
            b"0x7fffffff"
        };
        let uptr_max: &[u8] = if long64 {
            b"0xffffffffffffffffUL"
        } else {
            b"0xffffffffU"
        };
        self.define(b"__INT8_TYPE__", b"signed char");
        self.define(b"__INT16_TYPE__", b"short int");
        self.define(b"__INT32_TYPE__", b"int");
        self.define(b"__INT64_TYPE__", i64_ty);
        self.define(b"__UINT8_TYPE__", b"unsigned char");
        self.define(b"__UINT16_TYPE__", b"short unsigned int");
        self.define(b"__UINT32_TYPE__", b"unsigned int");
        self.define(b"__UINT64_TYPE__", u64_ty);
        self.define(b"__INT8_MAX__", b"0x7f");
        self.define(b"__INT16_MAX__", b"0x7fff");
        self.define(b"__INT32_MAX__", b"0x7fffffff");
        self.define(b"__INT64_MAX__", i64_max);
        self.define(b"__UINT8_MAX__", b"0xff");
        self.define(b"__UINT16_MAX__", b"0xffff");
        self.define(b"__UINT32_MAX__", b"0xffffffffU");
        self.define(b"__UINT64_MAX__", u64_max);
        self.define(b"__INT_FAST8_TYPE__", b"signed char");
        self.define(
            b"__INT_FAST16_TYPE__",
            if long64 { b"long int" } else { b"int" },
        );
        self.define(
            b"__INT_FAST32_TYPE__",
            if long64 { b"long int" } else { b"int" },
        );
        self.define(b"__INT_FAST64_TYPE__", i64_ty);
        self.define(b"__UINT_FAST8_TYPE__", b"unsigned char");
        self.define(
            b"__UINT_FAST16_TYPE__",
            if long64 {
                b"long unsigned int"
            } else {
                b"unsigned int"
            },
        );
        self.define(
            b"__UINT_FAST32_TYPE__",
            if long64 {
                b"long unsigned int"
            } else {
                b"unsigned int"
            },
        );
        self.define(b"__UINT_FAST64_TYPE__", u64_ty);
        self.define(b"__INT_FAST8_MAX__", b"0x7f");
        self.define(b"__INT_FAST16_MAX__", ptr_max);
        self.define(b"__INT_FAST32_MAX__", ptr_max);
        self.define(b"__INT_FAST64_MAX__", i64_max);
        self.define(b"__UINT_FAST8_MAX__", b"0xff");
        self.define(b"__UINT_FAST16_MAX__", uptr_max);
        self.define(b"__UINT_FAST32_MAX__", uptr_max);
        self.define(b"__UINT_FAST64_MAX__", u64_max);
        self.define(b"__INT_LEAST8_TYPE__", b"signed char");
        self.define(b"__INT_LEAST16_TYPE__", b"short int");
        self.define(b"__INT_LEAST32_TYPE__", b"int");
        self.define(b"__INT_LEAST64_TYPE__", i64_ty);
        self.define(b"__UINT_LEAST8_TYPE__", b"unsigned char");
        self.define(b"__UINT_LEAST16_TYPE__", b"short unsigned int");
        self.define(b"__UINT_LEAST32_TYPE__", b"unsigned int");
        self.define(b"__UINT_LEAST64_TYPE__", u64_ty);
        self.define(b"__INT_LEAST8_MAX__", b"0x7f");
        self.define(b"__INT_LEAST16_MAX__", b"0x7fff");
        self.define(b"__INT_LEAST32_MAX__", b"0x7fffffff");
        self.define(b"__INT_LEAST64_MAX__", i64_max);
        self.define(b"__UINT_LEAST8_MAX__", b"0xff");
        self.define(b"__UINT_LEAST16_MAX__", b"0xffff");
        self.define(b"__UINT_LEAST32_MAX__", b"0xffffffffU");
        self.define(b"__UINT_LEAST64_MAX__", u64_max);
        self.define(b"__INTPTR_MAX__", ptr_max);
        self.define(b"__UINTPTR_MAX__", uptr_max);
        self.define(b"__PTRDIFF_MAX__", ptr_max);
        self.define(b"__SIZE_MAX__", uptr_max);
        self.define(b"__INTMAX_MAX__", i64_max);
        self.define(b"__UINTMAX_MAX__", u64_max);
        self.define(b"__INT8_C(c)", b"c");
        self.define(b"__INT16_C(c)", b"c");
        self.define(b"__INT32_C(c)", b"c");
        self.define(b"__INT64_C(c)", if long64 { b"c ## L" } else { b"c ## LL" });
        self.define(
            b"__INTMAX_C(c)",
            if long64 { b"c ## L" } else { b"c ## LL" },
        );
        self.define(b"__UINT8_C(c)", b"c");
        self.define(b"__UINT16_C(c)", b"c");
        self.define(b"__UINT32_C(c)", b"c ## U");
        self.define(
            b"__UINT64_C(c)",
            if long64 { b"c ## UL" } else { b"c ## ULL" },
        );
        self.define(
            b"__UINTMAX_C(c)",
            if long64 { b"c ## UL" } else { b"c ## ULL" },
        );
        self.define(b"__ORDER_LITTLE_ENDIAN__", b"1234");
        self.define(b"__ORDER_BIG_ENDIAN__", b"4321");
        self.define(b"__BYTE_ORDER__", b"__ORDER_LITTLE_ENDIAN__");
        self.define(b"__ELF__", b"1");
        self.define(b"__ATOMIC_RELAXED", b"0");
        self.define(b"__ATOMIC_CONSUME", b"1");
        self.define(b"__ATOMIC_ACQUIRE", b"2");
        self.define(b"__ATOMIC_RELEASE", b"3");
        self.define(b"__ATOMIC_ACQ_REL", b"4");
        self.define(b"__ATOMIC_SEQ_CST", b"5");
        self.extensions(target, false);
        let ext = &target.isa.extensions;
        if ext.has(b"m") {
            self.define(b"__riscv_mul", b"1");
            self.define(b"__riscv_div", b"1");
            self.define(b"__riscv_muldiv", b"1");
        }
        if ext.has(b"a") {
            self.define(b"__riscv_atomic", b"1");
            if !ext.has(b"zaamo") {
                self.define(b"__riscv_zaamo", b"1000000");
            }
            if !ext.has(b"zalrsc") {
                self.define(b"__riscv_zalrsc", b"1000000");
            }
        }
        if ext.has(b"c") {
            self.define(b"__riscv_compressed", b"1");
        }
        if ext.has(b"d") {
            self.define(b"__riscv_flen", b"64");
            self.define(b"__riscv_fdiv", b"1");
            self.define(b"__riscv_fsqrt", b"1");
        } else if ext.has(b"f") {
            self.define(b"__riscv_flen", b"32");
            self.define(b"__riscv_fdiv", b"1");
            self.define(b"__riscv_fsqrt", b"1");
        }
        match abi.float() {
            Some(b"d") => self.define(b"__riscv_float_abi_double", b"1"),
            Some(_) => self.define(b"__riscv_float_abi_single", b"1"),
            None => self.define(b"__riscv_float_abi_soft", b"1"),
        }
        if abi.embedded() {
            self.define(b"__riscv_abi_rve", b"1");
        }
        if target.model == Model::Medany {
            self.define(b"__riscv_cmodel_medany", b"1");
        } else {
            self.define(b"__riscv_cmodel_medlow", b"1");
        }
        self.capabilities(target);
        if target.environment != Environment::Freestanding {
            self.define(b"__linux__", b"1");
            self.define(b"__linux", b"1");
            self.define(b"__unix__", b"1");
            self.define(b"__unix", b"1");
            self.define(b"__gnu_linux__", b"1");
            if dialect.gnu {
                self.define(b"linux", b"1");
                self.define(b"unix", b"1");
            }
        }
    }
}

fn in_table(name: &[u8]) -> bool {
    let mut at = 0;
    while let Some(row) = next_row(TABLE, at) {
        if row.name == name {
            return true;
        }
        at = row.next;
    }
    false
}

fn quoted(line: &'static [u8], at: usize) -> (&'static [u8], usize) {
    let mut end = at + 1;
    while end < line.len() && line[end] != b'"' {
        if line[end] == b'\\' {
            end += 1;
        }
        end += 1;
    }
    let end = if end < line.len() { end } else { line.len() };
    let start = if at < end { at + 1 } else { end };
    (&line[start..end], end + 1)
}

fn version_parts(v: &[u8]) -> [&[u8]; 3] {
    let mut parts: [&[u8]; 3] = [b"0", b"0", b"0"];
    let mut k = 0;
    let mut start = 0;
    let mut i = 0;
    while i <= v.len() && k < 3 {
        if i == v.len() || v[i] == b'.' {
            if i > start {
                parts[k] = &v[start..i];
            }
            k += 1;
            start = i + 1;
        }
        i += 1;
    }
    parts
}

fn cxx_only(name: &[u8]) -> bool {
    name.starts_with(b"__cpp_")
        || (name.starts_with(b"__GXX_") && name != b"__GXX_ABI_VERSION")
        || name.starts_with(b"__STDCPP_")
        || name.ends_with(b"CHAR8_T_LOCK_FREE")
        || match name {
            b"__cplusplus"
            | b"__GNUG__"
            | b"__DEPRECATED"
            | b"__EXCEPTIONS"
            | b"__GCC_HAVE_DWARF2_CFI_ASM"
            | b"__GNUC_GNU_INLINE__"
            | b"__private_extern__"
            | b"__STRICT_ANSI__"
            | b"_GNU_SOURCE" => true,
            _ => false,
        }
}
