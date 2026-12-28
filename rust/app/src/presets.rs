// presets.rs - Minimal, Design (padrão) e Custom: gravam os valores nas mesmas chaves que as opções usam (ApplyPreset, DetectPreset, LoadPreset).
use crate::{autostart, clock, global_keys, hotkeys, island, tray, widgets};
use std::cell::Cell;
use vizu_core::{config::{self, cfg, lite}, reg::{read_bool, read_dword, write_dword}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Preset { Minimal, Design, Custom }
/// Valor gravado numa instalação nova ou depois de redefinir: load() aplica o Design.
pub const PENDING_DESIGN: u32 = 100;
thread_local! { static NOW: Cell<Preset> = const { Cell::new(Preset::Custom) }; }
pub fn current() -> Preset { NOW.get() }

pub fn apply(p: Preset) {
    if p != Preset::Custom { // os atalhos do teclado são da pessoa: nenhum preset mexe neles
        let d = p == Preset::Design;
        let full = d && !lite();
        config::update(|c| {
            (c.space, c.picker, c.alt) = (true, d, full);
            (c.alt_delay, c.dpi300, c.pdf_raw, c.vector_text_paths, c.quality, c.webp_quality) = (500, false, false, false, 75, 75); // conversão no padrão
            (c.temp_permanent, c.tray, c.auto_update) = (false, true, true);
        });
        config::save();
        hotkeys::update();
        tray::update();
        if !autostart::enabled() { autostart::set(true); }
        if !full { clock::stop_all(); } // Roubo de Tempo e Pomodoro em andamento
        clock::update(|o| {
            (o.theft_on, o.pomo_on, o.agenda_on, o.clean, o.ocr_btn, o.chat, o.rec_btn) = (full, full, full, full, full, full, full);
            o.ocr = true;
        });
        write_dword("CleanRecycle", 0); // Lixeira fora da análise nos dois presets
        for k in widgets::Kind::ALL { if widgets::on(k) { write_dword(k.key(), 0); widgets::enable(k, false); } }
        if island::on() { write_dword("Island", 0); island::sync(); }
        if !lite() && clock::opts().time != full {
            if !full && clock::opts().docked { clock::dock(false); }
            clock::enable(full);
        }
        global_keys::register();
        clock::render();
    }
    NOW.set(p);
    write_dword("SettingsPreset", p as u32);
}
/// Sem preset guardado (quem vem da 9.11): reconhece se as opções batem com um deles.
fn detect() -> Preset {
    let (c, k) = (cfg(), clock::opts());
    let base = c.space && k.ocr && !c.temp_permanent && !read_bool("CleanRecycle", true) && !widgets::on(widgets::Kind::Disk) && !widgets::on(widgets::Kind::Perf);
    let all = [c.picker, c.alt, k.time, k.agenda_on, k.theft_on, k.pomo_on, k.clean, k.ocr_btn, k.chat];
    if !base { Preset::Custom } else if all.iter().all(|x| *x) { Preset::Design } else if !all.iter().any(|x| *x) { Preset::Minimal } else { Preset::Custom }
}
pub fn load() {
    match read_dword("SettingsPreset", u32::MAX) {
        PENDING_DESIGN => apply(Preset::Design), // instalação nova
        0 => NOW.set(Preset::Minimal),
        1 => NOW.set(Preset::Design),
        2 => NOW.set(Preset::Custom),
        _ => NOW.set(detect()),
    }
}
/// A pessoa mexeu numa opção que os presets definem: o seletor passa para Custom.
pub fn touched() { if !lite() && current() != Preset::Custom { apply(Preset::Custom); } }
