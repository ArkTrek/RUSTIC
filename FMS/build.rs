use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/rustic.ico");
    println!("cargo:rerun-if-changed=assets/rustic.rc");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let res_obj = out_dir.join("rustic_res.o");

        let status = Command::new("windres")
            .args([
                "assets/rustic.rc",
                "-O",
                "coff",
                "-o",
                res_obj.to_str().expect("invalid OUT_DIR path"),
            ])
            .status()
            .expect("failed to run windres");

        assert!(status.success(), "windres failed to compile rustic.rc");
        println!("cargo:rustc-link-arg={}", res_obj.display());
    }
}
