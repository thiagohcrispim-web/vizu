// updater.rs - procura versão nova e instala (CheckForUpdates e as mensagens WM_UPDATE_* do Vizu.cpp). Rede e SHA-256: vizu_core::update.
use crate::{app, msg, toast::{self, Action, State}, win};
use std::{cell::RefCell, path::PathBuf};
use vizu_core::{error::Error, i18n::t, reg, tf, update::{self, Release}, win::{take_box, Com}, VERSION};
use windows::Win32::{Foundation::LPARAM, System::SystemInformation::GetSystemTimeAsFileTime};

thread_local! { static FOUND: RefCell<Release> = RefCell::default(); }

/// Sozinho, no máximo uma vez por dia; `manual` (menu ou Configurações) procura na hora e já instala.
pub fn check(manual: bool) {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let now = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) / 10_000_000;
    if !manual && now.wrapping_sub(reg::read_qword("LastUpdateCheck", 0)) < 24 * 3600 { return; }
    reg::write_qword("LastUpdateCheck", now);
    let wnd = app::main_target();
    std::thread::spawn(move || match update::latest() {
        Ok(r) if update::compare(VERSION, &r.tag).is_lt() => { wnd.post_box(msg::UPDATE_FOUND, manual as usize, r); }
        r => if manual { if let Err(e) = r { wnd.post_box(msg::UPDATE_NONE, 0, e); } else { wnd.post(msg::UPDATE_NONE, 1, 0); } },
    });
}
pub fn on_found(manual: bool, lp: LPARAM) {
    let Some(r) = (unsafe { take_box::<Release>(lp) }) else { return };
    let title = tf!(("Nova versão {}", "New version {}", "Nueva versión {}"), r.tag);
    FOUND.set(*r);
    toast::set_action(Action::Update);
    toast::show(&title, t("Clique para atualizar", "Click to update", "Clic para actualizar"), 15000, State::Done);
    if manual { install(); } // a pessoa já pediu, não precisa clicar no aviso
}
pub fn on_none(ok: bool, lp: LPARAM) {
    let err = unsafe { take_box::<Error>(lp) };
    if let Some(e @ Error::NotPorted(_)) = err.as_deref() { return app::show(Err(e.clone())); }
    toast::set_action(Action::Nothing);
    toast::show(if ok { t("Você já tem a versão mais recente", "You're up to date", "Ya tienes la versión más reciente") } else { t("Não foi possível procurar atualização", "Couldn't check for updates", "No se pudo buscar actualización") },
        &tf!(("Versão {}", "Version {}", "Versión {}"), VERSION), 5000, if ok { State::Done } else { State::Error });
}
/// Baixa e roda o instalador, que fecha e reabre o Vizu.
pub fn install() {
    let r = FOUND.with_borrow(Clone::clone);
    toast::set_action(Action::Nothing);
    toast::set_progress(0, 0, "");
    toast::show(t("Baixando atualização…", "Downloading update…", "Descargando actualización…"), &r.tag, 0, State::Busy);
    let wnd = app::main_target();
    std::thread::spawn(move || {
        let got = update::download(&r, &mut |pct| { wnd.post(msg::UPDATE_PROGRESS, pct as usize, 0); });
        if let Err(e) = &got { vizu_core::diag::log(&format!("atualização: {e}")); }
        wnd.post_box(msg::UPDATE_READY, 0, got.ok());
    });
}
pub fn on_progress(pct: u32) { let tag = FOUND.with_borrow(|r| r.tag.clone()); toast::set_progress(pct, 100, &format!("{tag} · {pct}%")); }
/// `failed_to_open`: baixou, mas o Windows não abriu o instalador.
pub fn on_ready(failed_to_open: bool, lp: LPARAM) {
    let Some(file) = (unsafe { take_box::<Option<PathBuf>>(lp) }) else { return };
    let tag = FOUND.with_borrow(|r| r.tag.clone());
    let Some(file) = *file else { return toast::show(t("Falha ao baixar a atualização", "Update download failed", "Error al descargar la actualización"), &tag, 6000, State::Error) };
    if failed_to_open { return toast::show(t("Não foi possível abrir o instalador", "Couldn't open the installer", "No se pudo abrir el instalador"), &tag, 6000, State::Error); }
    toast::set_progress(100, 100, "");
    toast::show(t("Instalando a atualização…", "Installing the update…", "Instalando la actualización…"), t("O Vizu fecha e abre de novo sozinho", "Vizu closes and reopens by itself", "Vizu se cierra y se abre solo"), 0, State::Busy);
    // Fora da thread da tela: o antivírus pode segurar a abertura do instalador por vários segundos.
    let wnd = app::main_target();
    std::thread::spawn(move || {
        let _com = Com::sta();
        if !win::open(&file.to_string_lossy(), "/S /update") { wnd.post_box(msg::UPDATE_READY, 1, Some(file)); }
    });
}
