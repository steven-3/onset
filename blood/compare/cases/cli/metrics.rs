use crate::table::Module;
use serde_json::{Value, json};
use std::fs;

#[allow(dead_code)]
#[path = "../../../../crates/inflect-cli/src/metrics.rs"]
mod rust;

/// Two moments of one process are never quite the same.
fn close(a: &Value, b: &Value) -> bool {
    let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
    (a - b).abs() <= 0.1 * a.max(b)
}

pub fn cases(module: &mut Module) {
    module.case("megabytes", [0_u64, 1, 1 << 20, 123_456_789, u64::MAX], |&bytes| rust::bytes_to_mb(bytes));
    module.case("machine", [true], |_| rust::collect_machine_metadata());
    let folder = crate::engine_storage::temporary("metrics");
    fs::create_dir_all(&folder).unwrap();
    let mut files = vec![folder.join("not there"), folder.clone()];
    for size in [0, 1, 65_535, 65_536, 3_000_001] {
        let path = folder.join(size.to_string());
        fs::write(&path, vec![b'x'; size]).unwrap();
        files.push(path);
    }
    let paths: Vec<String> = files.iter().map(|path| path.display().to_string()).collect();
    module.case("sum", paths, |path| rust::sha256_file(path.as_ref()).ok());

    // `sleep` does nothing in between, so that its figures stand still.
    let mut asleep = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    module.case("process", [asleep.id(), u32::MAX], |&pid| rust::mem_for_pid(pid));
    asleep.kill().unwrap();
    asleep.wait().unwrap();

    let own: Value = serde_json::from_str(&module.answer("process", &std::process::id().to_string())).unwrap();
    let theirs = json!(rust::self_mem());
    let load: Value = serde_json::from_str(&module.answer("load", "true")).unwrap();
    let loads = json!(rust::current_load_average());
    for (blood, rust, names) in [(&own, &theirs, &["pid", "rss_bytes", "phys_footprint_bytes", "peak_phys_footprint_bytes"][..]), (&load, &loads, &["one_min", "five_min", "fifteen_min"][..])] {
        if names.iter().any(|&name| !close(&blood[name], &rust[name])) {
            println!("  other figures: {blood} for {rust}");
            module.wrong += 1;
        }
    }
    fs::remove_dir_all(&folder).unwrap();
}
