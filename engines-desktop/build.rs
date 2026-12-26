//! audio.cpp is loaded at runtime via dlopen(RTLD_DEEPBIND) from
//! `audiocpp_adapter` (see that module for why direct linking breaks
//! Vulkan registration when llama-cpp-sys is also linked). This build
//! script therefore emits no link directives; it only declares the
//! environment variables that affect the runtime search as
//! rerun triggers.

fn main() {
    println!("cargo:rerun-if-env-changed=AUDIOCPP_LIB_DIR");
    println!("cargo:rerun-if-env-changed=AUDIOCPP_LIB_PATH");
}
