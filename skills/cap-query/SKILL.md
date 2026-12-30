---
name: cap-query
description: Query CAP .facts streams and .build.lisp manifests with cap-query to triage callee blame, unsafe regions, origins, compilation units, and perform AST edits.
---

# Cap Relational Query Skill (`cap-query`)

Use this skill when inspecting `.facts` streams, auditing whole-tree build manifests (`<output>.build.lisp`), triaging safety blame hotspots, or running structured edits over Cap LISP sources.

## Command Invocation

```bash
# Query one or more .facts files directly
cap-query build.facts '(select [id tool target command] {:from compilation})'

# Generate whole-tree <stem>.facts first, then query beside .build.lisp
cap-infer --manifest prog.build.lisp
cap-query --manifest prog.build.lisp '(select [callee count tier] {:from callee_blame})'

# Query or dry-run edits against Cap LISP source files
cap-query --source main.lisp --dry-run '(select [id head atom] {:from node, :limit 20})'

# Apply machine-readable diagnostic fixes
cap-query --source main.lisp --fix diags.lisp
```

## Query Syntax

`cap-query` uses a map-clause `select` form (never positional Datalog `(rel a b c)`):

```clojure
(select [columns]
  {:from relation,
   :join [rel1 rel2],
   :where cond,
   :group-by [columns],
   :order-by [col :desc],
   :limit n})
```

### Supported Clauses and Operators

- **Projections:** column names (`id`, `callee`) and aggregates `(count col)`, `(sum col)`, `(min col)`, `(max col)`.
- **Predicates in `:where`:** `(eq a b)`, `(ne a b)`, `(lt a b)`, `(le a b)`, `(gt a b)`, `(ge a b)`, `(and ...)`, `(or ...)`, `(not ...)`, `(contains s substr)`.
- **Ordering:** `:order-by col` (ascending) or `:order-by [col :desc]`.
- **Views:** `(view name [cols] (select ...))` can be defined and joined in subsequent statements.
- **Form matching:** `(match form '(head ?a ?b))` matches structural LISP forms.

## Core Relations (`tables/relations.lisp`)

| Relation | Columns | Use |
| --- | --- | --- |
| `compilation` | `[id tool version target command]` | Audit exact compiler/linker invocations and targets across `--facts-dir`. |
| `file` | `[id path length hash]` | Map file IDs to source paths and hashes. |
| `origin` | `[unit id kind parent file start end name]` | Track source-to-IR provenance through lowering and optimisation. |
| `node_origin` | `[unit node origin role]` | Join IR nodes back to original source spans. |
| `calls` | `[unit caller callee node]` | Inspect static call graphs. |
| `verdict` | `[unit node function kind verdict reason]` | Inspect per-site spatial/temporal/RAII inference verdicts. |
| `infer_finding` | `[unit file line function domain kind severity verdict enforced_by subject detail action]` | Query unified `cap-infer --report` findings across spatial, temporal, RAII, concurrency, and purecap domains. |
| `unsafe_region` | `[unit node function ignores]` | List all `(unsafe {:ignore ...})` regions across a build. |
| `callee_blame` | `[unit callee count tier]` | Rank external/internal callees causing unproven safety findings. |
| `reachability_tier` | `[unit node function tier]` | Inspect reachability tiers from attack-surface `--roots`. |
| `compartment` | `[unit name kind code_start code_size data_start data_size mmio_caps]` | Inspect CHERIoT compartment layout and MMIO grants. |
| `thread_stack` | `[unit thread compartment entry stack_size trusted_stack_frames]` | Audit thread stack and trusted-stack budgets. |
| `section_digest` | `[unit stage section size sha256]` | Compare pre-link vs post-link ELF section SHA-256 digests. |
| `rule_fired` | `[unit node rule table]` | Trace which `cap-opt` rewrite rules fired on which nodes. |
| `insn` | `[unit node object section offset]` | Map IR nodes to emitted machine-code offsets. |

## Practical Triage Recipes

### Generate Facts During Compilation

```bash
cap-compat-gcc --facts-dir build/facts --ignore-temporal --ignore-spatial -c main.c -o main.o
cap-infer --manifest prog.build.lisp --facts prog.facts
```

### Rank Top Blame Callees

```bash
cap-query --manifest prog.build.lisp \
  '(select [callee count tier] {:from callee_blame, :order-by [count :desc], :limit 20})'
```

### Count Unsafe Regions Per Function

```bash
cap-query prog.facts \
  '(select [function (count node)] {:from unsafe_region, :group-by [function], :order-by function})'
```

### Query Purecap Porting Hazards (`infer_finding`)

```bash
cap-infer --manifest prog.build.lisp --report purecap --facts prog.facts
cap-query prog.facts \
  '(select [file line function kind action] {:from infer_finding, :where (eq domain purecap)})'
```

### Inspect Optimisation Rules Fired (`cap-opt --facts`)

```bash
cap-opt --target rv64imac --facts opt.facts main.lisp -o main.opt.lisp
cap-query opt.facts \
  '(select [name (count id)] {:from origin, :where (eq kind rule), :group-by [name]})'
```

### Verify Every TU Target in a Multi-File Build

```bash
cap-query build/facts/*.facts \
  '(select [id tool target] {:from compilation, :order-by id})'
```
