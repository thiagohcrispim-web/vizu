//! Fonte: Vizu.cpp 144-190, 401-784, 1037-1387 e a pintura e o mouse do WndProc 1449-1662. Dono: D.
use std::path::{Path, PathBuf};
use vizu_core::{error::Res, not_ported};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};

/// Liga a thread que carrega as prévias (WorkerLoop).
pub fn start() { pending!("preview::start"); }
pub fn is_open() -> bool { false }
/// Abre `file`; `siblings` são os vizinhos para as setas (OpenPath).
pub fn open(_file: &Path, _siblings: Vec<PathBuf>) -> Res<()> { Err(not_ported!("preview::open")) }
/// O arquivo em foco em app::file_list() (OpenSelection).
pub fn open_selection() -> Res<()> { Err(not_ported!("preview::open_selection")) }
pub fn close() {}
/// O tema mudou: descarte os recursos do Direct2D (DiscardDeviceResources). A janela é redesenhada em seguida.
pub fn on_theme() {}
/// O que a janela principal não trata: msg::LOADED, T_REFRESH, T_FLASH, T_ANIM, pintura, mouse, tamanho.
pub fn message(_h: HWND, _m: u32, _wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> { None }
