//! WallClock: HH:MM no centro do monitor principal, com a largura escolhida (1% a 100% do monitor).
use super::{cover, monitors, Config, Layer};
use crate::win;
use vizu_core::{fonts, text::hs, ui::{d2d, rect, rgba}};
use windows::{core::{Interface, Result, BOOL}, Win32::{Foundation::E_FAIL, Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Gdi::*}, System::SystemInformation::GetLocalTime}};
use windows_numerics::{Matrix3x2, Vector2};

/// Contorno dos números, guardado até mudar a hora ou a fonte.
#[derive(Default)]
pub struct Clock { key: String, shape: Option<(ID2D1PathGeometry, D2D_RECT_F)> }

/// Pela fonte do GDI, a mesma lista do seletor: vale para qualquer fonte que ele mostre (itálicos, pesos como "Arial Black",
/// fontes do Adobe Fonts que o DirectWrite não enxerga). As embutidas (Inter) o GDI não conhece.
unsafe fn face(family: &str, weight: u32, italic: bool) -> Result<IDWriteFontFace> {
    if let Some(all) = fonts::collection_for(family) {
        let (mut i, mut found) = (0, BOOL(0));
        all.FindFamilyName(&hs(family), &mut i, &mut found)?;
        if found.as_bool() {
            let style = if italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
            return all.GetFontFamily(i)?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STRETCH_NORMAL, style)?.CreateFontFace();
        }
    }
    let mut lf = LOGFONTW { lfHeight: -100, lfWeight: weight as i32, lfItalic: italic as u8, lfCharSet: DEFAULT_CHARSET, lfQuality: ANTIALIASED_QUALITY, ..Default::default() };
    for (to, c) in lf.lfFaceName[..31].iter_mut().zip(family.encode_utf16()) { *to = c; }
    let (font, dc) = (CreateFontIndirectW(&lf), CreateCompatibleDC(None));
    let old = SelectObject(dc, font.into());
    let r = fonts::dwrite().and_then(|f| f.GetGdiInterop()).and_then(|g| g.CreateFontFaceFromHdc(dc));
    SelectObject(dc, old);
    let _ = (DeleteDC(dc), DeleteObject(font.into()));
    r
}
unsafe fn outline(text: &str, family: &str, weight: u32, italic: bool) -> Result<(ID2D1PathGeometry, D2D_RECT_F)> {
    let (face, cps) = (face(family, weight, italic)?, text.chars().map(u32::from).collect::<Vec<_>>());
    let n = cps.len();
    let (mut idx, mut gm, mut fm) = (vec![0u16; n], vec![DWRITE_GLYPH_METRICS::default(); n], DWRITE_FONT_METRICS::default());
    face.GetMetrics(&mut fm);
    face.GetGlyphIndices(cps.as_ptr(), n as u32, idx.as_mut_ptr())?;
    face.GetDesignGlyphMetrics(idx.as_ptr(), n as u32, gm.as_mut_ptr(), false)?;
    let adv: Vec<f32> = gm.iter().map(|g| g.advanceWidth as f32 * 100.0 / fm.designUnitsPerEm.max(1) as f32).collect();
    let geo = d2d()?.CreatePathGeometry()?;
    let sink = geo.Open()?;
    face.GetGlyphRunOutline(100.0, idx.as_ptr(), Some(adv.as_ptr()), None, n as u32, false, false, &sink)?;
    sink.Close()?;
    let b = geo.GetBounds(None)?;
    if b.right - b.left < 1.0 { return Err(E_FAIL.into()); }
    Ok((geo, b))
}
/// Escala e deslocamento para o contorno `b` ocupar `size`% da largura do monitor, no centro dele.
fn place(m: &D2D_RECT_F, b: &D2D_RECT_F, size: u32) -> Matrix3x2 {
    let (mw, mh) = (m.right - m.left, m.bottom - m.top);
    let k = (mw * size.clamp(1, 100) as f32 / 100.0 / (b.right - b.left)).min(mh * 0.9 / (b.bottom - b.top));
    Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: m.left + mw / 2.0 - (b.left + b.right) / 2.0 * k, M32: m.top + mh / 2.0 - (b.top + b.bottom) / 2.0 * k }
}

impl Layer {
    /// Papel de parede a 1/16 com filtro cúbico: ampliado de volta com filtro linear, vira um desfoque suave.
    unsafe fn blur(&self, rt: &ID2D1RenderTarget) -> Result<ID2D1Bitmap> {
        let (wall, full) = (self.wall.image.as_ref().ok_or(E_FAIL)?, rt.GetSize());
        let small = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: (full.width / 16.0).max(1.0), height: (full.height / 16.0).max(1.0) }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
        let (dc, z) = (small.cast::<ID2D1DeviceContext>().ok(), wall.GetSize());
        small.BeginDraw();
        small.Clear(Some(&D2D1_COLOR_F { a: 1.0, ..Default::default() }));
        for m in monitors() {
            let m = self.local(&win::monitor_info(m).rcMonitor);
            let sixteenth = |r: D2D_RECT_F| rect(r.left / 16.0, r.top / 16.0, r.right / 16.0, r.bottom / 16.0);
            let to = sixteenth(cover(&m, z.width, z.height));
            small.PushAxisAlignedClip(&sixteenth(m), D2D1_ANTIALIAS_MODE_ALIASED);
            match &dc {
                Some(dc) => dc.DrawBitmap(wall, Some(&to), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                None => small.DrawBitmap(wall, Some(&to), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            }
            small.PopAxisAlignedClip();
        }
        small.EndDraw(None, None)?;
        small.GetBitmap()
    }
    pub(super) unsafe fn draw_clock(&mut self, rt: &ID2D1RenderTarget, c: &Config) -> Result<()> {
        let t = GetLocalTime();
        let (text, family) = (format!("{:02}:{:02}", t.wHour, t.wMinute), if c.clock_font.is_empty() { "Segoe UI" } else { &c.clock_font });
        let key = format!("{family}|{}|{}|{text}", c.clock_weight, c.clock_italic);
        if self.clock.key != key { self.clock = Clock { shape: outline(&text, family, c.clock_weight, c.clock_italic).ok(), key }; }
        let Some((geo, b)) = &self.clock.shape else { return Ok(()) };
        let at = place(&self.local(&win::monitor_info(win::primary_monitor()).rcMonitor), b, c.clock_size);
        let shape = d2d()?.CreateTransformedGeometry(geo, &at)?;
        let op = c.clock_opacity.clamp(0.05, 1.0);
        if c.clock_glass { // vidro: o papel de parede desfocado preenche os números, com um véu claro por cima
            if self.wall.blur.is_none() { self.wall.blur = self.blur(rt).ok(); }
            if let Some(b) = &self.wall.blur {
                let clamp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
                let brush = rt.CreateBitmapBrush(b, Some(&clamp), None)?;
                brush.SetTransform(&Matrix3x2 { M11: 16.0, M22: 16.0, ..Default::default() });
                rt.FillGeometry(&shape, &brush, None);
            }
            rt.FillGeometry(&shape, &rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 0.18 * op + 0.04), None)?, None);
            return Ok(());
        }
        let n = c.clock_count.clamp(1, 3) as usize;
        if n == 1 { rt.FillGeometry(&shape, &rt.CreateSolidColorBrush(&rgba(c.clock_colors[0], op), None)?, None); return Ok(()); }
        let stops: Vec<_> = (0..n).map(|i| D2D1_GRADIENT_STOP { position: i as f32 / (n - 1) as f32, color: rgba(c.clock_colors[i], op) }).collect(); // sempre de cima para baixo
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: b.top * at.M22 + at.M32 }, endPoint: Vector2 { X: 0.0, Y: b.bottom * at.M22 + at.M32 } };
        rt.FillGeometry(&shape, &rt.CreateLinearGradientBrush(&line, None, &rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?)?, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tamanho_e_centro() {
        let (m, b) = (rect(1000.0, 0.0, 3000.0, 1000.0), rect(10.0, -80.0, 210.0, 20.0));
        let at = place(&m, &b, 50); // 1000 de largura
        assert_eq!((at.M11, b.left * at.M11 + at.M31, b.right * at.M11 + at.M31, b.top * at.M22 + at.M32), (5.0, 1500.0, 2500.0, 250.0));
        assert_eq!(place(&m, &b, 100).M11, 9.0); // a altura limita em 90%
        let (_, r) = unsafe { outline("12:34", "Inter", 600, false) }.unwrap();
        assert!(r.right - r.left > 150.0 && (60.0..90.0).contains(&(r.bottom - r.top)), "{r:?}");
        assert!(unsafe { outline("12:34", "Arial", 700, true) }.is_ok());
    }
}
