// global_keys.rs - atalhos globais (OCR, Limpeza, gravar...). Valor no registro: modificadores << 16 | tecla virtual.
// A tela que captura a tecla é da página Teclado (settings.rs).
use crate::{agenda, app, clean_ui, clipboard, clock, msg::*, music_ui, ocr_ui, record_ui, settings};
use std::cell::Cell;
use vizu_core::{config::lite, reg::{read_dword, write_dword}, text::from_wide};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Key { pub hot: i32, pub reg: &'static str, pub def: u32, pub in_lite: bool }
const fn ctrl_alt(c: u8) -> u32 { (MOD_CONTROL.0 | MOD_ALT.0) << 16 | c as u32 }
const fn key(hot: i32, reg: &'static str, def: u32, in_lite: bool) -> Key { Key { hot, reg, def, in_lite } }
/// Na ordem da página Teclado. Atalho novo: acrescente aqui, em reset.rs e em docs/AJUSTES-E-CHAVES.md.
pub const KEYS: [Key; 8] = [
    key(HOT_CLEAN, "CleanHotkey", 0, false), key(HOT_OCR, "OcrHotkey", ctrl_alt(b'T'), true), key(HOT_REC, "RecHotkey", ctrl_alt(b'R'), false),
    key(HOT_AGENDA, "AgendaHotkey", 0, false), key(HOT_FOCUS, "FocusHotkey", 0, false), key(HOT_PLAY, "PlayHotkey", 0, false),
    key(HOT_CLIP, "ClipHotkey", 0, false), key(HOT_SETTINGS, "SettingsHotkey", 0, true),
];
impl Key {
    pub fn available(&self) -> bool { self.in_lite || !lite() }
    /// 0 = sem tecla.
    pub fn get(&self) -> u32 { if self.available() { read_dword(self.reg, self.def) } else { 0 } }
}
thread_local! { static BUSY: Cell<u32> = const { Cell::new(0) }; }
/// Outro programa já usa a tecla de KEYS[i].
pub fn taken(i: usize) -> bool { BUSY.get() >> i & 1 != 0 }
pub fn unregister() { for k in &KEYS { unsafe { let _ = UnregisterHotKey(Some(app::main_wnd()), k.hot); } } }
pub fn register() {
    unregister();
    let mut busy = 0;
    for (i, k) in KEYS.iter().enumerate() {
        let v = k.get();
        if v & 0xFFFF == 0 || (k.hot == HOT_OCR && !clock::opts().ocr) { continue; }
        if unsafe { RegisterHotKey(Some(app::main_wnd()), k.hot, HOT_KEY_MODIFIERS(v >> 16) | MOD_NOREPEAT, v & 0xFFFF) }.is_err() { busy |= 1 << i; }
    }
    BUSY.set(busy);
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clash { /** Outra ação do Vizu (índice em KEYS). */ Action(usize), Program }
/// Troca a tecla. Se já for usada, fica a anterior e devolve o conflito.
pub fn set(i: usize, now: u32) -> Result<(), Clash> {
    let old = KEYS[i].get();
    if now & 0xFFFF != 0 { if let Some(j) = (0..KEYS.len()).find(|&j| j != i && KEYS[j].get() == now) { register(); return Err(Clash::Action(j)); } }
    write_dword(KEYS[i].reg, now);
    register();
    if !taken(i) || now == old { return Ok(()); }
    write_dword(KEYS[i].reg, old);
    register();
    Err(Clash::Program)
}
/// "Ctrl+Alt+T"; vazio = sem tecla.
pub fn name(k: u32) -> String {
    let (vk, m) = (k & 0xFFFF, k >> 16);
    if vk == 0 { return String::new(); }
    let mut n: String = [(MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+"), (MOD_WIN, "Win+")].iter().filter(|x| m & x.0.0 != 0).map(|x| x.1).collect();
    match vk {
        0x30..=0x39 | 0x41..=0x5A => n.push(vk as u8 as char),
        0x70..=0x87 => n += &format!("F{}", vk - 0x6F),
        _ => {
            let ext = (0x21..=0x2F).contains(&vk) || vk == VK_DIVIDE.0 as u32 || vk == VK_NUMLOCK.0 as u32; // teclas estendidas
            let sc = (unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) } << 16) as i32 | (ext as i32) << 24;
            let mut b = [0u16; 64];
            if unsafe { GetKeyNameTextW(sc, &mut b) } == 0 { n += &format!("#{vk}"); } else { n += &from_wide(&b); }
        }
    }
    n
}
/// false = não é atalho global (é da prévia).
pub fn run(id: i32) -> bool {
    app::show(match id {
        HOT_AGENDA => agenda::open(),
        HOT_FOCUS => clock::pomodoro_toggle(), // começa o foco; já contando, pausa ou continua
        HOT_PLAY => music_ui::play_pause(),
        HOT_SETTINGS => settings::open(),
        HOT_CLIP => clipboard::open(),
        HOT_OCR => ocr_ui::start(),
        HOT_CLEAN => clean_ui::open(),
        HOT_REC => record_ui::shortcut(),
        _ => return false,
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nomes_e_conflito() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        assert_eq!(name(KEYS[1].def), "Ctrl+Alt+T");
        assert_eq!((name(0), name((MOD_WIN.0 | MOD_SHIFT.0) << 16 | 0x7B)), (String::new(), "Shift+Win+F12".into()));
        assert_eq!(set(0, KEYS[2].def), Err(Clash::Action(2))); // Ctrl+Alt+R já é gravar
        assert_eq!(KEYS[0].get(), 0);
    }
}
