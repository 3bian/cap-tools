#!/usr/bin/env python3
"""C++'s predefined macros and `__has_*` answers for each Cap target,
against the CHERIoT clang oracle (the lead's round-25 answer 3).

Cap's C++ predefines (tables/cpp/predefines.lisp) are the oracle's
`clang -dM -E -x c++ /dev/null`, and its `__has_feature`, `__has_extension`,
`__has_builtin`, `__has_attribute`, `__has_cpp_attribute`,
`__has_declspec_attribute` and `__is_identifier` answers
(tables/cpp/has.lisp) the oracle's for every name the oracle's sources
(clang/include/clang/Basic: Features.def, Builtins*, Attr.td, TokenKinds.def)
and the RTOS's headers ask about. This tool keeps them so:

  oracle.py oracle CLANG SOURCES RTOS
                         run the oracle for every configuration below and
                         save its lists here (CONFIG.dm, CONFIG.has);
                         SOURCES is the oracle's clang/include/clang/Basic
  oracle.py tables       write ../predefines.lisp and ../has.lisp from them
  oracle.py check CAP SCRATCH
                         run `CAP --language c++ ... -E` for every
                         configuration and compare with the saved lists
                         (Cap's own lists are left in SCRATCH)

Each configuration names the clang flags and the cap-lang-cc flags meaning
the same thing, and the facts the table's conditions read (cap-lang-cc
preprocess/predefined.rs `holds`). A row of the table holds where all of its
conditions do; `table` gives each (name, value) the fewest conditions that
pick out exactly the configurations whose oracle list has it.
"""
import itertools
import re
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TABLE = os.path.join(HERE, "..", "predefines.lisp")
HAS = os.path.join(HERE, "..", "has.lisp")
# The probe the `__has_*` answers are read from (written by `oracle`).
PROBE = os.path.join(HERE, "probe.txt")
# A probe line: `cap_probe "KIND" "NAME" EXPRESSION`; KIND names the
# operator, and the preprocessor writes EXPRESSION's value.
OPERATORS = {"feature": "__has_feature", "extension": "__has_extension",
             "builtin": "__has_builtin", "attribute": "__has_attribute",
             "cpp-attribute": "__has_cpp_attribute",
             "declspec-attribute": "__has_declspec_attribute",
             "identifier": "__is_identifier"}

# The RTOS's own flags (cheriot-rtos sdk/xmake.lua, `default_clang_flags`
# without -g, -I and -nostdinc; `languages` c++23).
RTOS = ("-target riscv32-unknown-cheriotrtos -mcpu=cheriot -mabi=cheriot "
        "-mxcheri-rvc -mrelax -ffunction-sections -fdata-sections "
        "-fomit-frame-pointer -fno-builtin-setjmp -fno-builtin-longjmp "
        "-fno-builtin-printf -fno-exceptions -fno-asynchronous-unwind-tables "
        "-fno-c++-static-destructors -fno-rtti -std=c++23")
# Cap has no exceptions or RTTI, so neither is claimed anywhere.
PLAIN = "-fno-exceptions -fno-rtti -std=c++23"

# name: (clang flags, cap-lang-cc flags, facts)
CONFIGS = {
    "cheriot": (RTOS + " -fshort-wchar", "--target rv32emc_xcheriot -fshort-wchar",
                "cheriot hosted short-wchar x/e x/m x/c x/xcheriot x/zca rve"),
    "cheriot-wide": (RTOS, "--target rv32emc_xcheriot",
                     "cheriot hosted x/e x/m x/c x/xcheriot x/zca rve"),
    "cheriot-free": (RTOS + " -fshort-wchar -ffreestanding",
                     "--target rv32emc_xcheriot -fshort-wchar --environment freestanding",
                     "cheriot short-wchar x/e x/m x/c x/xcheriot x/zca rve"),
    "cheriot-gnu": (RTOS.replace("c++23", "gnu++23") + " -fshort-wchar",
                    "--target rv32emc_xcheriot -fshort-wchar -std=gnu++23",
                    "cheriot hosted short-wchar gnu x/e x/m x/c x/xcheriot x/zca rve"),
    "rv32": ("--target=riscv32-unknown-linux-gnu -march=rv32imac -mabi=ilp32 " + PLAIN,
             "--target rv32imac", "linux hosted x/i x/m x/a x/c x/zca"),
    "rv32-free": ("--target=riscv32-unknown-elf -march=rv32imac -mabi=ilp32 -ffreestanding " + PLAIN,
                  "--target rv32imac --environment freestanding", "x/i x/m x/a x/c x/zca"),
    "rv32imc": ("--target=riscv32-unknown-elf -march=rv32imc -mabi=ilp32 -ffreestanding " + PLAIN,
                "--target rv32imc --environment freestanding", "x/i x/m x/c x/zca"),
    "rv32emc": ("--target=riscv32-unknown-elf -march=rv32emc -mabi=ilp32e -ffreestanding " + PLAIN,
                "--target rv32emc --environment freestanding", "x/e x/m x/c x/zca rve"),
    "rv32imafc": ("--target=riscv32-unknown-linux-gnu -march=rv32imafc -mabi=ilp32f " + PLAIN,
                  "--target rv32imafc", "linux hosted x/i x/m x/a x/f x/c x/zicsr x/zca x/zcf float-single"),
    "rv32imafc-soft": ("--target=riscv32-unknown-linux-gnu -march=rv32imafc -mabi=ilp32 " + PLAIN,
                       "--target rv32imafc --abi ilp32", "linux hosted x/i x/m x/a x/f x/c x/zicsr x/zca x/zcf"),
    "rv64": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 " + PLAIN,
             "", "64 linux hosted x/i x/m x/a x/c x/zca"),
    "rv64-free": ("--target=riscv64-unknown-elf -march=rv64imac -mabi=lp64 -ffreestanding " + PLAIN,
                  "--environment freestanding", "64 x/i x/m x/a x/c x/zca"),
    "rv64-kernel": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 -ffreestanding " + PLAIN,
                    "--environment kernel", "64 linux x/i x/m x/a x/c x/zca"),
    "rv64-gnu": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 " + PLAIN.replace("c++23", "gnu++23"),
                 "-std=gnu++23", "64 linux hosted gnu x/i x/m x/a x/c x/zca"),
    "rv64-signed": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 -fsigned-char " + PLAIN,
                    "-fsigned-char", "64 linux hosted signed-char x/i x/m x/a x/c x/zca"),
    "rv64-medany": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 -mcmodel=medany " + PLAIN,
                    "--code-model medany", "64 linux hosted medany x/i x/m x/a x/c x/zca"),
    # Crossings, so each condition is seen on more than one target.
    "cheriot-signed": (RTOS + " -fshort-wchar -fsigned-char",
                       "--target rv32emc_xcheriot -fshort-wchar -fsigned-char",
                       "cheriot hosted short-wchar signed-char x/e x/m x/c x/xcheriot x/zca rve"),
    "rv32-gnu": ("--target=riscv32-unknown-linux-gnu -march=rv32imac -mabi=ilp32 " + PLAIN.replace("c++23", "gnu++23"),
                 "--target rv32imac -std=gnu++23", "linux hosted gnu x/i x/m x/a x/c x/zca"),
    "rv32-signed": ("--target=riscv32-unknown-elf -march=rv32imac -mabi=ilp32 -ffreestanding -fsigned-char -mcmodel=medany " + PLAIN,
                    "--target rv32imac --environment freestanding -fsigned-char --code-model medany",
                    "signed-char medany x/i x/m x/a x/c x/zca"),
    "rv64-free-gnu": ("--target=riscv64-unknown-elf -march=rv64imac -mabi=lp64 -ffreestanding " + PLAIN.replace("c++23", "gnu++23"),
                      "--environment freestanding -std=gnu++23", "64 gnu x/i x/m x/a x/c x/zca"),
    "rv64-short": ("--target=riscv64-unknown-linux-gnu -march=rv64imac -mabi=lp64 -fshort-wchar " + PLAIN,
                   "-fshort-wchar", "64 linux hosted short-wchar x/i x/m x/a x/c x/zca"),
    "rv64gc-soft": ("--target=riscv64-unknown-linux-gnu -march=rv64gc -mabi=lp64 " + PLAIN,
                    "--target rv64gc --abi lp64", "64 linux hosted x/i x/m x/a x/f x/d x/c x/zicsr x/zifencei x/zca x/zcd"),
    "rv64gc": ("--target=riscv64-unknown-linux-gnu -march=rv64gc -mabi=lp64d " + PLAIN,
               "--target rv64gc", "64 linux hosted x/i x/m x/a x/f x/d x/c x/zicsr x/zifencei x/zca x/zcd float-double"),
}

# The conditions a row may name, in the order preferred; each also as `no-`.
FACTS = ["cheriot", "64", "linux", "hosted", "short-wchar", "gnu",
         "signed-char", "medany", "x/i", "x/e", "x/m", "x/a", "x/f", "x/d",
         "x/c", "x/xcheriot", "x/zca", "x/zcf", "x/zcd", "x/zicsr",
         "x/zifencei", "float-double", "float-single", "rve"]


# Identity macros overridden so Cap does not claim to be upstream CHERIoT LLVM.
IDENTITY_OVERRIDES = {
    "__VERSION__": '"Cap 0.1.0 (Clang 23.1.6 compatible)"',
    "__clang_version__": '"23.1.6 (Cap 0.1.0)"',
}


def read(path):
    rows = {}
    with open(path) as f:
        for line in f:
            line = line.rstrip("\n")
            if not line.startswith("#define "):
                continue
            rest = line[len("#define "):]
            # A function-like macro's name runs to its `)`.
            depth = 0
            i = 0
            while i < len(rest):
                c = rest[i]
                if c == "(":
                    depth += 1
                elif c == ")":
                    depth -= 1
                elif c == " " and depth == 0:
                    break
                i += 1
            name = rest[:i]
            rows[name] = IDENTITY_OVERRIDES.get(name, rest[i + 1:])
    return rows


def candidates(sources, rtos):
    """Every (kind, name) the probe asks: the oracle's own lists and what
    the RTOS's sources ask."""
    names = set()
    text = open(os.path.join(sources, "Features.def")).read()
    for kind, name in re.findall(r"^(FEATURE|EXTENSION)\((\w+)", text, re.M):
        names.add(("feature", name))
        names.add(("extension", name))
    for path in sorted(os.listdir(sources)):
        if path.startswith("Builtins") and (path.endswith(".td") or path.endswith(".def")):
            text = open(os.path.join(sources, path)).read()
            for name in re.findall(r'"(__\w+)"', text) + re.findall(r"BUILTIN\((\w+)", text):
                names.add(("builtin", name))
    text = open(os.path.join(sources, "TokenKinds.def")).read()
    for word in re.findall(r"^\w+\(\s*(\w+)", text, re.M):
        names.add(("identifier", word))
        if word.startswith("__"):
            names.add(("builtin", word))
    for word in re.findall(r'ALIAS\("(\w+)"', text):
        names.add(("identifier", word))
    text = open(os.path.join(sources, "Attr.td")).read()
    for kind, first, second in re.findall(r'\b(GNU|GCC|Clang|Declspec|CXX11|C23)<"([^"]*)"(?:\s*,\s*"([^"]*)")?', text):
        if kind in ("GNU", "GCC", "Clang"):
            names.add(("attribute", first))
        if kind == "GCC":
            names.add(("cpp-attribute", "gnu::" + first))
        if kind == "Clang":
            names.add(("cpp-attribute", "clang::" + first))
        if kind == "Declspec":
            names.add(("declspec-attribute", first))
        if kind == "CXX11":
            names.add(("cpp-attribute", (first + "::" if first else "") + second))
    asked = r"\b(__has_(?:feature|extension|builtin|attribute|cpp_attribute|declspec_attribute)|__is_identifier|__has_keyword)\(\s*([\w:]+)\s*\)"
    for root, _, files in os.walk(rtos):
        for f in files:
            try:
                text = open(os.path.join(root, f), errors="replace").read()
            except OSError:
                continue
            for op, name in re.findall(asked, text):
                kind = {"__has_keyword": "identifier", "__is_identifier": "identifier"}.get(op, op[len("__has_"):].replace("_", "-"))
                if kind in OPERATORS:
                    names.add((kind, name))
    return sorted(n for n in names if re.fullmatch(r"\w+(::\w+)?", n[1]))


def oracle(clang, sources, rtos):
    with open(PROBE, "w") as f:
        for kind, name in candidates(sources, rtos):
            f.write('cap_probe "%s" "%s" %s(%s)\n' % (kind, name, OPERATORS[kind], name))
    for name, (flags, _, _) in CONFIGS.items():
        out = subprocess.run([clang] + flags.split() + ["-dM", "-E", "-x", "c++", "/dev/null"],
                             check=True, capture_output=True, text=True).stdout
        with open(os.path.join(HERE, name + ".dm"), "w") as f:
            f.write("".join(sorted(out.splitlines(True))))
        out = subprocess.run([clang] + flags.split() + ["-w", "-P", "-E", "-x", "c++", PROBE],
                             capture_output=True, text=True).stdout
        with open(os.path.join(HERE, name + ".has"), "w") as f:
            f.write("".join(answers(out)))


def answers(out):
    """The probe's output as `KIND NAME VALUE` lines, those not 0 (for
    `identifier`, those 0: the keywords)."""
    lines = []
    for line in out.splitlines():
        m = re.match(r'cap_probe "([\w-]+)" "([^"]*)" (\d+)L?$', line.strip())
        if not m:
            continue
        kind, name, value = m.groups()
        if (value == "0") != (kind == "identifier"):
            continue
        lines.append("%s %s %s\n" % (kind, bare(kind, name), value))
    return sorted(set(lines))


def bare(kind, name):
    """A name as cap-lang-cc looks it up (condition.rs `cpp_has`): a
    feature's or attribute's `__NAME__` is `NAME`, a scope's `_Clang`
    `clang`."""
    if kind in ("builtin", "identifier"):
        return name
    parts = name.split("::")
    for i, part in enumerate(parts):
        if len(part) > 4 and part.startswith("__") and part.endswith("__"):
            parts[i] = part[2:-2]
    if parts[0] == "_Clang":
        parts[0] = "clang"
    return "::".join(parts)


def read_has(path):
    rows = {}
    with open(path) as f:
        for line in f:
            kind, name, value = line.split()
            rows[kind + " " + name] = value
    return rows


def holds(literal, facts):
    if literal.startswith("no-"):
        return literal[3:] not in facts
    return literal in facts


def quote(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def rows(lists, head):
    """The table rows giving each configuration exactly its list."""
    facts = {n: set(CONFIGS[n][2].split()) for n in CONFIGS}
    literals = []
    for f in FACTS:
        literals += [f, "no-" + f]
    names = list(CONFIGS)
    # Every conjunction of up to three conditions, as the set of
    # configurations it holds in (a bit each), fewest conditions first.
    combos = []
    seen = set()
    for size in range(0, 4):
        for combo in itertools.combinations(literals, size):
            mask = 0
            for i, n in enumerate(names):
                if all(holds(l, facts[n]) for l in combo):
                    mask |= 1 << i
            if mask and mask not in seen:
                seen.add(mask)
                combos.append((mask, combo))
    pairs = {}
    for n, rows in lists.items():
        for k, v in rows.items():
            pairs[(k, v)] = pairs.get((k, v), 0) | (1 << names.index(n))
    out = []
    for (k, v) in sorted(pairs):
        want = pairs[(k, v)]
        # One conjunction picking out exactly the configurations whose list
        # has the pair; failing that, the fewest such rows (each true only
        # where the oracle has it) covering them, an `or`.
        chosen = None
        # `__riscv_X` is the extension X's where that fits.
        own = "x/" + k[len("__riscv_"):] if k.startswith("__riscv_") else ""
        if own in FACTS and all(holds(own, facts[n]) == bool(want >> i & 1) for i, n in enumerate(names)):
            chosen = [(own,)]
        inside = [c for c in combos if c[0] & ~want == 0]
        for rows in range(1, 4 if chosen is None else 1):
            best = None
            for group in itertools.combinations(inside, rows):
                union = 0
                for c in group:
                    union |= c[0]
                if union == want:
                    cost = sum(len(c[1]) for c in group)
                    if best is None or cost < best[0]:
                        best = (cost, [c[1] for c in group])
            if best is not None:
                chosen = best[1]
                break
        if chosen is None:
            sys.exit("no conditions pick out %s %s" % (k, v))
        for found in chosen:
            conds = " ".join(":" + l for l in found)
            if head is None:
                kind, name = k.split(" ", 1)
                out.append("(%s %s [%s] %s)\n" % (kind, quote(name), conds, v))
            else:
                out.append("(%s %s [%s] %s)\n" % (head, quote(k), conds, quote(v)))
    return out


def tables():
    with open(TABLE, "w") as f:
        f.write(HEADER)
        f.writelines(rows({n: read(os.path.join(HERE, n + ".dm")) for n in CONFIGS}, "define"))
    with open(HAS, "w") as f:
        f.write(HAS_HEADER)
        f.writelines(rows({n: read_has(os.path.join(HERE, n + ".has")) for n in CONFIGS}, None))



def compare(name, want, got, rc):
    missing = sorted(k for k in want if k not in got)
    extra = sorted(k for k in got if k not in want)
    differ = sorted(k for k in want if k in got and got[k] != want[k])
    if missing or extra or differ or rc != 0:
        print("%s: %d missing, %d extra, %d differ (rc %d)" % (name, len(missing), len(extra), len(differ), rc))
        for k in missing[:20]:
            print("  - %s %s" % (k, want[k]))
        for k in extra[:20]:
            print("  + %s %s" % (k, got[k]))
        for k in differ[:20]:
            print("  ~ %s: %s, oracle %s" % (k, got[k], want[k]))
        return 1
    print("%s: same (%d)" % (name, len(want)))
    return 0


def check(cap, scratch):
    bad = 0
    for name, (_, flags, _) in CONFIGS.items():
        out = subprocess.run([cap, "--language", "c++"] + flags.split() + ["-E", "-dM"],
                             stdin=subprocess.DEVNULL, capture_output=True, text=True)
        path = os.path.join(scratch, "cap-" + name + ".dm")
        with open(path, "w") as f:
            f.write(out.stdout)
        bad += compare(name, read(os.path.join(HERE, name + ".dm")), read(path), out.returncode)
        # Cap answers `__has_*` only in `#if`, so each probe line becomes
        # a test of the oracle's answer, written out where Cap differs.
        want = read_has(os.path.join(HERE, name + ".has"))
        path = os.path.join(scratch, "probe-" + name + ".cc")
        with open(path, "w") as f:
            for line in open(PROBE):
                m = re.match(r'cap_probe "([\w-]+)" "([^"]*)" (.*)$', line.strip())
                kind, asked, expression = m.groups()
                value = want.get(kind + " " + bare(kind, asked), "1" if kind == "identifier" else "0")
                f.write('#if %s != %s\ncap_differs "%s" "%s" %s\n#endif\n' % (expression, value, kind, asked, value))
        out = subprocess.run([cap, "--language", "c++"] + flags.split() + ["-E", path],
                             stdin=subprocess.DEVNULL, capture_output=True, text=True)
        differ = [l for l in out.stdout.splitlines() if l.startswith("cap_differs")]
        if differ or out.returncode != 0:
            bad += 1
            print("%s (has): %d differ (rc %d) %s" % (name, len(differ), out.returncode, out.stderr[:300]))
            for l in differ[:20]:
                print("  ~ " + l)
        else:
            print("%s (has): same (%d asked)" % (name, len(want)))
    return bad


HEADER = """;; Cap's C++ predefined macros (add-cap-cpp-rtos round 26; the lead's
;; round-25 answer 3): what the CHERIoT clang oracle defines for each target,
;; so a difference is an ABI or library decision that follows clang.
;;
;; Written by tables/cpp/oracle/oracle.py `tables` from the oracle's lists
;; saved beside it (one CONFIG.dm per configuration); `oracle.py check`
;; compares cap-lang-cc's `-E -dM` with them. Do not edit by hand.
;;
;; One row a line, read as text by cap-lang-cc preprocess/predefined.rs:
;; (define NAME [CONDITION ...] VALUE)
;;   NAME and VALUE are strings (`\\"` and `\\\\` escaped); NAME may be a
;;   function-like macro's `NAME(PARAMETERS)`.
;;   The row is defined where every condition holds:
;;     :cheriot       CHERIoT, capabilities in hardware, purecap
;;     :64            a 64-bit ABI (LP64)
;;     :linux         hosted or kernel, not CHERIoT (clang's linux-gnu triple)
;;     :hosted        `--environment hosted` (clang without -ffreestanding)
;;     :short-wchar   -fshort-wchar
;;     :gnu           -std=gnu++23
;;     :signed-char   -fsigned-char
;;     :medany        --code-model medany
;;     :float-double  :float-single  the ABI passes floats in registers
;;     :rve           an embedded (RV32E) ABI
;;     :x/NAME        the ISA has extension NAME
;;   and `:no-X` where X does not. When two rows of one name both hold (a
;;   target no configuration covers), the first is taken.
;;   `-D`, `-U`, `--compartment` and `--clang-version`/`--gcc-version` are
;;   applied after the table.
"""

HAS_HEADER = """;; Cap's C++ `__has_*` answers (add-cap-cpp-rtos round 26; the lead's
;; round-25 answer 3): what the CHERIoT clang oracle answers for each target.
;;
;; Written by tables/cpp/oracle/oracle.py `tables` from the oracle's answers
;; saved beside it (one CONFIG.has per configuration, to the probe.txt
;; there: every name the oracle's sources and the RTOS's headers ask about);
;; `oracle.py check` compares cap-lang-cc's answers with them. Do not edit
;; by hand.
;;
;; One row a line, read as text by cap-lang-cc preprocess/condition.rs:
;; (KIND NAME [CONDITION ...] VALUE)
;;   KIND is the operator: feature (__has_feature), extension
;;   (__has_extension), builtin (__has_builtin), attribute
;;   (__has_attribute), cpp-attribute (__has_cpp_attribute, NAME may be
;;   `SCOPE::NAME`), declspec-attribute (__has_declspec_attribute) or
;;   identifier (__is_identifier: the rows are the keywords, VALUE 0).
;;   An attribute's NAME is without `__` wrapping, as clang compares it.
;;   The conditions are predefines.lisp's. A name with no row whose
;;   conditions hold answers 0 (__is_identifier: 1).
"""

if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "oracle" and len(sys.argv) == 5:
        oracle(sys.argv[2], sys.argv[3], sys.argv[4])
    elif what == "tables":
        tables()
    elif what == "check" and len(sys.argv) == 4:
        sys.exit(1 if check(sys.argv[2], sys.argv[3]) else 0)
    else:
        sys.exit(__doc__)
