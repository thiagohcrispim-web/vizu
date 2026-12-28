//! Fonte: Clock.inc.h (DesignThumbsClock: hora, botões, Pomodoro, Roubo de Tempo). Dono: B. Os ajustes (Opts) já estão portados.
use std::cell::RefCell;
use vizu_core::{config::lite, error::Res, not_ported, reg::{read_bool, read_dword, read_str, write_dword, write_str}};
use windows::Win32::Foundation::HWND;

/// Cores do Pomodoro: foco e pausa.
pub const POMO_PAIRS: [[u32; 2]; 3] = [[0x25D366, 0xE0245E], [0x0A84FF, 0x8E8E93], [0xB6FF3B, 0xA855F7]];
/// Foco, pausa e pausa longa, em minutos.
pub const POMO_TIMES: [[u32; 3]; 3] = [[25, 5, 15], [50, 10, 20], [15, 3, 10]];

#[derive(Debug, Clone, PartialEq)]
pub struct Opts {
    /// Mostra a hora. A janela existe com a hora OU com algum botão ligado.
    pub time: bool,
    pub docked: bool,
    pub font: String, pub font_px: u32, pub scale_pct: u32,
    /// Site ou programa que o botão do ChatGPT abre.
    pub app: String,
    pub pomo_times: u32, pub pomo_colors: u32,
    /// OCR inteiro (botão e atalho); `ocr_btn` é só o botão no relógio.
    pub ocr: bool, pub ocr_btn: bool,
    pub clean: bool, pub rec_btn: bool, pub chat: bool, pub theft_on: bool, pub pomo_on: bool, pub agenda_on: bool,
}
thread_local! { static OPTS: RefCell<Option<Opts>> = const { RefCell::new(None) }; }

fn read() -> Opts {
    let full = !lite(); // Lite: sem relógio (o OCR fica, pelo atalho)
    Opts {
        time: full && read_bool("ClockOn", false), docked: read_bool("ClockDocked", false),
        font: read_str("ClockFont", "Bahnschrift"), font_px: read_dword("ClockSize", 38).clamp(18, 96), scale_pct: match read_dword("ClockScale", 70) { v @ (100 | 90) => v, _ => 70 },
        app: read_str("ClockApp", "https://chatgpt.com"), pomo_times: read_dword("PomoTimes", 0).min(2), pomo_colors: read_dword("PomoColors", 0).min(2),
        ocr: read_bool("OcrOn", true), ocr_btn: read_bool("ClockOcr", true), clean: full && read_bool("ClockClean", true), rec_btn: full && read_bool("ClockRec", true),
        chat: read_bool("ClockChat", true), theft_on: read_bool("ClockTheft", true), pomo_on: read_bool("ClockPomo", true), agenda_on: read_bool("ClockAgenda", true),
    }
}
pub fn opts() -> Opts { OPTS.with_borrow_mut(|o| o.get_or_insert_with(read).clone()) }
/// Muda e grava no registro as chaves que mudaram. Não mexe na janela: depois chame sync() ou render().
pub fn update(f: impl FnOnce(&mut Opts)) {
    let old = opts();
    let mut n = old.clone();
    f(&mut n);
    for (key, a, b) in [
        ("ClockOn", old.time, n.time), ("ClockDocked", old.docked, n.docked), ("OcrOn", old.ocr, n.ocr), ("ClockOcr", old.ocr_btn, n.ocr_btn), ("ClockClean", old.clean, n.clean),
        ("ClockRec", old.rec_btn, n.rec_btn), ("ClockChat", old.chat, n.chat), ("ClockTheft", old.theft_on, n.theft_on), ("ClockPomo", old.pomo_on, n.pomo_on), ("ClockAgenda", old.agenda_on, n.agenda_on),
    ] { if a != b { write_dword(key, b as u32); } }
    for (key, a, b) in [("ClockSize", old.font_px, n.font_px), ("ClockScale", old.scale_pct, n.scale_pct), ("PomoTimes", old.pomo_times, n.pomo_times), ("PomoColors", old.pomo_colors, n.pomo_colors)] {
        if a != b { write_dword(key, b); }
    }
    for (key, a, b) in [("ClockFont", &old.font, &n.font), ("ClockApp", &old.app, &n.app)] { if a != b { write_str(key, b); } }
    OPTS.set(Some(n));
}

/// Na abertura: relê os ajustes e mostra a janela, se houver o que mostrar.
pub fn load() { OPTS.set(Some(read())); if !lite() { sync(); } }
/// Liga ou desliga a HORA; a janela continua enquanto houver algum botão.
pub fn enable(on: bool) { update(|o| o.time = on); sync(); }
/// Cria ou fecha a janela conforme os ajustes (ClockSync).
pub fn sync() { if !lite() { pending!("clock::sync"); } }
pub fn render() { if window().is_some() { pending!("clock::render"); } }
/// Anexa à barra de tarefas; também esconde e devolve a hora do Windows na bandeja.
pub fn dock(_on: bool) { pending!("clock::dock"); }
pub fn window() -> Option<HWND> { None }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase { Focus, Break, LongBreak }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pomodoro { pub phase: Phase, pub paused: bool, pub left_ms: u64, pub total_ms: u64 }
pub fn pomodoro() -> Option<Pomodoro> { None }
/// Começa o foco; já contando, pausa ou continua (o botão do relógio e o atalho).
pub fn pomodoro_toggle() -> Res<()> { Err(not_ported!("clock::pomodoro_toggle")) }
pub fn pomodoro_stop() {}
pub fn theft_running() -> bool { false }
/// Começa a contar, ou para e guarda no histórico (ToggleTheft).
pub fn toggle_theft() -> Res<()> { Err(not_ported!("clock::toggle_theft")) }
pub fn open_theft_history() -> Res<()> { Err(not_ported!("clock::open_theft_history")) }
/// Guarda o Roubo de Tempo em andamento e para o Pomodoro.
pub fn stop_all() {
    if theft_running() { crate::app::show(toggle_theft()); }
    if pomodoro().is_some() { pomodoro_stop(); }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FontChoice { pub face: String, pub px: u32, pub weight: u32, pub italic: bool }
/// Seletor de fonte do Windows; None = cancelou. Também usado pelo WallClock nas Configurações (PickFont).
pub fn pick_font(_owner: HWND, _now: &FontChoice) -> Res<Option<FontChoice>> { Err(not_ported!("clock::pick_font")) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ajustes_gravam_so_o_que_mudou() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        write_dword("ClockSize", 500);
        write_dword("ClockScale", 80);
        OPTS.set(None);
        let o = opts();
        assert_eq!((o.time, o.font_px, o.scale_pct, o.font.as_str(), o.ocr), (false, 96, 70, "Bahnschrift", true));
        update(|o| { o.chat = false; o.app = "https://claude.ai".into(); });
        assert_eq!((read_dword("ClockChat", 9), read_dword("ClockTheft", 9), read_str("ClockApp", "")), (0, 9, "https://claude.ai".into()));
        assert_eq!(read(), opts());
    }
}
