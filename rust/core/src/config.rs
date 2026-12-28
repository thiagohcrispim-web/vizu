// config.rs - ajustes do Vizu (struct Config, LoadConfig e SaveConfig do Vizu.cpp): mesmos valores, padrões e limites.
// Leia com `cfg()` (cópia barata, de qualquer thread) e mude com `update(|c| ...)`; `save()` grava tudo no registro.
// Ajuste novo: campo aqui, em read() e em save(), em reset.rs do app e em docs/AJUSTES-E-CHAVES.md.
use crate::{reg::{self, read_bool, read_dword, write_bool, write_dword, write_str}, ui};
use std::sync::{Arc, RwLock, atomic::{AtomicBool, Ordering::Relaxed}};

pub const ANIM_RATE: [f32; 3] = [0.6, 1.0, 1.6]; // 0 lenta, 1 normal, 2 rápida

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub theme_mode: u32, pub webp_quality: u32, pub neon: u32, pub tray: bool,
    pub space: bool, pub alt: bool, pub picker: bool, pub auto_update: bool, pub dpi300: bool, pub pdf_raw: bool,
    pub vector_text_paths: bool, pub temp_permanent: bool, pub alt_delay: u32, pub quality: u32,
    pub rain_enabled: bool, pub rain_color: u32, pub rain_opacity: u32, pub rain_cycle_ms: u32, pub rain_head_ratio: u32,
    pub rain_charset: u32, pub rain_fps: u32, pub rain_custom_chars: String,
    /// LiveWallpaper The_Eye (grade 0 = fina, 1 = grossa).
    pub eye_on: bool, pub eye_grid: u32, pub eye_size: u32,
    // WallEngine: WallClock e Calendário no fundo.
    pub wc_on: bool, pub wc_glass: bool, pub wc_color: [u32; 3], pub wc_count: u32, pub wc_opacity: u32, pub wc_size: u32,
    pub wc_font_weight: u32, pub wc_font_italic: bool, pub wc_font: String,
    /// cal_x/cal_y = i32::MIN: posição ainda não escolhida.
    pub cal_on: bool, pub cal_box: u32, pub cal_opacity: u32, pub cal_num: u32, pub cal_scale: u32, pub cal_x: i32, pub cal_y: i32,
    pub anim_speed: u32,
}

const UNSET: u32 = 0x8000_0000;

/// Lê do registro com os mesmos limites do C++ (não muda nada global).
pub fn read() -> Config {
    let num = |n: &str, def, lo, hi| read_dword(n, def).clamp(lo, hi);
    let rgb = |n: &str, def| read_dword(n, def) & 0xFF_FFFF;
    let text = |n: &str, max| reg::str_at(reg::HKEY_CURRENT_USER, reg::KEY, n, max).unwrap_or_default();
    let eye_on = read_bool("EyeOn", false);
    Config {
        space: read_bool("SpacePreview", true),
        alt: reg::edition() != reg::Edition::Lite && read_bool("AltButtons", true),
        alt_delay: num("AltDelay", 500, 150, 3000),
        quality: num("JpgQuality", 75, 50, 100),
        dpi300: read_dword("ConvertDpi", 72) == 300,
        picker: read_bool("ColorPicker", true),
        theme_mode: num("Theme2", ui::ThemeMode::Windows as u32, 0, 4),
        webp_quality: num("WebpQuality", 75, 30, 100),
        tray: read_bool("TrayIcon", true),
        auto_update: read_bool("AutoUpdate", true),
        pdf_raw: read_bool("PdfUncompressed", false),
        vector_text_paths: read_bool("VectorTextPaths", false),
        temp_permanent: read_bool("TempPermanent", false),
        neon: rgb("NeonColor", 0xFF6633),
        rain_enabled: read_bool("RainEnabled", false) && !eye_on, // LiveWallpaper: uma opção por vez
        rain_color: rgb("RainColor", 0x0E1014),
        rain_opacity: num("RainOpacity", 22, 5, 60),
        rain_cycle_ms: (num("RainCycleMs", 20000, 10000, 40000) + 2500) / 5000 * 5000,
        rain_head_ratio: num("RainHeadRatio", 15, 0, 60),
        rain_charset: num("RainCharset", 0, 0, 2),
        rain_fps: match read_dword("RainFps", 24) { v @ (20 | 24 | 30) => v, _ => 24 },
        rain_custom_chars: text("RainCustomChars", 512),
        eye_on,
        eye_grid: num("EyeGrid", 0, 0, 1),
        eye_size: (num("EyeSize", 100, 30, 100) + 5) / 10 * 10,
        wc_on: read_bool("WallClock", false),
        wc_glass: read_bool("WallClockGlass", false),
        wc_count: num("WallClockColors", 1, 1, 3),
        wc_color: [rgb("WallClockColor1", 0xFF6633), rgb("WallClockColor2", 0xFFFFFF), rgb("WallClockColor3", 0x4A4F57)],
        wc_opacity: num("WallClockOpacity", 60, 5, 100),
        wc_size: num("WallClockSize", 60, 1, 100),
        wc_font: text("WallClockFont", 128),
        wc_font_weight: num("WallClockFontWeight", 600, 100, 900),
        wc_font_italic: read_bool("WallClockFontItalic", false),
        cal_on: read_bool("WallCalendar", false),
        cal_box: rgb("WallCalBox", 0),
        cal_opacity: num("WallCalOpacity", 40, 0, 95),
        cal_num: rgb("WallCalNumbers", 0xFFFFFF),
        cal_scale: num("WallCalScale", 100, 60, 250),
        cal_x: read_dword("WallCalX", UNSET) as i32,
        cal_y: read_dword("WallCalY", UNSET) as i32,
        anim_speed: num("AnimSpeed", 1, 0, 2),
    }
}

static CFG: RwLock<Option<Arc<Config>>> = RwLock::new(None);
static LITE: AtomicBool = AtomicBool::new(false);

/// Ajustes atuais. É uma foto: chame de novo depois de um update() em vez de guardar.
pub fn cfg() -> Arc<Config> {
    if let Some(c) = &*CFG.read().unwrap_or_else(|p| p.into_inner()) { return c.clone(); }
    load();
    cfg()
}
/// Vizu Lite: só prévia com Espaço e miniaturas (g_lite).
pub fn lite() -> bool { LITE.load(Relaxed) }

fn set(c: Config) {
    ui::set_neon_color(c.neon);
    ui::set_anim_speed(ANIM_RATE[c.anim_speed.min(2) as usize]);
    *CFG.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(c));
}
/// LoadConfig: registro -> memória, com o neon e a velocidade da animação aplicados.
pub fn load() {
    LITE.store(reg::edition() == reg::Edition::Lite, Relaxed);
    set(read());
}
/// Muda na memória e aplica neon e velocidade; não grava (chame save()). Não chame cfg() nem update() lá dentro.
pub fn update(f: impl FnOnce(&mut Config)) {
    let mut c = (*cfg()).clone();
    f(&mut c);
    set(c);
}
/// SaveConfig: grava todos os valores.
pub fn save() { write(&cfg()); }

pub fn write(c: &Config) {
    for (n, v) in [
        ("SpacePreview", c.space), ("AltButtons", c.alt), ("ColorPicker", c.picker), ("TrayIcon", c.tray), ("AutoUpdate", c.auto_update),
        ("PdfUncompressed", c.pdf_raw), ("VectorTextPaths", c.vector_text_paths), ("TempPermanent", c.temp_permanent),
        ("RainEnabled", c.rain_enabled), ("EyeOn", c.eye_on), ("WallClock", c.wc_on), ("WallClockGlass", c.wc_glass),
        ("WallClockFontItalic", c.wc_font_italic), ("WallCalendar", c.cal_on),
    ] { write_bool(n, v); }
    for (n, v) in [
        ("AltDelay", c.alt_delay), ("JpgQuality", c.quality), ("ConvertDpi", if c.dpi300 { 300 } else { 72 }), ("Theme2", c.theme_mode),
        ("WebpQuality", c.webp_quality), ("NeonColor", c.neon), ("RainColor", c.rain_color), ("RainOpacity", c.rain_opacity),
        ("RainCycleMs", c.rain_cycle_ms), ("RainHeadRatio", c.rain_head_ratio), ("RainCharset", c.rain_charset), ("RainFps", c.rain_fps),
        ("EyeGrid", c.eye_grid), ("EyeSize", c.eye_size), ("WallClockColors", c.wc_count), ("WallClockColor1", c.wc_color[0]),
        ("WallClockColor2", c.wc_color[1]), ("WallClockColor3", c.wc_color[2]), ("WallClockOpacity", c.wc_opacity), ("WallClockSize", c.wc_size),
        ("WallClockFontWeight", c.wc_font_weight), ("WallCalBox", c.cal_box), ("WallCalOpacity", c.cal_opacity), ("WallCalNumbers", c.cal_num),
        ("WallCalScale", c.cal_scale), ("WallCalX", c.cal_x as u32), ("WallCalY", c.cal_y as u32), ("AnimSpeed", c.anim_speed),
    ] { write_dword(n, v); }
    write_str("RainCustomChars", &c.rain_custom_chars);
    write_str("WallClockFont", &c.wc_font);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::IsolatedRegistry;

    #[test]
    fn padroes_do_cpp() {
        let _r = IsolatedRegistry::new();
        reg::delete("AutoUpdate");
        let c = read();
        assert!(c.space && c.alt && c.picker && c.tray && c.auto_update && !c.dpi300 && !c.rain_enabled && !c.wc_on);
        assert_eq!((c.theme_mode, c.alt_delay, c.quality, c.webp_quality, c.neon, c.anim_speed), (2, 500, 75, 75, 0xFF6633, 1));
        assert_eq!((c.rain_color, c.rain_opacity, c.rain_cycle_ms, c.rain_head_ratio, c.rain_fps, c.eye_size), (0x0E1014, 22, 20000, 15, 24, 100));
        assert_eq!((c.wc_color, c.wc_opacity, c.wc_size, c.wc_font_weight), ([0xFF6633, 0xFFFFFF, 0x4A4F57], 60, 60, 600));
        assert_eq!((c.cal_opacity, c.cal_scale, c.cal_x, c.cal_y), (40, 100, i32::MIN, i32::MIN));
    }
    #[test]
    fn limites() {
        let _r = IsolatedRegistry::new();
        for n in ["AltDelay", "JpgQuality", "WebpQuality", "Theme2", "NeonColor", "RainOpacity", "RainCycleMs", "RainFps", "EyeGrid", "EyeSize", "AnimSpeed", "WallCalScale", "WallClockColors"] { write_dword(n, u32::MAX); }
        let c = read();
        assert_eq!((c.alt_delay, c.quality, c.webp_quality, c.theme_mode, c.neon), (3000, 100, 100, 4, 0xFFFFFF));
        assert_eq!((c.rain_opacity, c.rain_cycle_ms, c.rain_fps, c.eye_grid, c.eye_size, c.anim_speed, c.cal_scale, c.wc_count), (60, 40000, 24, 1, 100, 2, 250, 3));
        for n in ["AltDelay", "JpgQuality", "WebpQuality", "RainOpacity", "EyeSize"] { write_dword(n, 0); }
        write_dword("RainCycleMs", 12_600); // arredonda para múltiplo de 5 s
        let c = read();
        assert_eq!((c.alt_delay, c.quality, c.webp_quality, c.rain_opacity, c.eye_size, c.rain_cycle_ms), (150, 50, 30, 5, 30, 15000));
        // LiveWallpaper: uma por vez; Lite não tem os botões do Alt
        write_bool("RainEnabled", true); write_bool("EyeOn", true); write_dword("Edition", 0);
        let c = read();
        assert!(c.eye_on && !c.rain_enabled && !c.alt);
    }
    #[test]
    fn grava_e_le_de_volta() {
        let _r = IsolatedRegistry::new();
        let mut c = read();
        c.space = false; c.dpi300 = true; c.neon = 0x00E5FF; c.rain_custom_chars = "ação✓".into(); c.wc_font = "Inter".into();
        c.cal_x = -1200; c.cal_y = 40; c.wc_color = [1, 2, 3]; c.anim_speed = 2; c.eye_on = true; c.eye_size = 40;
        write(&c);
        assert_eq!(read(), c);
        // uma foto antiga não muda; a nova traz o ajuste
        load();
        let old = cfg();
        update(|c| c.neon = 0xB6FF3B);
        assert_eq!((old.neon, cfg().neon, ui::neon_color()), (0x00E5FF, 0xB6FF3B, 0xB6FF3B));
        assert_eq!(ui::anim_speed(), 1.6);
        ui::set_anim_speed(1.0); ui::set_neon_color(0xFF6633);
    }
}
