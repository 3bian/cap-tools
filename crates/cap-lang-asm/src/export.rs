// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::system::System;
use cap_common::window::output::Output;

const WORD: usize = 512;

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

fn emit_top(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut Output,
) -> Result<(), Error> {
    let n = nodes.get(system, at)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(());
    }
    let h = nodes.get(system, n.first)?;
    let mut hb = [0u8; WORD];
    let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
    let head = &hb[..hl];

    if head == b"ns" || head == b"loc" {
        return Ok(());
    }
    if head == b"asm-text" {
        let mut c = h.next;
        while c != NO_NODE {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::Text {
                let mut sb = [0u8; 4096];
                let sl = nodes.text(system, &cn, &mut sb)?.min(4096);
                out.write(system, &sb[..sl]).map_err(Error::Window)?;
                out.write(system, b"\n").map_err(Error::Window)?;
            }
            c = cn.next;
        }
        return Ok(());
    }
    if head == b"asm-section" {
        let name_at = h.next;
        if name_at == NO_NODE {
            return Ok(());
        }
        let nn = nodes.get(system, name_at)?;
        let mut nb = [0u8; WORD];
        let nl = nodes.text(system, &nn, &mut nb)?.min(WORD);
        out.write(system, b".section ").map_err(Error::Window)?;
        out.write(system, &nb[..nl]).map_err(Error::Window)?;
        out.write(system, b"\n").map_err(Error::Window)?;
        let mut c = nn.next;
        if c != NO_NODE {
            let maybe_map = nodes.get(system, c)?;
            if maybe_map.kind == Kind::List
                && maybe_map.bracket == cap_common::lisp::node::Bracket::Curly
            {
                c = maybe_map.next;
            }
        }
        while c != NO_NODE {
            emit_stmt(system, nodes, c, out)?;
            c = nodes.get(system, c)?.next;
        }
        return Ok(());
    }
    if head == b"asm-global" || head == b"asm-block" {
        let mut c = h.next;
        if c != NO_NODE {
            let maybe_map = nodes.get(system, c)?;
            if maybe_map.kind == Kind::List
                && maybe_map.bracket == cap_common::lisp::node::Bracket::Curly
            {
                c = maybe_map.next;
            }
        }
        while c != NO_NODE {
            emit_stmt(system, nodes, c, out)?;
            c = nodes.get(system, c)?.next;
        }
        return Ok(());
    }
    emit_stmt(system, nodes, at, out)
}

fn emit_stmt(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut Output,
) -> Result<(), Error> {
    let n = nodes.get(system, at)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(());
    }
    let h = nodes.get(system, n.first)?;
    let mut hb = [0u8; WORD];
    let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
    let head = &hb[..hl];

    if head == b"label" {
        if h.next != NO_NODE {
            emit_operand(system, nodes, h.next, out)?;
            out.write(system, b":\n").map_err(Error::Window)?;
        }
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

    let mut c = h.next;
    let mut first = true;
    while c != NO_NODE {
        let cn = nodes.get(system, c)?;
        if cn.kind == Kind::List && cn.bracket == cap_common::lisp::node::Bracket::Curly {
            c = cn.next;
            continue;
        }
        out.write(system, if first { b" " } else { b", " })
            .map_err(Error::Window)?;
        first = false;
        emit_operand(system, nodes, c, out)?;
        c = cn.next;
    }
    out.write(system, b"\n").map_err(Error::Window)?;
    Ok(())
}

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
    if n.kind == Kind::List && n.first != NO_NODE {
        let h = nodes.get(system, n.first)?;
        let mut hb = [0u8; WORD];
        let hl = nodes.text(system, &h, &mut hb)?.min(WORD);
        let head = &hb[..hl];
        if head == b"mem" && h.next != NO_NODE {
            let base = h.next;
            let disp = nodes.get(system, base)?.next;
            if disp != NO_NODE {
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
        if !head.is_empty() && head[0] == b'%' && h.next != NO_NODE {
            out.write(system, head).map_err(Error::Window)?;
            out.write(system, b"(").map_err(Error::Window)?;
            emit_operand(system, nodes, h.next, out)?;
            let addend = nodes.get(system, h.next)?.next;
            if addend != NO_NODE {
                out.write(system, b" + ").map_err(Error::Window)?;
                emit_operand(system, nodes, addend, out)?;
            }
            out.write(system, b")").map_err(Error::Window)?;
            return Ok(());
        }
        if (head == b"+" || head == b"-") && h.next != NO_NODE {
            let a = h.next;
            let b = nodes.get(system, a)?.next;
            if b != NO_NODE {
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
