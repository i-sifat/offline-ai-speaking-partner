//! Minimal stage check for llama-cpp-2 backend init (Phase 2.2 debug).

fn main() {
    eprintln!("stage: before backend init");
    let backend = llama_cpp_2::llama_backend::LlamaBackend::init().expect("backend init");
    eprintln!("stage: backend ready");
    let devices = llama_cpp_2::list_llama_ggml_backend_devices();
    let _ = &backend;
    eprintln!("stage: {} devices", devices.len());
    for (i, dev) in devices.iter().enumerate() {
        eprintln!("  device {i}: {} ({:?})", dev.name, dev.device_type);
    }
    eprintln!("mmap supported: {}", llama_cpp_2::mmap_supported());
}
