//! Fonte: IslandFiles.inc.h (soltar e guardar arquivos na ilha). Dono: B.
use vizu_core::reg::read_bool;

/// A ilha aceita arquivos arrastados.
pub fn receives() -> bool { read_bool("IslandDrop", true) }
