// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::time::{Duration, Instant};

use cap_common::system::file::File;
use cap_common::system::socket::Socket;
use cap_common::system::system::System;

use crate::child::spawn_child_with;
use crate::scratch_dir;

const SECOND: u64 = 1_000_000_000;

fn read_all(system: &mut System, file: File, want: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buffer = [0u8; 64];
    while out.len() < want {
        let n = system.read(file, &mut buffer).unwrap();
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buffer[..n]);
    }
    out
}

fn pair(system: &mut System, socket: Socket, address: &[u8]) -> (File, File, File) {
    let listener = system.listen(address, socket).unwrap();
    let mut ready = [false];
    assert_eq!(system.poll(&[listener], &mut ready, SECOND / 100), Ok(0));
    assert!(!ready[0]);
    let to = match socket {
        Socket::Tcp => format!("127.0.0.1:{}", system.local_port(listener).unwrap()).into_bytes(),
        Socket::Unix => address.to_vec(),
    };
    let client = system.connect(&to, socket).unwrap();
    assert_eq!(system.poll(&[listener], &mut ready, 5 * SECOND), Ok(1));
    assert!(ready[0], "a connection waiting makes the listener ready");
    let server = system.accept(listener).unwrap();
    (listener, client, server)
}

fn talk(system: &mut System, client: File, server: File) {
    let mut ready = [false, false];
    assert_eq!(
        system.poll(&[client, server], &mut ready, SECOND / 100),
        Ok(0),
        "nothing sent yet"
    );
    system.write(client, b"ping").unwrap();
    assert_eq!(
        system.poll(&[client, server], &mut ready, 5 * SECOND),
        Ok(1)
    );
    assert_eq!(ready, [false, true]);
    assert_eq!(read_all(system, server, 4), b"ping");
    system.write(server, b"pong!").unwrap();
    assert_eq!(read_all(system, client, 5), b"pong!");
    system.close(client);
    assert_eq!(system.poll(&[server], &mut ready[..1], 5 * SECOND), Ok(1));
    let mut buffer = [0u8; 8];
    assert_eq!(system.read(server, &mut buffer), Ok(0), "end of input");
    system.close(server);
}

#[test]
fn tcp_listen_connect_accept_and_poll() {
    let mut system = System::new();
    let (listener, client, server) = pair(&mut system, Socket::Tcp, b"127.0.0.1:0");
    assert!(system.local_port(listener).unwrap() > 0);
    assert!(
        system.local_port(client).is_err(),
        "only a listener has one"
    );
    talk(&mut system, client, server);
    system.close(listener);
    assert!(system.poll(&[listener], &mut [false], 0).is_err(), "closed");
}

#[test]
fn unix_listen_connect_accept_and_poll() {
    let path = std::env::temp_dir().join(format!(
        "cap-sys-unix-{}-{:?}.sock",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut system = System::new();
    let (listener, client, server) =
        pair(&mut system, Socket::Unix, path.to_str().unwrap().as_bytes());
    talk(&mut system, client, server);
    system.close(listener);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn connect_to_nobody_fails() {
    let mut system = System::new();
    let listener = system.listen(b"127.0.0.1:0", Socket::Tcp).unwrap();
    let port = system.local_port(listener).unwrap();
    system.close(listener);
    let to = format!("127.0.0.1:{port}");
    assert!(system.connect(to.as_bytes(), Socket::Tcp).is_err());
    assert!(
        system
            .connect(b"/nonexistent/socket", Socket::Unix)
            .is_err()
    );
    assert!(system.listen(b"not an address", Socket::Tcp).is_err());
}

#[test]
fn a_poll_times_out_after_its_timeout() {
    let mut system = System::new();
    let listener = system.listen(b"127.0.0.1:0", Socket::Tcp).unwrap();
    let start = Instant::now();
    assert_eq!(system.poll(&[listener], &mut [false], SECOND / 20), Ok(0));
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(50), "{took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn sleep_waits() {
    let system = System::new();
    let start = Instant::now();
    system.sleep(SECOND / 50);
    assert!(start.elapsed() >= Duration::from_millis(20));
}

#[test]
fn size_of_a_file() {
    let dir = scratch_dir("system-size");
    let path = dir.join("seven");
    std::fs::write(&path, b"1234567").unwrap();
    let mut system = System::new();
    assert_eq!(system.size(path.to_str().unwrap().as_bytes()), Ok(7));
    assert_eq!(system.size(b"/nonexistent/cap/file"), Err(2));
}

#[test]
fn a_piped_child_reads_and_writes() {
    let mut system = System::new();
    let child = system
        .spawn_piped(
            b"/bin/sh",
            &[b"-c", b"echo \"$GREETING\"; cat"],
            &[b"GREETING=hello there"],
        )
        .unwrap();
    let mut ready = [false];
    assert_eq!(system.poll(&[child], &mut ready, 5 * SECOND), Ok(1));
    assert_eq!(read_all(&mut system, child, 12), b"hello there\n");
    system.write(child, b"echoed").unwrap();
    assert_eq!(read_all(&mut system, child, 6), b"echoed");
    system.close(child);
    assert_eq!(system.open_files(), 0);
    assert!(
        system
            .spawn_piped(b"/nonexistent/program", &[], &[])
            .is_err()
    );
    assert!(
        system
            .spawn_piped(b"/bin/sh", &[], &[b"NO-EQUALS"])
            .is_err()
    );
}

#[test]
fn a_piped_child_s_end_of_output() {
    let mut system = System::new();
    let child = system
        .spawn_piped(b"/bin/sh", &[b"-c", b"printf done"], &[])
        .unwrap();
    assert_eq!(read_all(&mut system, child, 100), b"done");
    let mut buffer = [0u8; 4];
    assert_eq!(system.read(child, &mut buffer), Ok(0));
    system.close(child);
}

#[test]
fn standard_input_polls() {
    let c = spawn_child_with(&["poll-input"], b"hello\nworld\n", 3, &[]);
    assert_eq!(c.status, 0, "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(c.stdout, b"hello\nworld\n[end]\n");
}

fn fake_stty(label: &str) -> (std::path::PathBuf, String) {
    let dir = scratch_dir(label);
    let log = dir.join("log");
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> {}\n[ \"$1\" = -g ] && echo 'saved:mode'\nexit 0\n",
        log.display()
    );
    let stty = dir.join("stty");
    std::fs::write(&stty, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&stty, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    (log, path)
}

#[test]
fn the_terminal_is_restored_on_every_exit() {
    for end in ["exit", "error", "return", "panic", "restore"] {
        let (log, path) = fake_stty(&format!("system-raw-{end}"));
        let c = spawn_child_with(&["raw", end], b"", 0, &[("PATH", &path)]);
        let want = match end {
            "error" => 1,
            "panic" => 101,
            _ => 0,
        };
        assert_eq!(
            c.status,
            want,
            "{end}: {}",
            String::from_utf8_lossy(&c.stderr)
        );
        let log = std::fs::read_to_string(&log).unwrap();
        assert_eq!(log, "-g\nraw -echo\nsaved:mode\n", "{end}");
    }
}

#[test]
fn raw_mode_needs_a_terminal() {
    let dir = scratch_dir("system-raw-file");
    let path = dir.join("plain");
    std::fs::write(&path, b"").unwrap();
    let mut system = System::new();
    let file = system
        .open(
            path.to_str().unwrap().as_bytes(),
            cap_common::system::access::Access::Read,
        )
        .unwrap();
    assert!(system.terminal_mode(file, true).is_err());
    assert!(system.terminal_mode(File::OUTPUT, true).is_err());
    assert_eq!(system.terminal_mode(file, false), Ok(()));
}
