//! `blood/proof/tool/tool.blood` in Rust, with the network code that Onset has today.
use std::io::{Read, Write};
use std::time::Instant;
use ureq::tls::{RootCerts, TlsConfig};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("get") => get(&args[1]),
        Some("echo") => echo(),
        _ => std::process::exit(2),
    }
}

/// The settings of `build_agent` in `crates/inflect-llm/src/http.rs`.
fn get(url: &str) {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(true)
        .max_redirects(0)
        .tls_config(tls)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    for _ in 0..2 {
        let began = Instant::now();
        let mut answer = agent.get(url).call().expect("an answer");
        let body = answer.body_mut().read_to_vec().expect("a body");
        println!(
            "{}, {} bytes, {} ms",
            answer.status().as_u16(),
            body.len(),
            began.elapsed().as_millis()
        );
    }
}

fn echo() {
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut length = [0; 4];
    while input.read_exact(&mut length).is_ok() {
        let mut frame = vec![0; u32::from_le_bytes(length) as usize];
        input.read_exact(&mut frame).expect("a whole frame");
        output
            .write_all(&length)
            .and_then(|()| output.write_all(&frame))
            .and_then(|()| output.flush())
            .expect("a reader");
    }
}
