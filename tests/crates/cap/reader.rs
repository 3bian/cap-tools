// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

pub fn forms(input: &[u8]) -> Result<Vec<String>, String> {
    let dir = crate::scratch(&format!(
        "reader-{:x}",
        input.len() * 31 + input.iter().map(|b| *b as usize).sum::<usize>()
    ));
    let path = dir.join("input.lisp");
    std::fs::write(&path, input).unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let mut out = Vec::new();
    loop {
        match reader.run(&mut system, &mut nodes) {
            Ok(false) => break,
            Ok(true) => {
                let mut form = String::new();
                let mut i = 0;
                while i < nodes.length() {
                    let node = nodes.get(&mut system, i).ok().unwrap();
                    let mut text = vec![0u8; node.text_length as usize];
                    nodes.text(&mut system, &node, &mut text).ok().unwrap();
                    form.push_str(&format!(
                        "{} {} {} {} {} {} {}\n",
                        node.kind.number(),
                        node.bracket as u8,
                        node.quote as u8,
                        node.negative,
                        node.value,
                        node.children,
                        String::from_utf8_lossy(&text)
                    ));
                    i += 1;
                }
                out.push(form);
            }
            Err(e) => return Err(e.code().to_string()),
        }
    }
    nodes.finish(&mut system);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(out)
}

#[allow(dead_code)]
pub fn semantic_forms(input: &[u8]) -> Result<Vec<String>, String> {
    use cap_common::lisp::atom::Atom;
    use cap_common::lisp::kind::Kind;

    let dir = crate::scratch(&format!(
        "sem-reader-{:x}",
        input.len() * 37 + input.iter().map(|b| *b as usize).sum::<usize>()
    ));
    let path = dir.join("input.lisp");
    std::fs::write(&path, input).unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let mut out = Vec::new();
    loop {
        match reader.run(&mut system, &mut nodes) {
            Ok(false) => break,
            Ok(true) => {
                let mut form = String::new();
                let mut i = 0;
                while i < nodes.length() {
                    let node = nodes.get(&mut system, i).ok().unwrap();
                    let mut text = vec![0u8; node.text_length as usize];
                    nodes.text(&mut system, &node, &mut text).ok().unwrap();
                    let repr = match node.kind {
                        Kind::Integer => {
                            let tag = Atom::suffix(&text)
                                .map(|s| String::from_utf8_lossy(s).into_owned())
                                .unwrap_or_default();
                            format!("tag={tag}")
                        }
                        Kind::Decimal => {
                            let tag = Atom::suffix(&text)
                                .map(|s| String::from_utf8_lossy(s).into_owned())
                                .unwrap_or_default();
                            let num = String::from_utf8_lossy(Atom::number_part(&text));
                            format!("tag={tag} num={num}")
                        }
                        Kind::Character | Kind::Boolean => String::new(),
                        Kind::Symbol | Kind::Text | Kind::Bytes | Kind::List => {
                            String::from_utf8_lossy(&text).into_owned()
                        }
                    };
                    form.push_str(&format!(
                        "{} {} {} {} {} {} {}\n",
                        node.kind.number(),
                        node.bracket as u8,
                        node.quote as u8,
                        node.negative,
                        node.value,
                        node.children,
                        repr
                    ));
                    i += 1;
                }
                out.push(form);
            }
            Err(e) => return Err(e.code().to_string()),
        }
    }
    nodes.finish(&mut system);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(out)
}
