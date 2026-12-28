//! Fonte: Rain.inc.h (WallEngine: chuva digital, WallClock e The_Eye). Dono: D.
use std::cell::RefCell;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub enabled: bool, pub color: u32, pub opacity: f32, pub cycle_ms: u32, pub head_ratio: f32,
    /// 0 Katakana espelhado, 1 Latin, 2 custom_chars.
    pub charset: u32,
    pub fps: u32, pub custom_chars: String,
    // WallClock: relógio gigante por baixo da chuva
    pub clock: bool, pub clock_colors: [u32; 3], pub clock_count: u32, pub clock_opacity: f32,
    /// % da largura do monitor principal.
    pub clock_size: u32,
    pub clock_glass: bool, pub clock_font: String, pub clock_weight: u32, pub clock_italic: bool,
    // The_Eye: olho que segue o cursor
    pub eye: bool, pub eye_coarse: bool, pub eye_size: u32,
}
thread_local! { static CFG: RefCell<Config> = RefCell::default(); }

/// Guarda os ajustes; com a camada ligada, também os aplica.
pub fn update_config(c: Config) { CFG.set(c); }
pub fn should_run() -> bool { CFG.with_borrow(|c| c.enabled || c.clock || c.eye) }
pub fn running() -> bool { false }
pub fn start() { pending!("rain::start"); }
pub fn stop() {}
/// Para a inspeção: camada usada, quadros desenhados e o motivo da pausa.
#[derive(Debug, Clone, Default)]
pub struct Status { pub progman: bool, pub frames: u64, pub paused: &'static str }
pub fn status() -> Option<Status> { None }
