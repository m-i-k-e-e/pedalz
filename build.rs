// Compiles the miniaudio shim. miniaudio dlopen()s PulseAudio / ALSA / JACK at runtime,
// so no audio development packages are required to build.
fn main() {
    cc::Build::new()
        .file("csrc/audio_shim.c")
        .include("csrc")
        .opt_level(2)
        .warnings(false)
        .compile("mt2audio");
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rerun-if-changed=csrc/audio_shim.c");
}
