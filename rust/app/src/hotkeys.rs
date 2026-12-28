//! Fonte: Vizu.cpp 885-1035 (Alt segurado, teclas da prévia e eventos de foco). Dono: D.
use crate::{app, explorer, msg, preview, radial, toast, win::{self, class_of, cursor_over, visible}};
use std::{cell::{Cell, RefCell}, fs::OpenOptions, io::Write, panic::catch_unwind, path::PathBuf};
use vizu_core::{config::cfg, i18n::t, text::temp_dir};
use windows::Win32::{Foundation::HWND, System::SystemInformation::{GetLocalTime, GetTickCount64}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

const SPACE: i32 = 1;
const NO_MOD: HOT_KEY_MODIFIERS = HOT_KEY_MODIFIERS(0);
/// Teclas da prévia aberta, com os números do C++ (kOpenKeys).
const OPEN_KEYS: [(i32, HOT_KEY_MODIFIERS, VIRTUAL_KEY); 12] = [(2, NO_MOD, VK_ESCAPE), (3, NO_MOD, VK_RETURN), (4, MOD_CONTROL, VK_C), (5, NO_MOD, VK_Z), (6, NO_MOD, VK_0), (7, NO_MOD, VK_NUMPAD0),
    (8, NO_MOD, VK_OEM_PLUS), (9, NO_MOD, VK_OEM_MINUS), (10, NO_MOD, VK_ADD), (11, NO_MOD, VK_SUBTRACT), (12, NO_MOD, VK_PRIOR), (13, NO_MOD, VK_NEXT)];

#[derive(Default)]
struct State {
    hooks: RefCell<Vec<HWINEVENTHOOK>>,
    space: Cell<bool>, open_keys: Cell<bool>,
    /// Última falha ao reservar o Espaço (0 = nenhuma).
    space_err: Cell<u32>,
    watching_alt: Cell<bool>, alt_down_at: Cell<u64>, alt_fired: Cell<bool>,
}
thread_local! { static ME: State = State::default(); }

pub fn log_path() -> PathBuf { temp_dir().join("Vizu-teclado.log") }
/// Registro do teclado para o diagnóstico: só quando algo muda, no máximo ~64 KB (KeyLog).
pub fn log(line: &str) {
    thread_local! { static LAST: RefCell<String> = const { RefCell::new(String::new()) }; }
    if LAST.with_borrow(|l| l == line) { return; }
    LAST.set(line.into());
    let p = log_path();
    if p.metadata().is_ok_and(|m| m.len() > 64 * 1024) { let _ = std::fs::remove_file(&p); }
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(&p) { let _ = f.write_all(format!("{:02}:{:02}:{:02} {line}\r\n", t.wHour, t.wMinute, t.wSecond).as_bytes()); }
}
/// Liga os eventos de foco e o temporizador T_FOCUS_POLL (300 ms). false = o Windows recusou.
pub fn start() -> bool {
    let hook = |a, b| unsafe { SetWinEventHook(a, b, None, Some(focus_event), 0, 0, WINEVENT_OUTOFCONTEXT) };
    let h = [hook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS), hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), hook(EVENT_OBJECT_SELECTION, EVENT_OBJECT_SELECTIONWITHIN)];
    ME.with(|s| s.hooks.replace(h.iter().copied().filter(|h| !h.is_invalid()).collect()));
    update();
    win::timer(app::main_wnd(), msg::T_FOCUS_POLL, 300); // o foco também por tempo (leve: só lê o estado da janela)
    !h[0].is_invalid() && !h[1].is_invalid()
}
pub fn stop() { for h in ME.with(|s| s.hooks.take()) { unsafe { let _ = UnhookWinEvent(h); } } }

/// O Espaço está reservado pelo Vizu agora / o Windows aceitou os eventos de foco (inspeção).
pub fn space_held() -> bool { ME.with(|s| s.space.get()) }
pub fn focus_events() -> bool { ME.with(|s| s.hooks.borrow().len() == 3) }

/// O que o Vizu vê agora, para o diagnóstico.
fn seen(list: Option<HWND>) -> String {
    let info = explorer::gui_info();
    let class = |h: HWND| if h.is_invalid() { "-".into() } else { class_of(h) };
    let (fg, g) = info.unwrap_or_default();
    let caret = if !g.hwndCaret.is_invalid() && g.hwndCaret == g.hwndFocus { "na lista".into() } else { class(g.hwndCaret) };
    let on = |b| if b { "ligado" } else { "DESLIGADO" };
    format!("janela={} foco={} pai={} cursor={caret} menu={} lista={} espaço={} alt={}", class(fg), class(g.hwndFocus),
        if g.hwndFocus.is_invalid() { "-".into() } else { explorer::parent_of(g.hwndFocus).map_or("-".into(), class) },
        (g.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0) != 0) as u8, if list.is_some() { "SIM" } else { "não" }, on(cfg().space), on(cfg().alt))
}
fn radial_visible() -> bool { radial::window().is_some_and(visible) }
fn over_radial() -> bool { radial::window().is_some_and(cursor_over) }

/// Reserva ou solta as teclas conforme o que está em foco, para não atrapalhar a digitação (UpdateHotkeys).
pub fn update() {
    let (list, open, c, wnd) = (explorer::focused_list(), preview::is_open(), cfg(), app::main_wnd());
    log(&seen(list));
    let space = open || (c.space && list.is_some());
    if space != ME.with(|s| s.space.get()) {
        if !space {
            unsafe { let _ = UnregisterHotKey(Some(wnd), SPACE); }
            ME.with(|s| s.space.set(false));
        } else {
            match unsafe { RegisterHotKey(Some(wnd), SPACE, MOD_NOREPEAT, VK_SPACE.0 as u32) } {
                Ok(()) => ME.with(|s| { s.space.set(true); s.space_err.set(0); }),
                Err(e) => { // outro programa já reservou o Espaço: avisa uma vez por sessão
                    let code = e.code().0 as u32 & 0xFFFF;
                    log(&format!("ERRO: não deu para reservar o Espaço (código {code})"));
                    if ME.with(|s| s.space_err.replace(code.max(1))) == 0 {
                        toast::set_action(toast::Action::Open(log_path()));
                        toast::show(t("A barra de espaço está ocupada", "The Space bar is taken", "La barra espaciadora está ocupada"),
                            t("Outro programa reservou o Espaço. Feche-o para ver com o Vizu.", "Another program reserved Space. Close it to preview with Vizu.", "Otro programa reservó el Espacio. Ciérralo para ver con Vizu."), 8000, toast::State::Error);
                    }
                }
            }
        }
    }
    if ME.with(|s| s.open_keys.replace(open)) != open {
        for (id, m, vk) in OPEN_KEYS { unsafe { let _ = if open { RegisterHotKey(Some(wnd), id, m, vk.0 as u32) } else { UnregisterHotKey(Some(wnd), id) }; } }
    }
    // Alt só é observado com a lista de arquivos em foco (ou com o menu visível)
    let watch = c.alt && (list.is_some() || radial_visible());
    if ME.with(|s| s.watching_alt.replace(watch)) != watch {
        if watch { win::timer(wnd, msg::T_ALT, 40); } else { win::kill_timer(wnd, msg::T_ALT); ME.with(|s| s.alt_down_at.set(0)); }
    }
}

unsafe extern "system" fn focus_event(_: HWINEVENTHOOK, event: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) { let _ = catch_unwind(|| on_focus(event, h)); }
fn on_focus(event: u32, h: HWND) {
    let (wnd, valid) = (app::main_wnd(), !h.is_invalid());
    if cfg().alt && event != EVENT_SYSTEM_FOREGROUND && valid && explorer::focused_list().is_some_and(|l| l == h || explorer::parent_of(h) == Some(l)) { win::timer(wnd, msg::T_SEL, 60); } // a seleção pode ter mudado
    if preview::is_open() && event == EVENT_OBJECT_FOCUS && valid && explorer::parent_of(h).is_some_and(|p| Some(p) == app::file_list()) { win::timer(wnd, msg::T_REFRESH, 90); } // setas ou clique: atualiza a prévia
    if event == EVENT_SYSTEM_FOREGROUND && h != wnd && Some(h) != radial::window() && Some(h) != toast::wnd() {
        let root = |h| unsafe { GetAncestor(h, GA_ROOT) };
        if preview::is_open() && app::file_list().is_none_or(|l| root(l) != root(h)) { preview::close(); } // foi para outro programa
        if !over_radial() { radial::hide(); }
    }
    update();
}

/// WM_HOTKEY de 1 a 13 (Espaço, Esc, Enter, copiar, zoom, páginas).
pub fn preview_key(id: i32) {
    match id {
        SPACE if preview::is_open() => preview::close(),
        SPACE => if let Some(l) = explorer::focused_list() { radial::hide(); app::set_file_list(Some(l)); app::show(preview::open_selection()); },
        2 => preview::close(),
        3 => {
            let p = preview::path();
            preview::close();
            if let Some(p) = p { win::open(&p.to_string_lossy(), ""); }
        }
        4 => preview::copy(),
        5 => preview::actual_size(),
        6 | 7 => preview::fit(),
        8 | 10 => preview::zoom(1.25),
        9 | 11 => preview::zoom(0.8),
        12 => preview::change_page(-1),
        13 => preview::change_page(1),
        _ => {}
    }
    update();
}

/// Temporizador T_ALT, de 40 em 40 ms com a lista em foco (AltTick).
/// Qualquer clique ou outra tecla com o Alt apertado reinicia a contagem (Alt+Tab, Alt+Enter...).
pub fn alt_tick() {
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } < 0;
    if !down(VK_MENU.0 as i32) {
        ME.with(|s| { s.alt_down_at.set(0); s.alt_fired.set(false); });
        if radial_visible() && !over_radial() { radial::hide(); }
        return;
    }
    let now = unsafe { GetTickCount64() };
    let other = (1..255).filter(|vk| ![VK_MENU, VK_LMENU, VK_RMENU].iter().any(|m| m.0 as i32 == *vk)).any(down);
    let (since, fired) = ME.with(|s| {
        if s.alt_down_at.get() == 0 || other { s.alt_down_at.set(now); }
        if other { s.alt_fired.set(false); }
        (s.alt_down_at.get(), s.alt_fired.get())
    });
    if fired || preview::is_open() || radial_visible() || now - since < cfg().alt_delay as u64 { return; }
    ME.with(|s| s.alt_fired.set(true));
    let list = explorer::focused_list();
    log(if list.is_some() { "alt: segurado com a lista em foco" } else { "alt: segurado, mas a lista de arquivos não está em foco" });
    if list.is_some() { app::set_file_list(list); app::show(radial::show()); }
}
/// Temporizador T_SEL: a seleção pode ter mudado.
pub fn selection_changed() { if let Some(l) = explorer::focused_list() { let _ = explorer::selected_in_order(l); } }
