// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

use crate::{cap, scratch, text};

fn run_layout(dir: &Path, name: &str, source: &str) -> (i32, String) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, source).unwrap();
    let r = cap(
        dir,
        &[
            "lint",
            "--rust",
            "--layout",
            "--message-format",
            "lisp",
            name,
        ],
    );
    (r.status.code().unwrap_or(-1), text(&r.stderr))
}

#[test]
fn layout_accepts_clean_seven_band_file_and_child_chapter_module() {
    let dir = scratch("layout-clean");
    let clean = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub mod alpha;\n\
pub mod beta;\n\
mod chapter;\n\
\n\
use cap_common::system::system::System;\n\
use crate::options::Options;\n\
use super::parent::Parent;\n\
\n\
const ALPHA: usize = 1;\n\
static FLAGS: [&[u8]; 2] = [b\"--alpha\", b\"--beta\"];\n\
const ZETA: usize = 2;\n\
\n\
struct Helper {\n\
    v: usize,\n\
}\n\
\n\
pub struct Widget {\n\
    count: usize,\n\
}\n\
\n\
impl Helper {\n\
    fn alpha(&self) -> usize { self.v }\n\
    fn beta(&self) -> usize { self.v }\n\
}\n\
\n\
impl Widget {\n\
    pub fn add(&mut self) { self.count += 1; }\n\
    pub fn new() -> Widget { Widget { count: 0 } }\n\
}\n\
\n\
pub fn make_widget() -> Widget { Widget::new() }\n\
fn helper() -> usize { ALPHA + ZETA }\n";
    let (status, err) = run_layout(&dir, "widget.rs", clean);
    assert_eq!(status, 0, "expected clean 7-band file to pass:\n{err}");

    // Child chapter module `<type_name>/<chapter>.rs` has 0 public type definitions
    // and only `impl Widget` methods; it MUST be accepted cleanly.
    let chapter = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
use super::Widget;\n\
\n\
impl Widget {\n\
    pub fn decode(&self) -> usize { self.count }\n\
    pub fn encode(&self) -> usize { self.count }\n\
}\n";
    let (status, err) = run_layout(&dir, "widget/codec.rs", chapter);
    assert_eq!(status, 0, "expected child chapter module to pass:\n{err}");

    // Dogfood on crates/cap-lint/src/layout.rs itself!
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let self_file = repo_root.join("crates/cap-lint/src/layout.rs");
    let r = cap(
        &dir,
        &[
            "lint",
            "--rust",
            "--layout",
            self_file.to_str().unwrap(),
        ],
    );
    assert_eq!(
        r.status.code(),
        Some(0),
        "cap-lint/src/layout.rs itself must pass --rust --layout:\n{}",
        text(&r.stderr)
    );
}

#[test]
fn layout_catches_band_order_and_missing_spdx_violations() {
    let dir = scratch("layout-bands");
    let no_spdx = "pub struct Foo;\n";
    let (status, err) = run_layout(&dir, "foo.rs", no_spdx);
    assert_eq!(status, 1);
    assert!(err.contains("missing Band 1 SPDX"), "{err}");

    let bad_band = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub struct Foo;\n\
const AFTER_TYPE: usize = 1;\n";
    let (status, err) = run_layout(&dir, "foo.rs", bad_band);
    assert_eq!(status, 1);
    assert!(err.contains("appears after band 5"), "{err}");

    let fn_before_impl = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub struct Foo;\n\
fn free_fn() {}\n\
impl Foo {\n\
    pub fn a(&self) {}\n\
}\n";
    let (status, err) = run_layout(&dir, "foo.rs", fn_before_impl);
    assert_eq!(status, 1);
    assert!(err.contains("appears after band 7"), "{err}");
}

#[test]
fn layout_catches_one_public_type_per_file_violations() {
    let dir = scratch("layout-one-pub-type");
    let two_types = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub struct Alpha;\n\
pub enum Beta { A }\n";
    let (status, err) = run_layout(&dir, "alpha.rs", two_types);
    assert_eq!(status, 1);
    assert!(err.contains("one-public-type"), "{err}");
    assert!(err.contains("Beta"), "{err}");

    let wrong_file = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub struct ByteStream {\n\
    at: usize,\n\
}\n";
    let (status, err) = run_layout(&dir, "cursor.rs", wrong_file);
    assert_eq!(status, 1);
    assert!(err.contains("byte_stream.rs"), "{err}");
    assert!(err.contains("cursor.rs"), "{err}");
}

#[test]
fn layout_catches_unsorted_mods_consts_types_methods_fns_and_dispatch_tables() {
    let dir = scratch("layout-unsorted");

    let bad_mod = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub mod zeta;\n\
pub mod alpha;\n";
    let (status, err) = run_layout(&dir, "lib.rs", bad_mod);
    assert_eq!(status, 1);
    assert!(err.contains("unsorted-items") && err.contains("alpha"), "{err}");

    let bad_const = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
const ZETA: usize = 1;\n\
const ALPHA: usize = 2;\n";
    let (status, err) = run_layout(&dir, "consts.rs", bad_const);
    assert_eq!(status, 1);
    assert!(err.contains("unsorted-items") && err.contains("ALPHA"), "{err}");

    let bad_type = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
struct Zebra;\n\
struct Apple;\n";
    let (status, err) = run_layout(&dir, "types.rs", bad_type);
    assert_eq!(status, 1);
    assert!(err.contains("unsorted-items") && err.contains("Apple"), "{err}");

    let bad_method = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub struct Widget;\n\
impl Widget {\n\
    pub fn zeta(&self) {}\n\
    pub fn alpha(&self) {}\n\
}\n";
    let (status, err) = run_layout(&dir, "widget.rs", bad_method);
    assert_eq!(status, 1);
    assert!(err.contains("unsorted-items") && err.contains("alpha"), "{err}");

    let bad_fn = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
pub fn zeta() {}\n\
pub fn alpha() {}\n";
    let (status, err) = run_layout(&dir, "fns.rs", bad_fn);
    assert_eq!(status, 1);
    assert!(err.contains("unsorted-items") && err.contains("alpha"), "{err}");

    let bad_dispatch = "// Copyright 3bian Limited and Contributors.\n\
// SPDX-License-Identifier: MIT\n\
\n\
static FLAGS: [&[u8]; 2] = [\n\
    b\"--rust\",\n\
    b\"--layout\",\n\
];\n";
    let (status, err) = run_layout(&dir, "flags.rs", bad_dispatch);
    assert_eq!(status, 1);
    assert!(
        err.contains("dispatch table") && err.contains("--layout"),
        "{err}"
    );
}
