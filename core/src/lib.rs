//! Platform-independent core for the standalone offline AI speaking partner.
//!
//! The core owns conversation logic, model registry semantics, pronunciation
//! feedback selection, prosody DSP, and local persistence contracts. It has
//! no Android, desktop-audio, network, or inference-runtime dependencies:
//! concrete engines (sherpa-onnx, llama.cpp, ONNX Runtime) are injected
//! behind the traits in [`engines`]. This keeps the core testable with fake
//! engines on any host, including CI machines without model files.

pub mod config;
pub mod conversation;
pub mod engines;
pub mod events;
pub mod models;
pub mod pronunciation;
pub mod prosody;
pub mod store;
