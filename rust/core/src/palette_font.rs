//! Paletas de cor (.ase, .aco) e fontes (.ttf, .otf, .ttc): leitura e folhas de amostra.
use crate::{canvas::Canvas, dib::Dib, error::Res, formats::{be, unreadable}, i18n::t, text::hs, ui::{rect, rgb, rgba, Color, Rect}};
use windows::{core::w, Win32::Graphics::{Direct2D::*, DirectWrite::*}};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swatch { pub name: String, pub r: u8, pub g: u8, pub b: u8 }
impl Swatch {
    pub fn hex(&self) -> String { format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b) }
}

fn clamp255(v: f64) -> u8 { (v + 0.5).clamp(0.0, 255.0) as u8 }
/// De 0 a 1 por canal.
fn from_unit(c: [f64; 3]) -> [u8; 3] { c.map(|v| clamp255(v * 255.0)) }
fn lab(l: f64, a: f64, b: f64) -> [u8; 3] {
    let fy = (l + 16.0) / 116.0;
    let f = |t: f64| if t > 0.206893 { t * t * t } else { (t - 16.0 / 116.0) / 7.787 };
    let (x, y, z) = (0.95047 * f(fy + a / 500.0), f(fy), 1.08883 * f(fy - b / 200.0));
    from_unit([3.2406 * x - 1.5372 * y - 0.4986 * z, -0.9689 * x + 1.8758 * y + 0.0415 * z, 0.0557 * x - 0.2040 * y + 1.0570 * z]
        .map(|c| if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }))
}
fn hsb(h: f64, s: f64, v: f64) -> [u8; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    from_unit(match (h / 60.0) as i32 % 6 { 0 => [c, x, 0.0], 1 => [x, c, 0.0], 2 => [0.0, c, x], 3 => [0.0, x, c], 4 => [x, 0.0, c], _ => [c, 0.0, x] }.map(|k| k + v - c))
}
fn cmyk(c: f64, m: f64, y: f64, k: f64) -> [u8; 3] { from_unit([c, m, y].map(|v| (1.0 - v) * (1.0 - k))) }
/// UTF-16 big-endian até o primeiro zero.
fn utf16_be(b: &[u8]) -> String { String::from_utf16_lossy(&b.chunks_exact(2).map(|c| be(c) as u16).take_while(|c| *c != 0).collect::<Vec<_>>()) }

/// Photoshop .aco (versão 1 e 2, com nomes). Vazio = não deu para ler.
pub fn parse_aco(b: &[u8]) -> Vec<Swatch> {
    let u16 = |o: usize| b.get(o..o + 2).map_or(0, be) as u32;
    let (mut out, mut p) = (vec![], 0);
    for _ in 0..2 {
        if p + 4 > b.len() { break; }
        let (ver, count) = (u16(p), u16(p + 2));
        if !matches!(ver, 1 | 2) { break; }
        p += 4;
        let mut list = vec![];
        for _ in 0..count {
            if p + 10 > b.len() { break; }
            let [space, w, x, y, z] = [0, 2, 4, 6, 8].map(|o| u16(p + o));
            p += 10;
            let u = |v: u32| v as f64 / 65535.0;
            let [r, g, bl] = match space {
                0 => [w, x, y].map(|v| (v >> 8) as u8),
                1 => hsb(u(w) * 360.0, u(x), u(y)),
                2 => cmyk(1.0 - u(w), 1.0 - u(x), 1.0 - u(y), 1.0 - u(z)), // 0 = 100% de tinta
                7 => lab(w as f64 / 100.0, x as u16 as i16 as f64 / 100.0, y as u16 as i16 as f64 / 100.0),
                8 => [clamp255(255.0 - w as f64 / 10000.0 * 255.0); 3],
                _ => [0; 3],
            };
            let mut name = String::new();
            if ver == 2 && p + 8 <= b.len() {
                let len = be(&b[p + 4..p + 8]) as usize * 2;
                p += 8;
                let Some(n) = b.get(p..p + len) else { return out };
                name = utf16_be(n);
                p += len;
            }
            list.push(Swatch { name, r, g, b: bl });
        }
        if !list.is_empty() { out = list; } // a seção v2 (com nomes) substitui a v1
    }
    out
}

/// Adobe Swatch Exchange (.ase). Vazio = não deu para ler.
pub fn parse_ase(b: &[u8]) -> Vec<Swatch> {
    let mut out = vec![];
    if b.len() < 12 || !b.starts_with(b"ASEF") { return out; }
    let mut p = 12;
    for _ in 0..be(&b[8..12]) {
        let Some(h) = b.get(p..p + 6) else { break };
        let Some(q) = b.get(p + 6..p + 6 + be(&h[2..]) as usize) else { break };
        p += 6 + q.len();
        if be(&h[..2]) != 1 || q.len() < 2 { continue; }
        let n = be(&q[..2]) as usize * 2;
        let (Some(name), Some(c)) = (q.get(2..2 + n), q.get(2 + n..).filter(|c| c.len() >= 4)) else { continue };
        let f: Vec<f64> = c[4..].chunks_exact(4).take(4).map(|v| f32::from_bits(be(v) as u32) as f64).collect();
        let [r, g, bl] = match (&c[..4], &f[..]) {
            (b"RGB ", [r, g, b, ..]) => from_unit([*r, *g, *b]),
            (b"CMYK", [c, m, y, k]) => cmyk(*c, *m, *y, *k),
            (b"LAB ", [l, a, b, ..]) => lab(l * 100.0, *a, *b),
            (b"Gray", [g, ..]) => from_unit([*g; 3]),
            _ => continue,
        };
        out.push(Swatch { name: utf16_be(name), r, g, b: bl });
    }
    out
}

// ---------- desenho ----------
fn fill(c: &Canvas, r: Rect, radius: f32, k: Color, line: bool) {
    let Ok(b) = (unsafe { c.rt.CreateSolidColorBrush(&k, None) }) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
    unsafe { if line { c.rt.DrawRoundedRectangle(&rr, &b, 1.0, None) } else { c.rt.FillRoundedRectangle(&rr, &b) } }
}
struct Face<'a> { family: &'a str, coll: Option<&'a IDWriteFontCollection1>, weight: DWRITE_FONT_WEIGHT, style: DWRITE_FONT_STYLE, stretch: DWRITE_FONT_STRETCH }
impl Face<'_> {
    const fn ui(weight: DWRITE_FONT_WEIGHT) -> Self { Self { family: "Segoe UI", coll: None, weight, style: DWRITE_FONT_STYLE_NORMAL, stretch: DWRITE_FONT_STRETCH_NORMAL } }
}
/// Uma linha com reticências ou, com `wrap`, várias.
fn text(c: &Canvas, s: &str, r: Rect, size: f32, k: Color, face: &Face, wrap: bool) -> Res<()> {
    unsafe {
        let dw = crate::fonts::dwrite()?;
        let coll = face.coll.map(windows::core::Interface::cast::<IDWriteFontCollection>).transpose()?;
        let f = dw.CreateTextFormat(&hs(face.family), coll.as_ref(), face.weight, face.style, face.stretch, size, w!("pt-br"))?;
        let b = c.rt.CreateSolidColorBrush(&k, None)?;
        if !wrap {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if let Ok(e) = dw.CreateEllipsisTrimmingSign(&f) { f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &e)?; }
        }
        c.rt.DrawText(&s.encode_utf16().collect::<Vec<_>>(), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        Ok(())
    }
}
const INK: Color = rgb(0x1D1D1F);
const SOFT: Color = rgb(0x6E6E73);

/// Grade de amostras. Com espaço, cada uma ganha nome e HEX (na prévia); pequena (miniatura), só as cores.
pub fn render_palette(sw: &[Swatch], cx: u32) -> Res<Dib> {
    if sw.is_empty() { return Err(unreadable()); }
    let labels = cx >= 400;
    let cols = ((sw.len() as f64 * if labels { 1.6 } else { 1.0 }).sqrt().ceil() as usize).clamp(1, if labels { 8 } else { 12 });
    let rows = sw.len().div_ceil(cols) as f32;
    let w = cx as f32;
    let (pad, gap) = if labels { (w * 0.03, w * 0.02) } else { (w * 0.05, w * 0.025) };
    let cell = (w - 2.0 * pad - (cols - 1) as f32 * gap) / cols as f32;
    let text_h = if labels { (cell * 0.42).max(28.0) } else { 0.0 };
    let mut h = (2.0 * pad + rows * (cell + text_h) + (rows - 1.0) * gap) as u32;
    if !labels { h = h.max(cx); } // miniatura quadrada
    let h = h.min(16384);
    let c = Canvas::new(cx, h)?;
    unsafe { c.rt.Clear(Some(&rgb(0xFFFFFF))); }
    let top = if labels { pad } else { (h as f32 - (rows * cell + (rows - 1.0) * gap)) / 2.0 };
    for (i, s) in sw.iter().enumerate() {
        let (x, y) = (pad + (i % cols) as f32 * (cell + gap), top + (i / cols) as f32 * (cell + text_h + gap));
        if y > h as f32 { break; }
        let r = rect(x, y, x + cell, y + cell);
        fill(&c, r, cell * 0.14, rgb((s.r as u32) << 16 | (s.g as u32) << 8 | s.b as u32), false);
        fill(&c, r, cell * 0.14, rgba(0, 0.08), true);
        if labels {
            let fs = (cell * 0.11).clamp(10.0, 15.0);
            let y = y + cell + 4.0;
            let hex = s.hex();
            text(&c, if s.name.is_empty() { &hex } else { &s.name }, rect(x, y, x + cell, y + fs * 1.4), fs, INK, &Face::ui(DWRITE_FONT_WEIGHT_SEMI_BOLD), false)?;
            if !s.name.is_empty() { text(&c, &hex, rect(x, y + fs * 1.35, x + cell, y + fs * 2.8), fs * 0.9, SOFT, &Face::ui(DWRITE_FONT_WEIGHT_NORMAL), false)?; }
        }
    }
    c.finish()
}

pub fn is_font_magic(m: &[u8]) -> bool { [&[0, 1, 0, 0], b"OTTO", b"true", b"ttcf"].iter().any(|k| m.starts_with(*k)) }

/// A primeira fonte de um arquivo, aberta da memória, sem instalar (Windows 10 1703+).
pub struct FontFile {
    f5: IDWriteFactory5, loader: IDWriteInMemoryFontFileLoader, coll: Option<IDWriteFontCollection1>,
    pub family: String, pub style: String, pub glyphs: u32,
    weight: DWRITE_FONT_WEIGHT, fstyle: DWRITE_FONT_STYLE, stretch: DWRITE_FONT_STRETCH,
}
impl Drop for FontFile { fn drop(&mut self) { self.coll = None; unsafe { let _ = self.f5.UnregisterFontFileLoader(&self.loader); } } }
impl FontFile {
    pub fn open(data: &[u8]) -> Res<Self> {
        fn first(n: &IDWriteLocalizedStrings) -> windows::core::Result<String> {
            unsafe {
                let mut b = vec![0u16; n.GetStringLength(0)? as usize + 1];
                n.GetString(0, &mut b)?;
                Ok(crate::text::from_wide(&b))
            }
        }
        unsafe {
            let f5: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let loader = f5.CreateInMemoryFontFileLoader()?;
            f5.RegisterFontFileLoader(&loader)?;
            let mut o = Self { f5, loader, coll: None, family: String::new(), style: String::new(), glyphs: 0, weight: DWRITE_FONT_WEIGHT_NORMAL, fstyle: DWRITE_FONT_STYLE_NORMAL, stretch: DWRITE_FONT_STRETCH_NORMAL };
            let file = o.loader.CreateInMemoryFontFileReference(&o.f5, data.as_ptr() as _, u32::try_from(data.len()).map_err(|_| unreadable())?, None)?;
            let b = o.f5.CreateFontSetBuilder()?;
            b.AddFontFile(&file)?;
            let coll = o.f5.CreateFontCollectionFromFontSet(&b.CreateFontSet()?)?;
            let fam = coll.GetFontFamily(0)?;
            o.family = first(&fam.GetFamilyNames()?)?;
            if o.family.is_empty() { return Err(unreadable()); }
            if let Ok(font) = fam.GetFont(0) {
                (o.weight, o.fstyle, o.stretch) = (font.GetWeight(), font.GetStyle(), font.GetStretch());
                o.style = font.GetFaceNames().and_then(|n| first(&n)).unwrap_or_default();
                o.glyphs = font.CreateFontFace().map_or(0, |f| f.GetGlyphCount() as u32);
            }
            o.coll = Some(coll);
            Ok(o)
        }
    }
}

/// Folha de amostra: nome, alfabeto e frases em vários tamanhos.
pub fn render_font(data: &[u8], cx: u32) -> Res<Dib> {
    let ff = FontFile::open(data)?;
    let small = cx < 400;
    let (w, h) = (cx as f32, if small { cx } else { (cx as f32 * 1.3) as u32 });
    let c = Canvas::new(cx, h)?;
    unsafe { c.rt.Clear(Some(&rgb(0xFFFFFF))); }
    let face = Face { family: &ff.family, coll: ff.coll.as_ref(), weight: ff.weight, style: ff.fstyle, stretch: ff.stretch };
    let sample = |s: &str, y: f32, size: f32, wrap: bool| text(&c, s, rect(w * 0.06, y, w * 0.94, y + size * if wrap { 3.0 } else { 1.5 }), size, INK, &face, wrap);
    if small { // miniatura: "Aa" grande
        let h = h as f32;
        sample("Aa", h * 0.18, w * 0.42, false)?;
        text(&c, &ff.family, rect(w * 0.06, h * 0.78, w * 0.94, h * 0.94), w * 0.08, SOFT, &Face::ui(DWRITE_FONT_WEIGHT_NORMAL), false)?;
        return c.finish();
    }
    let u = w / 100.0;
    let mut y = 5.0 * u;
    let title = if ff.style.is_empty() { ff.family.clone() } else { format!("{} · {}", ff.family, ff.style) };
    text(&c, &title, rect(6.0 * u, y, 94.0 * u, y + 5.0 * u), 3.2 * u, SOFT, &Face::ui(DWRITE_FONT_WEIGHT_SEMI_BOLD), false)?;
    y += 7.0 * u;
    for (s, size, step) in [("Aa Bb Cc", 13.0, 19.0), ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", 5.2, 8.0), ("abcdefghijklmnopqrstuvwxyz", 5.2, 8.0), ("0123456789 !?&@#%()", 5.2, 10.0)] {
        sample(s, y, size * u, false)?;
        y += step * u;
    }
    for s in [6.5, 4.5, 3.2, 2.4] {
        sample(t("A rápida raposa marrom pula sobre o cão preguiçoso.", "The quick brown fox jumps over the lazy dog.", "El veloz murciélago hindú comía feliz cardillo y kiwi."), y, s * u, true)?;
        y += s * u * if s > 4.0 { 3.0 } else { 2.6 };
    }
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{extras::{write_aco, write_ase}, win::Com};
    fn sw(name: &str, c: u32) -> Swatch { Swatch { name: name.into(), r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8 } }
    #[test]
    fn ida_e_volta() {
        let l = [sw("Azul Royal ção 🎨", 0x1A2B3C), sw("", 0xFFFFFF), sw("P", 0)];
        // Erro herdado do C++: ele grava 6 bytes antes do nome e lê 8, então a volta cai na seção v1, sem nomes (cores certas).
        assert_eq!(parse_aco(&write_aco(&l).unwrap()), l.clone().map(|s| Swatch { name: String::new(), ..s }));
        let mut named = l.clone();
        named[1].name = "#FFFFFF".into(); // o ASE não aceita nome vazio
        assert_eq!(parse_ase(&write_ase(&l).unwrap()), named);
        for b in [write_aco(&l).unwrap(), write_ase(&l).unwrap()] {
            for n in 0..b.len() { parse_aco(&b[..n]); parse_ase(&b[..n]); }
            for i in 0..b.len() { let mut x = b.clone(); x[i] = 0xFF; parse_aco(&x); parse_ase(&x); }
        }
    }
    #[test]
    fn espacos_de_cor() {
        let one = |space: u16, v: [u16; 4]| { let mut b = vec![0, 1, 0, 1]; for x in [space, v[0], v[1], v[2], v[3]] { b.extend(x.to_be_bytes()); } let s = parse_aco(&b).remove(0); [s.r, s.g, s.b] };
        assert_eq!(one(1, [21845, 65535, 65535, 0]), [0, 255, 0]);
        assert_eq!(one(2, [0, 65535, 65535, 65535]), [0, 255, 255]);
        assert_eq!(one(7, [10000, 0, 0, 0]), [255; 3]);
        assert_eq!(one(8, [5000, 0, 0, 0]), [128; 3]);
        assert_eq!(one(99, [1; 4]), [0; 3]);
    }
    #[test]
    fn folhas() {
        let _c = Com::sta();
        let d = render_palette(&[sw("A", 0xFF0000), sw("B", 0x00FF00)], 100).unwrap();
        assert_eq!((d.w, d.ht), (100, 100));
        let at = |x: usize| &d.pixels()[(50 * 100 + x) * 4..][..4];
        assert_eq!((at(27), at(73)), (&[0, 0, 255, 255][..], &[0, 255, 0, 255][..]));
        assert!(render_palette(&vec![sw("nome comprido demais para caber", 0x336699); 70], 800).unwrap().ht > 800);
        assert!(render_palette(&[], 100).is_err());
        let f = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/Inter-700.otf")).unwrap();
        let ff = FontFile::open(&f).unwrap();
        assert_eq!((ff.family.as_str(), ff.glyphs > 500), ("Inter", true), "{}", ff.style);
        for (cx, h) in [(256, 256), (800, 1040)] {
            let d = render_font(&f, cx).unwrap();
            assert!(d.ht == h && d.pixels().chunks_exact(4).filter(|p| p[0] < 100).count() > 500);
        }
        assert!(FontFile::open(&f[..100]).is_err() && render_font(b"lixo", 256).is_err());
    }
}
