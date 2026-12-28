// tray.rs - ícone na área de notificação e o menu dele (UpdateTrayIcon, ShowTrayMenu, RestartSelf do Vizu.cpp).
use crate::{app, clean_ui, clipboard, msg, settings, updater, win};
use vizu_core::{config::{cfg, lite}, i18n::t, text::hs, VERSION};
use windows::{core::{PCWSTR, PWSTR}, Win32::{Foundation::*, System::Threading::*, UI::{Controls::{LoadIconMetric, LIM_SMALL}, Shell::*, WindowsAndMessaging::*}}};

const ID: u32 = 1;
const SETTINGS: usize = 1;
const RESTART: usize = 2;
const QUIT: usize = 3;
const UPDATES: usize = 4;
const CLEAN: usize = 5;
const CLIP: usize = 6;

fn data() -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: app::main_wnd(), uID: ID, ..Default::default() } }
pub fn remove() { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data()); } }
/// Mostra, atualiza ou tira, conforme o ajuste TrayIcon.
pub fn update() {
    if !cfg().tray { return remove(); }
    let mut n = data();
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
    n.uCallbackMessage = msg::TRAY;
    for (d, s) in n.szTip.iter_mut().zip(format!("Vizu {VERSION}").encode_utf16()) { *d = s; }
    unsafe {
        n.hIcon = LoadIconMetric(Some(app::inst()), PCWSTR(1 as _), LIM_SMALL).unwrap_or_default();
        if !Shell_NotifyIconW(NIM_MODIFY, &n).as_bool() { let _ = Shell_NotifyIconW(NIM_ADD, &n); }
        n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &n);
        if !n.hIcon.is_invalid() { let _ = DestroyIcon(n.hIcon); }
    }
}
pub fn quit() { app::main_target().post(WM_CLOSE, 0, 0); }
/// Abre uma nova instância que espera esta terminar. /waitpid por último: o resto da linha é ignorado depois dele.
pub fn restart(args: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd: Vec<u16> = format!("\"{}\" {args} /waitpid {}\0", exe.display(), std::process::id()).encode_utf16().collect();
    let (si, mut pi) = (STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() }, PROCESS_INFORMATION::default());
    unsafe {
        if CreateProcessW(None, Some(PWSTR(cmd.as_mut_ptr())), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi).is_ok() { let _ = CloseHandle(pi.hProcess); let _ = CloseHandle(pi.hThread); }
    }
    quit();
}
/// Mensagem do ícone (WM_TRAY).
pub fn message(lp: LPARAM) { if matches!(win::lo(lp.0), WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT) { menu(); } }
const NIN_KEYSELECT: u32 = NIN_SELECT | 1; // NIN_SELECT | NINF_KEY

fn menu() {
    let cmd = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, s: &str| { let _ = AppendMenuW(m, if id == 0 { MF_STRING | MF_GRAYED } else { MF_STRING }, id, &hs(s)); };
        add(0, &format!("Vizu {VERSION}"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        if !lite() { add(CLEAN, t("Limpeza", "Cleanup", "Limpieza")); }
        if clipboard::on() { add(CLIP, t("Área de transferência", "Clipboard", "Portapapeles")); }
        add(SETTINGS, t("Configurações", "Settings", "Configuración"));
        add(UPDATES, t("Atualizações", "Updates", "Actualizaciones"));
        add(RESTART, t("Reiniciar", "Restart", "Reiniciar"));
        add(QUIT, t("Encerrar", "Quit", "Salir"));
        let p = win::cursor();
        let _ = SetForegroundWindow(app::main_wnd()); // necessário para o menu fechar ao clicar fora
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, app::main_wnd(), None);
        let _ = DestroyMenu(m);
        c.0 as usize
    };
    match cmd {
        SETTINGS => app::show(settings::open()),
        CLEAN => app::show(clean_ui::open()),
        CLIP => app::show(clipboard::open()),
        UPDATES => updater::check(true),
        RESTART => restart(""),
        QUIT => quit(),
        _ => {}
    }
}
