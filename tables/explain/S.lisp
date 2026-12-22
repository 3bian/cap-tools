;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain S001
  "The firmware given to cap-riscv cannot run on the machine the target describes: the ELF file is 32-bit and the machine 64-bit (or the other way round), or a loadable segment lies outside the machine's RAM. Build the firmware for the same `--target`, or give the machine more memory with `--memory`, or link the firmware at the machine's RAM address.")
(explain S002
  "The run asks for something cap-riscv does not simulate yet: an ISA extension (named in the target or brought in by a profile), a device, or a feature of one. The message names it. Leave it out of `--target` or the device list, or run the program on another emulator.")
(explain S003
  "A message from a debugger (gdb remote protocol or DAP) or on cap-riscv's control channel could not be understood: a frame is cut short, a header is missing, or a field has the wrong form. The message is named; the client is not speaking the protocol cap-riscv expects.")
(explain S004
  "cap-riscv reached a state it should never reach. This is a bug in cap-riscv, not in the program it runs; please report it with the command line and firmware.")
