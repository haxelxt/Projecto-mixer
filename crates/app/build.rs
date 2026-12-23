use std::{env, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=autoeq.rc");
    println!("cargo:rerun-if-changed=../../assets/rickroll.ico");
    let target = env::var("TARGET")?;
    if !target.ends_with("windows-msvc") {
        return Ok(());
    }

    let resource = PathBuf::from(env::var("OUT_DIR")?).join("autoeq.res");
    let mut rc = find_msvc_tools::find(&target, "rc.exe").unwrap_or_else(|| Command::new("rc.exe"));
    let status = rc
        .args(["/nologo", "/fo"])
        .arg(&resource)
        .arg("autoeq.rc")
        .status()?;
    if !status.success() {
        return Err(format!("Windows resource compiler failed ({status})").into());
    }
    println!("cargo:rustc-link-arg-bin=autoeq={}", resource.display());
    Ok(())
}
