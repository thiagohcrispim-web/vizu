//! Fonte: Vizu.cpp 1831-2393 (menu circular do Alt, VizuAlt). Dono: D.
use vizu_core::{error::Res, not_ported};
use windows::Win32::Foundation::HWND;

/// Na abertura: cria a janela escondida, com WS_EX_LAYERED.
pub fn create() -> Res<()> { pending!("radial::create"); Ok(()) }
pub fn window() -> Option<HWND> { None }
/// Alt segurado: usa a seleção de app::file_list(); sem seleção, os atalhos de programas (ShowAltPopup).
pub fn show() -> Res<()> { Err(not_ported!("radial::show")) }
/// "/ring": o menu no cursor para batches::files().
pub fn show_files() -> Res<()> { Err(not_ported!("radial::show_files")) }
pub fn hide() {}
