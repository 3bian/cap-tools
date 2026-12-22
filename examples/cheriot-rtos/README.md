# CHERIoT RTOS examples for cap-make

Pure `cap-make` + Cap LISP manifests for `cheriot-rtos` (`431ade08`), laid out
to mirror the upstream `cheriot-rtos` directory structure.

All 21 projects include the single shared definition in `cheriot-rtos.lisp`,
which sets `:path "../../../git/cheriot-rtos/sdk"` (a `~/git/cheriot-rtos`
checkout), the default board `sdk/boards/sail.lisp`, and the SDK core and
library files under `sdk/`. Individual projects only override `:board` or
`:mode` when they differ from the defaults.

## Projects

| Path | Project | Upstream manifest |
| --- | --- | --- |
| `examples/hello-world/project.lisp` | hello-world | `examples/01.hello_world/cheriot-compose.toml` |
| `examples/hello-compartment/project.lisp` | hello-compartment | `examples/02.hello_compartment/cheriot-compose.toml` |
| `examples/hello-safe-compartment/project.lisp` | hello-safe-compartment | `examples/03.hello_safe_compartment/cheriot-compose.toml` |
| `examples/temporal-safety/project.lisp` | temporal-safety | `examples/04.temporal_safety/cheriot-compose.toml` |
| `examples/sealing/project.lisp` | sealing | `examples/05.sealing/cheriot-compose.toml` |
| `examples/producer-consumer/project.lisp` | producer-consumer | `examples/06.producer-consumer/cheriot-compose.toml` |
| `examples/error-handling/project.lisp` | error-handling | `examples/07.error_handling/cheriot-compose.toml` |
| `examples/memory-safety/project.lisp` | memory-safety | `examples/08.memory_safety/cheriot-compose.toml` |
| `examples/javascript/project.lisp` | javascript | `examples/09.javascript/cheriot-compose.toml` |
| `examples/audit/project.lisp` | audit | `examples/10.audit/cheriot-compose.toml` |
| `benchmarks/allocation/project.lisp` | allocation-benchmark | `benchmarks/allocation/cheriot-compose.toml` |
| `benchmarks/compartment-call/project.lisp` | compartment-call-benchmark | `benchmarks/compartment-call/cheriot-compose.toml` |
| `benchmarks/interrupt-latency/project.lisp` | interrupt-latency-benchmark | `benchmarks/interrupt-latency/cheriot-compose.toml` |
| `benchmarks/interrupt-latency-ext/project.lisp` | interrupt-latency-external-benchmark | `benchmarks/interrupt-latency-ext/cheriot-compose.toml` |
| `benchmarks/stack-usage/project.lisp` | stack-usage-benchmark | `benchmarks/stack-usage/cheriot-compose.toml` |
| `exercises/compartmentalisation/project.lisp` | compartmentalisation | `exercises/01.compartmentalisation/cheriot-compose.toml` |
| `tests/project.lisp` | cheriot-test-suite | `tests/cheriot-compose.toml` |
| `tests/extra/hardware-revoker-irqs/project.lisp` | hardware-revoker-irqs | `tests.extra/hardware_revoker_IRQs/cheriot-compose.toml` |
| `tests/extra/keep-ticking/project.lisp` | keep-ticking | `tests.extra/keep_ticking/cheriot-compose.toml` |
| `tests/extra/regress-double-ref-shared/project.lisp` | regress-double-reference-shared | `tests.extra/regress-double_ref_shared/cheriot-compose.toml` |
| `tests/extra/regress-thread-exit-irq/project.lisp` | regress-thread-exit-irq | `tests.extra/regress-thread_exit_IRQ/cheriot-compose.toml` |

The test suite (`tests/`) needs `tests/test-runner.patch` applied to the
checkout so the runner calls the generated `run_all_tests()` instead of
including `tests-all.inc`.

## Shared SDK layout

- `cheriot-rtos.lisp`: shared `(sdk cheriot-rtos ...)` entry point (path, default board, compiler flags, and SDK files).
- `workspace.lisp`: wholesale `(workspace cheriot-rtos ...)` covering all 21 projects (`~/cap-tools/cap make build --sdk ~/git/cheriot-rtos/sdk --jobs 2 examples/cheriot-rtos/workspace.lisp`).
- `sdk/core.lisp`: the RTOS core compartments and libraries.
- `sdk/lib/*.lisp`: the optional SDK libraries, one file per `sdk/lib` folder.
- `sdk/boards/*.lisp`: board definitions (`sail`, `ibex-safe-simulator`, `kudu-safe-simulator`, `sonata-0.2`, `sonata-1.1`, inheriting boards, and `sonata-1.x-sram-mixin.lisp` overlay).

## Usage (from the CAP repository root with `~/git/cheriot-rtos`)

```sh
~/cap-tools/cap make check --sdk ~/git/cheriot-rtos/sdk examples/cheriot-rtos/workspace.lisp
~/cap-tools/cap make build --sdk ~/git/cheriot-rtos/sdk --jobs 2 examples/cheriot-rtos/workspace.lisp
~/cap-tools/cap make run --sdk ~/git/cheriot-rtos/sdk --jobs 2 examples/cheriot-rtos/examples/hello-world/project.lisp
```

## Licensing & Attribution

This directory is licensed under the MIT License (see root `LICENSE`).
`examples/hello-world/hello.cc`, `tests/test-runner.patch`, and the manifests
converted from `cheriot-rtos` / `cheriot-compose` incorporate or adapt material
from `CHERIoT-Platform/cheriot-rtos` (Copyright Microsoft and CHERIoT
Contributors, MIT License; full notice in root `THIRD_PARTY_NOTICES.md`).
