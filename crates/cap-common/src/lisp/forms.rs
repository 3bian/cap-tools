// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const FORMS: &[u8] = include_bytes!("../../../../tables/language/forms.lisp");

pub fn is_head(name: &[u8]) -> bool {
    row(b"(form ", name).is_some() || row(b"(expression ", name).is_some()
}

pub const BUILT_IN_TYPES: [&[u8]; 29] = [
    b"bool",
    b"i8",
    b"i16",
    b"i32",
    b"i64",
    b"i128",
    b"u8",
    b"u16",
    b"u32",
    b"u64",
    b"u128",
    b"f32",
    b"f64",
    b"usize",
    b"isize",
    b"ptraddr",
    b"uintcap",
    b"intcap",
    b"unit",
    b"never",
    b"char8",
    b"char32",
    b"label",
    b"str",
    b"f16",
    b"bf16",
    b"f128",
    b"char16",
    b"nullptr-t",
];

pub const TYPE_CONSTRUCTORS: [&[u8]; 44] = [
    b"array",
    b"slice",
    b"slice-mut",
    b"tuple",
    b"ptr",
    b"cap",
    b"own",
    b"lease",
    b"option",
    b"fn",
    b"cell",
    b"uninit",
    b"opaque",
    b"vec",
    b"result",
    b"atom",
    b"volatile",
    b"sealed",
    b"complex",
    b"imaginary",
    b"vla",
    b"fam",
    b"tagged-union",
    b"zst",
    b"cstr",
    b"shared",
    b"weak",
    b"rref",
    b"pinned",
    b"member-ptr",
    b"member-fn-ptr",
    b"thread-local",
    b"jmp-buf",
    b"va-list",
    b"closure",
    b"dyn",
    b"impl-trait",
    b"assoc-type",
    b"type-param",
    b"const-param",
    b"pack-param",
    b"coro-handle",
    b"future",
    b"generator",
];

pub fn is_built_in_type(name: &[u8]) -> bool {
    let mut i = 0;
    while i < BUILT_IN_TYPES.len() {
        if BUILT_IN_TYPES[i] == name {
            return true;
        }
        i += 1;
    }
    false
}

pub fn is_type_constructor(name: &[u8]) -> bool {
    let mut i = 0;
    while i < TYPE_CONSTRUCTORS.len() {
        if TYPE_CONSTRUCTORS[i] == name {
            return true;
        }
        i += 1;
    }
    false
}

pub fn group(name: &[u8]) -> Option<&'static [u8]> {
    let rest = row(b"(expression ", name)?;
    let mut end = 0;
    while end < rest.len() && rest[end] != b')' && rest[end] != b' ' {
        end += 1;
    }
    Some(&rest[..end])
}

fn row(kind: &[u8], name: &[u8]) -> Option<&'static [u8]> {
    if name.is_empty() {
        return None;
    }
    let mut at = 0;
    while at < FORMS.len() {
        let mut end = at;
        while end < FORMS.len() && FORMS[end] != b'\n' {
            end += 1;
        }
        let line: &'static [u8] = &FORMS[at..end];
        at = end + 1;
        if !line.starts_with(kind) {
            continue;
        }
        let rest = &line[kind.len()..];
        if rest.len() > name.len()
            && rest.starts_with(name)
            && (rest[name.len()] == b' ' || rest[name.len()] == b')')
        {
            return Some(&rest[name.len() + 1..]);
        }
    }
    None
}
