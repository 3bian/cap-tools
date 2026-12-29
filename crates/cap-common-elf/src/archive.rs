// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::error::Error;
use crate::field::Field;
use crate::member::Member;
use crate::reader::Reader;

pub const HEADER: u64 = 60;
pub const MAGIC: &[u8] = b"!<arch>\n";
pub const THIN: &[u8] = b"!<thin>\n";

const LARGEST: u64 = 9_999_999_999;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Archive {
    pub first: u64,
    index: u64,
    names: u64,
    names_size: u64,
    pub strings: u64,
    pub symbols: u64,
    width: u64,
    pub thin: bool,
}

impl Archive {
    pub fn find(
        &self,
        system: &mut System,
        input: &mut Input,
        name: &[u8],
    ) -> Result<Option<u64>, Error> {
        let mut text = [0u8; 1024];
        let mut at = self.strings;
        let mut index = 0;
        while index < self.symbols {
            let (n, member) = self.symbol(system, input, index, at, &mut text)?;
            if &text[..n] == name {
                return Ok(Some(member));
            }
            at += n as u64 + 1;
            index += 1;
        }
        Ok(None)
    }

    pub fn index_size(count: u64, names_size: u64) -> u64 {
        4 + 4 * count + names_size
    }

    pub fn member(
        &self,
        system: &mut System,
        input: &mut Input,
        offset: u64,
    ) -> Result<Option<Member>, Error> {
        let mut bytes = [0u8; HEADER as usize];
        let n = Reader::copy(system, input, offset, &mut bytes)?;
        if n == 0 {
            return Ok(None);
        }
        if n < bytes.len() || bytes[58] != b'`' || bytes[59] != b'\n' {
            return Err(Error::Archive);
        }
        let size = match number(&bytes[48..58]) {
            Some(size) => size,
            None => return Err(Error::Archive),
        };
        let mut member = Member::new(offset, size);
        let field = &bytes[0..16];
        if field[0] == b'/' && field.len() > 1 && field[1].is_ascii_digit() {
            let start = match number(&field[1..]) {
                Some(start) => start,
                None => return Err(Error::Archive),
            };
            if self.names == 0 || start >= self.names_size {
                return Err(Error::Archive);
            }
            let mut name = [0u8; Member::NAME];
            let mut length = 0;
            let mut b = [0u8; 1];
            loop {
                if start + length as u64 >= self.names_size {
                    return Err(Error::Archive);
                }
                Reader::copy(system, input, self.names + start + length as u64, &mut b)?;
                if b[0] == b'\n' || b[0] == 0 {
                    break;
                }
                if length == name.len() {
                    return Err(Error::Limit);
                }
                name[length] = b[0];
                length += 1;
            }
            if length > 0 && name[length - 1] == b'/' {
                length -= 1;
            }
            member.set_name(&name[..length]);
        } else {
            let mut length = 0;
            while length < field.len() && field[length] != b' ' {
                length += 1;
            }
            let special = &field[..length] == b"/"
                || &field[..length] == b"//"
                || &field[..length] == b"/SYM64/";
            if !special && length > 0 && field[length - 1] == b'/' {
                length -= 1;
            }
            member.set_name(&field[..length]);
        }
        if self.thin && !member.special() {
            member.next = member.data;
        }
        Ok(Some(member))
    }

    pub fn member_size(size: u64) -> u64 {
        HEADER + size + (size & 1)
    }

    pub fn read(system: &mut System, input: &mut Input) -> Result<Archive, Error> {
        let mut magic = [0u8; 8];
        let n = Reader::copy(system, input, 0, &mut magic)?;
        if n < 8 || !is_archive(&magic) {
            return Err(Error::Archive);
        }
        let mut archive = Archive {
            first: 8,
            index: 0,
            names: 0,
            names_size: 0,
            strings: 0,
            symbols: 0,
            width: 4,
            thin: magic == THIN,
        };
        while let Some(member) = archive.member(system, input, archive.first)? {
            if member.name() == b"/" || member.name() == b"/SYM64/" {
                archive.width = if member.name() == b"/" { 4 } else { 8 };
                archive.index = member.data;
                let mut count = [0u8; 8];
                let w = archive.width as usize;
                if member.size < archive.width
                    || Reader::copy(system, input, member.data, &mut count[..w])? < w
                {
                    return Err(Error::Archive);
                }
                archive.symbols = Field::big(&count, 0, w);
                let table = match archive.symbols.checked_add(1) {
                    Some(n) => n.checked_mul(archive.width),
                    None => None,
                };
                match table {
                    Some(t) if t <= member.size => archive.strings = member.data + t,
                    _ => return Err(Error::Archive),
                }
            } else if member.name() == b"//" {
                archive.names = member.data;
                archive.names_size = member.size;
            } else {
                break;
            }
            archive.first = member.next;
        }
        Ok(archive)
    }

    pub fn symbol(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u64,
        at: u64,
        out: &mut [u8],
    ) -> Result<(usize, u64), Error> {
        if index >= self.symbols {
            return Err(Error::Archive);
        }
        let w = self.width as usize;
        let mut bytes = [0u8; 8];
        let offset_at = self.index + self.width * (1 + index);
        if Reader::copy(system, input, offset_at, &mut bytes[..w])? < w {
            return Err(Error::Archive);
        }
        let member = Field::big(&bytes, 0, w);
        let mut n = 0;
        let mut b = [0u8; 1];
        loop {
            if Reader::copy(system, input, at + n as u64, &mut b)? == 0 {
                return Err(Error::Archive);
            }
            if b[0] == 0 {
                return Ok((n, member));
            }
            if n == out.len() {
                return Err(Error::Limit);
            }
            out[n] = b[0];
            n += 1;
        }
    }

    pub fn write_end(system: &mut System, output: &mut Output, size: u64) -> Result<(), Error> {
        if size & 1 == 1 {
            window(output.write(system, b"\n"))?;
        }
        Ok(())
    }

    pub fn write_index(
        system: &mut System,
        output: &mut Output,
        count: u64,
        names_size: u64,
    ) -> Result<(), Error> {
        if count > u32::MAX as u64 {
            return Err(Error::Limit);
        }
        header(
            system,
            output,
            b"/",
            b"0",
            Archive::index_size(count, names_size) + (Archive::index_size(count, names_size) & 1),
        )?;
        let mut bytes = [0u8; 4];
        Field::set_big(&mut bytes, 0, 4, count);
        window(output.write(system, &bytes))
    }

    pub fn write_index_end(
        system: &mut System,
        output: &mut Output,
        size: u64,
    ) -> Result<(), Error> {
        if size & 1 == 1 {
            window(output.write(system, &[0]))?;
        }
        Ok(())
    }

    pub fn write_long(system: &mut System, output: &mut Output, name: &[u8]) -> Result<(), Error> {
        window(output.write(system, name))?;
        window(output.write(system, b"/\n"))
    }

    pub fn write_magic(system: &mut System, output: &mut Output) -> Result<(), Error> {
        window(output.write(system, MAGIC))
    }

    pub fn write_member(
        system: &mut System,
        output: &mut Output,
        name: &[u8],
        long: Option<u64>,
        size: u64,
    ) -> Result<(), Error> {
        let mut field = [0u8; 16];
        let length = match long {
            Some(offset) => {
                field[0] = b'/';
                let mut text = [b' '; 15];
                put_number(&mut text, offset);
                let mut n = 0;
                while n < 15 && text[n] != b' ' {
                    field[1 + n] = text[n];
                    n += 1;
                }
                if offset > 99_999_999_999_999 {
                    return Err(Error::Limit);
                }
                1 + n
            }
            None => {
                if name.len() > 15 {
                    return Err(Error::Limit);
                }
                field[..name.len()].copy_from_slice(name);
                field[name.len()] = b'/';
                name.len() + 1
            }
        };
        header(system, output, &field[..length], b"644", size)
    }

    pub fn write_name(system: &mut System, output: &mut Output, name: &[u8]) -> Result<(), Error> {
        window(output.write(system, name))?;
        window(output.write(system, &[0]))
    }

    pub fn write_names(system: &mut System, output: &mut Output, size: u64) -> Result<(), Error> {
        header(system, output, b"//", b"", size + (size & 1))
    }

    pub fn write_offset(
        system: &mut System,
        output: &mut Output,
        offset: u64,
    ) -> Result<(), Error> {
        if offset > u32::MAX as u64 {
            return Err(Error::Limit);
        }
        let mut bytes = [0u8; 4];
        Field::set_big(&mut bytes, 0, 4, offset);
        window(output.write(system, &bytes))
    }
}

pub fn is_archive(magic: &[u8]) -> bool {
    magic == MAGIC || magic == THIN
}

fn header(
    system: &mut System,
    output: &mut Output,
    name: &[u8],
    mode: &[u8],
    size: u64,
) -> Result<(), Error> {
    if size > LARGEST {
        return Err(Error::Limit);
    }
    let mut bytes = [b' '; HEADER as usize];
    put_text(&mut bytes[0..16], name);
    if name != b"//" {
        put_number(&mut bytes[16..28], 0);
        put_number(&mut bytes[28..34], 0);
        put_number(&mut bytes[34..40], 0);
    }
    put_text(&mut bytes[40..48], mode);
    put_number(&mut bytes[48..58], size);
    bytes[58] = b'`';
    bytes[59] = b'\n';
    window(output.write(system, &bytes))
}

fn number(field: &[u8]) -> Option<u64> {
    let mut value = 0u64;
    let mut i = 0;
    while i < field.len() && field[i] != b' ' {
        if !field[i].is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add((field[i] - b'0') as u64)?;
        i += 1;
    }
    if i == 0 { None } else { Some(value) }
}

fn put_number(field: &mut [u8], value: u64) {
    let mut text = [0u8; 20];
    let n = decimal(value, &mut text);
    put_text(field, &text[..n]);
}

fn put_text(field: &mut [u8], text: &[u8]) {
    let mut i = 0;
    while i < field.len() {
        field[i] = if i < text.len() { text[i] } else { b' ' };
        i += 1;
    }
}

fn window(result: Result<(), cap_common::window::error::Error>) -> Result<(), Error> {
    match result {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Window(e)),
    }
}
