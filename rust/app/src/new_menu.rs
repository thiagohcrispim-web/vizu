//! Fonte: Vizu.cpp 5353-5461 (Novo > Pasta Padrão Maker). Dono: D.
use std::path::Path;
use vizu_core::{error::Res, not_ported};

/// Liga ou tira a entrada do menu Novo do Explorer.
pub fn set(_on: bool) -> Res<()> { Err(not_ported!("new_menu::set")) }
/// "/newfolders": cria as pastas de pastas.txt no lugar do arquivo que o Explorer criou.
pub fn create_folders(_new_item: &Path) -> Res<()> { Err(not_ported!("new_menu::create_folders")) }
