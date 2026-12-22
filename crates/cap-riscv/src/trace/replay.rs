// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::region;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::protocol::message::InputItem;
use crate::protocol::message::Messages;
use crate::protocol::message::NAME_LIMIT;
use crate::protocol::message::SLOTS;
use crate::protocol::message::Stamp;
use crate::protocol::pipeline;
use crate::protocol::stream::MessageDecoder;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::trace::Path;
use crate::transport::Io;
use crate::transport::Outbox;

pub struct ReplayStage {
    path: Path,
    region: Option<u32>,
    decoder: MessageDecoder,
    pending: Option<u16>,
    horizon: u64,
    done: bool,
}

fn refused(path: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::Refused,
        &[
            b"`",
            path,
            b"` could not be read (error ",
            number.bytes(),
            b")",
        ],
    )
    .with_code(codes::FILE)
}

impl ReplayStage {
    pub fn build(path: &[u8]) -> Result<ReplayStage, Error> {
        let path = match Path::new(path) {
            Ok(path) => path,
            Err(_) => {
                return Err(Error::refused(b"name one logged run to replay")
                    .with_help(b"record a run with `--record FILE`, then give its file"));
            }
        };
        Ok(ReplayStage {
            path,
            region: None,
            decoder: MessageDecoder::over(0, 0),
            pending: None,
            horizon: 0,
            done: false,
        })
    }

    pub fn release(&mut self) {
        if let Some(region) = self.region {
            region::free(region);
        }
        self.region = None;
    }

    fn read(&mut self, io: &mut Io<'_>) -> Result<usize, Error> {
        let path = self.path.bytes();
        let size = match io.system.size(path) {
            Ok(size) => size as usize,
            Err(code) => return Err(refused(path, code)),
        };
        let region = match region::create(size) {
            Some(region) => region,
            None => return Err(Error::internal(b"the recording does not fit in memory")),
        };
        self.region = Some(region);
        let file = match io.system.open(path, Access::Read) {
            Ok(file) => file,
            Err(code) => return Err(refused(path, code)),
        };
        let mut buffer = [0u8; 4096];
        let mut done = 0;
        while done < size {
            let count = match io.system.read(file, &mut buffer) {
                Ok(count) => count,
                Err(code) => {
                    io.system.close(file);
                    return Err(refused(path, code));
                }
            };
            if count == 0 {
                break;
            }
            region::write(region, done, &buffer[..count]);
            done += count;
        }
        io.system.close(file);
        Ok(done)
    }

    fn prefixed(&self, error: Error) -> Error {
        error.prefixed(Phrase::of(&[b"`", self.path.bytes(), b"`: "]).bytes())
    }

    fn next_input(&mut self, messages: &mut Messages) -> Result<Option<u16>, Error> {
        loop {
            let found = match self.decoder.next(messages) {
                Ok(Some(slot)) => Some(slot),
                Ok(None) => match self.decoder.finish(messages) {
                    Ok(found) => found,
                    Err(error) => return Err(self.prefixed(error)),
                },
                Err(error) => return Err(self.prefixed(error)),
            };
            let record = match found {
                Some(record) => record,
                None => return Ok(None),
            };
            if !messages.is(record, b"trace", b"input") {
                messages.free(record);
                continue;
            }
            let converted = ReplayStage::input(messages, record);
            messages.free(record);
            return match converted {
                Ok(slot) => Ok(Some(slot)),
                Err(error) => Err(error),
            };
        }
    }

    fn input(messages: &mut Messages, record: u16) -> Result<u16, Error> {
        let cycle = match messages.stamp(record).count() {
            Some(cycle) => cycle,
            None => return Err(Error::input(b"a `trace input` message has no cycle")),
        };
        let mut channel = [0u8; NAME_LIMIT];
        let channel_length = messages.required_text(record, b"input-channel", &mut channel)?;
        let mut kind = [0u8; NAME_LIMIT];
        let kind_length = messages.required_text(record, b"input-kind", &mut kind)?;
        let slot = messages.allocate();
        messages.begin(
            slot,
            Stamp::At(cycle),
            &channel[..channel_length],
            &kind[..kind_length],
        );
        let count = messages.count(record);
        let mut index = 0;
        while index < count {
            let name = messages.field(record, index).name;
            if !name.is(b"input-channel") && !name.is(b"input-kind") {
                messages.copy_field(record, index, slot);
            }
            index += 1;
        }
        Ok(slot)
    }

    fn count_inputs(&self, messages: &mut Messages, length: usize) -> Result<u64, Error> {
        let region = match self.region {
            Some(region) => region,
            None => return Ok(0),
        };
        let mut decoder = MessageDecoder::over(region, length);
        let mut count = 0;
        loop {
            let found = match decoder.next(messages) {
                Ok(Some(slot)) => Some(slot),
                Ok(None) => match decoder.finish(messages) {
                    Ok(found) => found,
                    Err(error) => return Err(self.prefixed(error)),
                },
                Err(error) => return Err(self.prefixed(error)),
            };
            let slot = match found {
                Some(slot) => slot,
                None => return Ok(count),
            };
            if messages.is(slot, b"trace", b"input") {
                count += 1;
            }
            messages.free(slot);
        }
    }

    fn send_horizon(&mut self, outbox: &mut Outbox) {
        let horizon = match self.pending {
            Some(slot) => match outbox.messages.stamp(slot).count() {
                Some(cycle) => cycle,
                None => u64::MAX,
            },
            None => u64::MAX,
        };
        if horizon == self.horizon {
            return;
        }
        self.horizon = horizon;
        let slot = outbox.send(Stamp::Next, b"*", b"replay-horizon");
        outbox.integer(slot, b"cycle", horizon);
    }

    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        if self.done {
            return Ok(Progress::Waiting);
        }
        let mut fed = false;
        while outbox.messages.free_count() > SLOTS / 2 + 1 {
            let slot = match self.pending {
                Some(slot) => slot,
                None => break,
            };
            outbox.push(slot);
            fed = true;
            self.pending = self.next_input(&mut outbox.messages)?;
        }
        self.send_horizon(outbox);
        if self.pending.is_none() {
            self.done = true;
            return Ok(Progress::Running);
        }
        if fed {
            Ok(Progress::Running)
        } else {
            Ok(Progress::Blocked)
        }
    }

    pub fn finish(&mut self, outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        if let Some(slot) = self.pending {
            outbox.messages.free(slot);
            self.pending = None;
        }
        Ok(ExitStatus::Success)
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        if let InputItem::Message(slot) = item {
            let messages = &outbox.messages;
            if messages.is(slot, b"*", b"begin") && !messages.stamp(slot).is_to_center() {
                pipeline::stage(outbox, b"*", b"replay");
            }
        }
        Ok(Disposition::Pass)
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        let length = self.read(io)?;
        let inputs = self.count_inputs(&mut outbox.messages, length)?;
        let mut summary = Phrase::of(&[self.path.bytes(), b" ("]);
        summary.decimal(inputs);
        summary.add(if inputs == 1 { b" input)" } else { b" inputs)" });
        printer.status(io.system, b"Reading", summary.bytes());
        if let Some(region) = self.region {
            self.decoder = MessageDecoder::over(region, length);
        }
        self.pending = self.next_input(&mut outbox.messages)?;
        let first = match self.pending {
            Some(slot) => match outbox.messages.stamp(slot).count() {
                Some(cycle) => cycle,
                None => u64::MAX,
            },
            None => u64::MAX,
        };
        let slot = outbox.send(Stamp::Next, b"*", b"replay-horizon");
        outbox.integer(slot, b"cycle", first);
        self.horizon = first;
        Ok(())
    }
}
