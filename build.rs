use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=res");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.res");
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = fs::read_dir(&kits)
        .expect("Windows SDK not found")
        .filter_map(|e| Some(e.ok()?.path().join(r"x64\rc.exe")))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    let rc = found.pop().expect("rc.exe not found");
    let status = Command::new(rc).arg("/nologo").arg("/fo").arg(&out).arg("res/app.rc").status().unwrap();
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", out.display());
    for a in ["/ENTRY:entry", "/SUBSYSTEM:WINDOWS", "/MANIFEST:NO", "/MERGE:.rdata=.text", "/MERGE:.pdata=.text", "/NODEFAULTLIB"] {
        println!("cargo:rustc-link-arg-bins={a}");
    }
}
