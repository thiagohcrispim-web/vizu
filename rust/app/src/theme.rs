// theme.rs - aplica o tema e o WallEngine em tudo que está aberto (ApplyTheme, RainCfg, WallApply, SetMenuDarkMode do Vizu.cpp).
use crate::{app, clean_ui, clock, preview, rain, settings, toast, wallcal, widgets, win};
use std::cell::RefCell;
use vizu_core::{config::{cfg, lite}, fonts, reg, ui::{enable_glass, make_theme, system_dark, ThemeMode}, win::font_installed};
use windows::{core::w, Win32::{Foundation::HWND, System::LibraryLoader::*}};

thread_local! { static FONT: RefCell<String> = const { RefCell::new(String::new()) }; }
/// Fonte da interface escolhida pela pessoa (vazio = padrão).
pub fn chosen_font() -> String { FONT.with_borrow(Clone::clone) }
pub fn load_font() { FONT.set(reg::read_str("UiFont", "")); }
/// Inter, como no Design System Vizu; sem ela, a fonte do Windows.
pub fn default_font() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if fonts::exists("Inter") || font_installed("Inter") { "Inter" } else if font_installed("Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" })
}
pub fn font() -> String { let f = chosen_font(); if f.is_empty() { default_font().into() } else { f } }

/// Segue o Windows, claro, escuro, Crispy ou Classic. Reaplica o vidro e redesenha tudo.
pub fn apply() {
    let mode = ThemeMode::from_id(cfg().theme_mode);
    let dark = if mode == ThemeMode::Windows { system_dark() } else { mode != ThemeMode::Light };
    let ours: Vec<HWND> = [Some(app::main_wnd()), settings::window()].into_iter().flatten().filter(|h| !h.is_invalid()).collect();
    let glass = ours.iter().fold(true, |g, h| enable_glass(*h, dark) & g) & toast::on_theme(dark);
    let mut t = make_theme(mode, glass);
    t.font = font();
    app::set_theme(t);
    dark_menus(dark);
    preview::on_theme();
    for h in ours { win::invalidate(h); }
    clock::render();
    clean_ui::on_theme();
    widgets::render_all();
    rain_apply();
    wallcal::render(); // o calendário no fundo usa a cor de destaque do tema
}
fn dark_menus(dark: bool) { // funções sem nome do uxtheme: 135 = SetPreferredAppMode, 136 = FlushMenuThemes
    unsafe {
        let Ok(m) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        let by = |n: usize| GetProcAddress(m, windows::core::PCSTR(n as _));
        if let Some(f) = by(135) { std::mem::transmute::<_, unsafe extern "system" fn(i32) -> i32>(f)(if dark { 2 } else { 3 }); }
        if let Some(f) = by(136) { std::mem::transmute::<_, unsafe extern "system" fn()>(f)(); }
    }
}
pub fn rain_config() -> rain::Config {
    let c = cfg();
    let on = !lite();
    rain::Config {
        enabled: c.rain_enabled, color: c.rain_color, opacity: c.rain_opacity as f32 / 100.0, cycle_ms: c.rain_cycle_ms, head_ratio: c.rain_head_ratio as f32 / 100.0,
        charset: c.rain_charset, fps: c.rain_fps, custom_chars: c.rain_custom_chars.clone(),
        clock: c.wc_on && on, clock_colors: c.wc_color, clock_count: c.wc_count, clock_opacity: c.wc_opacity as f32 / 100.0, clock_size: c.wc_size, clock_glass: c.wc_glass,
        clock_font: if c.wc_font.is_empty() { font() } else { c.wc_font.clone() }, clock_weight: c.wc_font_weight, clock_italic: c.wc_font_italic,
        eye: c.eye_on && on, eye_coarse: c.eye_grid == 1, eye_size: c.eye_size,
    }
}
fn rain_apply() { rain::update_config(rain_config()); if rain::should_run() != rain::running() { if rain::running() { rain::stop(); } else { rain::start(); } } }
/// Liga, desliga ou redesenha a camada e o calendário depois de qualquer mudança no WallEngine.
pub fn wall_apply() {
    rain_apply();
    wallcal::enable(cfg().cal_on && !lite());
    wallcal::render();
}
