use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=glow.rc");
    println!("cargo:rerun-if-changed=glow.ico");
    let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let Some(rc) = fs::read_dir(sdk)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.exists())
        .max()
    else {
        return;
    };
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("glow.res");
    assert!(
        Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg("glow.rc")
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={}", res.display());
}
