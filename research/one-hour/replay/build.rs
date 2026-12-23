// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! FANG_LIBRARY=FILE: links the names of a checker in Rattle into this program (`rattle imports`). `rattle link` puts its code in afterwards.
fn main() {
    println!("cargo:rerun-if-env-changed=FANG_LIBRARY");
    println!("cargo:rustc-check-cfg=cfg(rattle)");
    if let Ok(file) = std::env::var("FANG_LIBRARY") {
        println!("cargo:rerun-if-changed={file}");
        println!("cargo:rustc-link-arg-bins={file}");
        println!("cargo:rustc-cfg=rattle");
    }
}
