// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod verdict;

use cap_common::command::tool::Tool;
use cap_common::lisp::form_index::{FormIndex, FormKind};
use cap_common::options::common::VERSION;
use cap_common::report::color::{BOLD, CYAN, Color, GREEN, PLACEHOLDER, RED, RESET};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
use cap_common_riscv::tables::set::Set;
use cap_kernel::check::{Context, Reject, read_token};
use cap_kernel::expr::{parse_i128, skip_sexpr, skip_ws, write_bytes};
use cap_kernel::program::check_script;
use cap_kernel::rv64::TargetIsa;

use crate::asm_refine::prove_asm_routines;
use crate::cache::{UnfoldDef, collect_unfold_defs, decl_digest_hex, load_cached_proof, store_cached_proof, unfold_defn_calls};
use crate::compose::{MAX_COMPOSE_CERTS, MAX_COMPOSE_SYMS, NameBuf, PathItem, run_compose};
use crate::counterexample::{find_counterexample, find_pre_witness, format_model};
use crate::lisp::{DefnSpan, FuncAnalysis, MAX_FUNCS, Vc, analyze_defn, scan_defns};
pub use crate::program::verdict::Verdict;
use crate::rules::validate_combine_rules;
use crate::solver::{ProofBuf, prove, prove_loop_induct};
use crate::stdlib::{STDLIB_LEMMAS, verify_stdlib};
use crate::upgrade::upgrade_bytes_ex;
use crate::validate::{ValidateStatus, init_rv64, validate_equiv_objects, validate_function_isa, validate_opt_source};

const MAX_FILE: usize = 262_144;
const MAX_PROOFS_OUT: usize = 262_144;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Prove,
    Validate,
    ValidateOpt,
    ValidateEquiv,
    Equiv,
    Upgrade,
    Compose,
    ValidateRules,
    Stdlib,
}

pub fn run(system: &mut System) -> i32 {
    let mut mode = Mode::Prove;
    let mut allow_axioms = false;
    let mut check_kernel = false;
    let mut erase_traps = false;
    let mut no_cache = false;
    let mut emit_witness = false;
    let mut isa = TargetIsa::Rv64Imc;
    let mut symbol = [0u8; 128];
    let mut symbol_len = 0usize;
    let mut param_count = 1usize;
    let mut only = [0u8; 128];
    let mut only_len = 0usize;
    let mut cache_dir = [0u8; 512];
    let mut cache_dir_len = 0usize;
    let mut proofs_in = [0u8; 512];
    let mut proofs_in_len = 0usize;
    let mut proofs_out = [0u8; 512];
    let mut proofs_out_len = 0usize;
    let mut out_path = [0u8; 512];
    let mut out_path_len = 0usize;
    let mut input_path = [0u8; 512];
    let mut input_len = 0usize;
    let mut obj_path = [0u8; 512];
    let mut obj_len = 0usize;
    let mut compose_certs = [PathItem::empty(); MAX_COMPOSE_CERTS];
    let mut compose_cert_count = 0usize;
    let mut compose_reqs = [NameBuf::empty(); MAX_COMPOSE_SYMS];
    let mut compose_req_count = 0usize;

    let mut color = Color::Automatic;
    let mut subcommand_given = false;
    let mut i = 1usize;
    let mut arg = [0u8; 512];
    while let Some(n) = system.arguments(i, &mut arg) {
        let a = &arg[..n];
        if a == b"--color" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(c) = Color::parse(&arg[..vn])
            {
                color = c;
            } else {
                write_error(
                    system,
                    color,
                    b"V004",
                    b"--color expects auto, always, or never",
                );
                return 2;
            }
            i += 1;
            continue;
        } else if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                color = c;
            } else {
                write_error(
                    system,
                    color,
                    b"V004",
                    b"--color expects auto, always, or never",
                );
                return 2;
            }
            i += 1;
            continue;
        }
        if a == b"--help" || a == b"-h" {
            if subcommand_given {
                print_mode_help(system, mode, color);
            } else {
                print_help(system, color);
            }
            return 0;
        } else if a == b"--help-lisp" {
            print_help_lisp(system);
            return 0;
        } else if a == b"--version" || a == b"-V" {
            let _ = system.write(File::OUTPUT, b"cap-prove ");
            let _ = system.write(File::OUTPUT, VERSION);
            let _ = system.write(File::OUTPUT, b"\n");
            return 0;
        } else if i == 1 && a == b"help" {
            if let Some(sn) = system.arguments(2, &mut arg) {
                let s = &arg[..sn];
                if s == b"prove" {
                    print_mode_help(system, Mode::Prove, color);
                    return 0;
                } else if s == b"validate" {
                    print_mode_help(system, Mode::Validate, color);
                    return 0;
                } else if s == b"validate-opt" {
                    print_mode_help(system, Mode::ValidateOpt, color);
                    return 0;
                } else if s == b"validate-equiv" {
                    print_mode_help(system, Mode::ValidateEquiv, color);
                    return 0;
                } else if s == b"equiv" {
                    print_mode_help(system, Mode::Equiv, color);
                    return 0;
                } else if s == b"upgrade" {
                    print_mode_help(system, Mode::Upgrade, color);
                    return 0;
                } else if s == b"compose" {
                    print_mode_help(system, Mode::Compose, color);
                    return 0;
                } else if s == b"validate-rules" {
                    print_mode_help(system, Mode::ValidateRules, color);
                    return 0;
                } else if s == b"stdlib" {
                    print_mode_help(system, Mode::Stdlib, color);
                    return 0;
                }
                write_error(system, color, b"V004", b"unknown subcommand");
                return 2;
            }
            print_help(system, color);
            return 0;
        } else if i == 1 && a == b"prove" {
            mode = Mode::Prove;
            subcommand_given = true;
        } else if i == 1 && a == b"validate" {
            mode = Mode::Validate;
            subcommand_given = true;
        } else if i == 1 && a == b"validate-opt" {
            mode = Mode::ValidateOpt;
            subcommand_given = true;
        } else if i == 1 && a == b"validate-equiv" {
            mode = Mode::ValidateEquiv;
            subcommand_given = true;
        } else if i == 1 && a == b"equiv" {
            mode = Mode::Equiv;
            subcommand_given = true;
        } else if i == 1 && a == b"upgrade" {
            mode = Mode::Upgrade;
            subcommand_given = true;
        } else if (i == 1 && a == b"compose") || a == b"--compose" {
            mode = Mode::Compose;
            subcommand_given = true;
        } else if (i == 1 && a == b"validate-rules") || a == b"--validate-rules" {
            mode = Mode::ValidateRules;
            subcommand_given = true;
        } else if i == 1 && a == b"stdlib" {
            mode = Mode::Stdlib;
            subcommand_given = true;
        } else if a == b"--isa" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(parsed) = TargetIsa::parse(&arg[..vn])
            {
                isa = parsed;
            } else {
                write_error(
                    system,
                    color,
                    b"V004",
                    b"--isa expects rv64imc, rv64imcy, or cheriot",
                );
                return 2;
            }
        } else if a == b"--symbol" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                symbol_len = copy_into(&arg[..vn], &mut symbol);
            } else {
                write_error(system, color, b"V004", b"--symbol expects a name");
                return 2;
            }
        } else if a == b"--params" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg)
                && let Some(n) = parse_i128(&arg[..vn])
                && n >= 0
                && n <= 8
            {
                param_count = n as usize;
            } else {
                write_error(system, color, b"V004", b"--params expects 0..8");
                return 2;
            }
        } else if a == b"--allow-axioms" {
            allow_axioms = true;
        } else if a == b"--check" {
            check_kernel = true;
        } else if a == b"--erase-traps" {
            erase_traps = true;
        } else if a == b"--no-cache" {
            no_cache = true;
        } else if a == b"--witness" {
            emit_witness = true;
        } else if a == b"--cache-dir" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                cache_dir_len = copy_into(&arg[..vn], &mut cache_dir);
            } else {
                write_error(system, color, b"V004", b"--cache-dir expects a directory");
                return 2;
            }
        } else if a == b"--entry" || a == b"--require" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                if compose_req_count < MAX_COMPOSE_SYMS {
                    compose_reqs[compose_req_count] = NameBuf::from_slice(&arg[..vn]);
                    compose_req_count += 1;
                }
            } else {
                write_error(system, color, b"V004", b"--require expects a symbol name");
                return 2;
            }
        } else if a == b"--only" || a == b"--fn" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                only_len = copy_into(&arg[..vn], &mut only);
            } else {
                write_error(system, color, b"V004", b"--only/--fn expects a name");
                return 2;
            }
        } else if a == b"--proofs" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                proofs_in_len = copy_into(&arg[..vn], &mut proofs_in);
            } else {
                write_error(system, color, b"V004", b"--proofs expects a file");
                return 2;
            }
        } else if a == b"--emit-proofs" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                proofs_out_len = copy_into(&arg[..vn], &mut proofs_out);
            } else {
                write_error(system, color, b"V004", b"--emit-proofs expects a file");
                return 2;
            }
        } else if a == b"-o" {
            i += 1;
            if let Some(vn) = system.arguments(i, &mut arg) {
                out_path_len = copy_into(&arg[..vn], &mut out_path);
            } else {
                write_error(system, color, b"V004", b"-o expects a file");
                return 2;
            }
        } else if !a.is_empty() && a[0] != b'-' {
            if mode == Mode::Compose {
                if compose_cert_count < MAX_COMPOSE_CERTS {
                    compose_certs[compose_cert_count] = PathItem::from_slice(a);
                    compose_cert_count += 1;
                }
            } else if input_len == 0 {
                input_len = copy_into(a, &mut input_path);
            } else if obj_len == 0
                && (mode == Mode::Validate
                    || mode == Mode::ValidateOpt
                    || mode == Mode::ValidateEquiv
                    || mode == Mode::Equiv)
            {
                obj_len = copy_into(a, &mut obj_path);
            } else {
                write_error(system, color, b"V004", b"unexpected positional argument");
                return 2;
            }
        } else {
            write_error(system, color, b"V004", b"unknown option");
            return 2;
        }
        i += 1;
    }

    if mode == Mode::Stdlib {
        match verify_stdlib(system) {
            Ok(checked) => {
                if proofs_out_len > 0
                    && !write_file(system, &proofs_out[..proofs_out_len], STDLIB_LEMMAS)
                {
                    write_error(system, color, b"V004", b"cannot write --emit-proofs");
                    return 2;
                }
                let mut v = Verdict::new();
                v.proved = checked;
                v.compute_tier(false);
                write_verdict(system, File::OUTPUT, &v);
                return 0;
            }
            Err(_) => {
                write_error(system, color, b"V002", b"stdlib verification failed");
                return 1;
            }
        }
    }

    if mode == Mode::Compose {
        if compose_cert_count == 0 {
            write_error(system, color, b"V004", b"compose requires at least one .proof.lisp");
            return 2;
        }
        return run_compose(
            system,
            &compose_certs[..compose_cert_count],
            &compose_reqs[..compose_req_count],
            &out_path[..out_path_len],
            allow_axioms,
        );
    }

    if input_len == 0 {
        write_error(system, color, b"V004", b"missing input file");
        return 2;
    }
    if mode == Mode::Validate && obj_len == 0 {
        write_error(
            system,
            color,
            b"V003",
            b"validate requires CHECKED.lisp and OBJECT.o",
        );
        return 2;
    }
    if mode == Mode::ValidateOpt && obj_len == 0 {
        write_error(
            system,
            color,
            b"V003",
            b"validate-opt requires BEFORE.lisp and AFTER.lisp",
        );
        return 2;
    }
    if mode == Mode::Equiv && obj_len == 0 {
        write_error(system, color, b"V003", b"equiv requires A.lisp and B.lisp");
        return 2;
    }
    if mode == Mode::ValidateEquiv && (obj_len == 0 || symbol_len == 0) {
        write_error(
            system,
            color,
            b"V003",
            b"validate-equiv requires BEFORE.o AFTER.o --symbol NAME",
        );
        return 2;
    }

    if mode == Mode::ValidateEquiv {
        let mut set = Set::new();
        if !init_rv64(system, &mut set) {
            let _ = system.write(
                File::ERROR,
                b"error[V003]: failed to initialize RV64I decoder tables\n",
            );
            return 2;
        }
        let mut emit_buf = [0u8; MAX_PROOFS_OUT];
        let mut emit_len = 0usize;
        let status = validate_equiv_objects(
            system,
            &set,
            isa,
            &input_path[..input_len],
            &obj_path[..obj_len],
            &symbol[..symbol_len],
            param_count,
            &mut emit_buf,
            &mut emit_len,
        );
        let mut v = Verdict::new();
        if status == ValidateStatus::Validated {
            v.validated = 1;
            if proofs_out_len > 0
                && !write_file(system, &proofs_out[..proofs_out_len], &emit_buf[..emit_len])
            {
                let _ = system.write(File::ERROR, b"error[V004]: cannot write --emit-proofs\n");
                return 2;
            }
        } else {
            v.unproved = 1;
            let _ = system.write(
                File::ERROR,
                b"error[V003]: object equivalence validation failed\n",
            );
        }
        v.compute_tier(true);
        write_verdict(system, File::OUTPUT, &v);
        return if status == ValidateStatus::Validated {
            0
        } else {
            1
        };
    }

    let mut src_buf = [0u8; MAX_FILE];
    // Fast O(1)-page single-form seek via `FormIndex` when `--only <sym>` matches an exact
    // top-level `defn` in `Prove` mode without `:unfold` cross-references (`COM-007`).
    let src_len = if mode == Mode::Prove
        && only_len > 0
        && let Some(n) = try_read_single_form(system, &input_path[..input_len], &only[..only_len], &mut src_buf)
    {
        n
    } else {
        match read_file(system, &input_path[..input_len], &mut src_buf) {
            Some(n) => n,
            None => {
                let _ = system.write(File::ERROR, b"error[V004]: cannot read input file\n");
                return 2;
            }
        }
    };
    let src = &src_buf[..src_len];

    if mode == Mode::ValidateRules {
        let mut emit_buf = [0u8; MAX_PROOFS_OUT];
        let mut emit_len = 0usize;
        let (proved, failed) = validate_combine_rules(system, src, &mut emit_buf, &mut emit_len);
        if proofs_out_len > 0
            && !write_file(system, &proofs_out[..proofs_out_len], &emit_buf[..emit_len])
        {
            let _ = system.write(File::ERROR, b"error[V004]: cannot write --emit-proofs\n");
            return 2;
        }
        let mut v = Verdict::new();
        v.proved = proved;
        v.validated = proved;
        v.unproved = failed;
        v.compute_tier(true);
        write_verdict(system, File::OUTPUT, &v);
        return if failed == 0 && proved > 0 { 0 } else { 1 };
    }

    if mode == Mode::ValidateOpt || mode == Mode::Equiv {
        let mut after_buf = [0u8; MAX_FILE];
        let after_len = match read_file(system, &obj_path[..obj_len], &mut after_buf) {
            Some(n) => n,
            None => {
                let _ = system.write(File::ERROR, b"error[V004]: cannot read AFTER.lisp\n");
                return 2;
            }
        };
        let mut emit_buf = [0u8; MAX_PROOFS_OUT];
        let mut emit_len = 0usize;
        let (proved, mut failed) = validate_opt_source(
            src,
            &after_buf[..after_len],
            &only[..only_len],
            &mut emit_buf,
            &mut emit_len,
        );
        if mode == Mode::Equiv && failed == 0 && proved > 0 {
            match check_script(system, &emit_buf[..emit_len], false) {
                Ok(res) if res.axioms == 0 && res.checked > 0 => {}
                _ => {
                    failed += 1;
                    let _ = system.write(
                        File::ERROR,
                        b"error[V003]: cap-kernel rejected emitted equivalence certificate\n",
                    );
                }
            }
        }
        if proofs_out_len > 0
            && !write_file(system, &proofs_out[..proofs_out_len], &emit_buf[..emit_len])
        {
            let _ = system.write(File::ERROR, b"error[V004]: cannot write --emit-proofs\n");
            return 2;
        }
        if mode == Mode::Equiv && check_kernel && failed == 0 && proved > 0 {
            let mut temp_path = [0u8; 64];
            let (cert_path, remove_temp): (&[u8], bool) = if proofs_out_len > 0 {
                (&proofs_out[..proofs_out_len], false)
            } else {
                let mut pos = 0usize;
                let prefix = b"/tmp/cap-prove-equiv-";
                let mut j = 0;
                while j < prefix.len() {
                    temp_path[pos] = prefix[j];
                    pos += 1;
                    j += 1;
                }
                let mut digits = [0u8; 20];
                let dn = decimal(system.process() as u64, &mut digits);
                j = 0;
                while j < dn && pos + 12 < temp_path.len() {
                    temp_path[pos] = digits[j];
                    pos += 1;
                    j += 1;
                }
                let suffix = b".proof.lisp";
                j = 0;
                while j < suffix.len() && pos < temp_path.len() {
                    temp_path[pos] = suffix[j];
                    pos += 1;
                    j += 1;
                }
                if !write_file(system, &temp_path[..pos], &emit_buf[..emit_len]) {
                    let _ = system.write(File::ERROR, b"error[V004]: cannot write temp proof\n");
                    return 2;
                }
                (&temp_path[..pos], true)
            };
            if let Some(tool) = Tool::find(system)
                && tool.exists(system, b"cap-kernel")
            {
                let rc = tool.spawn_exact(system, b"cap-kernel", &[cert_path]);
                if rc != 0 {
                    failed += 1;
                }
            }
            if remove_temp {
                let _ = system.remove(cert_path);
            }
        }
        let mut v = Verdict::new();
        v.proved = proved;
        v.validated = proved;
        v.unproved = failed;
        v.compute_tier(true);
        write_verdict(system, File::OUTPUT, &v);
        return if failed == 0 && proved > 0 { 0 } else { 1 };
    }

    if mode == Mode::Upgrade {
        let mut out_buf = [0u8; MAX_FILE];
        let mut out_len = 0usize;
        let stats = upgrade_bytes_ex(
            src,
            &only[..only_len],
            erase_traps,
            &mut out_buf,
            &mut out_len,
        );
        if out_path_len > 0 {
            if !write_file(system, &out_path[..out_path_len], &out_buf[..out_len]) {
                let _ = system.write(File::ERROR, b"error[V004]: cannot write output file\n");
                return 2;
            }
        } else {
            let _ = system.write(File::OUTPUT, &out_buf[..out_len]);
        }
        let mut v = Verdict::new();
        v.proved = stats.vcs_proved;
        v.unproved = stats.vcs_unproved;
        v.compute_tier(false);
        write_verdict(system, File::ERROR, &v);
        return if stats.vcs_unproved == 0 { 0 } else { 1 };
    }

    let mut manual_buf = [0u8; MAX_FILE];
    let manual_len = if proofs_in_len > 0 {
        match read_file(system, &proofs_in[..proofs_in_len], &mut manual_buf) {
            Some(n) => n,
            None => {
                let _ = system.write(File::ERROR, b"error[V002]: cannot read --proofs file\n");
                return 2;
            }
        }
    } else {
        0
    };
    let manual_src = &manual_buf[..manual_len];

    let mut emit_buf = [0u8; MAX_PROOFS_OUT];
    let mut emit_len = 0usize;

    let mut verdict = Verdict::new();
    let mut defns = [DefnSpan::empty(); MAX_FUNCS];
    let fn_count = scan_defns(src, &mut defns);
    let mut unfold_defs = [UnfoldDef::empty(); MAX_FUNCS];
    let unfold_count = collect_unfold_defs(src, &defns, fn_count, &mut unfold_defs);
    let mut analysis = FuncAnalysis::new();
    let mut proof_buf = ProofBuf::new();

    let mut set_loaded = false;
    let mut set = Set::new();
    if mode == Mode::Validate {
        if !init_rv64(system, &mut set) {
            let _ = system.write(
                File::ERROR,
                b"error[V003]: failed to initialize RV64I decoder tables\n",
            );
            return 2;
        }
        set_loaded = true;
    }

    // Check inline-assembly routines (`(asm-fn ...)` or `(defn {:asm true} ...)`) if present (`PRV-008`).
    if mode == Mode::Prove
        && (slice_has_bytes(src, b"(asm-fn ") || slice_has_bytes(src, b":asm true"))
    {
        if !set_loaded && init_rv64(system, &mut set) {
            set_loaded = true;
        }
        if set_loaded {
            let (ap, af) = prove_asm_routines(
                system,
                &set,
                isa,
                src,
                &only[..only_len],
                &mut emit_buf,
                &mut emit_len,
            );
            verdict.proved += ap;
            verdict.validated += ap;
            verdict.unproved += af;
        }
    }

    let mut unfolded_buf = [0u8; 32_768];
    let mut cache_buf = [0u8; 32_768];
    let mut d = 0;
    while d < fn_count {
        let span = defns[d];
        if only_len > 0 && !span.name_slice().starts_with(&only[..only_len]) {
            d += 1;
            continue;
        }
        // Skip inline-asm `defn`s already handled by `prove_asm_routines`.
        if slice_has_bytes(&src[span.start..span.end], b":asm true") {
            d += 1;
            continue;
        }
        // Controlled opaque-by-default unfolding (`PRV-007`): unfold ONLY callees marked `:unfold`.
        let (ulen, did_unfold) =
            unfold_defn_calls(src, &span, &unfold_defs, unfold_count, &mut unfolded_buf);
        let (eff_src, eff_span) = if did_unfold {
            let mut sp = span;
            sp.start = 0;
            sp.end = ulen;
            (&unfolded_buf[..ulen], sp)
        } else {
            (src, span)
        };

        // Digest-keyed declaration-level cache (`PRV-007`, `HYG-012`), bypassed by `--no-cache`.
        let mut digest_hex = [0u8; 64];
        let use_cache = cache_dir_len > 0 && !no_cache && mode == Mode::Prove;
        if cache_dir_len > 0 {
            decl_digest_hex(&eff_src[eff_span.start..eff_span.end], allow_axioms, &mut digest_hex);
        }
        if use_cache
            && let Some(clen) =
                load_cached_proof(system, &cache_dir[..cache_dir_len], &digest_hex, &mut cache_buf)
            && let Ok(stats) = check_script(system, &cache_buf[..clen], allow_axioms)
            && stats.checked > 0
        {
            verdict.proved += stats.checked;
            verdict.axioms += stats.axioms;
            if proofs_out_len > 0 {
                let _ = write_bytes(&cache_buf[..clen], &mut emit_buf, &mut emit_len);
            }
            d += 1;
            continue;
        }

        if !analyze_defn(eff_src, &eff_span, &mut analysis) {
            if analysis.malformed_contract {
                verdict.contract_errors += 1;
                let _ = system.write(File::ERROR, b"error[V004]: malformed contract on `");
                let _ = system.write(File::ERROR, span.name_slice());
                let _ = system.write(File::ERROR, b"`\n");
            }
            d += 1;
            continue;
        }

        if analysis.missing_decreases {
            verdict.contract_errors += 1;
            let _ = system.write(File::ERROR, b"error[V004]: recursive `:total` function `");
            let _ = system.write(File::ERROR, analysis.name_slice());
            let _ = system.write(File::ERROR, b"` requires a `:decreases` measure\n");
        }
        if analysis.effect_violation {
            verdict.contract_errors += 1;
            let _ = system.write(File::ERROR, b"error[V004]: effect violation in `");
            let _ = system.write(File::ERROR, analysis.name_slice());
            let _ = system.write(File::ERROR, b"` (disallowed by `:effects`)\n");
        }
        if analysis.pre_hyp_count > 0 {
            if let Some(false_expr) = analysis.exprs.add(cap_kernel::expr::Expr::Bool(false))
                && prove(
                    &mut analysis.exprs,
                    &analysis.pre_hyps[..analysis.pre_hyp_count],
                    false_expr,
                    &mut proof_buf,
                )
            {
                verdict.contract_errors += 1;
                let _ = system.write(File::ERROR, b"error[V004]: vacuous `:pre` contract on `");
                let _ = system.write(File::ERROR, analysis.name_slice());
                let _ = system.write(
                    File::ERROR,
                    b"` (precondition hypotheses are unsatisfiable; no witness exists)\n",
                );
            } else if emit_witness
                && let Some(wmodel) =
                    find_pre_witness(&analysis.exprs, &analysis.pre_hyps[..analysis.pre_hyp_count])
            {
                let mut wbuf = [0u8; 512];
                let mut wpos = 0usize;
                let _ = write_bytes(b"(pre-witness {:fn ", &mut wbuf, &mut wpos);
                let _ = write_bytes(analysis.name_slice(), &mut wbuf, &mut wpos);
                let _ = write_bytes(b", :assignment \"", &mut wbuf, &mut wpos);
                let _ = format_model(&analysis.exprs, &wmodel, &mut wbuf, &mut wpos);
                let _ = write_bytes(b"\"})\n", &mut wbuf, &mut wpos);
                let _ = system.write(File::OUTPUT, &wbuf[..wpos]);
            }
        }

        let mut decl_cert_buf = [0u8; 32_768];
        let mut decl_cert_len = 0usize;
        let mut decl_all_ok = true;
        let mut v = 0;
        while v < analysis.vc_count {
            let vc = analysis.vcs[v];
            let proved = if vc.use_loop_induct && analysis.loop_info.active {
                let li = analysis.loop_info;
                prove_loop_induct(
                    &mut analysis.exprs,
                    &vc.hyps[..vc.hyp_count],
                    &li.vars[..li.var_count],
                    &li.inits[..li.var_count],
                    &li.nexts[..li.var_count],
                    li.cond,
                    li.inv,
                    vc.goal,
                    &mut proof_buf,
                )
            } else {
                prove(
                    &mut analysis.exprs,
                    &vc.hyps[..vc.hyp_count],
                    vc.goal,
                    &mut proof_buf,
                )
            };
            if proved {
                verdict.proved += 1;
                if proofs_out_len > 0 || cache_dir_len > 0 || no_cache {
                    append_theorem(
                        &analysis.exprs,
                        &vc,
                        proof_buf.slice(),
                        &mut decl_cert_buf,
                        &mut decl_cert_len,
                    );
                }
                if proofs_out_len > 0 {
                    append_theorem(
                        &analysis.exprs,
                        &vc,
                        proof_buf.slice(),
                        &mut emit_buf,
                        &mut emit_len,
                    );
                }
            } else if manual_len > 0
                && let Some(mp) = find_manual_proof(manual_src, vc.name_slice())
            {
                match verify_manual(&analysis.exprs, &vc, mp, allow_axioms) {
                    Ok(axioms) => {
                        verdict.proved += 1;
                        verdict.manual += 1;
                        verdict.axioms += axioms;
                        if proofs_out_len > 0 || cache_dir_len > 0 || no_cache {
                            append_theorem(
                                &analysis.exprs,
                                &vc,
                                mp,
                                &mut decl_cert_buf,
                                &mut decl_cert_len,
                            );
                        }
                        if proofs_out_len > 0 {
                            append_theorem(&analysis.exprs, &vc, mp, &mut emit_buf, &mut emit_len);
                        }
                    }
                    Err(rej) => {
                        decl_all_ok = false;
                        verdict.kernel_rejected += 1;
                        let _ = system.write(
                            File::ERROR,
                            b"error[V002]: manual proof rejected by cap-kernel for `",
                        );
                        let _ = system.write(File::ERROR, vc.name_slice());
                        let _ = system.write(File::ERROR, b"`: ");
                        let _ = system.write(File::ERROR, rej.message());
                        let _ = system.write(File::ERROR, b"\n");
                    }
                }
            } else {
                decl_all_ok = false;
                verdict.unproved += 1;
                emit_open_goal(system, &analysis.exprs, &vc);
            }
            v += 1;
        }
        // Under `--no-cache`, ALWAYS re-check freshly emitted certificates via standalone `cap-kernel`!
        if no_cache && decl_cert_len > 0 && check_script(system, &decl_cert_buf[..decl_cert_len], allow_axioms).is_err() {
            verdict.kernel_rejected += 1;
            decl_all_ok = false;
        }
        if cache_dir_len > 0 && !no_cache && decl_all_ok && decl_cert_len > 0 {
            let _ = store_cached_proof(
                system,
                &cache_dir[..cache_dir_len],
                &digest_hex,
                &decl_cert_buf[..decl_cert_len],
            );
        }

        if mode == Mode::Validate && set_loaded {
            let status = if proofs_out_len > 0 {
                validate_function_isa(
                    system,
                    &set,
                    isa,
                    &mut analysis,
                    &obj_path[..obj_len],
                    &mut emit_buf,
                    &mut emit_len,
                )
            } else {
                let mut empty = [0u8; 0];
                let mut zero_len = 0usize;
                validate_function_isa(
                    system,
                    &set,
                    isa,
                    &mut analysis,
                    &obj_path[..obj_len],
                    &mut empty,
                    &mut zero_len,
                )
            };
            match status {
                ValidateStatus::Validated => {
                    verdict.validated += 1;
                }
                ValidateStatus::Skipped => {}
                ValidateStatus::Failed => {
                    verdict.unproved += 1;
                    let _ = system.write(
                        File::ERROR,
                        b"error[V003]: RV64I machine code failed translation validation for `",
                    );
                    let _ = system.write(File::ERROR, analysis.name_slice());
                    let _ = system.write(File::ERROR, b"`\n");
                }
            }
        }

        d += 1;
    }

    if proofs_out_len > 0
        && !write_file(system, &proofs_out[..proofs_out_len], &emit_buf[..emit_len])
    {
        let _ = system.write(
            File::ERROR,
            b"error[V004]: cannot write --emit-proofs file\n",
        );
        return 2;
    }

    verdict.compute_tier(mode == Mode::Validate);
    write_verdict(system, File::OUTPUT, &verdict);

    if verdict.unproved == 0 && verdict.kernel_rejected == 0 && verdict.contract_errors == 0 {
        0
    } else {
        1
    }
}

fn append_theorem(
    exprs: &cap_kernel::expr::Exprs,
    vc: &Vc,
    proof_bytes: &[u8],
    out: &mut [u8],
    pos: &mut usize,
) {
    let _ = write_bytes(b"(theorem ", out, pos);
    let _ = write_bytes(vc.name_slice(), out, pos);
    let _ = write_bytes(b" :hyps [", out, pos);
    let mut h = 0;
    while h < vc.hyp_count {
        if h > 0 {
            let _ = write_bytes(b" ", out, pos);
        }
        let _ = exprs.format(vc.hyps[h], out, pos);
        h += 1;
    }
    let _ = write_bytes(b"] :goal ", out, pos);
    let _ = exprs.format(vc.goal, out, pos);
    let _ = write_bytes(b" :proof ", out, pos);
    let _ = write_bytes(proof_bytes, out, pos);
    let _ = write_bytes(b")\n", out, pos);
}

fn copy_into(src: &[u8], dst: &mut [u8]) -> usize {
    let n = if src.len() > dst.len() {
        dst.len()
    } else {
        src.len()
    };
    let mut i = 0;
    while i < n {
        dst[i] = src[i];
        i += 1;
    }
    n
}

fn emit_open_goal(system: &mut System, exprs: &cap_kernel::expr::Exprs, vc: &Vc) {
    let mut buf = [0u8; 4096];
    let mut pos = 0usize;
    let _ = write_bytes(b"error[V001]: could not prove `", &mut buf, &mut pos);
    let _ = write_bytes(vc.name_slice(), &mut buf, &mut pos);
    let _ = write_bytes(b"`\n(goal ", &mut buf, &mut pos);
    let _ = write_bytes(vc.name_slice(), &mut buf, &mut pos);
    let _ = write_bytes(b" :hyps [", &mut buf, &mut pos);
    let mut h = 0;
    while h < vc.hyp_count {
        if h > 0 {
            let _ = write_bytes(b" ", &mut buf, &mut pos);
        }
        let _ = exprs.format(vc.hyps[h], &mut buf, &mut pos);
        h += 1;
    }
    let _ = write_bytes(b"] :goal ", &mut buf, &mut pos);
    let _ = exprs.format(vc.goal, &mut buf, &mut pos);
    let _ = write_bytes(b")\n", &mut buf, &mut pos);
    if let Some(model) = find_counterexample(exprs, &vc.hyps[..vc.hyp_count], vc.goal) {
        let _ = write_bytes(b"note: counterexample: ", &mut buf, &mut pos);
        let _ = format_model(exprs, &model, &mut buf, &mut pos);
        let _ = write_bytes(b"\n", &mut buf, &mut pos);
    }
    let _ = system.write(File::ERROR, &buf[..pos]);
}

fn find_manual_proof<'a>(src: &'a [u8], vc_name: &[u8]) -> Option<&'a [u8]> {
    let mut pos = 0usize;
    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            return None;
        }
        if src[pos] != b'(' {
            skip_sexpr(src, &mut pos)?;
            continue;
        }
        let mut p = pos + 1;
        let head = read_token(src, &mut p)?;
        let name = read_token(src, &mut p)?;
        if head == b"proof" && name == vc_name {
            skip_ws(src, &mut p);
            let ps = p;
            skip_sexpr(src, &mut p)?;
            return Some(&src[ps..p]);
        }
        if head == b"theorem" && name == vc_name {
            loop {
                skip_ws(src, &mut p);
                if p >= src.len() || src[p] == b')' {
                    break;
                }
                let key = read_token(src, &mut p)?;
                skip_ws(src, &mut p);
                let vs = p;
                skip_sexpr(src, &mut p)?;
                if key == b":proof" {
                    return Some(&src[vs..p]);
                }
            }
        }
        skip_sexpr(src, &mut pos)?;
    }
}

fn print_help(system: &mut System, color: Color) {
    write_help_text(
        system,
        b"Verify Cap LISP contracts and RV64I translation via cap-kernel.\n\
\n\
Usage: cap-prove [OPTIONS] [COMMAND] INPUT [SECOND]\n\
\n\
Commands:\n\
  prove                 prove contracts and :total obligations (default)\n\
  validate              prove and validate machine code in OBJECT.o (Tier 3)\n\
  validate-opt          prove source equivalence BEFORE.lisp vs AFTER.lisp\n\
  validate-equiv        prove object equivalence BEFORE.o vs AFTER.o\n\
  equiv                 prove LISP equivalence A.lisp vs B.lisp via cap-kernel\n\
  upgrade               discharge cap-infer :unproven sites to :proven\n\
  help [COMMAND]        show this help, or a command's help\n\
\n\
Options:\n\
  --isa ISA             rv64imc|rv64imcy|cheriot (validate / validate-equiv)\n\
  --symbol NAME         symbol name (validate-equiv)\n\
  --fn NAME             function name filter (equiv)\n\
  --check               re-verify emitted proof via standalone cap-kernel\n\
  --params N            parameter count 0..8 (validate-equiv)\n\
  --proofs FILE         manual proof certificates (Tier 2)\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  --allow-axioms        permit explicit (axiom NAME) steps (disclosed)\n\
  --erase-traps         rewrite kernel-proved *.trap ops to *.wrap (upgrade)\n\
  --only PREFIX         verify only functions matching PREFIX\n\
  -o FILE               output path (upgrade)\n\
  -h, --help            show this help\n\
  -V, --version         print version\n\
  --help-lisp           show every command and flag as LISP data\n\
\n\
See 'cap-prove help <command>' for more information on a specific command.\n",
        color,
    );
}

fn print_help_lisp(system: &mut System) {
    let _ = system.write(
        File::OUTPUT,
        b"(program cap-prove \"Verify Cap LISP contracts and RV64I translation via cap-kernel.\")\n\
(command prove \"INPUT\" \"prove contracts and :total obligations (default)\")\n\
(command validate \"INPUT OBJECT\" \"prove and validate machine code in OBJECT.o (Tier 3)\")\n\
(command validate-opt \"BEFORE AFTER\" \"prove source equivalence BEFORE.lisp vs AFTER.lisp\")\n\
(command validate-equiv \"BEFORE AFTER\" \"prove object equivalence BEFORE.o vs AFTER.o\")\n\
(command equiv \"A B\" \"prove LISP equivalence A.lisp vs B.lisp via cap-kernel\")\n\
(command upgrade \"INPUT\" \"discharge cap-infer :unproven sites to :proven\")\n\
(command help \"[COMMAND]\" \"show this help, or a command's help\")\n\
(flag \"--isa\" value \"ISA\" \"rv64imc|rv64imcy|cheriot\")\n\
(flag \"--symbol\" value \"NAME\" \"symbol name (validate-equiv)\")\n\
(flag \"--fn\" value \"NAME\" \"function name filter (equiv)\")\n\
(flag \"--check\" nothing \"re-verify emitted proof via standalone cap-kernel\")\n\
(flag \"--params\" value \"N\" \"parameter count 0..8 (validate-equiv)\")\n\
(flag \"--proofs\" value \"FILE\" \"manual proof certificates (Tier 2)\")\n\
(flag \"--emit-proofs\" value \"FILE\" \"write kernel-checkable proof certificates\")\n\
(flag \"--allow-axioms\" nothing \"permit explicit (axiom NAME) steps\")\n\
(flag \"--erase-traps\" nothing \"rewrite kernel-proved *.trap ops to *.wrap\")\n\
(flag \"--only\" value \"PREFIX\" \"verify only functions matching PREFIX\")\n\
(flag \"-o\" value \"FILE\" \"output path (upgrade)\")\n\
(flag \"-h\" nothing \"show this help\")\n\
(flag \"--help\" nothing \"show this help\")\n\
(flag \"-V\" nothing \"print version\")\n\
(flag \"--version\" nothing \"print version\")\n\
(flag \"--help-lisp\" nothing \"show every command and flag as LISP data\")\n",
    );
}

fn print_mode_help(system: &mut System, mode: Mode, color: Color) {
    let text: &[u8] = match mode {
        Mode::Prove => {
            b"Prove contracts and :total obligations via cap-kernel.\n\
\n\
Usage: cap-prove prove [OPTIONS] INPUT\n\
\n\
Arguments:\n\
  INPUT                 checked Cap LISP source file\n\
\n\
Options:\n\
  --proofs FILE         manual proof certificates (Tier 2)\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  --allow-axioms        permit explicit (axiom NAME) steps (disclosed)\n\
  --only PREFIX         verify only functions matching PREFIX\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::Validate => {
            b"Prove contracts and validate machine code in OBJECT.o (Tier 3).\n\
\n\
Usage: cap-prove validate [OPTIONS] INPUT OBJECT\n\
\n\
Arguments:\n\
  INPUT                 checked Cap LISP source file\n\
  OBJECT                compiled ELF object file (.o)\n\
\n\
Options:\n\
  --isa ISA             rv64imc|rv64imcy|cheriot (default rv64imc)\n\
  --proofs FILE         manual proof certificates (Tier 2)\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  --allow-axioms        permit explicit (axiom NAME) steps (disclosed)\n\
  --only PREFIX         verify only functions matching PREFIX\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::ValidateOpt => {
            b"Prove source equivalence BEFORE.lisp vs AFTER.lisp.\n\
\n\
Usage: cap-prove validate-opt [OPTIONS] BEFORE AFTER\n\
\n\
Arguments:\n\
  BEFORE                original Cap LISP source file\n\
  AFTER                 optimised Cap LISP source file\n\
\n\
Options:\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  --only PREFIX         verify only functions matching PREFIX\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::ValidateEquiv => {
            b"Prove machine-code equivalence BEFORE.o vs AFTER.o.\n\
\n\
Usage: cap-prove validate-equiv [OPTIONS] BEFORE AFTER --symbol NAME\n\
\n\
Arguments:\n\
  BEFORE                original ELF object file (.o)\n\
  AFTER                 optimised ELF object file (.o)\n\
\n\
Options:\n\
  --symbol NAME         symbol name to compare (required)\n\
  --params N            parameter count 0..8 (default 1)\n\
  --isa ISA             rv64imc|rv64imcy|cheriot (default rv64imc)\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::Equiv => {
            b"Prove CAP LISP functional equivalence A.lisp vs B.lisp via cap-kernel.\n\
\n\
Usage: cap-prove equiv [OPTIONS] A.lisp B.lisp\n\
\n\
Arguments:\n\
  A.lisp                first Cap LISP source file\n\
  B.lisp                second Cap LISP source file\n\
\n\
Options:\n\
  --fn NAME             compare only function matching NAME\n\
  --check               re-verify emitted proof via standalone cap-kernel\n\
  --emit-proofs FILE    write kernel-checkable proof certificates\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::Upgrade => {
            b"Discharge cap-infer :unproven sites to :proven via cap-kernel.\n\
\n\
Usage: cap-prove upgrade [OPTIONS] INPUT\n\
\n\
Arguments:\n\
  INPUT                 annotated Cap LISP file from cap-infer\n\
\n\
Options:\n\
  --erase-traps         rewrite kernel-proved *.trap ops to *.wrap\n\
  --only PREFIX         upgrade only functions matching PREFIX\n\
  -o FILE               write upgraded LISP to FILE (default stdout)\n\
  -h, --help            show this help\n\
  -V, --version         print version\n"
        }
        Mode::Compose => {
            b"Compose per-function refinement proofs and emit <NAME>.verdict.axioms.\n\
\n\
Usage: cap-prove compose [OPTIONS] CERT1 [CERT2...]\n\
\n\
Options:\n\
  --require SYM         require a verified certificate for SYM (repeatable)\n\
  --entry SYM           alias for --require SYM\n\
  --allow-axioms        permit disclosed axioms in composed verdict\n\
  -o FILE               write .verdict.axioms manifest to FILE\n"
        }
        Mode::ValidateRules => {
            b"Verify declarative (combine-rule ...) tables against RISC-V semantics.\n\
\n\
Usage: cap-prove validate-rules [OPTIONS] COMBINE.lisp\n\
\n\
Options:\n\
  --emit-proofs FILE    write kernel-checked proof certificates\n"
        }
        Mode::Stdlib => {
            b"Verify and emit CAP standard proof lemma library (:axioms 0).\n\
\n\
Usage: cap-prove stdlib [--emit-proofs FILE]\n"
        }
    };
    write_help_text(system, text, color);
}

fn read_file(system: &mut System, path: &[u8], buf: &mut [u8]) -> Option<usize> {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return None,
    };
    let mut total = 0usize;
    loop {
        if total >= buf.len() {
            system.close(fd);
            return None;
        }
        match system.read(fd, &mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => {
                system.close(fd);
                return None;
            }
        }
    }
    system.close(fd);
    Some(total)
}

fn slice_has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// Use `cap_common::lisp::FormIndex` to seek directly to a single exact `defn` matching
/// `only` in O(1) pages (`COM-007`), falling back to full-file read if `:unfold` or prefix
/// matching is needed.
fn try_read_single_form(
    system: &mut System,
    path: &[u8],
    only: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    let fd = system.open(path, Access::Read).ok()?;
    let mut input = match Input::new(system, fd, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return None;
        }
    };
    let mut fidx = match FormIndex::build(system, &mut input, b"/tmp") {
        Ok(idx) => idx,
        Err(_) => {
            input.finish();
            system.close(fd);
            return None;
        }
    };
    let entry_opt = match fidx.lookup_kind(system, only, FormKind::Defn) {
        Ok(e) => e,
        Err(_) => None,
    };
    let mut result: Option<usize> = None;
    if let Some(entry) = entry_opt {
        let blen = entry.byte_len as usize;
        if blen > 0
            && blen <= out.len()
            && let Ok(n) = FormIndex::read_form_bytes(system, &mut input, &entry, &mut out[..blen])
            && n == blen
            && !slice_has_bytes(&out[..n], b":unfold")
        {
            // Verify no other defn shares `only` as a strict prefix.
            let mut prefix_matches = 0u32;
            let total = fidx.count();
            let mut k = 0u64;
            let mut nbuf = [0u8; 128];
            while k < total {
                if let Ok(e) = fidx.entry(system, k)
                    && e.kind == FormKind::Defn
                    && let Ok(nl) = fidx.name_bytes(system, &e, &mut nbuf)
                    && nbuf[..nl].starts_with(only)
                {
                    prefix_matches += 1;
                    if prefix_matches > 1 {
                        break;
                    }
                }
                k += 1;
            }
            if prefix_matches == 1 {
                result = Some(n);
            }
        }
    }
    fidx.finish(system);
    input.finish();
    system.close(fd);
    result
}

fn verify_manual(
    exprs: &cap_kernel::expr::Exprs,
    vc: &Vc,
    proof_bytes: &[u8],
    allow_axioms: bool,
) -> Result<u32, Reject> {
    let mut ctx = Context::new();
    ctx.allow_axioms = allow_axioms;
    let mut k = 0;
    while k < exprs.count {
        ctx.exprs.nodes[k] = exprs.nodes[k];
        k += 1;
    }
    ctx.exprs.count = exprs.count;
    let mut v = 0;
    while v < exprs.var_count {
        ctx.exprs.vars[v] = exprs.vars[v];
        v += 1;
    }
    ctx.exprs.var_count = exprs.var_count;
    let mut h = 0;
    while h < vc.hyp_count {
        ctx.push_hyp(vc.hyps[h])?;
        h += 1;
    }
    ctx.verify(vc.goal, proof_bytes)?;
    Ok(ctx.axioms_used)
}

fn write_error(system: &mut System, color: Color, code: &[u8], message: &[u8]) {
    let colored = color.enabled(system, File::ERROR);
    if colored {
        let _ = system.write(File::ERROR, RED);
    }
    let _ = system.write(File::ERROR, b"error[");
    let _ = system.write(File::ERROR, code);
    let _ = system.write(File::ERROR, b"]");
    if colored {
        let _ = system.write(File::ERROR, RESET);
        let _ = system.write(File::ERROR, BOLD);
    }
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, message);
    if colored {
        let _ = system.write(File::ERROR, RESET);
    }
    let _ = system.write(File::ERROR, b"\n");
}

fn write_file(system: &mut System, path: &[u8], data: &[u8]) -> bool {
    let fd = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = system.write(fd, data).is_ok();
    system.close(fd);
    ok
}

fn write_help_text(system: &mut System, text: &[u8], color: Color) {
    let colored = color.enabled(system, File::OUTPUT);
    if !colored {
        let _ = system.write(File::OUTPUT, text);
        return;
    }
    let mut section = 0u8;
    let mut pos = 0usize;
    while pos < text.len() {
        let start = pos;
        while pos < text.len() && text[pos] != b'\n' {
            pos += 1;
        }
        let line = &text[start..pos];
        if line == b"Commands:" || line == b"Arguments:" || line == b"Options:" {
            section = if line == b"Arguments:" { 2 } else { 1 };
            write_styled(system, true, GREEN, line);
        } else if let Some(rest) = line.strip_prefix(b"Usage: ") {
            write_styled(system, true, GREEN, b"Usage:");
            let _ = system.write(File::OUTPUT, b" ");
            let mut end = 0usize;
            while end < rest.len() && rest[end] != b' ' {
                end += 1;
            }
            write_styled(system, true, CYAN, &rest[..end]);
            if end < rest.len() {
                write_styled(system, true, PLACEHOLDER, &rest[end..]);
            }
        } else if section != 0 && line.starts_with(b"  ") && line.len() > 2 {
            let mut col_end = 2usize;
            while col_end < line.len() {
                if col_end + 1 < line.len() && line[col_end] == b' ' && line[col_end + 1] == b' ' {
                    break;
                }
                col_end += 1;
            }
            let _ = system.write(File::OUTPUT, b"  ");
            let spec = &line[2..col_end];
            if section == 2 {
                write_styled(system, true, PLACEHOLDER, spec);
            } else {
                let mut sp = 0usize;
                while sp < spec.len() && spec[sp] != b' ' {
                    sp += 1;
                }
                if sp < spec.len() && spec[sp] == b' ' && sp > 0 && spec[sp - 1] == b',' {
                    write_styled(system, true, CYAN, spec);
                } else {
                    write_styled(system, true, CYAN, &spec[..sp]);
                    if sp < spec.len() {
                        write_styled(system, true, PLACEHOLDER, &spec[sp..]);
                    }
                }
            }
            let _ = system.write(File::OUTPUT, &line[col_end..]);
        } else {
            if line.is_empty() {
                section = 0;
            }
            let _ = system.write(File::OUTPUT, line);
        }
        if pos < text.len() && text[pos] == b'\n' {
            let _ = system.write(File::OUTPUT, b"\n");
            pos += 1;
        }
    }
}

fn write_styled(system: &mut System, colored: bool, ansi: &[u8], text: &[u8]) {
    if colored {
        let _ = system.write(File::OUTPUT, ansi);
    }
    let _ = system.write(File::OUTPUT, text);
    if colored {
        let _ = system.write(File::OUTPUT, RESET);
    }
}

fn write_verdict(system: &mut System, fd: File, v: &Verdict) {
    let mut n_tier = [0u8; 16];
    let mut n_proved = [0u8; 16];
    let mut n_val = [0u8; 16];
    let mut n_unp = [0u8; 16];
    let mut n_ax = [0u8; 16];
    let l1 = decimal(v.tier as u64, &mut n_tier);
    let l2 = decimal(v.proved as u64, &mut n_proved);
    let l3 = decimal(v.validated as u64, &mut n_val);
    let l4 = decimal(v.unproved as u64, &mut n_unp);
    let l5 = decimal(v.axioms as u64, &mut n_ax);
    let _ = system.write(fd, b"(verdict {:tier ");
    let _ = system.write(fd, &n_tier[..l1]);
    let _ = system.write(fd, b", :proved ");
    let _ = system.write(fd, &n_proved[..l2]);
    let _ = system.write(fd, b", :validated ");
    let _ = system.write(fd, &n_val[..l3]);
    let _ = system.write(fd, b", :unproved ");
    let _ = system.write(fd, &n_unp[..l4]);
    let _ = system.write(fd, b", :axioms ");
    let _ = system.write(fd, &n_ax[..l5]);
    let _ = system.write(fd, b"})\n");
}
