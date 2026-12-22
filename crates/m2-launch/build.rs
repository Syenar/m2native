//! Exports the Rust target triple this crate is built for as `M2_TARGET`. The updater
//! uses it to pick the release asset for the running build (`m2native-<target>.zip`
//! or `.tar.gz`) and to check that an install's manifest belongs to this build.

fn main() {
    let target = std::env::var("TARGET").expect("cargo sets TARGET for build scripts");
    println!("cargo:rustc-env=M2_TARGET={target}");
    println!("cargo:rerun-if-changed=build.rs");
}
