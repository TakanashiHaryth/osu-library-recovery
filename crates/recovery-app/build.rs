fn main() {
    #[cfg(windows)]
    {
        let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let ico_path = manifest_dir.join("../../assets/OsuRecoverLibrary.ico");
        println!("cargo:rerun-if-changed={}", ico_path.display());
        if ico_path.is_file() {
            let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
            let rc_path = out_dir.join("app.rc");
            let res_path = out_dir.join("app.o");
            let escaped = ico_path.to_string_lossy().replace('\\', "/");
            if std::fs::write(&rc_path, format!("1 ICON \"{escaped}\"\n")).is_ok() {
                let status = std::process::Command::new("windres")
                    .args([
                        rc_path.to_str().unwrap(),
                        "-O",
                        "coff",
                        "-o",
                        res_path.to_str().unwrap(),
                    ])
                    .status();
                if let Ok(s) = status {
                    if s.success() {
                        println!("cargo:rustc-link-arg={}", res_path.display());
                    }
                }
            }
        }
    }
}
