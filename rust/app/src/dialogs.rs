//! Fonte: Vizu.cpp 2395-2555 (Redimensionar e Páginas, VizuDialog). Dono: C.
use vizu_core::{error::Res, not_ported};
use windows::Win32::UI::WindowsAndMessaging::MSG;

/// As duas usam batches::files().
pub fn open_resize() -> Res<()> { Err(not_ported!("dialogs::open_resize")) }
pub fn open_pages() -> Res<()> { Err(not_ported!("dialogs::open_pages")) }
/// Laço de mensagens: true = Enter ou Esc na caixa de texto do diálogo, já tratado aqui.
pub fn take_key(_m: &MSG) -> bool { false }
