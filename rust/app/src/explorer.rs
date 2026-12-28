//! Fonte: Vizu.cpp 209-399 (lista em foco, seleção e ordem da seleção no Explorer e na Área de Trabalho). Dono: D.
use std::path::PathBuf;
use vizu_core::{error::Res, not_ported};
use windows::Win32::Foundation::HWND;

/// Lista de arquivos (SHELLDLL_DefView) com o foco, sem renomear nem menu aberto (FocusedFileList). Roda a cada 300 ms: só lê janelas.
pub fn focused_list() -> Option<HWND> { pending!("explorer::focused_list"); None }
/// O arquivo com foco e os vizinhos, para as setas da prévia (FocusedFile).
pub fn focused_file(_list: HWND) -> Res<(PathBuf, Vec<PathBuf>)> { Err(not_ported!("explorer::focused_file")) }
pub fn selected(_list: HWND) -> Res<Vec<PathBuf>> { Err(not_ported!("explorer::selected")) }
/// Atualiza e devolve a seleção na ordem em que a pessoa clicou (SyncSelectionOrder e g_selOrder).
pub fn selected_in_order(_list: HWND) -> Res<Vec<PathBuf>> { Err(not_ported!("explorer::selected_in_order")) }
