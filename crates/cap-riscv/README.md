<!-- Copyright 3bian Limited and Contributors -->
<!-- SPDX-License-Identifier: MIT -->

# cap-riscv

cap-riscv is a RISC-V simulator. It runs firmware, an ELF file built for a RISC-V processor, on a machine that exists only in software. A normal run prints nothing but what the firmware itself prints.

It can be four machines:

- **CHERIoT**: the CHERIoT capability architecture, on a 32-bit RV32E processor.
- **RV32**: a 32-bit RISC-V processor. This is the default.
- **RV64**: a 64-bit RISC-V processor.
- **RV64Y**: RV64 with CHERI's Y extension, which adds 128-bit capabilities.

Everything runs inside the one program: devices, debuggers, tracing and recording. cap-riscv is written in Rust and needs nothing outside this repository. It is part of Compilation Analysis and Proof (CAP), where CAP builds firmware and cap-riscv runs it.

## Quick Start

Build cap-riscv and put it on your `PATH`:

```sh
cargo build --release --manifest-path crates/cap-riscv/Cargo.toml
export PATH="$PWD/crates/cap-riscv/target/release:$PATH"
```

Run the terminal example. Its firmware is already built, so you need no RISC-V tools:

```sh
cap-riscv --device uart,io=stdio examples/cap-riscv/asm/terminal/main.elf
```

Type a line and press Return: the firmware echoes it back. Press Ctrl-D to end the run.

To run the tests:

```sh
cargo test --manifest-path crates/cap-riscv/Cargo.toml
```

## Choosing a Machine

`--target` chooses the machine. Without it, cap-riscv runs RV32.

| Machine | Example target |
| --- | --- |
| CHERIoT | `rv32emc_zicsr_xcheriot` |
| RV32 | `rv32imc_zicsr_zifencei`, the default |
| RV64 | `rv64imafdc_zicsr_zifencei` |
| RV64Y, hybrid | `rv64imafdcy_zicsr_zifencei-hybrid` |
| RV64Y, purecap | `rv64imafdcy_zicsr_zifencei` |

A target is an ISA string, which lists the processor's extensions:

- It starts with `rv32` or `rv64`, the width.
- Single-letter extensions follow, such as `i`, `m`, `a`, `c` and `y`. They may be joined or separated by `_`.
- Longer extensions follow, each after a `_`, such as `_zicsr`.
- The extensions may come in any order.

`xcheriot` chooses CHERIoT, and `y` chooses RV64Y. A hybrid RV64Y hart can switch between capabilities and plain integer pointers. A purecap one always uses capabilities. Add `-hybrid` to the end of a target, or the extension `_zyhybrid`, to get a hybrid hart.

cap-riscv refuses a target it cannot run, and says why. These are the extensions it has:

| Group | Extensions |
| --- | --- |
| Base | I, or E with 16 registers |
| Bit manipulation | Zba, Zbb, Zbc, Zbs |
| Capabilities | Xcheriot, Y, Zyhybrid |
| Common | M, A, C, F, D |
| Compressed | Zcb |
| Control registers and fences | Zicsr, Zifencei |
| Debugging | Sdtrig, Sdext |
| Floating point | Zfh, Zfhmin, Zfa |
| Floating point in integer registers | Zfinx, Zdinx, Zhinx |
| Integer conditions | Zicond |
| Privileges and memory protection | S with Sv32 or Sv39 page tables, PMP |

## Options

`cap-riscv --help` lists every option. The main ones, in alphabetical order:

| Option | What it does |
| --- | --- |
| `--clock HZ` | The machine's clock rate, 100 MHz unless given |
| `--control TRANSPORT` | Lets another program stop and inspect the machine |
| `--core plain\|ibex\|cva6` | Times instructions as that processor does |
| `--cycles N` | Stops the run after N cycles |
| `--dap-stdio` | Debugs through an editor's debug adapter |
| `--device KIND,KEY=VALUE...` | Attaches a device; see [Devices](#devices) |
| `--dry-run` | Checks the options and prints the plan, without running |
| `--gdb-listen PORT` | Waits for GDB on that port; `HOST:PORT` also works |
| `--harts N` | Runs N processor cores, from 1 to 4095 |
| `--memory SIZE` | The size of RAM, 128 MiB unless given |
| `--privileges m\|mu\|msu` | `m` is machine mode alone, the default; `mu` adds user mode; `msu` adds user and supervisor mode |
| `--record FILE` | Records the run's inputs |
| `--replay FILE` | Runs again with recorded inputs |
| `--steps N` | Stops the run after N instructions |
| `--target TARGET` | Chooses the machine |
| `--timebase HZ` | How fast the timer counts, 10 MHz unless given |
| `--timeout DURATION` | Stops the run after that much real time |
| `--timing exact\|live\|auto` | See [Time](#time) |
| `--trace FILE` | Writes a line for each instruction, trap and input |

`-h` prints help, `-V` the version, `-v` what cap-riscv is doing, and `-q` nothing but errors.

A size takes a binary unit: `B`, `KiB`, `MiB`, `GiB` or `TiB`. `K`, `M`, `G` and `T` mean the same. `KB`, `MB`, `GB` and `TB` are refused, as they are ambiguous. A duration takes `ms`, `s`, `m` or `h`, and a number alone is seconds.

## Examples

Each group shows one task.

### Debugging

```sh
# Debug through an editor's debug adapter
cap-riscv --dap-stdio hello.elf

# Wait for GDB, then run: gdb -ex 'target remote :3333' hello.elf
cap-riscv --gdb-listen 3333 hello.elf
```

### Devices

```sh
# A virtio disk that cannot be written
cap-riscv --device block,at=0x10014000,image=disk.img,read-only os.elf

# A sensor on I2C, played by a browser page
cap-riscv --device i2c,at=0x10011000,target=0x48,io=websocket-listen:9102 sensor.elf

# An SD card whose writes are kept in memory, not in the image
cap-riscv --device sdcard,at=0x10012000,chip-select=0,image=card.img,snapshot os.elf

# Check an SPI setup without running it
cap-riscv --dry-run --device spi,at=0x10012000,chip-select=1 display.elf

# Read the keyboard as well as printing
cap-riscv --device uart,io=stdio echo.elf
```

### Machines

```sh
# CHERIoT, stopping after a million instructions
cap-riscv --target rv32emc_zicsr_xcheriot --steps 1000000 firmware.elf

# RV32, the default; the UART prints to standard output
cap-riscv hello.elf

# RV64 with supervisor and user mode, and four cores
cap-riscv --target rv64imafdc_zicsr_zifencei --privileges msu --harts 4 kernel.elf

# RV64Y, hybrid
cap-riscv --target rv64imafdcy_zicsr_zifencei-hybrid --privileges msu kernel.elf
```

### Recording and Replay

```sh
# Record what is typed
cap-riscv --device uart,io=stdio --record run.lisp echo.elf

# Run again with the same input at the same cycles
cap-riscv --replay run.lisp echo.elf
```

### Tracing

```sh
# Write a line for each instruction, trap and input
cap-riscv --trace trace.lisp hello.elf
```

`examples/cap-riscv/` holds four more, which work with a page in a browser.

## Browser Examples

`examples/cap-riscv/` holds four pairs, each of some firmware and a browser page. The firmware runs on cap-riscv's RV32 machine. The page plays the device the firmware drives, and talks to cap-riscv over a WebSocket.

To try one:

1. Run its `cap-riscv` command, given in its section below.
2. Open its page in a browser, straight from disk.

The page and the machine find each other, in either order.

| Pair | Firmware | Page | Port |
| --- | --- | --- | --- |
| [Display over SPI](#display-over-spi) | `examples/cap-riscv/asm/display-spi` | `examples/cap-riscv/browser/display.html` | 9103 |
| [Memory Map](#memory-map) | `examples/cap-riscv/asm/memory-map` | `examples/cap-riscv/browser/memory-map.html` | 9104 |
| [Sensor over I2C](#sensor-over-i2c) | `examples/cap-riscv/asm/sensor-i2c` | `examples/cap-riscv/browser/sensor.html` | 9102 |
| [Terminal](#terminal) | `examples/cap-riscv/asm/terminal` | `examples/cap-riscv/browser/terminal.html` | 9101 |

### The Firmware

Four 32-bit RISC-V programs, one folder each, each with its own `main.S` and `linker.ld` and nothing shared. They run on the RV32 machine's built-in platform: RAM at `0x80000000`, uart0 at `0x10000000`, the CLINT at `0x02000000` and the PLIC at `0x0c000000`. Each ends a run by writing `(code << 1) | 1` to its `tohost` symbol; 1 is a pass.

| Folder | Device it drives | Ends |
| --- | --- | --- |
| `display-spi/` | SPI chip select 1 at `0x10012000` | on Ctrl-D on uart0, passing |
| `memory-map/` | uart1 at `0x10001000`, in user mode under PMP | never; stop it |
| `sensor-i2c/` | I2C target 0x48 at `0x10011000` | on Ctrl-D on uart0, passing |
| `terminal/` | uart0 | on Ctrl-D, passing |

Each folder's built `main.elf` and `main.bin` are committed beside its source, so the examples run without a RISC-V toolchain. `main.bin` is the flat image to load at `0x80000000`, without the zeroed `.bss`, heap and stacks. cap-riscv itself loads the ELF.

While they wait, the programs sleep in `wfi` and touch no device until `mip` shows an interrupt pending: the timer through `mtimecmp`, or uart0's receive interrupt through the PLIC. Only `mie` is set, never `mstatus.MIE`, so nothing traps; `wfi` just wakes. `wfi` here is a short nap, so the loop around it is needed. Times assume the default `--timebase` of 10 MHz.

### Assembling

Rebuild and commit `main.elf` and `main.bin` whenever a `main.S` or `linker.ld` changes. You need clang, `ld.lld` and `llvm-objcopy`. Clang must be new enough to accept `zicsr` in `-march`: clang 14 is too old, and clang 20 works.

Run this from the repository root:

```sh
for example in display-spi memory-map sensor-i2c terminal; do
  folder=examples/cap-riscv/asm/$example
  clang --target=riscv32 -march=rv32imc_zicsr -mabi=ilp32 -mno-relax \
    -nostdlib -static -fuse-ld=lld \
    -T $folder/linker.ld $folder/main.S -o $folder/main.elf
  llvm-objcopy -O binary $folder/main.elf $folder/main.bin
done
```

### The Pages

The pages are plain HTML with no dependencies, sharing `examples/cap-riscv/browser/common.js`. Open one straight from disk, or serve `examples/cap-riscv/browser`, and only that folder, with any static server:

```sh
cd examples/cap-riscv/browser
python3 -m http.server 8000
# then http://127.0.0.1:8000/terminal.html
```

A page connects to the port in the table above. To use another port, add `?port=9201` to the page's address; the host is the page's own, or 127.0.0.1 when the page is opened from disk. To give a whole address, add `?url=ws://192.168.1.20:9201/`. The page shows whether it is waiting, connected or closed. While no machine is listening, it tries again every second, so it can be left open across runs.

A `websocket-listen` transport waits for its page before the run begins, and takes one connection for the run. A device on a WebSocket makes the run live: with the default `--timing auto`, the machine keeps to the wall clock, at `--clock` cycles a second. When the host cannot keep up, the machine runs slower than the wall clock, and so do the firmware's timed loops.

`common.js` reads and writes cap-riscv's [Messages](#messages): one LISP form per line, in either direction. The machine stamps what it sends with its cycle; the pages stamp what they send "next" (`nil`). The machine sends its lines in binary WebSocket frames, and the pages send theirs as text frames; cap-riscv takes both.

The same file works in a page, where it sets `CapSim` on `globalThis`, and in Node, through `require("./common.js")`:

```js
const link = CapSim.connect({ port: 9101, onMessage(message) { console.log(CapSim.format(message)); } });
link.send({ channel: "uart0", kind: "data", fields: { bytes: new TextEncoder().encode("hi") } });
```

`CapSim.format` and `CapSim.parse` turn a message into its line and back, such as `(msg nil uart0 data {:bytes (byte-array [104 105])})`. To see what crosses a socket, run with `--trace FILE`: the trace is the same lines.

### Display over SPI

The firmware drives a 160 x 128 display on SPI chip select 1. Each transaction, from chip select active to inactive, is one window:

```text
x u8 | y u8 | width u8 | height u8 | width x height pixels, RGB 5-6-5, high byte first
```

It draws eight colour bars over a colour ramp, then bounces an orange ball across the bars, aiming at 30 frames a second, redrawing only the window around the ball. It asks the controller to wait for replies, so every exchange needs an answer.

The page follows `select` messages on `spi0/1` to find where windows begin, paints the pixels of each `data` message on a canvas and answers it with a `data` message of as many `0xff` bytes.

```sh
cap-riscv --device spi,at=0x10012000,chip-select=1,io=websocket-listen:9103 \
  examples/cap-riscv/asm/display-spi/main.elf
```

Open `display.html`. Stop the run with Ctrl-C. Or put uart0 on the terminal page, as described for the sensor, and press Ctrl-D there.

### Memory Map

A small machine-mode kernel runs a user-mode program under PMP and reports, on its own UART, what each part of memory is. It is the only example with a trap handler and user mode, so it needs `--privileges mu`. The page draws guest memory as a grid of 64-byte blocks, like a disk defragmenter: code, data, the heap's free and allocated blocks, the stacks, and in red the blocks where the machine raised an access fault.

Nothing on the page comes from reading guest memory, and the emulator adds nothing for it. The firmware says what it knows:

- its regions, from the linker script's symbols, at the start;
- each allocation and free its heap allocator makes;
- each access fault, as the trap handler sees it in `mtval`, `mcause` and `mepc`.

The faults are real ones. The user program may execute the code, use its own stack, and touch each live allocation, which is one PMP range of exactly its size; everything else is closed to it. The allocator works in 64-byte units and leaves a free unit after each allocation, so a write past the end lands outside every range. About one step in seven, the program breaks a rule on purpose, in turn: it stores just past an allocation, stores to a block it has freed, and loads from the kernel's data. Each access traps with a store or load access fault; the handler reports it, steps over the instruction and returns. uart0, on standard output, shows the same events as text.

```sh
cap-riscv --privileges mu --device uart,at=0x10001000,io=websocket-listen:9104 \
  examples/cap-riscv/asm/memory-map/main.elf
```

Open `memory-map.html`. Hover over a block for its address, owner and faults. The program runs until stopped with Ctrl-C.

The records travel as the bytes of uart1's `data` messages. Messages may split or join records anywhere, so a reader keeps what is left over for the next message. Numbers are unsigned 32-bit little-endian.

| Record | Bytes | Meaning |
| --- | --- | --- |
| Begin | `'B'` | A run starts; forget everything. |
| Region | `'R'` | base | size | flags u8 | length u8 | name | A region the linker made: `code`, `data`, `bss`, `heap`, `user stack` or `machine stack`. |
| Allocation | `'A'` | base | size | The heap gave out `size` bytes at `base`. |
| Free | `'F'` | base | The allocation at `base` is free again. |
| Violation | `'V'` | address | cause | pc | An access fault: `mtval`, `mcause` (5 load, 7 store) and `mepc`. |

Region flags are added together: 1 means user mode may read, 2 that it may write, and 4 that it may execute. 8 marks the heap, which is closed to user mode but for its live allocations.

A run begins with `B` and six `R`s, such as:

```text
42                                   B
52 00000080 800a0000 05 04 "code"    R base 0x80000000, size 0xa80, read and execute, "code"
```

### Sensor over I2C

The firmware reads an LM75-style temperature sensor, I2C target `0x48`, twice a second: a `write-read` of the register pointer, 0, then two bytes. It prints each reading on uart0, which goes to standard output, as `temperature: 23.5 C`.

The page is the sensor. Its slider sets the temperature register, a signed 16-bit big-endian value whose top 9 bits count half degrees, so 23.5  deg C is `17 80`. It answers each request on `i2c0/0x48`. A `read` or `write-read` gets `data`, with as many `bytes` as `count` asks for. A `write` gets `ack`. While "Answer" is unchecked, everything gets `nack`.

```sh
cap-riscv --device i2c,at=0x10011000,target=0x48,io=websocket-listen:9102 \
  examples/cap-riscv/asm/sensor-i2c/main.elf
```

Open `sensor.html` and move the slider. Stop the run with Ctrl-C. Or put uart0 on the terminal page as well, with `--device uart,io=websocket-listen:9101`, and end the run with Ctrl-D there.

### Terminal

The firmware prints a banner on uart0 and echoes what it is sent: Return starts a new line, Backspace rubs out a character and Ctrl-D ends the run with a pass. The page shows uart0's `data` messages and sends each key as a `data` message with its bytes.

```sh
cap-riscv --device uart,io=websocket-listen:9101 examples/cap-riscv/asm/terminal/main.elf
```

Open `terminal.html`, click the terminal and type.

## Devices

Every machine has these built in:

| Device | Address |
| --- | --- |
| CLINT, the timer | `0x02000000` |
| PLIC, the interrupt controller | `0x0c000000` |
| RAM, 128 MiB unless `--memory` says otherwise | `0x80000000` |
| Test device | `0x00100000` |
| UART, a 16550 | `0x10000000` |

Firmware ends a run by writing `(code << 1) | 1` to its `tohost` symbol or to the test device. A code of 0 is a pass.

`--device KIND,KEY=VALUE,...` attaches another device. Give a key that does not exist, as in `--device i2c,bad`, to list the keys a kind takes.

| Kind | What it is |
| --- | --- |
| `block` | A virtio disk. Keys: `image=`, `read-only`, `snapshot=`, `latency=`, `rate=` |
| `ethernet` | A virtio network card. `capture:` saves its frames as a pcap file |
| `gpio` | Pins in and out, with interrupts |
| `i2c` | An I2C controller and its targets: 7- and 10-bit addresses, 100 kHz to 1 MHz, clock stretching, NACK and lost arbitration. A read nobody answers is NACKed |
| `sdcard` | A microSD card in SPI mode, on a chip select of the `spi` controller at the same `at=`. Keys: `chip-select=`, `image=`, `read-only`, and `snapshot`, which keeps writes in memory. The image must be a whole number of 512 KiB; `mkfs.fat -C card.img 1024` makes one |
| `spi` | An SPI controller: chip selects, modes 0 to 3, LSB first and a clock divider. A byte nobody answers reads `0xff` |
| `uart` | A 16550 UART. Without `at=`, it is the built-in one |
| `usb` | A USB device controller. `usbip-listen:` connects it to a USB/IP host |

A device talks to the outside world through a transport. `io=` carries both ways, `in=` only into the machine, and `out=` only out of it.

| Transport | Connects to |
| --- | --- |
| A file path | A file |
| `capture:FILE` | A pcap file, for `ethernet` |
| `program:COMMAND` | A program cap-riscv starts |
| `stdio` | cap-riscv's standard input and output |
| `tcp:HOST:PORT`, `tcp-listen:PORT` | A TCP socket |
| `/dev/tty` | The terminal, in raw mode |
| `unix:PATH`, `unix-listen:PATH` | A Unix socket |
| `usbip-listen:PORT` | A USB/IP host, for `usb` |
| `websocket:HOST:PORT`, `websocket-listen:PORT` | A WebSocket, as a browser page uses |

A `-listen` transport waits for the other side to connect. Nothing is opened unless a device names it. A terminal put in raw mode is put back when the run ends.

### Host hardware

`cap-riscv-bridge`, built with cap-riscv, connects a `gpio`, `i2c` or `spi` device to the host's real lines, bus or device through a `program:` transport. It runs the usual command-line tools as children: `gpioset`, `gpioget` and `gpiomon` from libgpiod v2, `i2ctransfer` from i2c-tools, and `spi-config` and `spi-pipe` from spi-tools.

```sh
cap-riscv firmware.elf \
  --device 'gpio,io=program:cap-riscv-bridge gpio gpiochip0 --out 0=17 --in 1=27 --bias pull-up' \
  --device 'i2c,target=0x48,io=program:cap-riscv-bridge i2c 1' \
  --device 'spi,chip-select=0,io=program:cap-riscv-bridge spi /dev/spidev0.0'
```

- `gpio`: `--out PIN=LINE` drives host line LINE from the guest's pin PIN, and `--in PIN=LINE` makes the line an input pin, with edges reported as they happen. A host line is one or the other.
- `i2c`: each transaction is one `i2ctransfer` on the bus. A failure is a NACK. 10-bit targets are not supported.
- `spi`: a burst is sent when its chip select ends, or as soon as the controller waits for the answer. A burst over 4096 bytes goes out in equal blocks. Mode, bit order and speed are set with `spi-config` whenever they change.

## Time

`--timing` chooses how the machine's time relates to real time:

- `exact` gives the same cycles for the same firmware and inputs, every time. A device that needs an answer stops the machine until it has one.
- `live` keeps the machine in step with the host's clock.
- `auto`, the default, is `live` when something live is attached, such as a terminal, a browser page or host hardware, and `exact` otherwise.

When every hart is waiting in `wfi`, time skips ahead to the next event.

## Messages

cap-riscv uses one format for everything it exchanges with other programs and browser pages, and for its recordings, replays and traces: LISP data, one form per line, which cap-common's reader reads.

```lisp
(msg 1500 trace input {:bytes (byte-array [104 105]), :input-channel "uart0", :input-kind "data"})
(msg (at 1500) uart0 data {:bytes (byte-array [104 105])})
(msg nil spi0/1 select {:active true})
```

Each message is `(msg STAMP CHANNEL KIND {FIELDS})`:

- The stamp is a cycle `N`, `(at N)` for "at this cycle", or `nil` for "next".
- The channel and kind are symbols. A name that is not spelled as a symbol is written as a string.
- The fields are a map of keywords, in name order. Each value is an unsigned 64-bit integer, written as `#x` hex; `true` or `false`; a string, using the reader's escapes (`\n`, `\"`, `\\`, `\xHEX;`); or bytes, written as `(byte-array [..])`.

When reading, cap-riscv also accepts decimal integers, commas or none, fields in any order (but not twice), a missing map, blank lines and `;` comments. A line holds at most 64 KiB of bytes. A program started by `program:COMMAND` speaks the same lines on its standard input and output, and gets its channel as the arguments `--channel NAME`, after the command's own: cap-riscv runs `sh -c 'COMMAND "$@"' sh --channel NAME`. The format is defined in `crates/cap-riscv/src/protocol/stream.rs`.

## Exit Status

| Status | Meaning |
| --- | --- |
| 0 | the firmware passed, or the run was stopped |
| 1-120 | the firmware's own code; a code above 120 exits 120 |
| 121 | `--steps`, `--cycles` or `--timeout` reached |
| 122 | a trap loop: the machine cannot continue |
| 123 | input or output failed |
| 124 | the command line or a device was refused |
| 125 | an internal error, or something not built |

The firmware's real code, unclamped, is the `code` of the run's `* end` message, which links receive and `--trace` writes as its last line.

## Licence

MIT. See `LICENSE`.
