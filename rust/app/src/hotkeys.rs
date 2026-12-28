//! Fonte: Vizu.cpp 885-1035 (Alt segurado, teclas da prévia e eventos de foco). Dono: D.
use std::{cell::RefCell, fs::OpenOptions, io::Write, path::PathBuf};
use vizu_core::text::temp_dir;
use windows::Win32::System::SystemInformation::GetLocalTime;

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
pub fn start() -> bool { pending!("hotkeys::start"); false }
pub fn stop() {}
/// Reserva ou solta as teclas conforme o que está em foco (UpdateHotkeys).
pub fn update() { pending!("hotkeys::update"); }
/// WM_HOTKEY de 1 a 13 (Espaço, Esc, Enter, copiar, zoom, páginas).
pub fn preview_key(_id: i32) { pending!("hotkeys::preview_key"); }
/// Temporizador T_ALT, de 40 em 40 ms com a lista em foco (AltTick).
pub fn alt_tick() { pending!("hotkeys::alt_tick"); }
/// Temporizador T_SEL: a seleção pode ter mudado.
pub fn selection_changed() { pending!("hotkeys::selection_changed"); }
