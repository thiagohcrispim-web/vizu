//! Fonte: Vizu.cpp 5463-5586 (/diag). Dono: D.
use std::path::Path;
use vizu_core::{error::Res, not_ported};

pub fn file(_p: &Path) -> Res<()> { Err(not_ported!("diagnose::file")) }
/// Diagnóstico do teclado; o registro é hotkeys::log_path().
pub fn keys() -> Res<()> { Err(not_ported!("diagnose::keys")) }
