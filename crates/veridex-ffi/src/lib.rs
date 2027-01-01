//! Shared VERIDEX mobile engine (`veridex-core` + `veridex-vision` + `veridex-sync`)
//! and panic-safe Android JNI bridge.

pub mod engine;
#[cfg(target_os = "android")]
pub mod jni_bridge;

pub use engine::VeridexMobileEngine;
