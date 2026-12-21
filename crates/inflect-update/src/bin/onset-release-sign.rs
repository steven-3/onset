//! Dev-only Ed25519 manifest signing and verification tool for Onset releases.
//! Uses the same implementation as `inflect-update`. Not shipped in `inflect` CLI or the app.

use inflect_update::{
    RELEASE_PUBLIC_KEY_B64, decode_signing_key, decode_verifying_key, encode_signature,
    encode_signing_key, encode_verifying_key, generate_keypair, sign_bytes, verify_bytes,
};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("onset-release-sign: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let Some(cmd) = args.next() else {
        return Err(usage());
    };
    let rest: Vec<String> = args.collect();
    match cmd.as_str() {
        "keygen" => cmd_keygen(&rest),
        "sign" => cmd_sign(&rest),
        "verify" => cmd_verify(&rest),
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown subcommand '{other}'\n{}", usage())),
    }
}

fn usage() -> String {
    "usage:\n  onset-release-sign keygen [--out-seed <path>] [--out-pub <path>]\n  onset-release-sign sign <file> [--key-file <path>] [--out <sig_path>]\n  onset-release-sign verify <file> [--sig <sig_path>] [--pub-key <b64> | --pub-key-file <path>]"
        .to_owned()
}

fn cmd_keygen(args: &[String]) -> Result<(), String> {
    let mut out_seed: Option<PathBuf> = None;
    let mut out_pub: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-seed" => {
                i += 1;
                out_seed = Some(PathBuf::from(args.get(i).ok_or("--out-seed needs a path")?));
            }
            "--out-pub" => {
                i += 1;
                out_pub = Some(PathBuf::from(args.get(i).ok_or("--out-pub needs a path")?));
            }
            other => return Err(format!("unexpected argument '{other}'")),
        }
        i += 1;
    }

    let (signing, verifying) = generate_keypair().map_err(|e| e.to_string())?;
    let seed_b64 = encode_signing_key(&signing);
    let pub_b64 = encode_verifying_key(&verifying);

    if let Some(path) = out_seed {
        write_private_file(&path, &format!("{seed_b64}\n"))?;
    } else {
        println!("seed={seed_b64}");
    }

    if let Some(path) = out_pub {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        fs::write(&path, format!("{pub_b64}\n"))
            .map_err(|e| format!("write {}: {e}", path.display()))?;
    }

    println!("public_key={pub_b64}");
    Ok(())
}

fn cmd_sign(args: &[String]) -> Result<(), String> {
    let mut file: Option<PathBuf> = None;
    let mut key_file: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--key-file" => {
                i += 1;
                key_file = Some(PathBuf::from(args.get(i).ok_or("--key-file needs a path")?));
            }
            "--out" => {
                i += 1;
                out_path = Some(PathBuf::from(args.get(i).ok_or("--out needs a path")?));
            }
            arg if arg.starts_with('-') => return Err(format!("unknown flag '{arg}'")),
            arg => {
                if file.is_some() {
                    return Err(format!("unexpected extra file '{arg}'"));
                }
                file = Some(PathBuf::from(arg));
            }
        }
        i += 1;
    }

    let file = file.ok_or_else(|| format!("sign requires <file>\n{}", usage()))?;
    let seed_b64 = if let Some(path) = key_file {
        fs::read_to_string(&path).map_err(|e| format!("read key file {}: {e}", path.display()))?
    } else {
        env::var("ONSET_RELEASE_SIGNING_KEY").map_err(|_| {
            "missing signing key: pass --key-file <path> or set ONSET_RELEASE_SIGNING_KEY"
                .to_owned()
        })?
    };

    let signing = decode_signing_key(&seed_b64).map_err(|e| e.to_string())?;
    let bytes = fs::read(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
    let sig = sign_bytes(&signing, &bytes);
    let sig_b64 = encode_signature(&sig);

    let sig_dest = out_path.unwrap_or_else(|| default_sig_path(&file));
    fs::write(&sig_dest, format!("{sig_b64}\n"))
        .map_err(|e| format!("write {}: {e}", sig_dest.display()))?;
    println!("signed {} -> {}", file.display(), sig_dest.display());
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let mut file: Option<PathBuf> = None;
    let mut sig_path: Option<PathBuf> = None;
    let mut pub_key: Option<String> = None;
    let mut pub_key_file: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sig" => {
                i += 1;
                sig_path = Some(PathBuf::from(args.get(i).ok_or("--sig needs a path")?));
            }
            "--pub-key" => {
                i += 1;
                pub_key = Some(args.get(i).ok_or("--pub-key needs a base64 key")?.clone());
            }
            "--pub-key-file" => {
                i += 1;
                pub_key_file = Some(PathBuf::from(
                    args.get(i).ok_or("--pub-key-file needs a path")?,
                ));
            }
            arg if arg.starts_with('-') => return Err(format!("unknown flag '{arg}'")),
            arg => {
                if file.is_some() {
                    return Err(format!("unexpected extra file '{arg}'"));
                }
                file = Some(PathBuf::from(arg));
            }
        }
        i += 1;
    }

    let file = file.ok_or_else(|| format!("verify requires <file>\n{}", usage()))?;
    let sig_path = sig_path.unwrap_or_else(|| default_sig_path(&file));
    let key_b64 = match (pub_key, pub_key_file) {
        (Some(_), Some(_)) => {
            return Err("pass either --pub-key or --pub-key-file, not both".to_owned());
        }
        (Some(k), None) => k,
        (None, Some(path)) => {
            fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?
        }
        (None, None) => RELEASE_PUBLIC_KEY_B64.to_owned(),
    };

    let verifying = decode_verifying_key(&key_b64).map_err(|e| e.to_string())?;
    let bytes = fs::read(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
    let sig_b64 =
        fs::read_to_string(&sig_path).map_err(|e| format!("read {}: {e}", sig_path.display()))?;

    verify_bytes(&verifying, &bytes, &sig_b64).map_err(|e| e.to_string())?;
    println!("verified {}", file.display());
    Ok(())
}

fn default_sig_path(file: &Path) -> PathBuf {
    let mut os = file.as_os_str().to_os_string();
    os.push(".sig");
    PathBuf::from(os)
}

fn write_private_file(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?;
    file.write_all(contents.as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    file.sync_all()
        .map_err(|e| format!("sync {}: {e}", path.display()))?;
    Ok(())
}
