// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::system::System;
use cap_common::window::output::Output;

const WORD: usize = 512;

fn emit_operand(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut Output,
) -> Result<(), Error> {
    let n = nodes.get(system, at)?;
    if n.kind == Kind::Text {
        let mut sb = [0u8; 1024];
        let sl = nodes.text(system, &n, &mut sb)?.min(1024);
        out.write(system, b"\"").map_err(Error::Window)?;
        out.write(system, &sb[..sl]).map_err(Error::Window)?;
        out.write(system, b"\"").map_err(Error::Window)?;
        return Ok(());
    }
    if let Some(mut stream) = FormStream::enter(system, nodes, at)?
        && let Some(head_idx) = stream.next_node(system, nodes)?
    {
        let h = nodes.get(system, head_idx)?;
        let mut hb = [0u8; WORD];
        let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
        let head = &hb[..hl];
        if head == b"mem"
            && let Some(base) = stream.next_node(system, nodes)?
        {
            if let Some(disp) = stream.next_node(system, nodes)? {
                emit_operand(system, nodes, disp, out)?;
            } else {
                out.write(system, b"0").map_err(Error::Window)?;
            }
            out.write(system, b"(").map_err(Error::Window)?;
            emit_operand(system, nodes, base, out)?;
            out.write(system, b")").map_err(Error::Window)?;
            return Ok(());
        }
        if head == b"here" {
            out.write(system, b".").map_err(Error::Window)?;
            return Ok(());
        }
        if !head.is_empty()
            && head[0] == b'%'
            && let Some(sym) = stream.next_node(system, nodes)?
        {
            out.write(system, head).map_err(Error::Window)?;
            out.write(system, b"(").map_err(Error::Window)?;
            emit_operand(system, nodes, sym, out)?;
            if let Some(addend) = stream.next_node(system, nodes)? {
                out.write(system, b" + ").map_err(Error::Window)?;
                emit_operand(system, nodes, addend, out)?;
            }
            out.write(system, b")").map_err(Error::Window)?;
            return Ok(());
        }
        if (head == b"+" || head == b"-")
            && let Some(a) = stream.next_node(system, nodes)?
        {
            if let Some(b) = stream.next_node(system, nodes)? {
                emit_operand(system, nodes, a, out)?;
                out.write(system, if head == b"+" { b" + " } else { b" - " })
                    .map_err(Error::Window)?;
                emit_operand(system, nodes, b, out)?;
            } else {
                out.write(system, head).map_err(Error::Window)?;
                emit_operand(system, nodes, a, out)?;
            }
            return Ok(());
        }
    }
    let mut tb = [0u8; WORD];
    let tl = nodes.text(system, &n, &mut tb)?.min(WORD);
    out.write(system, &tb[..tl]).map_err(Error::Window)?;
    Ok(())
}

fn emit_stmt(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut Output,
) -> Result<(), Error> {
    let mut stream = match FormStream::enter(system, nodes, at)? {
        Some(s) => s,
        None => return Ok(()),
    };
    let head_idx = match stream.next_node(system, nodes)? {
        Some(idx) => idx,
        None => return Ok(()),
    };
    let h = nodes.get(system, head_idx)?;
    let mut hb = [0u8; WORD];
    let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
    let head = &hb[..hl];

    if head == b"label" {
        if let Some(target) = stream.next_node(system, nodes)? {
            emit_operand(system, nodes, target, out)?;
            out.write(system, b":\n").map_err(Error::Window)?;
        }
        return Ok(());
    }
    if head == b".symver" {
        out.write(system, b".symver").map_err(Error::Window)?;
        let mut idx = 0usize;
        while !stream.is_empty() {
            let c = match stream.next_node(system, nodes)? {
                Some(i) => i,
                None => break,
            };
            out.write(system, if idx == 0 { b" " } else { b", " })
                .map_err(Error::Window)?;
            let cn = nodes.get(system, c)?;
            if idx == 1 && cn.kind == Kind::Text {
                let mut sb = [0u8; WORD];
                let sl = nodes.text(system, &cn, &mut sb)?.min(WORD);
                out.write(system, &sb[..sl]).map_err(Error::Window)?;
            } else {
                emit_operand(system, nodes, c, out)?;
            }
            idx += 1;
        }
        out.write(system, b"\n").map_err(Error::Window)?;
        return Ok(());
    }
    let mnemonic: &[u8] = if head == b".capability" {
        b".chericap"
    } else if head == b".capability-ro" {
        b".chericap_ro"
    } else {
        head
    };
    if mnemonic.is_empty() {
        return Ok(());
    }
    if mnemonic[0] != b'.' {
        out.write(system, b"  ").map_err(Error::Window)?;
    }
    out.write(system, mnemonic).map_err(Error::Window)?;

    let mut first = true;
    while !stream.is_empty() {
        if stream.eat_map(system, nodes)?.is_some() {
            continue;
        }
        let c = match stream.next_node(system, nodes)? {
            Some(idx) => idx,
            None => break,
        };
        out.write(system, if first { b" " } else { b", " })
            .map_err(Error::Window)?;
        first = false;
        emit_operand(system, nodes, c, out)?;
    }
    out.write(system, b"\n").map_err(Error::Window)?;
    Ok(())
}

fn emit_top(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut Output,
) -> Result<(), Error> {
    let mut stream = match FormStream::enter(system, nodes, at)? {
        Some(s) => s,
        None => return Ok(()),
    };
    let head_idx = match stream.next_node(system, nodes)? {
        Some(idx) => idx,
        None => return Ok(()),
    };
    let h = nodes.get(system, head_idx)?;
    let mut hb = [0u8; WORD];
    let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
    let head = &hb[..hl];

    if head == b"ns" || head == b"loc" {
        return Ok(());
    }
    if head == b"asm-text" {
        while let Some(c) = stream.next_node(system, nodes)? {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::Text {
                let mut sb = [0u8; 4096];
                let sl = nodes.text(system, &cn, &mut sb)?.min(4096);
                out.write(system, &sb[..sl]).map_err(Error::Window)?;
                out.write(system, b"\n").map_err(Error::Window)?;
            }
        }
        return Ok(());
    }
    if head == b"asm-section" {
        let name_at = match stream.next_node(system, nodes)? {
            Some(idx) => idx,
            None => return Ok(()),
        };
        let nn = nodes.get(system, name_at)?;
        let mut nb = [0u8; WORD];
        let nl = nodes.text(system, &nn, &mut nb)?.min(WORD);
        out.write(system, b".section ").map_err(Error::Window)?;
        out.write(system, &nb[..nl]).map_err(Error::Window)?;
        out.write(system, b"\n").map_err(Error::Window)?;
        let _ = stream.eat_map(system, nodes)?;
        while let Some(c) = stream.next_node(system, nodes)? {
            emit_stmt(system, nodes, c, out)?;
        }
        return Ok(());
    }
    if head == b"asm-global" || head == b"asm-block" {
        let _ = stream.eat_map(system, nodes)?;
        while let Some(c) = stream.next_node(system, nodes)? {
            emit_stmt(system, nodes, c, out)?;
        }
        return Ok(());
    }
    emit_stmt(system, nodes, at, out)
}

pub fn export_gnu(
    system: &mut System,
    reader: &mut Reader,
    nodes: &mut Nodes,
    out: &mut Output,
) -> Result<(), Error> {
    while reader.run(system, nodes)? {
        if nodes.length() == 0 {
            continue;
        }
        emit_top(system, nodes, 0, out)?;
    }
    Ok(())
}
