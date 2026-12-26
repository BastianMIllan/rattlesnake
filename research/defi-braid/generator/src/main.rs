// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Deterministic DeFi Braid Window v3 generator (`init` + `finalize`).
//!
//!   defi-braid-gen init <PROGRAMS_DIR> <OUT_WINDOW> [NUM_BLOCKS=64]
//!   defi-braid-gen finalize <OUT_WINDOW> <RECORD_FILE>

mod parent;
mod state;
mod workload;

use std::{env, fs, path::PathBuf, process::exit};

fn usage() -> ! {
    eprintln!(
        "usage:\n  defi-braid-gen init <PROGRAMS_DIR> <OUT_WINDOW> [NUM_BLOCKS]\n  defi-braid-gen finalize <OUT_WINDOW> <RECORD_FILE>"
    );
    exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    match args.first().map(String::as_str) {
        Some("init") if args.len() == 3 || args.len() == 4 => {
            let programs_dir = PathBuf::from(&args[1]);
            let out_window = PathBuf::from(&args[2]);
            let num_blocks: usize = args
                .get(3)
                .map_or(64, |s| s.parse().expect("NUM_BLOCKS must be an integer"));
            let work_dir = out_window.with_extension("work");
            let _ = fs::remove_dir_all(&out_window);
            let _ = fs::remove_dir_all(&work_dir);
            fs::create_dir_all(&out_window).unwrap();
            fs::create_dir_all(&work_dir).unwrap();

            let world = state::BraidWorld::new();
            let built_parent = parent::build_parent_and_accounts(
                &world,
                &here,
                &programs_dir,
                &out_window,
                &work_dir,
            );
            workload::generate_blocks(&world, &built_parent, num_blocks, &out_window);
            let _ = fs::remove_dir_all(&work_dir);
        }
        Some("finalize") if args.len() == 3 => {
            let out_window = PathBuf::from(&args[1]);
            let record_file = PathBuf::from(&args[2]);
            workload::finalize_window(&out_window, &record_file);
        }
        _ => usage(),
    }
}
