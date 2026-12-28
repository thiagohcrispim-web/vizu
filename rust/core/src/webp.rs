//! Gravação de WEBP pela libwebp (FFI, já ligada pelo build.rs). Fonte: a parte de WEBP do Ops.h. Dono: A.
use crate::{dib::Dib, error::Res, not_ported};
use std::ffi::c_int;

extern "C" { fn WebPGetEncoderVersion() -> c_int; }
pub fn version() -> i32 { unsafe { WebPGetEncoderVersion() } }
/// `quality` de 0 a 1.
pub fn encode(_d: &Dib, _quality: f32) -> Res<Vec<u8>> { Err(not_ported!("webp::encode")) }

#[cfg(test)]
mod tests { #[test] fn biblioteca_ligada() { assert!(super::version() >> 16 >= 1); } }
