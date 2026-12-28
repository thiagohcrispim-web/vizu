//! Fonte: Vizu.cpp 5588-5839 e InstallerUi.h (instalar, atualizar, desinstalar; mensagens WM_APP+180 e 181). Dono: D.
use std::{fs, path::PathBuf};
use vizu_core::{cmdline::Preview, error::Res, not_ported, text::{dir_of, eq_ignore_case}};

/// %LOCALAPPDATA%\\Programs\\DesignThumbs
pub fn install_dir() -> Option<PathBuf> { std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|d| PathBuf::from(d).join(r"Programs\DesignThumbs")) }
pub fn running_installed() -> bool {
    let (Ok(exe), Some(dir)) = (std::env::current_exe(), install_dir()) else { return false };
    eq_ignore_case(&dir_of(&exe).to_string_lossy(), &dir.to_string_lossy())
}
/// Apaga os *.old que a última atualização não conseguiu apagar.
pub fn cleanup_old() {
    for f in install_dir().and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("old")) { let _ = fs::remove_file(f.path()); }
    }
}
/// Devolvem o código de saída.
pub fn install(_silent: bool) -> Res<i32> { Err(not_ported!("installer::install")) }
pub fn uninstall(_silent: bool) -> Res<i32> { Err(not_ported!("installer::uninstall")) }
/// Telas do instalador sem instalar nada.
pub fn preview(_p: Preview) -> Res<()> { Err(not_ported!("installer::preview")) }
