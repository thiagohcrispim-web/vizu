//! Fonte: Vizu.cpp 2895-3038, 3189-3775, 3777-5250 (Configurações: VizuSettings e VizuDim). Pode virar pasta settings/. Dono: C.
use vizu_core::{error::Res, not_ported};
use windows::Win32::Foundation::HWND;

pub fn open() -> Res<()> { Err(not_ported!("settings::open")) }
/// Direto na página da ilha.
pub fn open_island() -> Res<()> { Err(not_ported!("settings::open_island")) }
pub fn close() {}
/// A janela, se estiver aberta (o tema aplica o vidro nela).
pub fn window() -> Option<HWND> { None }
/// Selo "Salvo" no canto das Configurações (SetToast).
pub fn saved(_text: &str) { pending!("settings::saved"); }
