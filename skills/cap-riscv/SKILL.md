---
name: cap-riscv
description: Boot, network, trace, and debug RV32, RV64, RV64Y, and CHERIoT ELF images and Linux/CheriBSD kernels in cap-riscv, including decoding CHERI hardware capability traps.
---

# Cap RISC-V Simulator and Debugging Skill (`cap-riscv`)

Use this skill when running bare-metal firmware, RTOS images, CheriBSD, or purecap CHERI-Linux on `cap-riscv`, attaching virtual devices/networking, or diagnosing CHERI hardware capability faults.

## Common Target Profiles

| Target String | Machine Mode | Typical Workload |
| --- | --- | --- |
| `rv32imc_zicsr_zifencei` | RV32 (default) | Bare-metal RV32 / PMP demos (`--privileges mu`) |
| `rv32emc_xcheriot` | CHERIoT | CHERIoT RTOS firmware & network stack (`--timebase 1000000`) |
| `rv64imac_zicsr_zifencei` | RV64 | Plain RV64 Zephyr / FreeBSD / Linux |
| `rv64imacy_zicsr_zifencei` | RV64Y purecap | CHERI-Zephyr, Purecap CheriBSD (`--sbi`) |
| `rv64imafdcy_zyhybrid_zicsr_zifencei` | RV64Y hybrid+purecap | Purecap CHERI-Linux 7.1 (`--sbi --initrd`) |

Note: `-hybrid` is shorthand for adding `zyhybrid`.

## Essential Run Patterns

### Booting S-Mode Kernels with Built-in SBI and VirtIO-Net

```bash
cap-riscv --sbi \
  --target rv64imafdcy_zyhybrid_zicsr_zifencei \
  --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0 pty.legacy_count=0 cap.selftest=1" \
  --initrd rootfs.cpio \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 examples/cap-riscv/net-bridge.py" \
  Image

# Boot with a VirtIO block disk image (block/blk, image=/file=, optional snapshot=)
cap-riscv --sbi \
  --target rv64imafdcy_zyhybrid_zicsr_zifencei \
  --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0 root=/dev/vda rw rootwait" \
  --device "blk,at=0x10002000,interrupt=3,file=rootfs.ext2" \
  Image
```

- Pass `--local-sntp` to `examples/cap-riscv/net-bridge.py` for offline DHCP (`10.0.2.15`), gateway (`10.0.2.2`), DNS, and SNTP.
- Interactive console exit: type `poweroff` or `exit` inside the guest, or press `Ctrl-A` then `x`.

### Bounded Non-Interactive Runs and Tracing

- `--steps N` / `--cycles N` / `--timeout 30s`: bound execution in CI/tests (exit code `121` means limit reached; `122` means trap loop; `0` means clean pass/shutdown).
- `--dry-run`: validate CLI flags and device layout without executing.
- `--symbolize ELF`: resolve trap `epc` addresses to `.symtab` symbols, DWARF `.debug_line` `file:line`, and decoded capability `[base, top)` bounds delta on capability traps.
- `--no-decode-cache`: disable the direct-mapped decoded instruction cache for debugging or architectural parity checks.
- `--trace trace.log` (or `--trace -`): log every instruction, trap, and device input.
- `--record rec.bin` / `--replay rec.bin`: deterministically record and replay interactive sessions.
- `--gdb-listen 127.0.0.1:1234` / `--dap-stdio`: attach GDB or a Debug Adapter Protocol client.

### WebSocket UART / Memory-Map Visualisation

```bash
cap-riscv --target rv64imacy_zicsr_zifencei \
  --device uart,at=0x10001000,io=websocket-listen:9104 \
  main.elf
```

## Decoding CHERI Hardware Traps on RV64Y

When purecap Linux or CheriBSD prints a CHERI fault dump, read three fields first:

```text
grep[38]: unhandled signal 4 code 0x4 at 0x000000000004f3ca in grep[3f3ca,10000+54000]
 epc: 0x000000000004f3ca[V:1000:C:r.xCal.e:1:.:0x10000-0xa7000]
 a1 : 0x0000800083ffc040[I:1000:C:rw.C.lse:1:.:0x800083ffc000-0x800083ffd000]
 status: 0000000200004020 badaddr: 0000800083ffc040 cause: 0000000000000021
```

1. **Cause code:** `cause: 0x21` (33) is a RISC-V Y-extension capability fault (tag violation, bounds violation, permission violation, or sealed-capability violation).
2. **Tag and bounds notation:**
   - `[V:...]` = valid capability tag (`tag = 1`); `[I:...]` = invalid/cleared tag (`tag = 0`, typically from integer arithmetic or a 64-bit pointer cast stripping the tag).
   - Compare `badaddr` against the register's `[base-top]` range: `badaddr < base` or `badaddr >= top` means an out-of-bounds access; `badaddr == small offset` (such as `0x30`) with an untagged integer base means a null/integer pointer dereference.
   - Permissions `rwxCalse` show read/write/execute/cap-rw/load-mutable/etc.; writing through an `r..` capability or executing an `rw.` capability triggers a permission fault.
3. **Map `epc` back to instructions and symbols:**
   ```bash
   # Locate the nearest function symbol at or below epc (for example 0x4f3ca)
   cap-compat-nm binary.elf | awk '$1 <= "000000000004f3ca"' | sort | tail -n 5

   cap-as --target rv64imafdcy_zicsr_zifencei --allow-draft y=0.9.10 \
     --disassemble binary.elf -o binary.s.lisp
   ```
   Inspect the surrounding `ly`/`sy`/`yaddi`/`yaddrw`/`ybndsrw` instructions in `binary.s.lisp`.
4. **`Trace/breakpoint trap` (SIGTRAP):** Indicates a compiler-inserted `ebreak` / `c.ebreak` runtime trap rather than a CHERI `cause=0x21` hardware fault. Search `binary.s.lisp` for `\((c\.)?ebreak\)` and check the immediately preceding `(c.li t0 N)` or `(addi t0 zero N)` trap number:

| `t0` | Code | Meaning |
| ---: | --- | --- |
| `1` | `T01` | Out of bounds |
| `2` | `T02` | Untagged capability |
| `3` | `T03` | Missing permission |
| `4` | `T04` | Seal violation |
| `5` | `T05` | Overflow in `.trap` arithmetic (pass `-fwrapv` when porting legacy C with signed wraparound) |
| `6` | `T06` | Divide by zero |
| `7` | `T07` | `unreachable` reached |
| `8` | `T08` | Bounds not representable |
| `9` | `T09` | Explicit `(trap n)` |
| `11` | `T11` | Wrong variant case |
