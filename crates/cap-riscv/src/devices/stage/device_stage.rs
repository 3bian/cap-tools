// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::devices::backends;
use crate::devices::backends::block::BlockDevice;
use crate::devices::backends::sdcard::SdCardDevice;
use crate::devices::backends::usb::UsbDevice;
use crate::error::Error;
use crate::error::Phrase;
use crate::protocol::message::InputItem;
use crate::protocol::message::Name;
use crate::protocol::message::Stamp;
use crate::protocol::pipeline;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::protocol::stream::MessageDecoder;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::runtime::StageDescription;
use crate::transport::CHUNK_BYTES;
use crate::transport::Direction;
use crate::transport::Io;
use crate::transport::Outbox;
use crate::transport::READ_CHUNK;
use crate::transport::Transport;
use crate::transport::TransportFormat;
use crate::transport::address::AddressKind;
use crate::transport::address::TransportAddress;
use crate::transport::pcap;

use super::Attachment;
use super::Backend;
use super::BackendDevice;
use super::DEVICE_OPTIONS;
use super::WAITING_LIMIT;
use super::starts_with;

pub struct DeviceStage {
    pub(super) backend: Backend,
    pub(super) device: BackendDevice,
    pub(super) address: Option<u64>,
    pub(super) attachment: Option<Attachment>,
    pub(super) channel: Option<Name>,
    pub(super) clock: u64,
    pub(super) copy: bool,
    pub(super) decoder: Option<MessageDecoder>,
    pub(super) direction: Direction,
    pub(super) messages: bool,
    pub(super) selector: Option<(&'static [u8], u64)>,
    pub(super) transport: Option<Transport>,
    pub(super) transport_address: Option<TransportAddress>,
    pub(super) waiting: Option<u32>,
    pub(super) waiting_length: usize,
    pub(super) backlog: bool,
    pub(super) begun: bool,
    pub(super) whole: Option<File>,
}

impl DeviceStage {
    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        if self.channel.is_some() && self.waiting_length > 0 && !self.backlog {
            self.deliver_waiting(outbox)?;
            if self.waiting_length > 0 {
                return Ok(Progress::Blocked);
            }
        }
        if self.backlog {
            self.drain(outbox)?;
            if self.backlog {
                return Ok(Progress::Blocked);
            }
            return Ok(Progress::Running);
        }
        Ok(Progress::Waiting)
    }

    pub fn build(
        system: &mut System,
        backend: Backend,
        command_line: &CommandLine,
    ) -> Result<DeviceStage, Error> {
        let mut direction = Direction::None;
        let mut given: Option<&[u8]> = None;
        let mut count = 0;
        if let Some(value) = command_line.value(b"in") {
            direction = Direction::In;
            given = Some(value);
            count += 1;
        }
        if let Some(value) = command_line.value(b"io") {
            direction = Direction::InOut;
            given = Some(value);
            count += 1;
        }
        if let Some(value) = command_line.value(b"out") {
            direction = Direction::Out;
            given = Some(value);
            count += 1;
        }
        if count > 1 {
            return Err(Error::refused(
                b"give at most one of `--in`, `--out` and `--io`",
            ));
        }
        let transport_address = match given {
            Some(text) => Some(TransportAddress::parse(text)?),
            None => None,
        };
        if let Some(address) = transport_address
            && address.kind == AddressKind::Capture
        {
            if backend != Backend::Ethernet {
                return Err(Error::of(
                    ExitStatus::Refused,
                    &[
                        b"`capture:` keeps ethernet frames, and a ",
                        backend.name(),
                        b" device has none",
                    ],
                ));
            }
            if direction != Direction::Out {
                return Err(Error::refused(
                    b"`capture:` is written, never read: give it to `--out`",
                ));
            }
        }
        let address = command_line.integer(b"address")?;
        let mut live = command_line.flag(b"live");
        if let Some(address) = transport_address
            && address.is_live()
        {
            live = true;
        }
        let mut attachment = backend.attachment(system, command_line)?;
        let mut selector = None;
        if let Some(found) = &mut attachment {
            if live {
                found.add(b"live", 1);
            }
            if let Some(value) = found.integer(b"chip-select") {
                selector = Some((b"chip-select" as &'static [u8], value));
            } else if let Some(value) = found.integer(b"target") {
                selector = Some((b"target" as &'static [u8], value));
            }
        }
        let given_format = command_line.value(b"transport-format");
        let transport_format = match transport_address {
            Some(address) => {
                TransportFormat::choose(given_format, backend.default_transport_format(&address))?
            }
            None => TransportFormat::choose(given_format, TransportFormat::Raw)?,
        };
        if !backend.raw() && given_format.is_some() {
            transport_format
                .refuse_raw(Phrase::of(&[b"a ", backend.name(), b" device"]).bytes())?;
        }
        let messages = match transport_address {
            Some(address) => transport_format.is_messages() && !address.is_host_device(),
            None => false,
        };
        let channel = if address.is_none() {
            Some(Name::new(Phrase::of(&[backend.kind(), b"0"]).bytes()))
        } else {
            None
        };
        let device = match backend {
            Backend::Block => BackendDevice::Block(BlockDevice::build(system, command_line)?),
            Backend::SdCard => BackendDevice::SdCard(SdCardDevice::build(system, command_line)?),
            Backend::Usb => BackendDevice::Usb(UsbDevice::build(command_line)?),
            _ => BackendDevice::None,
        };
        let decoder = if messages {
            Some(MessageDecoder::create()?)
        } else {
            None
        };
        Ok(DeviceStage {
            backend,
            device,
            address,
            attachment,
            channel,
            clock: 1,
            copy: command_line.flag(b"copy"),
            decoder,
            direction,
            messages,
            selector,
            transport: None,
            transport_address,
            waiting: None,
            waiting_length: 0,
            backlog: false,
            begun: false,
            whole: None,
        })
    }

    pub fn describe(backend: Backend) -> StageDescription {
        StageDescription::new(backend.name(), backend.about())
            .with_options(DEVICE_OPTIONS)
            .with_options(backend.options())
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        self.transport = None;
        Ok(ExitStatus::Success)
    }

    pub fn is_live(&self) -> bool {
        match self.attachment {
            Some(attachment) => attachment.integer(b"live") == Some(1),
            None => false,
        }
    }

    pub fn receive(
        &mut self,
        item: InputItem,
        outbox: &mut Outbox,
        io: &mut Io<'_>,
    ) -> Result<Disposition, Error> {
        match item {
            InputItem::Ended => Ok(Disposition::Pass),
            InputItem::Mark => {
                if let BackendDevice::Usb(device) = &mut self.device {
                    device.connection();
                }
                if self.messages && self.channel.is_some() {
                    if self.backlog {
                        return Ok(Disposition::Keep);
                    }
                    let found = match &mut self.decoder {
                        Some(decoder) => decoder.finish(&mut outbox.messages)?,
                        None => None,
                    };
                    if let (Some(slot), Some(channel)) = (found, self.channel) {
                        DeviceStage::send_on(slot, channel.as_bytes(), outbox);
                    }
                }
                Ok(Disposition::Take)
            }
            InputItem::Transport { chunk, length } => {
                if self.backlog {
                    return Ok(Disposition::Keep);
                }
                let mut buffer = [0u8; CHUNK_BYTES];
                let count = outbox.chunk(chunk, length, &mut buffer);
                self.deliver(&buffer[..count], outbox)?;
                self.flush_transport(outbox);
                Ok(Disposition::Take)
            }
            InputItem::Message(slot) => self.receive_message(slot, outbox, io),
        }
    }

    pub fn release(&mut self) {
        if let Some(decoder) = &mut self.decoder {
            decoder.release();
        }
        if let Some(region) = self.waiting {
            region::free(region);
        }
        self.waiting = None;
        if let BackendDevice::Usb(device) = &mut self.device {
            device.release();
        }
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        match &mut self.device {
            BackendDevice::Block(device) => device.start(io)?,
            BackendDevice::SdCard(device) => device.start(io)?,
            _ => {}
        }
        if let Some(address) = self.transport_address {
            let name = match self.channel {
                Some(name) => name,
                None => Name::new(self.backend.kind()),
            };
            self.transport = Some(Transport::open(
                address,
                self.direction,
                name.as_bytes(),
                io,
                printer,
            )?);
        }
        Ok(())
    }

    pub(super) fn deliver(&mut self, bytes: &[u8], outbox: &mut Outbox) -> Result<(), Error> {
        let channel = match self.channel {
            Some(channel) => channel,
            None => return self.keep_waiting(bytes),
        };
        if self.messages {
            if let Some(decoder) = &mut self.decoder {
                decoder.push(bytes)?;
            }
            return self.drain(outbox);
        }
        match &mut self.device {
            BackendDevice::Usb(device) => device.from_transport(bytes, channel.as_bytes(), outbox),
            _ => {
                if self.backend.raw() {
                    let slot = outbox.send(Stamp::Next, channel.as_bytes(), b"data");
                    outbox.bytes(slot, b"bytes", bytes);
                }
            }
        }
        Ok(())
    }

    pub(super) fn deliver_waiting(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        let region_handle = match self.waiting {
            Some(region_handle) => region_handle,
            None => return Ok(()),
        };
        let length = self.waiting_length;
        let mut buffer = [0u8; CHUNK_BYTES];
        let mut done = 0;
        while done < length && outbox.room() > 0 && !self.backlog {
            let mut count = length - done;
            if count > buffer.len() {
                count = buffer.len();
            }
            region::read(region_handle, done, &mut buffer[..count]);
            self.waiting_length = 0;
            self.deliver(&buffer[..count], outbox)?;
            done += count;
        }
        let left = length - done;
        if left > 0 {
            region::copy_within(region_handle, done, 0, left);
        }
        self.waiting_length = left;
        Ok(())
    }

    pub(super) fn drain(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        self.backlog = false;
        let channel = match self.channel {
            Some(channel) => channel,
            None => return Ok(()),
        };
        let decoder = match &mut self.decoder {
            Some(decoder) => decoder,
            None => return Ok(()),
        };
        loop {
            if outbox.room() == 0 {
                self.backlog = true;
                return Ok(());
            }
            let slot = match decoder.next(&mut outbox.messages)? {
                Some(slot) => slot,
                None => return Ok(()),
            };
            DeviceStage::send_on(slot, channel.as_bytes(), outbox);
        }
    }

    pub(super) fn flush_transport(&mut self, outbox: &mut Outbox) {
        if let BackendDevice::Usb(device) = &mut self.device
            && let Some(transport) = &self.transport
        {
            device.take_transport(transport, outbox);
        }
    }

    pub(super) fn keep_waiting(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let region_handle = match self.waiting {
            Some(region_handle) => region_handle,
            None => match region::create(WAITING_LIMIT) {
                Some(region_handle) => {
                    self.waiting = Some(region_handle);
                    region_handle
                }
                None => return Err(Error::internal(b"no memory for a device's waiting bytes")),
            },
        };
        if self.waiting_length + bytes.len() > WAITING_LIMIT {
            return Err(Error::input(
                b"more than 1 MiB came from a device's transport before the machine named its channel",
            ));
        }
        region::write(region_handle, self.waiting_length, bytes);
        self.waiting_length += bytes.len();
        Ok(())
    }

    pub(super) fn open_whole(&mut self, io: &mut Io<'_>) -> Result<(), Error> {
        let address = match self.transport_address {
            Some(address) => address,
            None => return Ok(()),
        };
        if address.kind != AddressKind::File || !self.direction.reads() {
            return Ok(());
        }
        let size = match io.system.size(address.text()) {
            Ok(size) => size,
            Err(_) => 0,
        };
        if size == 0 {
            return Ok(());
        }
        match io.system.open(address.text(), Access::Read) {
            Ok(file) => {
                io.opened(file);
                self.whole = Some(file);
                Ok(())
            }
            Err(code) => Err(backends::block::refused(address.text(), code)),
        }
    }

    pub(super) fn read_whole(&mut self, outbox: &mut Outbox, io: &mut Io<'_>) -> Result<bool, Error> {
        let file = match self.whole {
            Some(file) => file,
            None => return Ok(true),
        };
        let mut piece = [0u8; READ_CHUNK];
        loop {
            if self.backlog {
                self.drain(outbox)?;
                if self.backlog {
                    return Ok(false);
                }
            }
            if self.channel.is_some() && outbox.room() == 0 {
                return Ok(false);
            }
            let count = match io.system.read(file, &mut piece) {
                Ok(count) => count,
                Err(code) => return Err(Error::from_input(code)),
            };
            if count == 0 {
                self.whole = None;
                if self.messages && self.channel.is_some() {
                    let found = match &mut self.decoder {
                        Some(decoder) => decoder.finish(&mut outbox.messages)?,
                        None => None,
                    };
                    if let (Some(slot), Some(channel)) = (found, self.channel) {
                        DeviceStage::send_on(slot, channel.as_bytes(), outbox);
                    }
                }
                return Ok(true);
            }
            let channel = match self.channel {
                Some(channel) => channel,
                None => {
                    self.keep_waiting(&piece[..count])?;
                    continue;
                }
            };
            if self.messages {
                if let Some(decoder) = &mut self.decoder {
                    decoder.push(&piece[..count])?;
                }
                self.drain(outbox)?;
                continue;
            }
            if !self.backend.raw() {
                continue;
            }
            let slot = outbox.send(Stamp::Next, channel.as_bytes(), b"data");
            let start = outbox.messages.payload_used(slot);
            outbox.messages.push_payload(slot, &piece[..count]);
            let mut total = count;
            while total < MESSAGE_LIMIT {
                let mut wanted = MESSAGE_LIMIT - total;
                if wanted > READ_CHUNK {
                    wanted = READ_CHUNK;
                }
                let more = match io.system.read(file, &mut piece[..wanted]) {
                    Ok(more) => more,
                    Err(code) => return Err(Error::from_input(code)),
                };
                if more == 0 {
                    break;
                }
                outbox.messages.push_payload(slot, &piece[..more]);
                total += more;
            }
            outbox.messages.close_bytes(slot, b"bytes", start);
        }
    }

    pub(super) fn receive_message(
        &mut self,
        slot: u16,
        outbox: &mut Outbox,
        io: &mut Io<'_>,
    ) -> Result<Disposition, Error> {
        let stamp = outbox.messages.stamp(slot);
        let message_channel = outbox.messages.channel(slot);
        let kind = outbox.messages.kind(slot);
        let pipeline_channel: &[u8] = b"*";
        if message_channel.is(pipeline_channel) && kind.is(b"begin") && !stamp.is_to_center() {
            if !self.begun {
                self.begun = true;
                pipeline::stage(outbox, pipeline_channel, self.backend.name());
                if let Some(attachment) = self.attachment {
                    attachment.send(outbox);
                }
                self.open_whole(io)?;
            }
            if self.whole.is_some() && !self.read_whole(outbox, io)? {
                return Ok(Disposition::Keep);
            }
            return Ok(Disposition::Pass);
        }
        if message_channel.is(pipeline_channel)
            && kind.is(b"hello")
            && let Some(clock) = outbox.messages.integer_of(slot, b"clock")
        {
            self.clock = clock;
        }
        if kind.is(b"hello")
            && self.channel.is_none()
            && starts_with(message_channel.as_bytes(), self.backend.kind())
        {
            let at_matches = outbox.messages.integer_of(slot, b"at") == self.address;
            let selected = match self.selector {
                Some((name, value)) => outbox.messages.integer_of(slot, name) == Some(value),
                None => true,
            };
            if at_matches && selected {
                self.channel = Some(message_channel);
                if self.waiting_length > 0 {
                    let copy = outbox.messages.allocate();
                    outbox.messages.copy(slot, copy);
                    outbox.push(copy);
                    self.deliver_waiting(outbox)?;
                    return Ok(Disposition::Take);
                }
            }
        }
        let ours = match self.channel {
            Some(channel) => channel == message_channel && !stamp.is_to_center(),
            None => false,
        };
        if ours && !kind.is(b"hello") {
            let answered = match &mut self.device {
                BackendDevice::Block(device) => {
                    device.answer(io.system, outbox, slot, message_channel.as_bytes())?
                }
                BackendDevice::SdCard(device) => {
                    device.answer(io.system, outbox, slot, message_channel.as_bytes())?
                }
                BackendDevice::Usb(device) => {
                    device.answer(outbox, slot, message_channel.as_bytes())?
                }
                BackendDevice::None => false,
            };
            self.flush_transport(outbox);
            if answered {
                return Ok(if self.copy {
                    Disposition::Pass
                } else {
                    Disposition::Take
                });
            }
        }
        if !ours || !self.direction.writes() || kind.is(b"hello") {
            return Ok(Disposition::Pass);
        }
        if let Some(transport) = &self.transport {
            let capturing = match self.transport_address {
                Some(address) => address.kind == AddressKind::Capture,
                None => false,
            };
            if capturing {
                if let Stamp::Count(cycle) = stamp
                    && kind.is(b"frame")
                {
                    pcap::record(cycle, self.clock, slot, b"bytes", transport, outbox);
                }
            } else if self.messages {
                transport.write_message(outbox, slot);
            } else if self.backend.raw() && kind.is(b"data") {
                transport.write_field(outbox, slot, b"bytes");
            }
        }
        Ok(if self.copy {
            Disposition::Pass
        } else {
            Disposition::Take
        })
    }

    pub(super) fn send_on(slot: u16, channel: &[u8], outbox: &mut Outbox) {
        outbox.messages.set_channel(slot, channel);
        if !outbox.messages.stamp(slot).is_to_center() {
            outbox.messages.set_stamp(slot, Stamp::Next);
        }
        outbox.push(slot);
    }
}
