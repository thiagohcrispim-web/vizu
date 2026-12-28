//! Fonte: Clipboard.inc.h (VizuClipListen e a janela do histórico). Dono: C.
use vizu_core::{config::lite, error::Res, not_ported, reg::read_bool};

pub fn on() -> bool { !lite() && read_bool("ClipOn", false) }
/// Liga ou desliga a escuta conforme o ajuste.
pub fn sync() { if on() { pending!("clipboard::sync"); } }
/// Grava o que falta e fecha.
pub fn shutdown() { if on() { pending!("clipboard::shutdown"); } }
/// Redesenha a janela do histórico, se estiver aberta.
pub fn repaint() {}
pub fn open() -> Res<()> { Err(not_ported!("clipboard::open")) }
