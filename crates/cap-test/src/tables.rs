// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::shape;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;

use cap_query::problem::Problem;

use crate::data::Data;
use crate::runtime::Path;

const WORD: usize = 64;

const C_FAMILY: &[u8] = b"tables/lisp/c-family.lisp";
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    Spellings,
    Lowerings,
    Keywords,
}

impl Table {
    fn path(self) -> &'static [u8] {
        match self {
            Table::Spellings => b"crates/cap-common/src/export/spellings.rs",
            Table::Lowerings => b"crates/cap-common/src/export/lowerings.rs",
            Table::Keywords => b"crates/cap-common/src/export/keywords.rs",
        }
    }

    fn header(self) -> &'static [u8] {
        match self {
            Table::Spellings => SPELLINGS_HEADER,
            Table::Lowerings => LOWERINGS_HEADER,
            Table::Keywords => KEYWORDS_HEADER,
        }
    }

    fn fields(
        self,
    ) -> (
        &'static [u8],
        &'static [&'static [u8]],
        &'static [&'static [u8]],
    ) {
        match self {
            Table::Spellings => (
                b"    Spelling {\n",
                &[
                    b"        head: b\"",
                    b"        c: b\"",
                    b"        rust: b\"",
                ],
                &[b"\",\n", b"\",\n", b"\",\n"],
            ),
            Table::Lowerings => (
                b"    Lowering {\n",
                &[
                    b"        head: b\"",
                    b"        from: Language::",
                    b"        to: b\"",
                ],
                &[b"\",\n", b",\n", b"\",\n"],
            ),
            Table::Keywords => (
                b"    Keyword {\n",
                &[
                    b"        head: b\"",
                    b"        role: b\"",
                    b"        c: b\"",
                    b"        rust: b\"",
                ],
                &[b"\",\n", b"\",\n", b"\",\n", b"\",\n"],
            ),
        }
    }
}

const TABLES: [Table; 3] = [Table::Spellings, Table::Lowerings, Table::Keywords];

pub fn tables(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    out: &[u8],
) -> Result<u8, Problem> {
    let mut t = 0;
    while t < TABLES.len() {
        generate(system, root, directory, out, TABLES[t])?;
        t += 1;
    }
    Ok(0)
}

fn generate(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    out: &[u8],
    which: Table,
) -> Result<(), Problem> {
    let table = Path::of(&[root, b"/", C_FAMILY])?;
    let dest = Path::of(&[out, b"/", which.path()])?;
    let dest = dest.get();
    let mut folder = dest.len();
    while folder > 0 && dest[folder - 1] != b'/' {
        folder -= 1;
    }
    if folder > 1 && system.make_directory(&dest[..folder - 1]).is_err() {
        return Err(Problem::new(
            b"C006",
            &[b"cannot make `", &dest[..folder - 1], b"`"],
        ));
    }
    let file = match system.open(dest, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            return Err(Problem::new(b"C006", &[b"cannot write `", dest, b"`"]));
        }
    };
    let r = write_table(system, table.get(), directory, file, which);
    system.close(file);
    r
}

const SPELLINGS_HEADER: &[u8] = b"// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::spelling::Spelling;

pub static SPELLINGS: [Spelling; ";

const LOWERINGS_HEADER: &[u8] = b"// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::lower::Lowering;
use crate::language::Language;

pub static LOWERINGS: [Lowering; ";

const KEYWORDS_HEADER: &[u8] = b"// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::spelling::Keyword;

pub static KEYWORDS: [Keyword; ";

const WORDS: usize = 4;

struct Row {
    words: [[u8; WORD]; WORDS],
    lengths: [usize; WORDS],
}

fn write_table(
    system: &mut System,
    table: &[u8],
    directory: &[u8],
    file: File,
    which: Table,
) -> Result<(), Problem> {
    let count = rows(system, table, directory, None, which)?;
    put(system, file, which.header())?;
    let mut digits = [0u8; 20];
    let dn = decimal(count as u64, &mut digits);
    put(system, file, &digits[..dn])?;
    put(system, file, b"] = [\n")?;
    rows(system, table, directory, Some(file), which)?;
    put(system, file, b"];\n")
}

fn rows(
    system: &mut System,
    table: &[u8],
    directory: &[u8],
    file: Option<File>,
    which: Table,
) -> Result<usize, Problem> {
    let mut data = Data::open(system, table, directory)?;
    let r = each_row(system, &mut data, file, which);
    data.close(system);
    r
}

fn each_row(
    system: &mut System,
    data: &mut Data,
    file: Option<File>,
    which: Table,
) -> Result<usize, Problem> {
    let mut count = 0;
    while data.next(system)? {
        let mut row = Row {
            words: [[0; WORD]; WORDS],
            lengths: [0; WORDS],
        };
        let taken = match which {
            Table::Spellings => spelled(system, data, &mut row)?,
            Table::Lowerings => lowered(system, data, &mut row)?,
            Table::Keywords => {
                count += keywords(system, data, &mut row, file)?;
                false
            }
        };
        if !taken {
            continue;
        }
        count += 1;
        if let Some(f) = file {
            write_row(system, f, &row, which)?;
        }
    }
    Ok(count)
}

fn keywords(
    system: &mut System,
    data: &mut Data,
    row: &mut Row,
    file: Option<File>,
) -> Result<usize, Problem> {
    let map = match spelling_map(system, data, row)? {
        Some(m) => m,
        None => return Ok(0),
    };
    let mut count = 0;
    let mut key = data.get(system, map)?.first;
    while key != NO_NODE {
        let k = data.get(system, key)?;
        let value = k.next;
        if value == NO_NODE {
            break;
        }
        key = data.get(system, value)?.next;
        let mut word = [0u8; WORD];
        let n = match data.text(system, &k, &mut word)? {
            Some(n) if n > 1 && word[0] == b':' => n,
            _ => {
                return Err(Problem::new(
                    b"E002",
                    &[b"a `:spelling` key that is not a keyword"],
                ));
            }
        };
        if &word[..n] == b":c" || &word[..n] == b":rust" {
            continue;
        }
        row.words[1][..n - 1].copy_from_slice(&word[1..n]);
        row.lengths[1] = n - 1;
        languages(system, data, value, row, 2)?;
        count += 1;
        if let Some(f) = file {
            write_row(system, f, row, Table::Keywords)?;
        }
    }
    Ok(count)
}

fn spelled(system: &mut System, data: &mut Data, row: &mut Row) -> Result<bool, Problem> {
    let map = match spelling_map(system, data, row)? {
        Some(m) => m,
        None => return Ok(false),
    };
    languages(system, data, map, row, 1)?;
    Ok(row.lengths[1] > 0 || row.lengths[2] > 0)
}

fn spelling_map(
    system: &mut System,
    data: &mut Data,
    row: &mut Row,
) -> Result<Option<u32>, Problem> {
    let head = match row_head(system, data, row)? {
        Some(h) => h,
        None => return Ok(None),
    };
    match shape::get(system, &mut data.nodes, head.next, b":spelling") {
        Ok(m) => Ok(m),
        Err(e) => Err(Problem::lisp(e)),
    }
}

fn languages(
    system: &mut System,
    data: &mut Data,
    map: u32,
    row: &mut Row,
    at: usize,
) -> Result<(), Problem> {
    let keys: [&[u8]; 2] = [b":c", b":rust"];
    let mut k = 0;
    while k < 2 {
        row.lengths[at + k] = 0;
        let found = match shape::get(system, &mut data.nodes, map, keys[k]) {
            Ok(a) => a,
            Err(e) => return Err(Problem::lisp(e)),
        };
        if let Some(a) = found {
            let node = data.get(system, a)?;
            if node.kind != Kind::Text {
                return Err(Problem::new(
                    b"E002",
                    &[b"a `:spelling` that is not a string"],
                ));
            }
            row.lengths[at + k] = match data.text(system, &node, &mut row.words[at + k])? {
                Some(n) => n,
                None => return Err(Problem::new(b"E002", &[b"a `:spelling` too long"])),
            };
        }
        k += 1;
    }
    Ok(())
}

fn row_head(system: &mut System, data: &mut Data, row: &mut Row) -> Result<Option<Node>, Problem> {
    let head = match data.child(system, 0, 1)? {
        Some(h) => h,
        None => return Ok(None),
    };
    row.lengths[0] = match data.text(system, &head, &mut row.words[0])? {
        Some(n) => n,
        None => {
            return Err(Problem::new(
                b"E002",
                &[b"a c-family.lisp row's head is not a word"],
            ));
        }
    };
    Ok(if head.next == NO_NODE {
        None
    } else {
        Some(head)
    })
}

fn lowered(system: &mut System, data: &mut Data, row: &mut Row) -> Result<bool, Problem> {
    let head = match row_head(system, data, row)? {
        Some(h) => h,
        None => return Ok(false),
    };
    let to = match shape::get(system, &mut data.nodes, head.next, b":lowers-to") {
        Ok(Some(t)) => data.get(system, t)?,
        Ok(None) => return Ok(false),
        Err(e) => return Err(Problem::lisp(e)),
    };
    row.lengths[2] = match data.text(system, &to, &mut row.words[2])? {
        Some(n) if to.kind == Kind::Symbol => n,
        _ => {
            return Err(Problem::new(
                b"E002",
                &[b"a `:lowers-to` that is not a word"],
            ));
        }
    };
    let first = match shape::get(system, &mut data.nodes, head.next, b":languages") {
        Ok(Some(l)) => data.get(system, l)?.first,
        Ok(None) => NO_NODE,
        Err(e) => return Err(Problem::lisp(e)),
    };
    let mut word = [0u8; WORD];
    let n = if first == NO_NODE {
        None
    } else {
        let f = data.get(system, first)?;
        data.text(system, &f, &mut word)?
    };
    let name: &[u8] = match n {
        Some(n) if &word[..n] == b":c" => b"C",
        Some(n) if &word[..n] == b":cpp" => b"Cpp",
        Some(n) if &word[..n] == b":rust" => b"Rust",
        _ => {
            return Err(Problem::new(
                b"E002",
                &[b"a `:lowers-to` row whose `:languages` is not one of :c, :cpp, :rust"],
            ));
        }
    };
    row.words[1][..name.len()].copy_from_slice(name);
    row.lengths[1] = name.len();
    Ok(true)
}

fn write_row(system: &mut System, file: File, row: &Row, which: Table) -> Result<(), Problem> {
    let (open, fields, ends) = which.fields();
    put(system, file, open)?;
    let mut k = 0;
    while k < fields.len() {
        put(system, file, fields[k])?;
        escaped(system, file, &row.words[k][..row.lengths[k]])?;
        put(system, file, ends[k])?;
        k += 1;
    }
    put(system, file, b"    },\n")
}

fn escaped(system: &mut System, file: File, text: &[u8]) -> Result<(), Problem> {
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let mut b = [b'\\', c, 0, 0];
        let n = if c == b'"' || c == b'\\' {
            2
        } else if c >= b' ' && c <= b'~' {
            b[0] = c;
            1
        } else {
            let hex = b"0123456789abcdef";
            b[1] = b'x';
            b[2] = hex[(c >> 4) as usize];
            b[3] = hex[(c & 15) as usize];
            4
        };
        put(system, file, &b[..n])?;
        i += 1;
    }
    Ok(())
}

fn put(system: &mut System, file: File, bytes: &[u8]) -> Result<(), Problem> {
    match system.write(file, bytes) {
        Ok(()) => Ok(()),
        Err(_) => Err(Problem::new(b"C006", &[b"cannot write a generated table"])),
    }
}
