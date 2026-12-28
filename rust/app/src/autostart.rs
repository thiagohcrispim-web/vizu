// autostart.rs - atalhos na pasta Inicializar e no menu Iniciar (em vez de chave Run no registro).
use std::{fs, path::{Path, PathBuf}};
use vizu_core::{error::Res, text::{hp, hs}};
use windows::{core::{Interface, GUID}, Win32::{System::Com::*, UI::Shell::*}};

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe { let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?; let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s.map(PathBuf::from) }
}
fn create(lnk: &Path, args: &str, desc: &str) -> Res<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&hp(&std::env::current_exe()?))?;
        l.SetArguments(&hs(args))?;
        l.SetDescription(&hs(desc))?;
        Ok(l.cast::<IPersistFile>()?.Save(&hp(lnk), true)?)
    }
}
fn put(dir: Option<PathBuf>, on: bool, args: &str, desc: &str) {
    let Some(dir) = dir else { return };
    let _ = fs::remove_file(dir.join("DesignPeek.lnk")); // atalho das versões antigas
    let lnk = dir.join("Vizu.lnk");
    if !on { let _ = fs::remove_file(lnk); } else if let Err(e) = create(&lnk, args, desc) { vizu_core::diag::log(&format!("atalho não criado: {e}")); }
}
pub fn enabled() -> bool { known(&FOLDERID_Startup).is_some_and(|d| d.join("Vizu.lnk").exists()) }
pub fn set(on: bool) { put(known(&FOLDERID_Startup), on, "", "Vizu"); }
/// Atalho para abrir as configurações.
pub fn set_start_menu(on: bool) { put(known(&FOLDERID_Programs), on, "/settings", "Vizu - configurações"); }
