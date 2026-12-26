// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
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
use crate::transport;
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

pub const DEVICE_OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"address", b"ADDRESS", b"Where the device's registers are"),
    OptionDefinition::value(
        b"interrupt",
        b"N",
        b"Its interrupt source [default: by address, from 11]",
    ),
    OptionDefinition::value(b"in", b"TRANSPORT", b"Feed the device from the transport"),
    OptionDefinition::value(b"io", b"TRANSPORT", b"Both ways"),
    OptionDefinition::value(
        b"out",
        b"TRANSPORT",
        b"Send what the device puts out to the transport",
    ),
    OptionDefinition::flag(
        b"copy",
        b"Pass the device's messages on as well as acting on them",
    ),
    OptionDefinition::flag(b"live", b"Mark the transport as moving in real time"),
    transport::OPTION,
];

const WAITING_LIMIT: usize = 1 << 20;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Backend {
    Block,
    Ethernet,
    Gpio,
    I2c,
    SdCard,
    Spi,
    Uart,
    Usb,
}

impl Backend {
    pub fn parse(kind: &[u8]) -> Option<Backend> {
        if kind == b"block" {
            Some(Backend::Block)
        } else if kind == b"ethernet" {
            Some(Backend::Ethernet)
        } else if kind == b"gpio" {
            Some(Backend::Gpio)
        } else if kind == b"i2c" {
            Some(Backend::I2c)
        } else if kind == b"sdcard" {
            Some(Backend::SdCard)
        } else if kind == b"spi" {
            Some(Backend::Spi)
        } else if kind == b"uart" {
            Some(Backend::Uart)
        } else if kind == b"usb" {
            Some(Backend::Usb)
        } else {
            None
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Backend::Block => b"block",
            Backend::Ethernet => b"ethernet",
            Backend::Gpio => b"gpio",
            Backend::I2c => b"i2c",
            Backend::SdCard => b"sdcard",
            Backend::Spi => b"spi",
            Backend::Uart => b"uart",
            Backend::Usb => b"usb",
        }
    }

    pub fn kind(self) -> &'static [u8] {
        match self {
            Backend::SdCard => b"spi",
            other => other.name(),
        }
    }

    pub fn about(self) -> &'static [u8] {
        match self {
            Backend::Block => backends::block::ABOUT,
            Backend::Ethernet => backends::ethernet::ABOUT,
            Backend::Gpio => backends::gpio::ABOUT,
            Backend::I2c => backends::i2c::ABOUT,
            Backend::SdCard => backends::sdcard::ABOUT,
            Backend::Spi => backends::spi::ABOUT,
            Backend::Uart => backends::uart::ABOUT,
            Backend::Usb => backends::usb::ABOUT,
        }
    }

    pub fn options(self) -> &'static [OptionDefinition] {
        match self {
            Backend::Block => backends::block::OPTIONS,
            Backend::Ethernet => backends::ethernet::OPTIONS,
            Backend::Gpio => backends::gpio::OPTIONS,
            Backend::I2c => backends::i2c::OPTIONS,
            Backend::SdCard => backends::sdcard::OPTIONS,
            Backend::Spi => backends::spi::OPTIONS,
            Backend::Uart => backends::uart::OPTIONS,
            Backend::Usb => backends::usb::OPTIONS,
        }
    }

    pub fn raw(self) -> bool {
        self == Backend::Uart || self == Backend::Spi
    }

    fn default_transport_format(self, address: &TransportAddress) -> TransportFormat {
        if self == Backend::Uart && !address.carries_messages() {
            return TransportFormat::Raw;
        }
        TransportFormat::Messages
    }

    fn attachment(
        self,
        system: &mut System,
        command_line: &CommandLine,
    ) -> Result<Option<Attachment>, Error> {
        match self {
            Backend::Block => backends::block::attachment(system, command_line),
            Backend::Ethernet => backends::ethernet::attachment(command_line),
            Backend::Gpio => backends::gpio::attachment(command_line),
            Backend::I2c => backends::i2c::attachment(command_line),
            Backend::SdCard => backends::sdcard::attachment(system, command_line),
            Backend::Spi => backends::spi::attachment(command_line),
            Backend::Uart => backends::uart::attachment(command_line),
            Backend::Usb => backends::usb::attachment(command_line),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Attachment {
    names: [&'static [u8]; 12],
    values: [u64; 12],
    count: usize,
    device: &'static [u8],
    role: Option<&'static [u8]>,
}

impl Attachment {
    pub fn new(device: &'static [u8], at: u64) -> Attachment {
        let mut attachment = Attachment {
            names: [b""; 12],
            values: [0; 12],
            count: 0,
            device,
            role: None,
        };
        attachment.add(b"at", at);
        attachment
    }

    pub fn add(&mut self, name: &'static [u8], value: u64) {
        if self.count < self.names.len() {
            self.names[self.count] = name;
            self.values[self.count] = value;
            self.count += 1;
        }
    }

    pub fn set_role(&mut self, role: &'static [u8]) {
        self.role = Some(role);
    }

    pub fn integer(&self, name: &[u8]) -> Option<u64> {
        let mut index = 0;
        while index < self.count {
            if self.names[index] == name {
                return Some(self.values[index]);
            }
            index += 1;
        }
        None
    }

    fn send(&self, outbox: &mut Outbox) -> u16 {
        let slot = outbox.send(Stamp::Next, b"*", b"attach");
        let mut index = 0;
        while index < self.count {
            outbox.integer(slot, self.names[index], self.values[index]);
            index += 1;
        }
        outbox.text(slot, b"device", self.device);
        if let Some(role) = self.role {
            outbox.text(slot, b"role", role);
        }
        slot
    }
}

pub enum BackendDevice {
    None,
    Block(BlockDevice),
    SdCard(SdCardDevice),
    Usb(UsbDevice),
}

pub struct DeviceStage {
    backend: Backend,
    device: BackendDevice,
    address: Option<u64>,
    attachment: Option<Attachment>,
    channel: Option<Name>,
    clock: u64,
    copy: bool,
    decoder: Option<MessageDecoder>,
    direction: Direction,
    messages: bool,
    selector: Option<(&'static [u8], u64)>,
    transport: Option<Transport>,
    transport_address: Option<TransportAddress>,
    waiting: Option<u32>,
    waiting_length: usize,
    backlog: bool,
    begun: bool,
    whole: Option<File>,
}

impl DeviceStage {
    pub fn describe(backend: Backend) -> StageDescription {
        StageDescription::new(backend.name(), backend.about())
            .with_options(DEVICE_OPTIONS)
            .with_options(backend.options())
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

    pub fn is_live(&self) -> bool {
        match self.attachment {
            Some(attachment) => attachment.integer(b"live") == Some(1),
            None => false,
        }
    }

    fn deliver(&mut self, bytes: &[u8], outbox: &mut Outbox) -> Result<(), Error> {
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

    fn keep_waiting(&mut self, bytes: &[u8]) -> Result<(), Error> {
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

    fn deliver_waiting(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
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

    fn drain(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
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

    fn send_on(slot: u16, channel: &[u8], outbox: &mut Outbox) {
        outbox.messages.set_channel(slot, channel);
        if !outbox.messages.stamp(slot).is_to_center() {
            outbox.messages.set_stamp(slot, Stamp::Next);
        }
        outbox.push(slot);
    }

    fn open_whole(&mut self, io: &mut Io<'_>) -> Result<(), Error> {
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

    fn read_whole(&mut self, outbox: &mut Outbox, io: &mut Io<'_>) -> Result<bool, Error> {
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

    fn flush_transport(&mut self, outbox: &mut Outbox) {
        if let BackendDevice::Usb(device) = &mut self.device
            && let Some(transport) = &self.transport
        {
            device.take_transport(transport, outbox);
        }
    }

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

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        self.transport = None;
        Ok(ExitStatus::Success)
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

    fn receive_message(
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
}

fn starts_with(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && &text[..prefix.len()] == prefix
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum AnswerPurpose {
    AllRegisters,
    Capabilities,
    CapabilityFor(u64, u32),
    CapabilityOne(u32),
    Ignore,
    Memory,
    MemoryFor(u64),
    Okay,
    OneRegister(u64),
    StackFor(u64),
    Stepping,
    Value,
    VariablesFor(u64),
}
