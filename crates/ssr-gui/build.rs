//! macOS: ScreenCaptureKit's Swift bridge asks for
//! `@rpath/libswift_Concurrency.dylib`. Without the folder where the system
//! has it, the program stops before it starts.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    }
}
