;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(explain C001
  "The command line names a flag this program does not have. Run the program with `--help` for its flags. There is no `--cheri` and no `--pointers` flag: the target names its capabilities (`--target ISA[-VARIANT]`; see `cap targets`). Core Cap programs exit with status 2; the compatibility programs exit with status 1, as GCC does.")
(explain C002
  "A flag was given a value it does not accept, or no value where one is needed. For example `--window-pages 3` is refused because the ring size must be a power of two of at least 2, and `--abi` takes only a psABI name (lp64, lp64f, lp64d, lp64e, ilp32, ilp32f, ilp32d or ilp32e). The program exits with status 2.")
(explain C003
  "The input is a pipe and the program had to read back a page that has already left the window. Give `--spill FILE` so that evicted pages are kept, or read from a regular file. The program exits with status 1.")
(explain C004
  "The target is not valid, or `--abi` does not fit it: for example `y` and `xcheriot` together, `xcheriot` on a base other than RV32E, `y` on RV32 (the Y format is RV64 only for now), `-hybrid` with nothing to mix or with CHERIoT, an unknown variant, or two extensions that share encodings. `--target` is `ISA[-VARIANT]`: capability hardware is named in the ISA part (`y`, `zyhybrid`, `xcheriot`) and the variants are `-softcaps` and `-hybrid`; `cap targets` lists the supported combinations. The program exits with status 2.")
(explain C005
  "The input uses an instruction module whose status is draft or unratified and `--allow-draft` does not name it with the matching version. Name the module and version with `--allow-draft`, or remove the use.")
(explain C006
  "A file the program needs could not be opened, read, written or removed. The message names the file and gives the system's reason. The program exits with status 1.")
