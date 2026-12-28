// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{HELLO, run, scratch, write};

#[test]
fn a_plain_project_file() {
    let d = scratch("plain");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(err.is_empty(), "{err}");
}

#[test]
fn a_file_in_another_format() {
    let d = scratch("toml");
    write(&d, &[("cheriot-compose.toml", "name = \"hello\"\n")]);
    let (status, _, err) = run(&d, &["check", "cheriot-compose.toml"]);
    assert_eq!(status, 2);
    assert!(err.contains("B001") && err.contains(":1:1"), "{err}");
}

#[test]
fn no_project_file_named() {
    let d = scratch("unnamed");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, _, err) = run(&d, &["build"]);
    assert_eq!(status, 2, "{err}");
}

#[test]
fn misspelt_key() {
    let d = scratch("misspelt");
    write(
        &d,
        &[(
            "project.lisp",
            &HELLO.replace(":stack-size 1024", ":stack-sise 1024"),
        )],
    );
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B003") && err.contains(":stack-size"), "{err}");
}

#[test]
fn missing_required_key() {
    let d = scratch("missing");
    write(&d, &[("project.lisp", &HELLO.replace(":entry entry,", ""))]);
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B004") && err.contains(":entry"), "{err}");
}

#[test]
fn board_override() {
    let d = scratch("override");
    let text = format!(
        "{HELLO}\n(board sail-big {{:inherit sail, :memory {{:data {{:size 0x100000}}}}}})\n"
    );
    write(&d, &[("project.lisp", &text)]);
    let (status, out, err) = run(
        &d,
        &["configuration", "project.lisp", "--board", "sail-big"],
    );
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":size 1048576"), "{out}");
    assert!(out.contains(":origin 2147745792"), "{out}");
    assert!(out.contains(":interrupts"), "{out}");
}

#[test]
fn inheritance_cycle() {
    let d = scratch("cycle");
    let text = HELLO.replace("(board sail\n  {", "(board sail\n  {:inherit other\n   ")
        + "\n(board other {:inherit sail})\n";
    write(&d, &[("project.lisp", &text)]);
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B007"), "{err}");
}

#[test]
fn overlay_order() {
    let d = scratch("overlay");
    let one = "(firmware hello_safe_compartment {:heap 2})";
    let two = "(firmware hello_safe_compartment {:heap 3})";
    write(
        &d,
        &[
            ("project.lisp", HELLO),
            ("one.lisp", one),
            ("two.lisp", two),
        ],
    );
    let (status, out, err) = run(
        &d,
        &[
            "configuration",
            "project.lisp",
            "--overlay",
            "one.lisp",
            "--overlay",
            "two.lisp",
        ],
    );
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":heap 3"), "{out}");
}

#[test]
fn board_dependent_compartments() {
    let d = scratch("evaluate");
    let text = HELLO.replace(
        ":compartments [hello uart]",
        ":compartments (concat [hello] (if (board? sail) [uart] []))",
    );
    write(&d, &[("project.lisp", &text)]);
    let (status, out, err) = run(&d, &["configuration", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":compartments [hello uart]"), "{out}");
}

#[test]
fn generated_threads() {
    let d = scratch("for");
    let text = HELLO
        .replace(
            "(compartment hello {:sources [\"hello.lisp\"]})",
            "(compartment a {:sources [\"a.lisp\"]})\n(compartment b {:sources [\"b.lisp\"]})",
        )
        .replace(":compartments [hello uart]", ":compartments [a b uart]")
        .replace(
            "[{:name hello, :compartment hello, :entry entry,\n              :priority 1, :stack-size 1024, :trusted-stack-frames 2}]",
            "(for [t [a b]] {:name t, :compartment t, :entry run, :priority 1, :stack-size 1024, :trusted-stack-frames 2})",
        );
    write(&d, &[("project.lisp", &text)]);
    let (status, out, err) = run(&d, &["configuration", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("{:name a, :compartment a"), "{out}");
    assert!(out.contains("{:name b, :compartment b"), "{out}");
}

#[test]
fn same_input_same_result() {
    let d = scratch("same");
    write(&d, &[("project.lisp", HELLO)]);
    let first = run(&d, &["configuration", "project.lisp"]);
    let second = run(&d, &["configuration", "project.lisp"]);
    assert_eq!(first, second);
}

#[test]
fn undefined_compartment() {
    let d = scratch("undefined");
    write(
        &d,
        &[(
            "project.lisp",
            &HELLO.replace(":compartment hello,", ":compartment helo,"),
        )],
    );
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B008") && err.contains("hello"), "{err}");
}

#[test]
fn stack_size_not_a_multiple_of_16() {
    let d = scratch("stack");
    write(
        &d,
        &[(
            "project.lisp",
            &HELLO.replace(":stack-size 1024", ":stack-size 1000"),
        )],
    );
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("B005") && err.contains("multiple of 16"),
        "{err}"
    );
}

#[test]
fn help_without_a_project() {
    let d = scratch("help");
    let (status, out, _) = run(&d, &["build", "--help"]);
    assert_eq!(status, 0);
    assert!(out.contains("--build-dir"), "{out}");
}

#[test]
fn conflicting_options() {
    let d = scratch("conflict");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, _, err) = run(&d, &["build", "project.lisp", "--verbose", "--quiet"]);
    assert_eq!(status, 2);
    assert!(
        err.contains("--verbose") && err.contains("--quiet"),
        "{err}"
    );
}

#[test]
fn plan_is_stable_and_names_operations() {
    let d = scratch("plan");
    write(&d, &[("project.lisp", HELLO)]);
    let first = run(&d, &["plan", "project.lisp"]);
    let second = run(&d, &["plan", "project.lisp"]);
    assert_eq!(first.0, 0, "{}", first.2);
    assert_eq!(first, second);
    assert!(
        first.1.contains("\"link.compartment.hello\""),
        "{}",
        first.1
    );
    assert!(
        first.1.contains("\"link.firmware.hello_safe_compartment\""),
        "{}",
        first.1
    );
}

#[test]
fn cpp_goes_through_lisp() {
    let d = scratch("cpp");
    write(
        &d,
        &[(
            "project.lisp",
            &HELLO.replace("\"hello.lisp\"]", "\"hello.cc\"]"),
        )],
    );
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"import.hello.hello.cc\""), "{out}");
    assert!(out.contains("\"lower.hello.hello.cc\""), "{out}");
}

#[test]
fn preprocessed_assembly() {
    let d = scratch("dot-s");
    write(
        &d,
        &[(
            "project.lisp",
            &HELLO.replace("\"uart.lisp\"]", "\"entry.S\"]"),
        )],
    );
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"preprocess.uart.entry.S\""), "{out}");
    assert!(out.contains("\"assemble.uart.entry.S\""), "{out}");
}

#[test]
fn explain_an_operation() {
    let d = scratch("explain");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, out, err) = run(&d, &["explain", "link.compartment.hello", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(
        out.contains(":made-by \"assemble.hello.hello.lisp\""),
        "{out}"
    );
}

#[test]
fn no_linker_script_or_template_is_planned() {
    let d = scratch("no-script");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    for bad in [
        ".ld\"",
        ".ldscript",
        ".lds\"",
        ".mustache",
        ".in\"",
        "\"-T\"",
        "--script",
    ] {
        assert!(!out.contains(bad), "{bad} in the plan:\n{out}");
    }
    assert!(out.contains("--firmware"), "{out}");
}

#[test]
fn safety_waivers_and_facts_go_to_the_converter() {
    let d = scratch("ignore");
    let project = HELLO
        .replace("\"hello.lisp\"]", "\"hello.c\"], :ignore [:spatial]")
        .replace("\"uart.lisp\"]", "\"uart.c\"]");
    write(&d, &[("project.lisp", &project)]);
    let (status, out, err) = run(&d, &["explain", "import.hello.hello.c", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("--ignore-spatial"), "{out}");
    assert!(
        out.contains("hello.c.facts") || out.contains("hello.facts"),
        "{out}"
    );
    let (status, out, err) = run(&d, &["explain", "import.uart.uart.c", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(!out.contains("--ignore-spatial"), "{out}");
}

#[test]
fn unsafe_regions_is_a_firmware_key() {
    let d = scratch("unsafe-key");
    let project = HELLO.replace(
        "(firmware hello_safe_compartment\n  {",
        "(firmware hello_safe_compartment\n  {:unsafe-regions 0\n   ",
    );
    assert_ne!(project, HELLO, "the firmware form was found");
    write(&d, &[("project.lisp", &project)]);
    let (status, _, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
}

#[test]
fn the_test_list_is_maps() {
    let d = scratch("test-list");
    let project = HELLO.replace(
        ":threads [",
        ":tests [{:name a, :compartment hello, :title \"A\"} {:name b, :compartment hello, :absorbed true} {:name pre, :enabled-only true}]\n   :threads [",
    );
    assert_ne!(project, HELLO);
    write(&d, &[("project.lisp", &project)]);
    let _ = run(&d, &["build", "project.lisp"]);
    let tests = std::fs::read_to_string(d.join("build/hello_safe_compartment/tests.lisp"))
        .expect("tests.lisp is generated first");
    assert!(
        tests.contains("(extern test_a {:compartment \"hello\", :entry true} [] i32)"),
        "{tests}"
    );
    assert!(tests.contains("(extern test_b [] i32)"), "{tests}");
    assert!(
        tests.contains("(def ^:const TestEnabled_pre i32 1)"),
        "{tests}"
    );
    assert!(
        tests.contains("(defn run_all_tests {:private true} [] unit"),
        "{tests}"
    );
    assert!(
        tests.contains("(run_test_finished (cast (ptr char) (addr-of (index str.1 0))) (test_a))"),
        "{tests}"
    );
    assert!(
        !tests.contains("test_pre)"),
        "an enabled-only test is not called: {tests}"
    );
}

#[test]
fn a_board_inherits_from_the_file_beside_it_and_removes_keys() {
    let d = scratch("inherit-file");
    let parent = "(board parent {:cpu \"cheriot\", :clock 1000, :simulation true,\n  :memory {:ram {:origin 0x80000000, :size 0x40000}}})\n";
    let child = "(board child {:inherit parent, :remove [:simulation], :clock 2000})\n";
    write(
        &d,
        &[
            ("project.lisp", HELLO),
            ("boards/parent.lisp", parent),
            ("boards/child.lisp", child),
        ],
    );
    let (status, out, err) = run(
        &d,
        &[
            "configuration",
            "project.lisp",
            "--board",
            "boards/child.lisp",
        ],
    );
    assert_eq!(status, 0, "{err}");
    let child_block = out
        .split("(board child")
        .nth(1)
        .expect("child board")
        .split("\n(")
        .next()
        .unwrap();
    assert!(child_block.contains(":clock 2000"), "{out}");
    assert!(!child_block.contains(":simulation"), "{out}");
}

#[test]
fn a_compartments_units_name_it() {
    let d = scratch("compartment-flag");
    let project = HELLO.replace("hello.lisp", "hello.c");
    write(
        &d,
        &[
            ("project.lisp", &project),
            ("hello.c", "int entry(void) { return 0; }\n"),
        ],
    );
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"--compartment\" \"hello\""), "{out}");
}

#[test]
fn multi_target_elf_and_output_kinds() {
    let d = scratch("multi-target");
    let elf_project = "\
(project demo {:target \"rv64imacy\", :output :elf})
(compartment app {:sources [\"main.lisp\" \"boot.S\"]})
(firmware demo {:compartments [app]})
";
    write(&d, &[("project.lisp", elf_project)]);
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"--target\" \"rv64imacy\""), "{out}");
    assert!(out.contains("\"cap-lang-asm\""), "{out}");
    assert!(out.contains("\"link.elf.demo\""), "{out}");
    assert!(!out.contains("--firmware"), "{out}");
    assert!(!out.contains("--compartment"), "{out}");

    for (output_kw, expect_flag, expect_ext) in [
        (":pie", "--pie", ".elf"),
        (":shared", "-shared", ".so"),
        (":dynamic", "--dynamic-linker", ".elf"),
        (":raw", "--raw", ".bin"),
        (":archive", "cap-compat-ar", ".a"),
    ] {
        let proj = format!(
            "(project demo {{:target \"rv64gc\", :output {output_kw}}})\n\
             (compartment app {{:sources [\"main.lisp\"]}})\n\
             (firmware demo {{:compartments [app]}})\n"
        );
        write(&d, &[("project.lisp", &proj)]);
        let (status, out, err) = run(&d, &["plan", "project.lisp"]);
        assert_eq!(status, 0, "{output_kw}: {err}");
        assert!(out.contains(expect_flag), "{output_kw}: {out}");
        assert!(out.contains(expect_ext), "{output_kw}: {out}");
    }
}

#[test]
fn remaining_b_codes_are_reported() {
    let d = scratch("b002");
    write(
        &d,
        &[("project.lisp", &format!("{HELLO}\n(bogus-form x {{}})\n"))],
    );
    let (status, _, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B002"), "{err}");

    let d = scratch("b006");
    write(
        &d,
        &[(
            "project.lisp",
            &format!("{HELLO}\n(compartment hello {{:sources [\"b.lisp\"]}})\n"),
        )],
    );
    let (status, _, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B006"), "{err}");

    let d = scratch("b009");
    let bad_eval = HELLO.replace("\"hello.lisp\"]", "\"hello.lisp\"] :extra (concat 1 2)");
    write(&d, &[("project.lisp", &bad_eval)]);
    let (status, _, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 1);
    assert!(err.contains("B009"), "{err}");

    let d = scratch("b014");
    write(&d, &[("project.lisp", HELLO)]);
    let (status, _, err) = run(&d, &["explain", "no.such.op", "project.lisp"]);
    assert_ne!(status, 0);
    assert!(err.contains("B014"), "{err}");

    let codes = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tables/codes.lisp"),
    )
    .unwrap();
    for code in ["B010", "B011", "B013", "B015"] {
        assert!(codes.contains(&format!("(code {code} ")), "missing {code}");
    }
}

#[test]
fn workspace_checks_multiple_projects() {
    let d = scratch("workspace");
    write(
        &d,
        &[
            ("a/project.lisp", HELLO),
            ("b/project.lisp", HELLO),
            (
                "workspace.lisp",
                "(workspace demo {:projects [\"a/project.lisp\" \"b/project.lisp\"]})\n",
            ),
        ],
    );
    let (status, _, err) = run(&d, &["check", "workspace.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(err.contains("a/project.lisp"), "{err}");
    assert!(err.contains("b/project.lisp"), "{err}");
}

#[test]
fn zephyr_generators_and_declarative_link_layout() {
    let d = scratch("zephyr-gen");
    let proj = "\
(board virt
  {:cpu \"rv64y\"
   :memory {:ram {:origin 0x80000000, :size 0x1000000}}
   :kconfig {:CONFIG_BOARD \"virt\" :CONFIG_64BIT true :CONFIG_NUM_IRQS 16}
   :dts {:chosen {:zephyr_console \"uart0\"}
         :nodes [{:path \"/\" :compatible [\"riscv-virtio\"]}
                 {:path \"/uart@10000000\" :label \"uart0\" :compatible [\"ns16550\"]
                  :reg [0x10000000 0x100]
                  :props {:clock_frequency 3686400 :parity \"none\"}}]}})
(sdk z
  {:board virt
   :target \"rv64imacy_zicsr_zifencei\"
   :output :elf
   :version {:major 4 :minor 1 :patch 99 :build \"test\"}
   :kconfig {:CONFIG_PRINTK true :CONFIG_DISABLED false}
   :link {:entry \"__start\"
          :gc true
          :no-relax true
          :section-start {:rom_start 0x80000000}
          :align {:rom_start 16}
          :groups [{:out \"rom_start\" :pattern \".vectors.*\" :keep true}]
          :defines {:__rom_start \"__start_rom_start\"}
          :discard [\".eh_frame\"]
          :order [\"rom_start\" \"text\"]}})
(project app-proj {:kconfig {:CONFIG_MAIN_STACK_SIZE 4096}})
(compartment app {:sources [\"main.lisp\"]})
(firmware demo {:compartments [app]})
";
    write(&d, &[("project.lisp", proj)]);
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"generate.kconfig\""), "{out}");
    assert!(out.contains("\"generate.dts\""), "{out}");
    assert!(out.contains("\"generate.version\""), "{out}");
    assert!(out.contains("\"--entry\" \"__start\""), "{out}");
    assert!(
        out.contains("\"--section-start\" \"rom_start=0x80000000\""),
        "{out}"
    );
    assert!(
        out.contains("\"--group\" \"rom_start=.vectors.*\""),
        "{out}"
    );
    assert!(out.contains("\"--order\" \"rom_start,text\""), "{out}");
    assert!(out.contains("\"--allow-draft\" \"y=0.9.10\""), "{out}");

    let _ = run(&d, &["build", "project.lisp"]);
    let autoconf =
        std::fs::read_to_string(d.join("build/demo/include/generated/zephyr/autoconf.h"))
            .expect("autoconf.h generated");
    assert!(
        autoconf.contains("#define CONFIG_BOARD \"virt\""),
        "{autoconf}"
    );
    assert!(autoconf.contains("#define CONFIG_64BIT 1"), "{autoconf}");
    assert!(
        autoconf.contains("#define CONFIG_MAIN_STACK_SIZE 4096"),
        "{autoconf}"
    );
    assert!(!autoconf.contains("CONFIG_DISABLED"), "{autoconf}");

    let dts = std::fs::read_to_string(
        d.join("build/demo/include/generated/zephyr/devicetree_generated.h"),
    )
    .expect("devicetree_generated.h generated");
    assert!(
        dts.contains("#define DT_CHOSEN_zephyr_console DT_N_S_uart_10000000"),
        "{dts}"
    );
    assert!(
        dts.contains("#define DT_N_NODELABEL_uart0 DT_N_S_uart_10000000"),
        "{dts}"
    );
    assert!(
        dts.contains("#define DT_N_S_uart_10000000_REG_IDX_0_VAL_ADDRESS 268435456"),
        "{dts}"
    );
    assert!(
        dts.contains("#define DT_N_S_uart_10000000_P_clock_frequency 3686400"),
        "{dts}"
    );
    assert!(
        dts.contains("#define DT_FOREACH_OKAY_INST_ns16550(fn) fn(0)"),
        "{dts}"
    );

    let ver = std::fs::read_to_string(d.join("build/demo/include/generated/zephyr/version.h"))
        .expect("version.h generated");
    assert!(
        ver.contains("#define KERNEL_VERSION_STRING \"4.1.99\""),
        "{ver}"
    );
    assert!(ver.contains("#define BUILD_VERSION test"), "{ver}");
}

#[test]
fn guard_page_options_check_and_preserve_in_resolved_configuration() {
    let d = scratch("guard-thread");
    let text = HELLO.replace(
        ":trusted-stack-frames 2}]",
        ":trusted-stack-frames 2, :guard-page true}]",
    );
    write(&d, &[("project.lisp", &text)]);
    let (status, _, err) = run(&d, &["check", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    let (status, out, err) = run(&d, &["configuration", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":guard-page true"), "{out}");

    let d2 = scratch("guard-firmware");
    let text2 = HELLO.replace(
        ":compartments [hello uart]",
        ":guard-pages true\n   :compartments [hello uart]",
    );
    write(&d2, &[("project.lisp", &text2)]);
    let (status, _, err) = run(&d2, &["check", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    let (status, out, err) = run(&d2, &["configuration", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":guard-pages true"), "{out}");

    let d3 = scratch("guard-bad-type");
    let bad = HELLO.replace(
        ":trusted-stack-frames 2}]",
        ":trusted-stack-frames 2, :guard-page 1}]",
    );
    write(&d3, &[("project.lisp", &bad)]);
    let (status, _, err) = run(&d3, &["check", "project.lisp"]);
    assert_eq!(status, 1, "{err}");
    assert!(err.contains("B005"), "{err}");
}

#[test]
fn guard_spec_formatting_matches_cap_riscv_syntax() {
    let mut buf = [0u8; 128];
    let n = cap_make::commands::format_guard_spec(0x8004_1000, 0x1000, &mut buf);
    assert_eq!(&buf[..n], b"0x80041000,0x1000,perm=none");

    let d = scratch("guard-elf-scan");
    let elf_path = d.join("guarded.elf");
    let shstrtab: &[u8] = b"\0.shstrtab\0.guard_stack_main\0";
    let mut elf = Vec::new();
    elf.extend_from_slice(&[0x7f, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    elf.extend_from_slice(&2u16.to_le_bytes());
    elf.extend_from_slice(&243u16.to_le_bytes());
    elf.extend_from_slice(&1u32.to_le_bytes());
    elf.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    elf.extend_from_slice(&0u32.to_le_bytes());
    let shoff = 52u32 + shstrtab.len() as u32;
    elf.extend_from_slice(&shoff.to_le_bytes());
    elf.extend_from_slice(&0u32.to_le_bytes());
    elf.extend_from_slice(&52u16.to_le_bytes());
    elf.extend_from_slice(&0u16.to_le_bytes());
    elf.extend_from_slice(&0u16.to_le_bytes());
    elf.extend_from_slice(&40u16.to_le_bytes());
    elf.extend_from_slice(&3u16.to_le_bytes());
    elf.extend_from_slice(&1u16.to_le_bytes());
    elf.extend_from_slice(shstrtab);
    let mut sh = |name: u32, kind: u32, flags: u32, addr: u32, off: u32, size: u32| {
        elf.extend_from_slice(&name.to_le_bytes());
        elf.extend_from_slice(&kind.to_le_bytes());
        elf.extend_from_slice(&flags.to_le_bytes());
        elf.extend_from_slice(&addr.to_le_bytes());
        elf.extend_from_slice(&off.to_le_bytes());
        elf.extend_from_slice(&size.to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&1u32.to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
    };
    sh(0, 0, 0, 0, 0, 0);
    sh(1, 3, 0, 0, 52, shstrtab.len() as u32);
    sh(11, 8, 3, 0x8004_2000, 0, 0x1000);
    std::fs::write(&elf_path, &elf).unwrap();

    let mut system = cap_common::system::system::System::new();
    let mut guards = [(0u64, 0u64); cap_make::commands::MAX_GUARDS];
    let path_str = elf_path.to_string_lossy();
    let count =
        cap_make::commands::elf_guard_regions(&mut system, path_str.as_bytes(), &mut guards);
    assert_eq!(count, 1);
    assert_eq!(guards[0], (0x8004_2000, 0x1000));
}

#[test]
fn freebsd_kobj_headers_and_links_generate_cleanly() {
    let d = scratch("freebsd-kobj");
    write(
        &d,
        &[
            ("inc/arch/tag.h", "#define ARCH_TAG 42\n"),
            (
                "demo_if.m",
                "INTERFACE demo;\n\
                 HEADER {\n\
                 #define DEMO_HDR 1\n\
                 };\n\
                 CODE {\n\
                 static int skipped(void) { return 0; }\n\
                 };\n\
                 METHOD int ping {\n\
                     device_t dev;\n\
                     int val;\n\
                 };\n\
                 STATICMETHOD void reset {\n\
                     driver_t *drv;\n\
                 };\n",
            ),
            (
                "main.c",
                "#include <opt_demo.h>\n\
                 #include <machine/tag.h>\n\
                 typedef void *device_t;\n\
                 typedef void *driver_t;\n\
                 typedef void *kobjop_t;\n\
                 typedef struct { void *ops; } *kobj_t;\n\
                 struct kobjop_desc { int id; };\n\
                 #define KOBJOPLOOKUP(OPS, OP) do { _m = (OPS); } while (0)\n\
                 #include <demo_if.h>\n\
                 int _start(void) { return OPT_DEMO + ARCH_TAG + DEMO_HDR; }\n",
            ),
            (
                "project.lisp",
                "(project demo-bsd\n\
                   {:target \"rv64imac\"\n\
                    :output :elf\n\
                    :flags [\"-nostdinc\" \"-ffreestanding\"]\n\
                    :ignore [:spatial :temporal]\n\
                    :include-links {:machine \"inc/arch\"}\n\
                    :generated-headers {:opt_demo.h \"#define OPT_DEMO 1\\n\"}\n\
                    :kobj-interfaces [\"demo_if.m\"]\n\
                    :link {:entry \"_start\"}})\n\
                 (compartment app {:sources [\"main.c\"]})\n\
                 (firmware demo_bsd {:compartments [app]})\n",
            ),
        ],
    );
    let (status, out, err) = run(&d, &["plan", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("generate.headers"), "{out}");
    assert!(out.contains("generate.links"), "{out}");
    assert!(out.contains("generate.kobj"), "{out}");

    let (status, _, err) = run(&d, &["build", "--build-dir", "out", "project.lisp"]);
    assert_eq!(status, 0, "{err}");
    let opt = std::fs::read_to_string(d.join("out/include/generated/opt_demo.h")).unwrap();
    assert_eq!(opt, "#define OPT_DEMO 1\n");
    let tag = std::fs::read_to_string(d.join("out/include/generated/machine/tag.h")).unwrap();
    assert_eq!(tag, "#define ARCH_TAG 42\n");
    let kobj = std::fs::read_to_string(d.join("out/include/generated/demo_if.h")).unwrap();
    assert!(kobj.contains("#ifndef _demo_if_h_"), "{kobj}");
    assert!(kobj.contains("#define DEMO_HDR 1"), "{kobj}");
    assert!(!kobj.contains("skipped"), "{kobj}");
    assert!(
        kobj.contains("typedef int demo_ping_t(device_t dev, int val);"),
        "{kobj}"
    );
    assert!(
        kobj.contains("static __inline int DEMO_PING(device_t dev, int val)"),
        "{kobj}"
    );
    assert!(
        kobj.contains("KOBJOPLOOKUP(((kobj_t)dev)->ops, demo_ping);"),
        "{kobj}"
    );
    assert!(
        kobj.contains("static __inline void DEMO_RESET(driver_t *drv)"),
        "{kobj}"
    );
    assert!(
        kobj.contains("KOBJOPLOOKUP(drv->ops, demo_reset);"),
        "{kobj}"
    );
}

#[test]
fn emit_lisp_flags_and_build_manifest_are_accepted() {
    let d = scratch("emit-lisp-flags");
    write(
        &d,
        &[
            ("uart.lisp", "(ns uart)\n"),
            ("hello.lisp", "(ns hello)\n"),
            ("project.lisp", HELLO),
        ],
    );
    let (bad, _, err) = run(
        &d,
        &["build", "--emit-lisp-stage", "invalid", "project.lisp"],
    );
    assert_eq!(bad, 2, "{err}");

    let (ok, _, err) = run(
        &d,
        &[
            "build",
            "--dry-run",
            "--emit-lisp",
            "--emit-lisp-stage",
            "lowered",
            "--emit-lisp-dir",
            "mirror",
            "project.lisp",
        ],
    );
    assert_eq!(ok, 0, "{err}");
    assert!(!d.join("mirror").exists());

    // Real (non-dry-run) build with --emit-lisp + --emit-lisp-dir on a C project.
    let d2 = scratch("emit-lisp-real");
    write(
        &d2,
        &[
            ("main.c", "int _start(void) { return 42; }\n"),
            (
                "project.lisp",
                "(project demo-lisp\n\
                   {:target \"rv64imac\"\n\
                    :output :elf\n\
                    :flags [\"-nostdinc\" \"-ffreestanding\"]\n\
                    :ignore [:spatial :temporal]\n\
                    :link {:entry \"_start\"}})\n\
                 (compartment app {:sources [\"main.c\"]})\n\
                 (firmware demo_lisp {:compartments [app]})\n",
            ),
        ],
    );
    let (status, _, err) = run(
        &d2,
        &[
            "build",
            "--build-dir",
            "out",
            "--emit-lisp",
            "--emit-lisp-dir",
            "mirror",
            "project.lisp",
        ],
    );
    assert_eq!(status, 0, "{err}");
    let man = std::fs::read_to_string(d2.join("out/build.lisp")).unwrap();
    assert!(man.contains("(build-manifest"), "{man}");
    assert!(man.contains(":source-lisp \""), "{man}");
    assert!(man.contains(":lowered-lisp \""), "{man}");
    assert!(man.contains(":asm-opt-lisp \""), "{man}");
    assert!(man.contains(":lisp-dir \"mirror\""), "{man}");
    assert!(!d2.join("out/demo_lisp.elf").exists());
    let has_mirrored = std::fs::read_dir(d2.join("mirror/app"))
        .map(|it| it.filter_map(Result::ok).any(|e| e.file_name().to_string_lossy().ends_with(".s.lisp")))
        .unwrap_or(false);
    assert!(has_mirrored, "expected mirrored .s.lisp under mirror/app");

    // Default cap-make build (ZERO extra flags) produces all 4 LISP stages + image + <image>.build.lisp.
    let (full_status, _, full_err) = run(&d2, &["build", "--build-dir", "full", "project.lisp"]);
    assert_eq!(full_status, 0, "{full_err}");
    for expected in [
        "full/app/main.c.lisp",
        "full/app/main.c.opt.lisp",
        "full/app/main.c.s.lisp",
        "full/app/main.c.s.opt.lisp",
        "full/app/main.c.o",
        "full/demo_lisp.elf",
        "full/demo_lisp.elf.build.lisp",
    ] {
        assert!(d2.join(expected).is_file(), "missing {expected}");
    }
    let full_man = std::fs::read_to_string(d2.join("full/demo_lisp.elf.build.lisp")).unwrap();
    assert!(full_man.contains("(build-manifest"), "{full_man}");
    assert!(full_man.contains(":source-lisp \""), "{full_man}");
    assert!(full_man.contains(":opt-lisp \""), "{full_man}");
    assert!(full_man.contains(":lowered-lisp \""), "{full_man}");
    assert!(full_man.contains(":asm-opt-lisp \""), "{full_man}");
    assert!(full_man.contains(":object \""), "{full_man}");
    assert!(full_man.contains(":sha1 \""), "{full_man}");
}

#[test]
fn cap_make_handles_driver_build_convert_and_cache_commands() {
    let dir = scratch("driver-mode");
    write(
        &dir,
        &[(
            "main.c",
            "int main(void) { return 42; }\n",
        )],
    );
    // Direct `cap-make build main.c -o prog` works seamlessly alongside project.lisp builds
    let (status, _, err) = run(
        &dir,
        &["build", "main.c", "--target", "rv64imac", "--abi", "lp64", "-o", "prog"],
    );
    assert_eq!(status, 0, "cap-make build main.c failed: {err}");
    assert!(dir.join("prog").is_file(), "expected prog output");

    // Direct `cap-make convert --to lisp main.c` works
    let (cstatus, cout, cerr) = run(&dir, &["convert", "--to", "lisp", "main.c"]);
    assert_eq!(cstatus, 0, "cap-make convert failed: {cerr}");
    assert!(cout.contains("(defn main"), "{cout}");

    // Direct `cap-make cache info` and `prune` work on a cache dir populated by `check`
    let cache_dir = dir.join("mycache");
    let cstr = cache_dir.to_str().unwrap();
    let (chk_status, _, chk_err) = run(&dir, &["check", "--cache-dir", cstr, "main.c"]);
    assert_eq!(chk_status, 0, "cap-make check --cache-dir failed: {chk_err}");
    let (info_status, info_out, info_err) = run(&dir, &["cache", "info", cstr]);
    assert_eq!(info_status, 0, "cap-make cache info failed: {info_err}");
    assert!(info_out.contains("cache:") && info_out.contains("entries"), "{info_out}");
    let (prune_status, _, prune_err) = run(&dir, &["cache", "prune", cstr]);
    assert_eq!(prune_status, 0, "cap-make cache prune failed: {prune_err}");
    let (after_status, after_out, _) = run(&dir, &["cache", "info", cstr]);
    assert_eq!(after_status, 0);
    assert!(after_out.contains("0 entries"), "{after_out}");
}
