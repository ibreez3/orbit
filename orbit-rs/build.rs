use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=cbindgen.toml");
    println!("cargo:rerun-if-changed=include/orbit.h");
    println!("cargo:rerun-if-env-changed=ORBIT_SKIP_CBINDGEN_WRITE");
    println!("cargo:rerun-if-env-changed=ORBIT_CHECK_CBINDGEN");

    let crate_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
    let config = cbindgen::Config::from_file("cbindgen.toml")
        .expect("failed to load orbit-rs/cbindgen.toml");

    let bindings = cbindgen::Builder::new()
        .with_crate(crate_dir.clone())
        .with_config(config)
        .generate()
        .expect("cbindgen failed to generate orbit.h");

    let tracked_path = PathBuf::from(&crate_dir).join("include").join("orbit.h");

    if env::var("ORBIT_CHECK_CBINDGEN").as_deref() == Ok("1") {
        let out_path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set")).join("orbit.h");
        bindings.write_to_file(&out_path);
        let generated = fs::read_to_string(&out_path)
            .expect("failed to read generated orbit.h")
            .replace("\r\n", "\n");
        let tracked = fs::read_to_string(&tracked_path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if generated != tracked {
            panic!(
                "orbit-rs/include/orbit.h is out of date with Rust FFI exports. Run `./scripts/build-rust.sh` to regenerate it."
            );
        }
        return;
    }

    if env::var("ORBIT_SKIP_CBINDGEN_WRITE").as_deref() == Ok("1") {
        let out_path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set")).join("orbit.h");
        bindings.write_to_file(&out_path);
        return;
    }

    bindings.write_to_file(&tracked_path);
}
