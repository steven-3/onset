//! Gives `Onset.exe` its icon and version information when the target is Windows.
//!
//! Explorer, the taskbar and Task Manager show the icon. Task Manager shows FileDescription as the
//! program's name, and Onset's own focused-app lookup reads it the same way. For any other target
//! this script does nothing.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=installer/Onset.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let script = out_dir.join("onset.rc");
    let icon = manifest_dir.join("installer").join("Onset.ico");
    fs::write(&script, resource_script(&icon)).expect("write onset.rc");

    // An object or .res file named on the link line is always linked whole, so the linker cannot
    // drop the resources as unreferenced. Only the Onset.exe binary gets them.
    let compiled = match env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("gnu") => compile_with_windres(&script, &out_dir),
        Ok("msvc") => compile_with_rc(&script, &out_dir),
        other => {
            panic!("build.rs: no resource compiler for the Windows target environment {other:?}")
        }
    };
    println!("cargo:rustc-link-arg-bins={}", compiled.display());
}

/// One icon group made from every image in Onset.ico, and the version resource.
fn resource_script(icon: &Path) -> String {
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let part = |name: &str| -> u16 {
        let raw = env::var(name).expect("cargo sets the version parts");
        raw.parse().unwrap_or_else(|_| {
            panic!("build.rs: {name}={raw} does not fit a Windows version number")
        })
    };
    let numbers = format!(
        "{},{},{},0",
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH")
    );
    let icon = icon.to_str().expect("the icon path is UTF-8");
    // 0x3f is VS_FFI_FILEFLAGSMASK, 0x40004 VOS_NT_WINDOWS32 and 0x1 VFT_APP: numbers, so the
    // script needs no header. 0x409 and 1200 are US English and UTF-16.
    format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEFLAGSMASK 0x3f
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Onset"
            VALUE "FileDescription", "Onset"
            VALUE "FileVersion", "{version}"
            VALUE "ProductName", "Onset"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        icon = rc_string(icon),
        version = rc_string(&version),
    )
}

/// Escapes text for a double-quoted string in a resource script.
fn rc_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\"\"")
}

fn compile_with_windres(script: &Path, out_dir: &Path) -> PathBuf {
    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("cargo sets CARGO_CFG_TARGET_ARCH");
    let triple = if arch == "x86" {
        "i686".to_owned()
    } else {
        arch
    };
    let object = out_dir.join("onset-resources.o");
    // The cross tool first, then a native mingw-w64 install, where it has no prefix.
    for windres in [
        format!("{triple}-w64-mingw32-windres"),
        "windres".to_owned(),
    ] {
        let ran = Command::new(&windres)
            .arg("--input")
            .arg(script)
            .arg("--output")
            .arg(&object)
            .arg("--output-format=coff")
            .status();
        match ran {
            Ok(status) if status.success() => return object,
            Ok(status) => panic!(
                "build.rs: {windres} failed with {status} on {}",
                script.display()
            ),
            Err(_) => {}
        }
    }
    panic!(
        "build.rs: {triple}-w64-mingw32-windres was not found. It comes with mingw-w64: on macOS \
         `brew install mingw-w64`, on Debian or Ubuntu `apt install binutils-mingw-w64-x86-64`."
    );
}

fn compile_with_rc(script: &Path, out_dir: &Path) -> PathBuf {
    let res = out_dir.join("onset-resources.res");
    let ran = Command::new("rc.exe")
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(script)
        .status();
    match ran {
        Ok(status) if status.success() => res,
        Ok(status) => panic!(
            "build.rs: rc.exe failed with {status} on {}",
            script.display()
        ),
        Err(_) => panic!(
            "build.rs: rc.exe was not found. It comes with the Windows SDK: build from a Developer \
             Command Prompt for Visual Studio, or put the SDK's bin folder on PATH."
        ),
    }
}
