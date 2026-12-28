// theme.rs - temas (Claro, Escuro, Windows, Vizu Crispy e Vizu Classic) e tokens de design.
use super::{rgb, rgba, Color};
use crate::reg::{dword_at, HKEY_CURRENT_USER};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum ThemeMode { Light = 0, Dark, Windows, Crispy, Classic }
impl ThemeMode { pub fn from_id(v: u32) -> Self { match v { 0 => Self::Light, 1 => Self::Dark, 3 => Self::Crispy, 4 => Self::Classic, _ => Self::Windows } } }

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool, pub glass: bool,
    /// Brilho laranja (tema Crispy).
    pub neon: bool,
    /// Vizu Classic: chapado, laranja só como preenchimento.
    pub classic: bool,
    pub font: String,
    /// Fundo da janela (sobre o desfoque), cartões/cápsulas, cartão sob o mouse e borda de luz.
    pub tint: Color, pub panel: Color, pub panel_hot: Color, pub stroke: Color,
    pub text: Color, pub text2: Color,
    pub accent: Color, pub on_accent: Color, pub danger: Color, pub track: Color, pub knob: Color, pub knob_on: Color,
    /// Item selecionado do controle segmentado.
    pub seg_fill: Color, pub seg_text: Color,
    pub icon: Color,
    /// Brilho que segue o mouse no anel.
    pub glow: u32, pub glow_a: f32,
}

static NEON: AtomicU32 = AtomicU32::new(0xFF6633);
/// Cor do neon do tema Crispy (escolhida pela pessoa). Muda por config::update.
pub fn neon_color() -> u32 { NEON.load(Relaxed) }
pub fn set_neon_color(c: u32) { NEON.store(c, Relaxed); }

pub fn system_dark() -> bool { dword_at(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0) }
/// Cor de destaque do Windows (Configurações > Personalização > Cores).
pub fn system_accent() -> u32 {
    dword_at(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor").map_or(0x0067C0, |v| (v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16 & 0xFF)) // ABGR -> RGB
}

pub fn make_theme(mode: ThemeMode, glass: bool) -> Theme {
    let white = |a| rgba(0xFFFFFF, a);
    let base = Theme {
        dark: true, glass, neon: false, classic: false, font: "Bahnschrift".into(),
        tint: rgb(0), panel: rgb(0), panel_hot: rgb(0), stroke: rgb(0), text: rgb(0xFFFFFF), text2: rgb(0xFFFFFF), accent: rgb(0), on_accent: rgb(0xFFFFFF),
        danger: rgb(0xFF6961), track: rgb(0), knob: rgb(0xF2F2F2), knob_on: rgb(0xF2F2F2), seg_fill: rgb(0xFFFFFF), seg_text: rgb(0), icon: rgb(0xFFFFFF), glow: 0xFFFFFF, glow_a: 0.10,
    };
    match mode {
        // Crispy V2: grafite em vidro, cartões em degradê de 115°, borda branco -> neon e neon em duas camadas.
        ThemeMode::Crispy => {
            let n = neon_color();
            Theme {
                neon: true, tint: if glass { rgba(0x101013, 0.55) } else { rgb(0x08080A) }, // vidro: ~55% sobre o acrílico do DWM
                panel: rgba(0x16171B, 0.92), panel_hot: rgba(n, 0.16), stroke: rgb(0x232326), text: rgb(0xF2F2F2), text2: rgb(0xA8A8AF),
                accent: rgb(n), on_accent: rgb(0x0E0E10), danger: rgb(0xFF3B5C), track: rgb(0x141416),
                glow: n, glow_a: 0.40, seg_fill: rgba(n, 0.18), seg_text: rgb(n), icon: rgb(0xF2F2F2), ..base
            }
        }
        // Design System Vizu: grafite e Ardósia, laranja #FF6633 só como preenchimento, sem brilhos.
        ThemeMode::Classic => Theme {
            classic: true, glass: false, tint: rgb(0x2E333B), panel: rgb(0x4A4F57), panel_hot: rgb(0x5C6472), stroke: rgb(0x5C6472), text2: rgb(0xBCC2CC),
            accent: rgb(0xFF6633), on_accent: rgb(0), track: rgb(0x5C6472), seg_fill: rgb(0xF2F2F2), seg_text: rgb(0x1E2126), glow_a: 0.05, ..base
        },
        // Preto (#0F0F11) e chumbo, sem cor. Ligado: trilha clara com botão escuro (claro sobre claro some).
        ThemeMode::Dark => Theme {
            tint: rgba(0x0F0F11, if glass { 0.80 } else { 1.0 }), panel: white(0.05), panel_hot: white(0.10), stroke: rgb(0x2A2A2E),
            text: rgb(0xEDEDEF), text2: rgb(0xA1A1A8), accent: rgb(0xEDEDEF), on_accent: rgb(0x0F0F11), track: rgb(0x2A2A2E), knob_on: rgb(0x0F0F11),
            seg_fill: rgb(0xEDEDEF), seg_text: rgb(0x0F0F11), icon: rgb(0x9AA1AD), ..base
        },
        ThemeMode::Windows if system_dark() => {
            let t = white(0.96);
            Theme {
                tint: rgba(0x1C1C1E, if glass { 0.62 } else { 1.0 }), panel: white(0.08), panel_hot: white(0.14), stroke: white(0.14), text: t, text2: white(0.58),
                accent: rgb(system_accent()), track: white(0.18), knob: rgb(0xFFFFFF), knob_on: rgb(0xFFFFFF), seg_fill: white(0.14), seg_text: t, icon: t,
                glow: system_accent(), glow_a: 0.22, ..base
            }
        }
        _ => {
            let (win, t) = (mode == ThemeMode::Windows, rgb(0x1D1D1F));
            let th = Theme { // Padrão Windows, claro
                dark: false, tint: rgba(0xF5F5F7, if glass { 0.70 } else { 1.0 }), panel: white(0.62), panel_hot: white(0.88), stroke: rgba(0, 0.07),
                text: t, text2: rgba(0, 0.52), accent: rgb(system_accent()), danger: rgb(0xD70015), track: rgba(0, 0.10),
                knob: rgb(0xFFFFFF), knob_on: rgb(0xFFFFFF), glow: system_accent(), glow_a: 0.16, seg_text: t, icon: t, ..base
            };
            if win { return th; }
            Theme { // Claro do canvas: branco, preto e laranja só nos interruptores e seleções
                tint: rgb(0xFFFFFF), stroke: rgb(0xD5D9DF), text: rgb(0), text2: rgb(0x4A4F57), accent: rgb(0xFF6633), on_accent: rgb(0), track: rgb(0xD5D9DF),
                knob: rgb(0xF2F2F2), knob_on: rgb(0xF2F2F2), seg_fill: rgb(0), seg_text: rgb(0xFFFFFF), icon: rgb(0), glow: 0xFFFFFF, glow_a: 0.30, ..th
            }
        }
    }
}

/// Medidas do GUIA-DESIGN (px a 100%) e cores semânticas do tema.
#[derive(Clone, Copy, Debug)]
pub struct Tokens { pub accent2: Color, pub warn: Color, pub crit: Color, pub ok: Color, pub overlay: Color }
impl Tokens {
    pub const R_WINDOW: f32 = 16.0;
    pub const R_CARD: f32 = 14.0;
    pub const R_CONTROL: f32 = 10.0;
    pub const R_CHIP: f32 = 8.0;
    /// Espaçamento em grade de 4 px: SP * n.
    pub const SP: f32 = 4.0;
    pub fn of(th: &Theme) -> Self {
        let (accent2, warn, ok, overlay) = if th.classic { (rgb(0xFF8A5C), 0xFFB400, 0x30D158, 0.45) } else if th.neon { (rgb(0xFF8A5C), 0xFFB400, 0x30D158, 0.55) }
            else if th.dark { (rgba(0xFFFFFF, 0.20), 0xFFB400, 0x30D158, 0.50) } else { (rgba(0, 0.10), 0xB06000, 0x30A030, 0.30) };
        Self { accent2, warn: rgb(warn), crit: th.danger, ok: rgb(ok), overlay: rgba(0, overlay) }
    }
}
/// Concentricidade: raio interno = externo - espaçamento, no mínimo 4.
pub fn inner_radius(outer: f32, spacing: f32) -> f32 { (outer - spacing).max(4.0) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{reg, testutil::IsolatedRegistry};
    #[test]
    fn valores_dos_temas() {
        let _r = IsolatedRegistry::new();
        assert_eq!((system_accent(), system_dark()), (0x0067C0, false));
        reg::set_dword_at(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor", 0xFF112233);
        assert_eq!(system_accent(), 0x332211);
        let w = make_theme(ThemeMode::Windows, true);
        assert_eq!((w.dark, w.accent, w.tint, w.glow, w.glow_a), (false, rgb(0x332211), rgba(0xF5F5F7, 0.70), 0x332211, 0.16));
        reg::set_dword_at(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 0);
        let w = make_theme(ThemeMode::Windows, false);
        assert_eq!((w.dark, w.tint, w.text, w.knob_on), (true, rgb(0x1C1C1E), rgba(0xFFFFFF, 0.96), rgb(0xFFFFFF)));
        let l = make_theme(ThemeMode::Light, true);
        assert_eq!((l.dark, l.tint, l.accent, l.on_accent, l.panel, l.glow_a), (false, rgb(0xFFFFFF), rgb(0xFF6633), rgb(0), rgba(0xFFFFFF, 0.62), 0.30));
        let c = make_theme(ThemeMode::Classic, true);
        assert_eq!((c.classic, c.glass, c.text, c.icon), (true, false, rgb(0xFFFFFF), rgb(0xFFFFFF)));
        let c = make_theme(ThemeMode::Crispy, true);
        assert!(c.neon && c.tint == rgba(0x101013, 0.55) && c.danger == rgb(0xFF3B5C));
        assert_eq!(ThemeMode::from_id(99), ThemeMode::Windows);
        assert_eq!((inner_radius(10.0, 4.0), inner_radius(5.0, 4.0)), (6.0, 4.0));
    }
}
