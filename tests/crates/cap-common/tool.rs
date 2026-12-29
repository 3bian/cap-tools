// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::os::unix::fs::PermissionsExt;

use cap_common::command::commands::Commands;
use cap_common::command::tool::{PATH, Tool};
use cap_common::system::system::System;

use crate::scratch_dir;

#[test]
fn tool_discovery_paths_and_exists() {
    let dir = scratch_dir("tool-exists");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let sample = dir.join("cap-sample");
    std::fs::write(&sample, b"#!/bin/sh\nexit 0\n").unwrap();

    let mut system = System::new();
    let found = Tool::find(&system).expect("Tool::find should resolve test binary directory");
    assert!(!found.directory().is_empty());
    assert_eq!(found.runner(), b"cap");

    let custom = found.with_runner(b"cap-compat");
    assert_eq!(custom.runner(), b"cap-compat");

    let tool = Tool::from_directory(dir_bytes, b"cap").unwrap();
    assert_eq!(tool.directory(), dir_bytes);
    assert!(tool.exists(&mut system, b"cap-sample"));
    assert!(!tool.exists(&mut system, b"cap-missing"));

    let mut out = [0u8; PATH];
    let n = tool.path(b"cap-sample", &mut out).unwrap();
    assert_eq!(&out[..n], sample.to_str().unwrap().as_bytes());
    let pb = tool.path_buf(b"cap-sample").unwrap();
    assert!(pb.equals(sample.to_str().unwrap().as_bytes()));

    // Empty directory normalizes to ".", root "/" avoids double slash.
    let dot = Tool::from_directory(b"", b"cap").unwrap();
    assert_eq!(dot.directory(), b".");
    let root = Tool::from_directory(b"/", b"cap").unwrap();
    let root_path = root.path_buf(b"bin").unwrap();
    assert!(root_path.equals(b"/bin"));

    // Oversized directory rejected cleanly.
    assert!(Tool::from_directory(&[b'a'; PATH + 1], b"cap").is_none());
}

#[test]
fn tool_spawn_and_commands() {
    let dir = scratch_dir("tool-spawn");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let helper = dir.join("cap-helper");
    std::fs::write(
        &helper,
        b"#!/bin/sh\nif [ \"$1\" = \"ok\" ]; then exit 0; else exit 7; fi\n",
    )
    .unwrap();
    let mut perms = std::fs::metadata(&helper).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&helper, perms).unwrap();

    let mut system = System::new();
    let tool = Tool::from_directory(dir_bytes, b"cap-test").unwrap();

    assert_eq!(tool.spawn(&mut system, b"cap-helper", &[b"ok"]), Ok(0));
    assert_eq!(tool.spawn(&mut system, b"cap-helper", &[b"fail"]), Ok(7));
    assert_eq!(tool.spawn_exact(&mut system, b"cap-helper", &[b"ok"]), 0);
    assert_eq!(tool.spawn_exact(&mut system, b"cap-helper", &[b"no"]), 7);

    // Missing sibling binary fails cleanly.
    assert_eq!(tool.spawn(&mut system, b"no-such-tool", &[]), Err(1));
    assert_eq!(tool.run_with_prefix(&mut system, b"no-such-tool", &[], 1), 2);

    // Commands integration.
    let mut cmds = Commands::new();
    cmds.runner = b"cap-test";
    cmds.add(b"cap-helper");
    cmds.arg(b"ok");
    assert_eq!(tool.run_commands(&mut system, &cmds), 0);
    assert_eq!(tool.run_pipeline(&mut system, &cmds), 0);
}
