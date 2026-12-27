//! Gives the Rust modules and their Blood ports the same input, names every kind of difference with
//! its shortest input, and ends with an error when there is one. The Rust side is the crates the
//! app is built from, not a copy. `blood/AGENTS.md` says how to add a case.
//!
//! `onset-blood-compare [MODULE...]`: all modules, or those whose name starts with one of these.
//! `ONSET_BLOOD_LIB` names the library with the Blood side, so that a change there needs no new build
//! here. One alone gives the best times.

// Not every kind of case is in use at any time.
#[allow(dead_code)]
mod table;
#[allow(dead_code)]
mod texts;
#[allow(dead_code)]
mod wire;

use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// This Mac has other work to do beside this.
const AT_ONCE: usize = 4;

/// One module, in this process.
fn run_one(name: &str) -> ExitCode {
    let (name, cases) = MODULES.iter().find(|module| module.0 == name).unwrap();
    table::report_crashes();
    let mut module = table::Module::new(name);
    cases(&mut module);
    if module.wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, name] = &wanted[..]
        && flag == "--one"
    {
        return run_one(name);
    }
    let names: Vec<&str> = MODULES
        .iter()
        .map(|module| module.0)
        .filter(|name| wanted.is_empty() || wanted.iter().any(|start| name.starts_with(start)))
        .collect();
    println!(
        "{:<48} {:>9} {:>7} {:>10} {:>10}",
        "case", "inputs", "differ", "Rust", "Blood"
    );
    // Each in a process of its own, so that a crash ends one module and not the others.
    let next = AtomicUsize::new(0);
    let failed: Vec<&str> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..AT_ONCE)
            .map(|_| {
                scope.spawn(|| {
                    let mut failed = Vec::new();
                    while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let ran = Command::new(std::env::current_exe().unwrap())
                            .args(["--one", name])
                            .output()
                            .unwrap();
                        print!(
                            "{}{}",
                            String::from_utf8_lossy(&ran.stdout),
                            String::from_utf8_lossy(&ran.stderr)
                        );
                        if !ran.status.success() {
                            failed.push(*name);
                        }
                    }
                    failed
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    if names.is_empty() {
        println!("no module has such a name");
    } else if failed.is_empty() {
        println!("{} modules, no difference", names.len());
        return ExitCode::SUCCESS;
    } else {
        println!(
            "{} modules, these differ: {}",
            names.len(),
            failed.join(", ")
        );
    }
    ExitCode::FAILURE
}
