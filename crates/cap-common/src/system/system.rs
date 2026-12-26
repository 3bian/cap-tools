// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::io::{ErrorKind, IsTerminal, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt, OsStringExt};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

use super::access::Access;
use super::file::File;
use super::socket::Socket;

#[derive(Default)]
struct Inbound {
    bytes: Vec<u8>,
    ended: bool,
}

impl Inbound {
    fn take(&mut self, buffer: &mut [u8]) -> Option<usize> {
        if !self.bytes.is_empty() {
            let n = self.bytes.len().min(buffer.len());
            buffer[..n].copy_from_slice(&self.bytes[..n]);
            self.bytes.drain(..n);
            return Some(n);
        }
        if self.ended { Some(0) } else { None }
    }

    fn ready(&self) -> bool {
        !self.bytes.is_empty() || self.ended
    }

    fn add(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            self.ended = true;
        } else {
            self.bytes.extend_from_slice(bytes);
        }
    }
}

enum Stream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl Stream {
    fn reader(&mut self) -> &mut dyn Read {
        match self {
            Stream::Tcp(s) => s,
            #[cfg(unix)]
            Stream::Unix(s) => s,
        }
    }

    fn writer(&mut self) -> &mut dyn Write {
        match self {
            Stream::Tcp(s) => s,
            #[cfg(unix)]
            Stream::Unix(s) => s,
        }
    }
}

enum Listener {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(UnixListener),
}

impl Listener {
    fn try_accept(&self) -> Result<Option<Stream>, i32> {
        let accepted = match self {
            Listener::Tcp(l) => l.accept().and_then(|(s, _)| {
                s.set_nonblocking(true)?;
                Ok(Stream::Tcp(s))
            }),
            #[cfg(unix)]
            Listener::Unix(l) => l.accept().and_then(|(s, _)| {
                s.set_nonblocking(true)?;
                Ok(Stream::Unix(s))
            }),
        };
        match accepted {
            Ok(stream) => Ok(Some(stream)),
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {
                Ok(None)
            }
            Err(e) => Err(number(e)),
        }
    }
}

struct Scratch {
    directory: PathBuf,
    bytes: Vec<u8>,
    at: u64,
}

enum Handle {
    Closed,
    Input,
    Output,
    Error,
    Disk(fs::File),
    Watched(fs::File, Inbound),
    Listening(Listener, Option<Stream>),
    Connected(Stream, Inbound),
    Piped(Child, Option<ChildStdin>, Inbound),
    Memory(usize, u64),
    Scratch(Scratch),
}

struct Remembered {
    path: Vec<u8>,
    bytes: Vec<u8>,
    exists: bool,
}

struct Chunk {
    index: u32,
    serial: u64,
    bytes: Vec<u8>,
}

struct Route {
    to: Option<Sender<Chunk>>,
    kept: Vec<u8>,
    ended: bool,
    started: bool,
}

static INPUT: Mutex<Route> = Mutex::new(Route {
    to: None,
    kept: Vec::new(),
    ended: false,
    started: false,
});

struct Saved {
    owner: u64,
    index: u32,
    terminal: Option<fs::File>,
    mode: Vec<u8>,
}

static TERMINALS: Mutex<Vec<Saved>> = Mutex::new(Vec::new());

static TEMPORARIES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static HOOK: Once = Once::new();
static SERIAL: AtomicU64 = AtomicU64::new(1);

const SOCKET_CHECK: Duration = Duration::from_millis(1);

fn remove_temporaries() {
    if let Ok(mut list) = TEMPORARIES.lock() {
        for path in list.drain(..) {
            let _ = fs::remove_file(path);
        }
    }
}

fn stty(terminal: Option<&fs::File>, arguments: &[&[u8]]) -> Result<Vec<u8>, i32> {
    let input = match terminal {
        Some(f) => Stdio::from(f.try_clone().map_err(number)?),
        None => Stdio::inherit(),
    };
    let mut command = Command::new("stty");
    for argument in arguments {
        command.arg(path_of(argument)?);
    }
    let output = command
        .stdin(input)
        .stderr(Stdio::null())
        .output()
        .map_err(number)?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(-1)
    }
}

fn restore_terminals(owner: Option<u64>, index: Option<u32>) {
    let Ok(mut list) = TERMINALS.lock() else {
        return;
    };
    let mut i = 0;
    while i < list.len() {
        let mine =
            owner.is_none_or(|o| list[i].owner == o) && index.is_none_or(|n| list[i].index == n);
        if mine {
            let saved = list.remove(i);
            let _ = stty(saved.terminal.as_ref(), &[&saved.mode]);
        } else {
            i += 1;
        }
    }
}

fn number(error: std::io::Error) -> i32 {
    error.raw_os_error().unwrap_or(-1)
}

#[cfg(unix)]
fn path_of(bytes: &[u8]) -> Result<PathBuf, i32> {
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
fn path_of(bytes: &[u8]) -> Result<PathBuf, i32> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(PathBuf::from(text)),
        Err(_) => Err(-1),
    }
}

fn text_of(bytes: &[u8]) -> Result<&str, i32> {
    std::str::from_utf8(bytes).map_err(|_| -1)
}

fn read_into(mut from: impl Read, index: u32, serial: u64, to: Sender<Chunk>) {
    let mut buffer = [0u8; 4096];
    loop {
        let n = match from.read(&mut buffer) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => 0,
        };
        let chunk = Chunk {
            index,
            serial,
            bytes: buffer[..n].to_vec(),
        };
        if to.send(chunk).is_err() || n == 0 {
            return;
        }
    }
}

fn read_input() {
    let mut buffer = [0u8; 4096];
    loop {
        let n = match std::io::stdin().lock().read(&mut buffer) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => 0,
        };
        let Ok(mut route) = INPUT.lock() else {
            return;
        };
        let chunk = Chunk {
            index: 0,
            serial: 0,
            bytes: buffer[..n].to_vec(),
        };
        let unsent = match &route.to {
            Some(to) => to.send(chunk).err().map(|e| e.0),
            None => Some(chunk),
        };
        if let Some(chunk) = unsent {
            route.to = None;
            route.kept.extend_from_slice(&chunk.bytes);
            route.ended |= n == 0;
        }
        if n == 0 {
            return;
        }
    }
}

fn write_waiting(to: &mut dyn Write, mut bytes: &[u8]) -> std::io::Result<()> {
    while !bytes.is_empty() {
        match to.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(SOCKET_CHECK),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    to.flush()
}

pub const TOOL_STACK: usize = 64 << 20;
pub const SCRATCH_HANDLE_LIMIT: usize = 256 * 1024;
pub const SCRATCH_TOTAL_LIMIT: usize = 2 * 1024 * 1024;

pub struct System {
    handles: Vec<Handle>,
    temporary: Vec<Option<PathBuf>>,
    since: Vec<u64>,
    opened: u64,
    given: Option<Vec<Vec<u8>>>,
    start: Instant,
    made: u64,
    serial: u64,
    wake: Sender<Chunk>,
    inbox: Receiver<Chunk>,
    input: Option<Inbound>,
    memory: Vec<Remembered>,
}

impl System {
    pub fn new() -> System {
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore_terminals(None, None);
                if cfg!(panic = "abort") {
                    remove_temporaries();
                }
                previous(info);
            }));
        });
        let (wake, inbox) = channel();
        System {
            handles: vec![Handle::Input, Handle::Output, Handle::Error],
            temporary: vec![None, None, None],
            since: vec![0, 0, 0],
            opened: 0,
            given: None,
            start: Instant::now(),
            made: 0,
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            wake,
            inbox,
            input: None,
            memory: Vec::new(),
        }
    }

    pub fn scratch_bytes(&self) -> usize {
        self.handles
            .iter()
            .filter_map(|handle| match handle {
                Handle::Scratch(scratch) => Some(scratch.bytes.len()),
                _ => None,
            })
            .sum()
    }

    pub fn is_in_memory(&self, file: File) -> bool {
        matches!(
            self.handles.get(file.index as usize),
            Some(Handle::Scratch(_) | Handle::Memory(..))
        )
    }

    pub fn keep_in_memory(&mut self, path: &[u8]) -> bool {
        if self.remembered(path).is_some() {
            return true;
        }
        if self.memory.len() >= 4096 {
            return false;
        }
        self.memory.push(Remembered {
            path: path.to_vec(),
            bytes: Vec::new(),
            exists: false,
        });
        true
    }

    fn remembered(&self, path: &[u8]) -> Option<usize> {
        self.memory.iter().position(|m| m.path == path)
    }

    fn spill_memory(&mut self) -> Result<(), i32> {
        if self.memory.is_empty() {
            return Ok(());
        }
        let mut i = 0;
        while i < self.handles.len() {
            if let Handle::Memory(m, _) = self.handles[i] {
                let r = &self.memory[m];
                let mut f = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(path_of(&r.path)?)
                    .map_err(number)?;
                f.write_all(&r.bytes).map_err(number)?;
                if let Handle::Memory(_, at) = self.handles[i] {
                    f.seek(SeekFrom::Start(at)).map_err(number)?;
                }
                self.handles[i] = Handle::Disk(f);
            }
            i += 1;
        }
        for r in &self.memory {
            if r.exists {
                fs::write(path_of(&r.path)?, &r.bytes).map_err(number)?;
            }
        }
        self.memory.clear();
        Ok(())
    }

    fn open_memory(&mut self, m: usize, access: Access) -> Result<File, i32> {
        let r = &mut self.memory[m];
        match access {
            Access::Read if !r.exists => return Err(2),
            Access::Read | Access::Both => {}
            Access::Write | Access::Executable => r.bytes.clear(),
            Access::Temporary => return Err(-1),
        }
        r.exists = true;
        let index = self.free_slot();
        Ok(self.place(index, Handle::Memory(m, 0), None))
    }

    pub fn arguments(&self, index: usize, buffer: &mut [u8]) -> Option<usize> {
        if let Some(list) = &self.given {
            let bytes = list.get(index)?;
            let n = bytes.len().min(buffer.len());
            buffer[..n].copy_from_slice(&bytes[..n]);
            return Some(bytes.len());
        }
        let argument = std::env::args_os().nth(index)?;
        #[cfg(unix)]
        let bytes = argument.into_vec();
        #[cfg(not(unix))]
        let bytes = argument.to_string_lossy().into_owned().into_bytes();
        let n = bytes.len().min(buffer.len());
        buffer[..n].copy_from_slice(&bytes[..n]);
        Some(bytes.len())
    }

    pub fn set_arguments(&mut self, list: &[&[u8]]) {
        self.given = Some(list.iter().map(|a| a.to_vec()).collect());
    }

    pub fn take(&mut self) -> System {
        std::mem::replace(self, System::new())
    }

    pub fn run_tool(&mut self, entry: fn(&mut System) -> i32) -> i32 {
        self.run_with_stack(TOOL_STACK, entry)
    }

    pub fn run_with_stack(&mut self, bytes: usize, entry: fn(&mut System) -> i32) -> i32 {
        let system = self;
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .stack_size(bytes)
                .spawn_scoped(scope, || entry(system));
            match worker {
                Ok(handle) => match handle.join() {
                    Ok(status) => status,
                    Err(panic) => std::panic::resume_unwind(panic),
                },
                Err(_) => -1,
            }
        })
    }

    pub fn clear_arguments(&mut self) {
        self.given = None;
    }

    pub fn mark(&self) -> u64 {
        self.opened
    }

    pub fn close_since(&mut self, mark: u64) {
        let mut i = 3;
        while i < self.handles.len() {
            if self.since[i] >= mark && !matches!(self.handles[i], Handle::Closed) {
                self.close(File::new(i as u32));
            }
            i += 1;
        }
    }

    pub fn open_files(&self) -> usize {
        let mut n = 0;
        let mut i = 3;
        while i < self.handles.len() {
            if !matches!(self.handles[i], Handle::Closed) {
                n += 1;
            }
            i += 1;
        }
        n
    }

    pub fn program(&self, buffer: &mut [u8]) -> Option<usize> {
        let path = std::env::current_exe().ok()?;
        #[cfg(unix)]
        let bytes = path.into_os_string().into_vec();
        #[cfg(not(unix))]
        let bytes = path.to_string_lossy().into_owned().into_bytes();
        let n = bytes.len().min(buffer.len());
        buffer[..n].copy_from_slice(&bytes[..n]);
        Some(bytes.len())
    }

    pub fn process(&self) -> u32 {
        std::process::id()
    }

    pub fn clock(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    pub fn close(&mut self, file: File) {
        let i = file.index as usize;
        if i < 3 || i >= self.handles.len() {
            return;
        }
        restore_terminals(Some(self.serial), Some(file.index));
        if let Handle::Piped(mut child, input, _) =
            std::mem::replace(&mut self.handles[i], Handle::Closed)
        {
            drop(input);
            let _ = child.wait();
        }
        if let Some(path) = self.temporary[i].take() {
            let _ = fs::remove_file(&path);
            if let Ok(mut list) = TEMPORARIES.lock() {
                list.retain(|p| p != &path);
            }
        }
    }

    fn remove_own(&mut self) {
        let mut i = 0;
        while i < self.temporary.len() {
            if let Some(path) = self.temporary[i].take() {
                self.handles[i] = Handle::Closed;
                let _ = fs::remove_file(&path);
                if let Ok(mut list) = TEMPORARIES.lock() {
                    list.retain(|p| p != &path);
                }
            }
            i += 1;
        }
    }

    pub fn exit(&mut self, status: i32) -> ! {
        restore_terminals(None, None);
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        remove_temporaries();
        std::process::exit(status)
    }

    pub fn is_terminal(&self, file: File) -> bool {
        match self.handles.get(file.index as usize) {
            Some(Handle::Input) => std::io::stdin().is_terminal(),
            Some(Handle::Output) => std::io::stdout().is_terminal(),
            Some(Handle::Error) => std::io::stderr().is_terminal(),
            Some(Handle::Disk(f)) | Some(Handle::Watched(f, _)) => f.is_terminal(),
            _ => false,
        }
    }

    fn free_slot(&mut self) -> usize {
        let mut index = 3;
        while index < self.handles.len() {
            if let Handle::Closed = self.handles[index] {
                return index;
            }
            index += 1;
        }
        self.handles.push(Handle::Closed);
        self.temporary.push(None);
        self.since.push(0);
        index
    }

    fn place(&mut self, index: usize, handle: Handle, temporary: Option<PathBuf>) -> File {
        self.since[index] = self.opened;
        self.opened += 1;
        self.handles[index] = handle;
        self.temporary[index] = temporary;
        File::new(index as u32)
    }

    fn create_temporary_file(
        &mut self,
        directory: &std::path::Path,
    ) -> Result<(fs::File, Option<PathBuf>), i32> {
        let mut attempt = 0;
        let (opened, temporary) = loop {
            self.made += 1;
            let name = directory.join(format!("cap-{}-{}.tmp", std::process::id(), self.made));
            let result = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&name);
            match result {
                Err(e) if e.kind() == ErrorKind::AlreadyExists && attempt < 100 => {
                    attempt += 1;
                }
                other => break (other, Some(name)),
            }
        };
        let file = opened.map_err(number)?;
        #[cfg(unix)]
        let temporary: Option<PathBuf> = match temporary {
            Some(name) => {
                let _ = fs::remove_file(&name);
                None
            }
            None => None,
        };
        if let Some(name) = &temporary
            && let Ok(mut list) = TEMPORARIES.lock()
        {
            list.push(name.clone());
        }
        Ok((file, temporary))
    }

    fn spill_scratch(&mut self, index: usize) -> Result<(), i32> {
        let Handle::Scratch(scratch) = std::mem::replace(&mut self.handles[index], Handle::Closed)
        else {
            return Ok(());
        };
        let (mut file, temporary) = match self.create_temporary_file(&scratch.directory) {
            Ok(pair) => pair,
            Err(e) => {
                self.handles[index] = Handle::Scratch(scratch);
                return Err(e);
            }
        };
        if let Err(e) = file
            .write_all(&scratch.bytes)
            .and_then(|()| file.seek(SeekFrom::Start(scratch.at)))
        {
            if let Some(path) = temporary {
                let _ = fs::remove_file(&path);
                if let Ok(mut list) = TEMPORARIES.lock() {
                    list.retain(|p| p != &path);
                }
            }
            self.handles[index] = Handle::Scratch(scratch);
            return Err(number(e));
        }
        self.handles[index] = Handle::Disk(file);
        self.temporary[index] = temporary;
        Ok(())
    }

    pub fn open(&mut self, path: &[u8], access: Access) -> Result<File, i32> {
        if access != Access::Temporary
            && let Some(m) = self.remembered(path)
        {
            return self.open_memory(m, access);
        }
        let path = path_of(path)?;
        if access == Access::Temporary {
            let meta = fs::metadata(&path).map_err(number)?;
            if !meta.is_dir() {
                return Err(20);
            }
            let index = self.free_slot();
            return Ok(self.place(
                index,
                Handle::Scratch(Scratch {
                    directory: path,
                    bytes: Vec::new(),
                    at: 0,
                }),
                None,
            ));
        }
        let mut options = fs::OpenOptions::new();
        let opened = match access {
            Access::Read => options.read(true).open(&path),
            Access::Write => options.write(true).create(true).truncate(true).open(&path),
            Access::Executable => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o777);
                }
                options.write(true).create(true).truncate(true).open(&path)
            }
            Access::Both => options
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path),
            Access::Temporary => unreachable!(),
        };
        let file = opened.map_err(number)?;
        let index = self.free_slot();
        Ok(self.place(index, Handle::Disk(file), None))
    }

    fn pump(&mut self, wait: Option<Duration>) -> bool {
        let chunk = match wait {
            None => self.inbox.recv().ok(),
            Some(wait) => self.inbox.recv_timeout(wait).ok(),
        };
        match chunk {
            Some(chunk) => {
                self.route(chunk);
                true
            }
            None => false,
        }
    }

    fn pump_waiting(&mut self) {
        while let Ok(chunk) = self.inbox.try_recv() {
            self.route(chunk);
        }
    }

    fn route(&mut self, chunk: Chunk) {
        let i = chunk.index as usize;
        if i == 0 {
            if let Some(input) = &mut self.input {
                input.add(&chunk.bytes);
            }
            return;
        }
        if i >= self.handles.len() || self.since[i] != chunk.serial {
            return;
        }
        match &mut self.handles[i] {
            Handle::Watched(_, inbound) | Handle::Piped(_, _, inbound) => inbound.add(&chunk.bytes),
            _ => {}
        }
    }

    fn watch_input(&mut self) {
        if self.input.is_some() {
            return;
        }
        let Ok(mut route) = INPUT.lock() else {
            return;
        };
        if !route.started {
            route.started = true;
            std::thread::spawn(read_input);
        }
        route.to = Some(self.wake.clone());
        self.input = Some(Inbound {
            bytes: std::mem::take(&mut route.kept),
            ended: route.ended,
        });
    }

    fn watch(&mut self, i: usize) -> Result<(), i32> {
        let Handle::Disk(f) = &self.handles[i] else {
            return Ok(());
        };
        if f.metadata().map_err(number)?.is_file() {
            return Ok(());
        }
        let reader = f.try_clone().map_err(number)?;
        let (index, serial, to) = (i as u32, self.since[i], self.wake.clone());
        std::thread::spawn(move || read_into(reader, index, serial, to));
        if let Handle::Disk(f) = std::mem::replace(&mut self.handles[i], Handle::Closed) {
            self.handles[i] = Handle::Watched(f, Inbound::default());
        }
        Ok(())
    }

    fn ready(&mut self, file: File) -> Result<bool, i32> {
        let i = file.index as usize;
        if i == 0 {
            self.watch_input();
        } else if matches!(self.handles.get(i), Some(Handle::Disk(_))) {
            self.watch(i)?;
        }
        match self.handles.get_mut(i) {
            Some(Handle::Input) => Ok(self.input.as_ref().is_some_and(Inbound::ready)),
            Some(Handle::Disk(_) | Handle::Memory(..) | Handle::Scratch(_)) => Ok(true),
            Some(Handle::Watched(_, inbound) | Handle::Piped(_, _, inbound)) => Ok(inbound.ready()),
            Some(Handle::Connected(stream, inbound)) => {
                if !inbound.ready() {
                    fill(stream, inbound);
                }
                Ok(inbound.ready())
            }
            Some(Handle::Listening(listener, waiting)) => {
                if waiting.is_none() {
                    *waiting = listener.try_accept()?;
                }
                Ok(waiting.is_some())
            }
            Some(Handle::Output | Handle::Error) => Ok(false),
            Some(Handle::Closed) | None => Err(-1),
        }
    }

    pub fn poll(&mut self, files: &[File], ready: &mut [bool], timeout: u64) -> Result<usize, i32> {
        if ready.len() < files.len() {
            return Err(-1);
        }
        let until = if timeout == u64::MAX {
            None
        } else {
            Instant::now().checked_add(Duration::from_nanos(timeout))
        };
        loop {
            self.pump_waiting();
            let mut count = 0;
            let mut sockets = false;
            let mut i = 0;
            while i < files.len() {
                ready[i] = self.ready(files[i])?;
                count += usize::from(ready[i]);
                sockets |= matches!(
                    self.handles.get(files[i].index as usize),
                    Some(Handle::Connected(..) | Handle::Listening(..))
                );
                i += 1;
            }
            let left = until.map(|u| u.saturating_duration_since(Instant::now()));
            if count > 0 || left == Some(Duration::ZERO) {
                return Ok(count);
            }
            let wait = if sockets {
                Some(left.map_or(SOCKET_CHECK, |l| l.min(SOCKET_CHECK)))
            } else {
                left
            };
            self.pump(wait);
        }
    }

    pub fn read(&mut self, file: File, buffer: &mut [u8]) -> Result<usize, i32> {
        let i = file.index as usize;
        loop {
            let result = match self.handles.get_mut(i) {
                Some(Handle::Input) => match &mut self.input {
                    None => std::io::stdin().lock().read(buffer),
                    Some(inbound) => match inbound.take(buffer) {
                        Some(n) => return Ok(n),
                        None => {
                            self.pump(None);
                            continue;
                        }
                    },
                },
                Some(Handle::Disk(f)) => f.read(buffer),
                Some(Handle::Memory(m, at)) => {
                    let bytes = &self.memory[*m].bytes;
                    let from = (*at as usize).min(bytes.len());
                    let n = buffer.len().min(bytes.len() - from);
                    buffer[..n].copy_from_slice(&bytes[from..from + n]);
                    *at += n as u64;
                    return Ok(n);
                }
                Some(Handle::Scratch(scratch)) => {
                    let bytes = &scratch.bytes;
                    let from = (scratch.at as usize).min(bytes.len());
                    let n = buffer.len().min(bytes.len() - from);
                    buffer[..n].copy_from_slice(&bytes[from..from + n]);
                    scratch.at += n as u64;
                    return Ok(n);
                }
                Some(Handle::Watched(_, inbound) | Handle::Piped(_, _, inbound)) => {
                    match inbound.take(buffer) {
                        Some(n) => return Ok(n),
                        None => {
                            self.pump(None);
                            continue;
                        }
                    }
                }
                Some(Handle::Connected(stream, inbound)) => {
                    if !inbound.ready() {
                        fill(stream, inbound);
                    }
                    match inbound.take(buffer) {
                        Some(n) => return Ok(n),
                        None => {
                            self.pump(Some(SOCKET_CHECK));
                            continue;
                        }
                    }
                }
                _ => return Err(-1),
            };
            match result {
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                other => return other.map_err(number),
            }
        }
    }

    pub fn make_directory(&mut self, path: &[u8]) -> Result<(), i32> {
        fs::create_dir_all(path_of(path)?).map_err(number)
    }

    pub fn finish_child(&mut self, file: File) -> Result<i32, i32> {
        let i = file.index as usize;
        if i < 3 || i >= self.handles.len() {
            return Err(-1);
        }
        if let Handle::Piped(mut child, input, _) =
            std::mem::replace(&mut self.handles[i], Handle::Closed)
        {
            drop(input);
            let status = child.wait().map_err(number)?;
            return Ok(status.code().unwrap_or(-1));
        }
        self.close(file);
        Err(-1)
    }

    pub fn remove(&mut self, path: &[u8]) -> Result<(), i32> {
        if let Some(m) = self.remembered(path) {
            let r = &mut self.memory[m];
            if !r.exists {
                return Err(2);
            }
            r.exists = false;
            r.bytes = Vec::new();
            return Ok(());
        }
        fs::remove_file(path_of(path)?).map_err(number)
    }

    pub fn symlink(&mut self, target: &[u8], link: &[u8]) -> Result<(), i32> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(path_of(target)?, path_of(link)?).map_err(number)
        }
        #[cfg(not(unix))]
        {
            let _ = (target, link);
            Err(-1)
        }
    }

    pub fn seek(&mut self, file: File, position: u64) -> Result<(), i32> {
        match self.handles.get_mut(file.index as usize) {
            Some(Handle::Disk(f)) => f
                .seek(SeekFrom::Start(position))
                .map(|_| ())
                .map_err(number),
            Some(Handle::Memory(_, at)) => {
                *at = position;
                Ok(())
            }
            Some(Handle::Scratch(scratch)) => {
                scratch.at = position;
                Ok(())
            }
            _ => Err(-1),
        }
    }

    pub fn sync(&mut self, file: File) -> Result<(), i32> {
        match self.handles.get_mut(file.index as usize) {
            Some(Handle::Disk(f)) => f.sync_all().map_err(number),
            Some(Handle::Memory(..) | Handle::Scratch(_)) => Ok(()),
            _ => Err(-1),
        }
    }

    pub fn size(&mut self, path: &[u8]) -> Result<u64, i32> {
        if let Some(m) = self.remembered(path) {
            let r = &self.memory[m];
            return if r.exists {
                Ok(r.bytes.len() as u64)
            } else {
                Err(2)
            };
        }
        fs::metadata(path_of(path)?)
            .map(|m| m.len())
            .map_err(number)
    }

    pub fn sleep(&self, nanoseconds: u64) {
        std::thread::sleep(Duration::from_nanos(nanoseconds));
    }

    pub fn spawn(&mut self, program: &[u8], arguments: &[&[u8]]) -> Result<i32, i32> {
        self.spill_memory()?;
        let mut command = Command::new(path_of(program)?);
        for argument in arguments {
            command.arg(path_of(argument)?);
        }
        let _ = std::io::stdout().flush();
        let status = command.status().map_err(number)?;
        Ok(status.code().unwrap_or(-1))
    }

    pub fn spawn_pipeline(
        &mut self,
        programs: &[&[u8]],
        arguments: &[&[u8]],
        ends: &[usize],
    ) -> Result<i32, i32> {
        if programs.is_empty() {
            return Ok(0);
        }
        if programs.len() != ends.len() {
            return Err(-1);
        }
        if programs.len() == 1 {
            let end = ends[0].min(arguments.len());
            return self.spawn(programs[0], &arguments[..end]);
        }
        self.spill_memory()?;
        let _ = std::io::stdout().flush();
        let mut children: Vec<Child> = Vec::with_capacity(programs.len());
        let mut prev_stdout: Option<std::process::ChildStdout> = None;
        let last = programs.len() - 1;
        let mut arg_start = 0usize;
        for (idx, program) in programs.iter().enumerate() {
            let arg_end = ends[idx];
            if arg_end < arg_start || arg_end > arguments.len() {
                drop(prev_stdout);
                for mut c in children {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                return Err(-1);
            }
            let mut command = Command::new(path_of(program)?);
            for argument in &arguments[arg_start..arg_end] {
                command.arg(path_of(argument)?);
            }
            arg_start = arg_end;
            if let Some(out) = prev_stdout.take() {
                command.stdin(Stdio::from(out));
            } else {
                command.stdin(Stdio::inherit());
            }
            if idx < last {
                command.stdout(Stdio::piped());
            } else {
                command.stdout(Stdio::inherit());
            }
            command.stderr(Stdio::inherit());
            match command.spawn() {
                Ok(mut child) => {
                    if idx < last {
                        prev_stdout = child.stdout.take();
                    }
                    children.push(child);
                }
                Err(e) => {
                    drop(prev_stdout);
                    for mut c in children {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    return Err(number(e));
                }
            }
        }
        drop(prev_stdout);
        let mut first_err: Option<i32> = None;
        for mut child in children {
            match child.wait() {
                Ok(status) => {
                    let code = status.code().unwrap_or(-1);
                    if code != 0 && first_err.is_none() {
                        first_err = Some(code);
                    }
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(number(e));
                    }
                }
            }
        }
        Ok(first_err.unwrap_or(0))
    }

    pub fn spawn_piped(
        &mut self,
        program: &[u8],
        arguments: &[&[u8]],
        environment: &[&[u8]],
    ) -> Result<File, i32> {
        self.spill_memory()?;
        let mut command = Command::new(path_of(program)?);
        for argument in arguments {
            command.arg(path_of(argument)?);
        }
        for pair in environment {
            let at = pair.iter().position(|&b| b == b'=').ok_or(-1)?;
            command.env(path_of(&pair[..at])?, path_of(&pair[at + 1..])?);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(number)?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or(-1)?;
        let index = self.free_slot();
        let (serial, to) = (self.opened, self.wake.clone());
        std::thread::spawn(move || read_into(output, index as u32, serial, to));
        Ok(self.place(index, Handle::Piped(child, input, Inbound::default()), None))
    }

    pub fn listen(&mut self, address: &[u8], socket: Socket) -> Result<File, i32> {
        let listener = match socket {
            Socket::Tcp => {
                let l = TcpListener::bind(text_of(address)?).map_err(number)?;
                l.set_nonblocking(true).map_err(number)?;
                Listener::Tcp(l)
            }
            #[cfg(unix)]
            Socket::Unix => {
                let l = UnixListener::bind(path_of(address)?).map_err(number)?;
                l.set_nonblocking(true).map_err(number)?;
                Listener::Unix(l)
            }
            #[cfg(not(unix))]
            Socket::Unix => return Err(-1),
        };
        let index = self.free_slot();
        Ok(self.place(index, Handle::Listening(listener, None), None))
    }

    pub fn local_port(&self, file: File) -> Result<u16, i32> {
        match self.handles.get(file.index as usize) {
            Some(Handle::Listening(Listener::Tcp(l), _)) => {
                l.local_addr().map(|a| a.port()).map_err(number)
            }
            _ => Err(-1),
        }
    }

    pub fn accept(&mut self, file: File) -> Result<File, i32> {
        let i = file.index as usize;
        let stream = loop {
            let found = match self.handles.get_mut(i) {
                Some(Handle::Listening(listener, waiting)) => match waiting.take() {
                    Some(stream) => Some(stream),
                    None => listener.try_accept()?,
                },
                _ => return Err(-1),
            };
            match found {
                Some(stream) => break stream,
                None => {
                    self.pump(Some(SOCKET_CHECK));
                }
            }
        };
        let index = self.free_slot();
        Ok(self.place(index, Handle::Connected(stream, Inbound::default()), None))
    }

    pub fn connect(&mut self, address: &[u8], socket: Socket) -> Result<File, i32> {
        let stream = match socket {
            Socket::Tcp => {
                let s = TcpStream::connect(text_of(address)?).map_err(number)?;
                s.set_nonblocking(true).map_err(number)?;
                Stream::Tcp(s)
            }
            #[cfg(unix)]
            Socket::Unix => {
                let s = UnixStream::connect(path_of(address)?).map_err(number)?;
                s.set_nonblocking(true).map_err(number)?;
                Stream::Unix(s)
            }
            #[cfg(not(unix))]
            Socket::Unix => return Err(-1),
        };
        let index = self.free_slot();
        Ok(self.place(index, Handle::Connected(stream, Inbound::default()), None))
    }

    pub fn terminal_mode(&mut self, file: File, raw: bool) -> Result<(), i32> {
        if !raw {
            restore_terminals(Some(self.serial), Some(file.index));
            return Ok(());
        }
        let terminal = match self.handles.get(file.index as usize) {
            Some(Handle::Input) => None,
            Some(Handle::Disk(f) | Handle::Watched(f, _)) => Some(f.try_clone().map_err(number)?),
            _ => return Err(-1),
        };
        let mut list = TERMINALS.lock().map_err(|_| -1)?;
        let mut i = 0;
        while i < list.len() {
            if list[i].owner == self.serial && list[i].index == file.index {
                return Ok(());
            }
            i += 1;
        }
        let mut mode = stty(terminal.as_ref(), &[b"-g"])?;
        while mode.last().is_some_and(u8::is_ascii_whitespace) {
            mode.pop();
        }
        stty(terminal.as_ref(), &[b"raw", b"-echo"])?;
        list.push(Saved {
            owner: self.serial,
            index: file.index,
            terminal,
            mode,
        });
        Ok(())
    }

    pub fn write(&mut self, file: File, bytes: &[u8]) -> Result<(), i32> {
        let i = file.index as usize;
        if let Some(Handle::Scratch(scratch)) = self.handles.get(i) {
            let from = scratch.at as usize;
            let end = from.checked_add(bytes.len()).ok_or(-1)?;
            let old_len = scratch.bytes.len();
            let new_len = old_len.max(end);
            let added = new_len - old_len;
            if new_len > SCRATCH_HANDLE_LIMIT
                || (added > 0 && self.scratch_bytes().saturating_add(added) > SCRATCH_TOTAL_LIMIT)
            {
                self.spill_scratch(i)?;
            } else if let Some(Handle::Scratch(scratch)) = self.handles.get_mut(i) {
                if old_len < from {
                    scratch.bytes.resize(from, 0);
                }
                let overlap = (scratch.bytes.len() - from).min(bytes.len());
                scratch.bytes[from..from + overlap].copy_from_slice(&bytes[..overlap]);
                scratch.bytes.extend_from_slice(&bytes[overlap..]);
                scratch.at += bytes.len() as u64;
                return Ok(());
            }
        }
        let result = match self.handles.get_mut(i) {
            Some(Handle::Output) => {
                let mut out = std::io::stdout().lock();
                out.write_all(bytes).and_then(|()| out.flush())
            }
            Some(Handle::Error) => std::io::stderr().lock().write_all(bytes),
            Some(Handle::Disk(f) | Handle::Watched(f, _)) => f.write_all(bytes),
            Some(Handle::Memory(m, at)) => {
                let buffer = &mut self.memory[*m].bytes;
                let from = *at as usize;
                if buffer.len() < from {
                    buffer.resize(from, 0);
                }
                let overlap = (buffer.len() - from).min(bytes.len());
                buffer[from..from + overlap].copy_from_slice(&bytes[..overlap]);
                buffer.extend_from_slice(&bytes[overlap..]);
                *at += bytes.len() as u64;
                return Ok(());
            }
            Some(Handle::Connected(stream, _)) => write_waiting(stream.writer(), bytes),
            Some(Handle::Piped(_, Some(input), _)) => {
                input.write_all(bytes).and_then(|()| input.flush())
            }
            _ => return Err(-1),
        };
        result.map_err(number)
    }
}

fn fill(stream: &mut Stream, inbound: &mut Inbound) {
    let mut buffer = [0u8; 4096];
    loop {
        match stream.reader().read(&mut buffer) {
            Ok(0) => inbound.ended = true,
            Ok(n) => inbound.bytes.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => inbound.ended = true,
        }
        return;
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.remove_own();
        restore_terminals(Some(self.serial), None);
        if let Some(mut input) = self.input.take()
            && let Ok(mut route) = INPUT.lock()
        {
            route.to = None;
            while let Ok(chunk) = self.inbox.try_recv() {
                if chunk.index == 0 {
                    input.add(&chunk.bytes);
                }
            }
            input.bytes.extend_from_slice(&route.kept);
            route.kept = input.bytes;
            route.ended |= input.ended;
        }
    }
}
