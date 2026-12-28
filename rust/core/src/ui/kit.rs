// kit.rs - peças que a Limpeza criou e os widgets, a ilha e a música também usam (ClColors, ClCheckbox, ClButton do CleanUi.inc.h),
// e as cores de destaque da agenda (AccentOf, OnAccentOf). ClText e ClMeasure são Painter::text e Painter::measure.
// Os raios não levam a escala: o C++ também não multiplica aqui.
use super::{painter::*, *};
use crate::config::cfg;

#[derive(Debug, Clone, Copy)]
pub struct Palette { pub panel: Color, pub line: Color, pub used: Color, pub track: Color, pub accent: Color, pub on_accent: Color, pub warn: Color, pub box_: Color, pub hover: Color }
impl Palette {
    pub fn of(th: &Theme) -> Self {
        let pick = |classic, dark, light| if th.classic { classic } else if th.dark { dark } else { light };
        Self {
            accent: th.accent, on_accent: th.on_accent,
            line: if th.neon { rgb(0x232326) } else { pick(rgb(0x4A4F57), rgba(0xFFFFFF, 0.10), rgb(0xD5D9DF)) },
            panel: if th.neon { rgba(0xFFFFFF, 0.045) } else { pick(rgb(0x3A3F47), rgba(0xFFFFFF, 0.05), rgb(0xF5F5F7)) },
            used: pick(rgb(0x8A919C), rgb(0x5A5A62), rgb(0xAEB4BD)),
            track: pick(rgb(0x2A2F36), rgba(0xFFFFFF, 0.08), rgb(0xECEDF0)),
            warn: if th.dark { rgb(0xFFB199) } else { rgb(0xB23A0E) },
            box_: pick(rgb(0xB5BAC2), rgb(0xA1A1A8), rgb(0x8A909A)),
            hover: if th.dark { rgba(0xFFFFFF, 0.06) } else { rgba(0x000000, 0.04) },
        }
    }
}
const CHECK: &str = "M20 6L9 17l-5-5";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check { Off, On, Partial }
pub fn checkbox(p: &mut Painter, c: &Palette, r: Rect, state: Check) {
    let s = p.s;
    if state == Check::Off { return p.stroke(r, Tokens::R_CONTROL, c.box_, 1.5 * s); }
    if p.th.neon { p.neon(r, 5.0 * s, 1.0); }
    p.fill(r, Tokens::R_CONTROL, c.accent);
    if state == Check::On { return p.feather(CHECK, r, 13.0 * s, c.on_accent, 3.0); }
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    p.fill(rect(cx - 4.5 * s, cy - 1.25 * s, cx + 4.5 * s, cy + 1.25 * s), s, c.on_accent);
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Button<'a> { pub primary: bool, pub hot: bool, pub disabled: bool, pub icon: Option<&'a str> }
/// O fundo acende (~200 ms) e afunda ao clicar; a chave da animação vem da posição.
pub fn button(p: &mut Painter, c: &Palette, r0: Rect, label: &str, b: Button) {
    let (s, lit) = (p.s, b.hot && !b.disabled);
    let key = 0x5000 + (r0.left / 4.0) as i32 * 977 + (r0.top / 4.0) as i32;
    let r = p.press(r0, key, lit);
    let hk = p.a(key * 4 + 1, if lit { 1.0 } else { 0.0 }, 200.0, false, false);
    let rad = if p.th.neon { (r.bottom - r.top) / 2.0 } else { Tokens::R_CONTROL };
    let main = Color { a: if b.disabled { 0.35 } else { c.accent.a }, ..c.accent };
    if b.primary {
        if p.th.neon && !b.disabled { p.neon(r, rad, 1.0); }
        p.fill(r, rad, main);
        if lit { p.fill(r, rad, rgba(0xFFFFFF, 0.14)); }
    } else if p.th.neon {
        p.fill(r, rad, rgba(0xFFFFFF, 0.04));
        p.neon(r, rad, hk);
        p.fill(r, rad, rgba(neon_color(), 0.16 * hk));
        p.stroke(r, rad, mix(rgba(0xFFFFFF, 0.12), c.accent, hk), s);
    } else {
        p.fill(r, rad, fade(c.hover, hk));
        p.stroke(r, rad, c.line, s);
    }
    let tc = if b.primary { c.on_accent } else if p.th.neon { mix(p.th.text, c.accent, hk) } else { p.th.text };
    let (tw, iw) = (p.measure(label, 14.0, SEMI_BOLD), if b.icon.is_some() { 22.0 * s } else { 0.0 });
    let x0 = (r.left + r.right) / 2.0 - (tw + iw) / 2.0;
    if let Some(d) = b.icon { p.feather(d, rect(x0, r.top, x0 + 16.0 * s, r.bottom), 15.0 * s, tc, 2.0); }
    p.text(label, rect(x0 + iw, r.top, x0 + iw + tw + 4.0 * s, r.bottom), 14.0, tc, SEMI_BOLD, LEFT);
}

fn windows_mode() -> bool { cfg().theme_mode == ThemeMode::Windows as u32 }
pub fn accent_of(th: &Theme) -> Color {
    if th.classic { rgb(0xFF6633) } else if th.neon { rgb(neon_color()) } else if windows_mode() { th.accent } else if th.dark { rgb(0xE6E6E8) } else { rgb(0x1D1D1F) }
}
pub fn on_accent_of(th: &Theme) -> Color {
    if th.classic { rgb(0) } else if th.neon || (th.dark && !windows_mode()) { rgb(0x0E0E10) } else { rgb(0xFFFFFF) }
}
