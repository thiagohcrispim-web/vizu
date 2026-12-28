//! Fonte: CleanUi.inc.h (janela da Limpeza; mensagens a partir de WM_APP+60). Dono: C.
use vizu_core::{error::Res, not_ported};

pub fn open() -> Res<()> { Err(not_ported!("clean_ui::open")) }
/// Refaz o vidro com o tema novo. Sem janela aberta, não há o que fazer.
pub fn on_theme() {}
/// Encerrando o Vizu: a limpeza em andamento para entre um arquivo e outro.
pub fn close_before_quit() {}
/// Nome do programa para mostrar (CleanProgramName): "chrome.exe" vira "Google Chrome".
pub fn program_name(exe: &str) -> String { pending!("clean_ui::program_name"); exe.into() }
