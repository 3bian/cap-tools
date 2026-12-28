# Third-Party Notices and Attribution

This project (Compilation Analysis and Proof, "CAP") is licensed under the MIT License (see `LICENSE`,
Copyright (c) 2026 3bian Limited and Contributors).

It includes, adapts, or embeds data and patches derived from the third-party
works listed below. **Both source and binary distributions of Cap MUST include
this file** so that binary-distribution notice obligations (including
BSD-3-Clause clause 2 and BSD-2-Clause clause 2 for embedded instruction, CSR,
and semantics tables) are satisfied.

---

## 1. RISC-V Opcodes (`riscv/riscv-opcodes`) - BSD-3-Clause

**Used in:**
- `tables/riscv/*.lisp` (embedded into binaries by `crates/cap-common-riscv/src/tables.rs`)
- `tables/operands.lisp` (derived from `arg_lut.csv` and `constants.py`, embedded by `crates/cap-common-riscv/src/tables.rs`)
- `crates/cap-common-riscv/src/csr.rs` (derived from `csrs.csv` and `csrs32.csv`)

**Upstream:** `https://github.com/riscv/riscv-opcodes` (commit `a97ddb2afb310d34f681ef0e41845a4130b5decb`).
Also preserved in `tables/riscv/LICENSE`.

```text
Copyright (c) 2022 RISC-V International

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software without
   specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

---

## 2. Sail RISC-V Model (`riscv/sail-riscv`) - BSD-2-Clause

**Used in:**
- `tables/semantics/riscv.lisp` (Sail-derived instruction semantics, embedded into binaries by `crates/cap-common-riscv/src/semantics.rs`)

**Upstream:** `https://github.com/riscv/sail-riscv` (commit `23337e32c831e3cb569f5c3ffd7e3bfea1c62524`).

```text
RISCV Sail Model

Copyright (c) 2017-2025
   ahadali5000
   Alasdair Armstrong
   Alexander Richardson
   Aril Computer Corp., for contributions by Scott Johnson
   Ben Marshall
   Bicheng Yang
   Bilal Sakhawat
   Brian Campbell
   Chris Casinghino
   Christopher Pulte
   Codasip, for contributions by Tim Hutt, Martin Berger and Ben Fletcher
   dylux
   eroom1966
   Google LLC, for contributions by its employees
   Hesham Almatary
   Jan Henrik Weinstock
   Jessica Clarke
   Jon French
   Jordan Carlin
   Martin Berger
   Michael Sammler
   Microsoft, for contributions by Robert Norton-Wright and Nathaniel Wesley Filardo
   Muhammad Bilal Sakhawat
   Nathaniel Wesley Filardo
   Paul A. Clarke
   Peter Rugg
   Peter Sewell
   Philipp Tomsich
   Prashanth Mundkur
   Rafael Sene
   Rishiyur S. Nikhil (Bluespec, Inc.)
   Robert Norton-Wright
   Scott Johnson (Aril Inc.)
   Shaked Flur
   Thibaut Perami
   Thomas Bauereiss
   VRULL GmbH, for contributions by its employees
   William McSpaddden
   Xinlai Wan

All rights reserved.

This software was developed by the above within the Rigorous
Engineering of Mainstream Systems (REMS) project, partly funded by
EPSRC grant EP/K008528/1, at the Universities of Cambridge and
Edinburgh.

This software was developed by SRI International and the University of
Cambridge Computer Laboratory (Department of Computer Science and
Technology) under DARPA/AFRL contract FA8650-18-C-7809 ("CIFV"), and
under DARPA contract HR0011-18-C-0016 ("ECATS") as part of the DARPA
SSITH research programme.

This project has received funding from the European Research Council
(ERC) under the European Union's Horizon 2020 research and innovation
programme (grant agreement 789108, ELVER).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the
   distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS''
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF
USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
```

---

## 3. CHERIoT Sail Model (`CHERIoT-Platform/cheriot-sail`) - BSD-2-Clause

**Used in:**
- `tables/cheriot.lisp` (instruction encodings, embedded by `crates/cap-common-riscv/src/tables.rs`)
- `tables/semantics/riscv.lisp` (CHERIoT instruction semantics, embedded by `crates/cap-common-riscv/src/semantics.rs`)
- `tables/capability/operations.lisp` and `crates/cap-common-riscv/src/capability/cheriot.rs` (architectural encoding reference)

**Upstream:** `https://github.com/CHERIoT-Platform/cheriot-sail` (commit `f63521837007c11a587eae60851a407ed8371c4b`).

```text
CHERI RISCV Sail Model

Copyright (c) 2017-2023
  Alasdair Armstrong
  Thomas Bauereiss
  Brian Campbell
  Jessica Clarke
  Nathaniel Wesley Filardo (contributions prior to July 2020, thereafter Microsoft)
  Alexandre Joannou
  Microsoft
  Prashanth Mundkur
  Robert Norton-Wright (contributions prior to March 2020, thereafter Microsoft)
  Alexander Richardson
  Peter Rugg
  Peter Sewell

All rights reserved.

This software was developed by SRI International and the University of
Cambridge Computer Laboratory (Department of Computer Science and
Technology) under DARPA/AFRL contract FA8650-18-C-7809 ("CIFV"), and
under DARPA contract HR0011-18-C-0016 ("ECATS") as part of the DARPA
SSITH research programme.

This software was developed within the Rigorous Engineering of
Mainstream Systems (REMS) project, partly funded by EPSRC grant
EP/K008528/1, at the Universities of Cambridge and Edinburgh.

This project has received funding from the European Research Council
(ERC) under the European Union's Horizon 2020 research and innovation
programme (grant agreement 789108, ELVER).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the
   distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS''
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF
USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
```

---

## 4. CHERIoT RTOS (`CHERIoT-Platform/cheriot-rtos`) - MIT

**Used in:**
- `examples/cheriot-rtos/examples/hello-world/hello.cc` (copied from `cheriot-rtos`)
- `examples/cheriot-rtos/tests/test-runner.patch` (patch against `cheriot-rtos` test runner)
- `examples/cheriot-rtos/**/*.lisp` (build manifests derived from `cheriot-rtos`)
- `tables/make/loader.lisp` (firmware header layout transcribed from `cheriot-rtos` `sdk/core/loader/types.h` and `sdk/firmware.rwdata.ldscript.in`, embedded by `crates/cap-ld/src/firmware.rs`)

**Upstream:** `https://github.com/CHERIoT-Platform/cheriot-rtos` (commit `431ade08d7283af6fdcc5a8e973037753ba38700`).

```text
MIT License

Copyright Microsoft and CHERIoT Contributors.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

## 5. CHERI-Zephyr (`CHERI-Alliance/CHERI-zephyr`) - Apache-2.0

**Used in:**
- `examples/zephyr/rvy-0.9.10.patch` (unified diff modifying 18 upstream files from `CHERI-Alliance/CHERI-zephyr` commit `3910bda93c4215e2fea9a5941585b12f2e7fdb60` to support the RVY `0.9.10-draft` ISA and purecap ABI with Cap)

**Notice of modifications (Apache-2.0 Section 4(b)):** `examples/zephyr/rvy-0.9.10.patch` modifies the following upstream CHERI-Zephyr files for RVY `0.9.10-draft` instruction mnemonics, CSRs, mcause codes (`32..34`), and purecap assembly/build compatibility:
`arch/riscv/core/{fatal.c,ipi_clint.c,isr.S,reset.S,smp.c,switch.S,thread.c}`,
`arch/riscv/include/cheri/cheri_riscv_asm_defines.h`,
`arch/riscv/include/kernel_arch_func.h`,
`drivers/interrupt_controller/intc_plic.c`,
`drivers/serial/{uart_ns16550.c,uart_xlnx_uartlite.c}`,
`drivers/timer/riscv_machine_timer.c`,
`include/zephyr/arch/riscv/{arch.h,arch_inlines.h}`,
`include/zephyr/sw_isr_table.h`,
`include/zephyr/sys/util.h`, and
`soc/common/riscv-privileged/vector.S`.

**Retained upstream copyright notices (Apache-2.0 Section 4(c)):**
- Copyright (c) 2010, 2011-2015 Wind River Systems, Inc.
- Copyright (c) 2016-2017 Jean-Paul Etienne
- Copyright (c) 2017 NXP
- Copyright (c) 2018 Foundries.io Ltd
- Contributors: 2018 Antmicro
- Copyright (c) 2018-2023 Intel Corporation
- Copyright (c) 2020 Henrik Brix Andersen
- Copyright (c) 2020, 2022 BayLibre, SAS
- Copyright (c) 2023 Meta
- Copyright (c) 2023, 2025 University of Birmingham
- Copyright (c) 2024 MASSDRIVER EI

Licensed under the Apache License, Version 2.0 (full text included in Section 9 below).

---

## 6. CHERIoT-LLVM (`CHERIoT-Platform/llvm-project`) - Apache-2.0 WITH LLVM-exception

**Referenced / ABI & interface facts derived in:**
- `tables/cheriot.lisp` (atomic capability instruction encodings from `RISCVInstrInfoXCheri.td`)
- `tables/cheriot/attributes.lisp` (CHERIoT attribute metadata)
- `tables/cpp/predefines.lisp`, `tables/cpp/has.lisp`, `tables/cpp/builtins.lisp`, `tables/cpp/oracle/*` (preprocessor macro / `__has_*` compatibility tables)

**Upstream:** `https://github.com/CHERIoT-Platform/llvm-project` (branch `cheriot`, commit `fd016fee6eb60898d6dc27adbb18333104eb27ac`).
Licensed under the Apache License, Version 2.0 with LLVM Exceptions (`Apache-2.0 WITH LLVM-exception`; Apache-2.0 text in Section 9 below, plus the LLVM Exception):

```text
---- LLVM Exceptions to the Apache 2.0 License ----

As an exception, if, as a result of your compiling your source code, portions
of this Software are embedded into an Object form of such source code, you
may redistribute such embedded portions in such Object form without complying
with the conditions of Sections 4(a), 4(b) and 4(d) of the License.

In addition, if you combine or link compiled forms of this Software with
software that is licensed under the GPLv2 ("Combined Software") and if a
court of competent jurisdiction determines that the patent provision (Section
3), the indemnity provision (Section 9) or other Section 4 conditions of the
License conflicts with the conditions of the GPLv2, you may retroactively and
prospectively choose to deem waived or otherwise exclude such Section(s) of
the License, but only in their entirety and only with respect to the Combined
Software.
```

---

## 7. Specifications and Hardware References - CC-BY-4.0 / Solderpad

- **RISC-V CHERI Specification (`riscv/riscv-cheri`, commit `717e468ba43a6fd6c770d8246b486fc2479c6c5f`)** - Creative Commons Attribution 4.0 International (`CC-BY-4.0`, `https://creativecommons.org/licenses/by/4.0/`).
  Used as specification reference and adapted into Cap LISP format in `tables/semantics/riscv.lisp`, `tables/capability/operations.lisp`, and `crates/cap-common-riscv/src/capability/y.rs`. Modifications: transcribed and condensed into Cap's S-expression semantics and Rust capability representation.
- **RISC-V ELF psABI Specification (`riscv-non-isa/riscv-elf-psabi-doc`, commit `d1085d8b6cbd794c1a2be5dc03df7bfd3eea66db`)** - Creative Commons Attribution 4.0 International (`CC-BY-4.0`).
  Referenced for relocation numbers and ABI definitions in `tables/relocations.lisp`.
- **lowRISC CVA6-CHERI (`lowRISC/cva6-cheri`, commit `c1eda9b54e7684c2c39926118405f5b1b93e4f17`)** - Solderpad Hardware License / Apache-2.0.
  Referenced for RVY `0.9.10-draft` instruction encodings decoded by CVA6-CHERI in `tables/rvy.lisp`.
- **External demo upstream references and standalone patches (not bundled in CAP binaries):**
  - `CHERIoT-Platform/network-stack` (MIT) - external demo checkout referenced by `examples/cheriot-network-stack/` and `examples/cheriot-rtos/examples/rust-net/`.
  - `CTSRD-CHERI/cheribsd` (BSD-2-Clause, commit `bfaee654f98b2b68ffe550434c1153e8ac972712`) - external demo checkout referenced by `examples/cheribsd/`.
  - `CHERI-Alliance/linux` (GPL-2.0-only, commit `1acbb0573a75ca3ad89af618057053cb80daf691`) - external demo checkout referenced by `examples/cheri-linux/` and `examples/linux/`.
  - Alpine Linux distfiles `musl-1.2.6.tar.gz` (`v3.25`, MIT) and `busybox-1.37.0.tar.bz2` (`v3.24`, GPL-2.0-only) - fetched out-of-tree by users; minimal standalone purecap RV64Y adaptation patches live in `examples/cheri-linux/musl-1.2.6.patch` and `examples/cheri-linux/busybox-1.37.0.patch`.

---

## 8. Rust Standard Library and Compiler Runtime (`rust-lang/rust`) - MIT OR Apache-2.0

**Used in:**
- Compiled host binaries of Cap link the Rust standard library (`std`, `alloc`, `core`, `compiler_builtins`) through `crates/cap-common/src/system/`. (Cap has zero external Cargo crate dependencies in `Cargo.lock`.)
- `cap-lang-rustc`, `cap-compat-rustc`, and `cap-compat-cargo` implement compatibility with the Rust language (2021/2024 editions), v0 symbol mangling, and Cargo path-workspace workflow.

**Upstream:** `https://github.com/rust-lang/rust`
Dual-licensed under the MIT License (below) or the Apache License, Version 2.0 (Section 9 below), at your option. Compiler-runtime components derived from LLVM are licensed under `Apache-2.0 WITH LLVM-exception` (Section 6 and Section 9).

```text
Copyright (c) The Rust Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

---

## 9. Apache License, Version 2.0 (Full Text)

```text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.
```

---

## 10. Trademark and Non-Endorsement Notice

Compilation Analysis and Proof (CAP) is an independent project by 3bian Limited and Contributors. It is
not affiliated with, sponsored by, or endorsed by any of the following
organizations:

- **Rust** and **Cargo** are registered trademarks of the Rust Foundation.
  `cap-compat-rustc`, `cap-compat-cargo`, and `cap-lang-rustc` provide
  compatibility with a subset of the Rust language and Cargo build workflow;
  they are not official Rust Foundation tools.
- **RISC-V** is a registered trademark of RISC-V International.
- **GNU** and **GCC** are trademarks/projects of the Free Software Foundation.
- **LLVM** and **Clang** are trademarks/projects of the LLVM Foundation.
- **Zephyr** is a trademark of the Linux Foundation.
- **CHERI** and **CHERIoT** are used strictly to describe architectural
  compatibility with the CHERI / CHERIoT specifications.
