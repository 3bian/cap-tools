// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::debug::dap::DapStage;
use crate::debug::gdb::GdbStage;
use crate::devices::stage::DeviceStage;
use crate::trace::Recorder;
use crate::trace::Tracer;
use crate::trace::replay::ReplayStage;

use super::CONTROL_MAXIMUM;
use super::ControlLink;
use super::DAP_MAXIMUM;
use super::DEVICE_MAXIMUM;
use super::GDB_MAXIMUM;
use super::MACHINE_MAXIMUM;
use super::RECORDER_MAXIMUM;
use super::REPLAY_MAXIMUM;
use super::TRACER_MAXIMUM;

pub enum Stage {
    Empty,
    Machine,
    Control(ControlLink),
    Dap(DapStage),
    Device(DeviceStage),
    Gdb(GdbStage),
    Recorder(Recorder),
    Replay(ReplayStage),
    Tracer(Tracer),
}

impl Stage {
    pub fn is_live(&self) -> bool {
        match self {
            Stage::Device(stage) => stage.is_live(),
            Stage::Gdb(stage) => stage.is_live(),
            Stage::Dap(stage) => stage.is_live(),
            _ => false,
        }
    }

    pub fn maximum(&self) -> usize {
        match self {
            Stage::Empty => 0,
            Stage::Machine => MACHINE_MAXIMUM,
            Stage::Control(_) => CONTROL_MAXIMUM,
            Stage::Dap(_) => DAP_MAXIMUM,
            Stage::Device(_) => DEVICE_MAXIMUM,
            Stage::Gdb(_) => GDB_MAXIMUM,
            Stage::Recorder(_) => RECORDER_MAXIMUM,
            Stage::Replay(_) => REPLAY_MAXIMUM,
            Stage::Tracer(_) => TRACER_MAXIMUM,
        }
    }
}
