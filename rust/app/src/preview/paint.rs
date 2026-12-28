//! O desenho da prévia (Vizu.cpp 1037-1387): imagem, setas, conta-gotas e as barras de cada tema.
use super::{center, hex, View};
use crate::app;
use std::{cell::RefCell, collections::HashSet, mem::ManuallyDrop};
use vizu_core::{color_info, config::cfg, diag, formats::Info, i18n::t, text::{from_wide, lower}, ui::*, win::now_ms};
use windows::{core::{Interface, Result}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Gdi::*}}};
use windows_numerics::{Matrix3x2, Vector2};

fn file_size(b: u64) -> String {
    let b = b as f64;
    if b >= (1u64 << 30) as f64 { format!("{:.1} GB", b / 1073741824.0) } else if b >= (1u64 << 20) as f64 { format!("{:.1} MB", b / 1048576.0) } else { format!("{:.0} KB", (b / 1024.0).max(1.0)) }.replace('.', ",")
}
/// Fontes do Windows e seus nomes completos; relida a cada minuto: as ativadas há pouco (Adobe Fonts) também contam.
fn font_here(family: &str) -> bool {
    thread_local! { static ALL: RefCell<(f64, HashSet<String>)> = RefCell::default(); }
    unsafe extern "system" fn each(lf: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, p: LPARAM) -> i32 {
        let (all, e) = (&mut *(p.0 as *mut HashSet<String>), &*(lf as *const ENUMLOGFONTEXW));
        all.insert(lower(from_wide(&e.elfLogFont.lfFaceName).trim_start_matches('@')));
        all.insert(lower(&from_wide(&e.elfFullName)));
        1
    }
    ALL.with_borrow_mut(|(at, all)| {
        if all.is_empty() || now_ms() - *at > 60_000.0 {
            all.clear();
            unsafe {
                let dc = GetDC(None);
                EnumFontFamiliesExW(dc, &LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() }, Some(each), LPARAM(all as *mut _ as isize), 0);
                ReleaseDC(None, dc);
            }
            *at = now_ms();
        }
        all.contains(&lower(family))
    })
}
/// Informações em etiquetas, na ordem em que somem quando falta espaço (da última para a primeira).
fn chips(info: Option<&Info>, size: u64) -> Vec<String> {
    let Some(i) = info else { return vec![t("Carregando informações…", "Loading details…", "Cargando información…").into()] };
    let mut v = vec![];
    if i.w > 0 && i.h > 0 {
        v.push(format!("{} × {} px", i.w, i.h));
        if i.dpi >= 1.0 && i.note.is_empty() { v.push(format!("{:.0} dpi · {} × {} cm", i.dpi, cm(i.w, i.dpi), cm(i.h, i.dpi))); }
    }
    let mut add = |s: &str| if !s.is_empty() { v.push(s.into()); };
    add(&i.page_size);
    if i.pages > 1 { add(&format!("{} {}", i.pages, t("páginas", "pages", "páginas"))); }
    if !i.color.is_empty() { add(&if i.bits > 0 { format!("{} · {} bits", i.color, i.bits) } else { i.color.clone() }); }
    add(&i.camera);
    if size > 0 { add(&file_size(size)); }
    add(&i.app);
    add(&i.note);
    v
}
fn cm(px: u32, dpi: f64) -> String { format!("{:.1}", px as f64 / dpi * 2.54).replace('.', ",") }

impl View {
    /// Solta o que foi criado na superfície do Direct2D.
    pub(super) fn discard(&mut self) { (self.gpu, self.checker) = (None, None); self.surf.release(); }

    /// Xadrez para transparência.
    fn make_checker(rt: &ID2D1RenderTarget, dark: bool) -> Option<ID2D1BitmapBrush> {
        let (a, b) = if dark { (0xFF3A3A3Cu32, 0xFF2C2C2E) } else { (0xFFFFFFFF, 0xFFE5E5EA) };
        let cells: Vec<u32> = (0..256).map(|i| if (i % 16 < 8) != (i / 16 < 8) { a } else { b }).collect();
        unsafe {
            let bmp = rt.CreateBitmap(D2D_SIZE_U { width: 16, height: 16 }, Some(cells.as_ptr() as _), 64, &bitmap_props()).ok()?;
            rt.CreateBitmapBrush(&bmp, Some(&D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }), None).ok()
        }
    }

    pub(super) fn paint(&mut self, h: HWND) {
        let th = app::theme();
        let Some(rt) = self.surf.begin(h) else { return };
        unsafe {
            self.max_tex = rt.GetMaximumBitmapSize();
            if self.checker.is_none() { self.checker = Self::make_checker(&rt, th.dark); }
            if self.gpu.is_none() {
                if let Some(d) = &self.dib { self.gpu = rt.CreateBitmap(D2D_SIZE_U { width: d.w, height: d.ht }, Some(d.pixels().as_ptr() as _), d.stride() as u32, &bitmap_props()).map_err(|e| diag::log(&format!("prévia na placa de vídeo: {e}"))).ok(); }
            }
            let size = rt.GetSize();
            rt.Clear(Some(&if th.classic { rgb(0x23272E) } else { th.tint }));
            if !th.classic { backdrop(&rt, &th, size.width, size.height); }
            let mut an = std::mem::take(&mut self.anim);
            an.frame();
            if let Ok(p) = Painter::new(&rt, &th, self.ui) {
                let mut p = p.with_anim(&mut an).with_mouse(self.mouse.x as f32, self.mouse.y as f32, false);
                self.image(&mut p);
                if self.pages > 1 { for d in [-1, 1] { self.page_arrow(&mut p, d); } }
                self.picker(&p, size);
                if th.classic { self.classic_bars(&p, size); } else { self.glass_bars(&mut p, size); }
            }
            if !th.classic { an.pump(h); }
            self.anim = an;
        }
        if !self.surf.end() { (self.gpu, self.checker) = (None, None); super::redraw(); } // o Windows perdeu a superfície: pinta de novo
    }

    /// Imagem flutuando, com cantos arredondados; entra crescendo de 97% com fade.
    fn image(&self, p: &mut Painter) {
        let a = self.area();
        let loading = t("Carregando…", "Loading…", "Cargando…");
        let (Some(gpu), Some(d)) = (&self.gpu, &self.dib) else { return p.text(loading, a, 13.0, p.th.text2, NORMAL, CENTER) };
        let x = ((now_ms() - self.started) as f32 * anim_speed() / 160.0).clamp(0.0, 1.0);
        let anim = 1.0 - (1.0 - x).powi(3);
        let k = 0.97 + 0.03 * anim;
        let (w, h, (cx, cy)) = (self.nw * self.scale * k, self.nh * self.scale * k, center(&a));
        let (cx, cy) = (cx + self.ox, cy + self.oy);
        let dst = rect(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
        let (bars, radius) = (p.th.classic, if p.th.classic { 8.0 } else { 14.0 } * p.s);
        if self.fit && !bars { p.shadow(dst, radius); }
        let clip = if self.fit { dst } else { a };
        let draw = || -> Result<()> {
            unsafe {
                let g: ID2D1Geometry = p.fac.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: clip, radiusX: radius, radiusY: radius })?.cast()?;
                let layer = p.rt.CreateLayer(None)?;
                let mut lp = D2D1_LAYER_PARAMETERS { contentBounds: rect(f32::MIN, f32::MIN, f32::MAX, f32::MAX), geometricMask: ManuallyDrop::new(Some(g)), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(), opacity: anim, opacityBrush: ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS_NONE };
                p.rt.PushLayer(&lp, &layer);
                ManuallyDrop::drop(&mut lp.geometricMask);
                if self.alpha { if let Some(c) = &self.checker { p.rt.FillRectangle(&dst, c); } }
                let peep = w / d.w as f32 >= 3.0; // zoom alto: pixels nítidos
                match p.rt.cast::<ID2D1DeviceContext>() {
                    Ok(dc) => dc.DrawBitmap(gpu, Some(&dst), 1.0, if peep { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC }, None, None),
                    Err(_) => p.rt.DrawBitmap(gpu, Some(&dst), 1.0, if peep { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }, None),
                }
                p.rt.PopLayer();
            }
            Ok(())
        };
        let _ = draw();
        if self.fit && !bars { p.stroke(dst, radius, p.th.stroke, 1.0); }
    }

    fn page_arrow(&self, p: &mut Painter, d: i32) {
        let (r, on, hot, th) = (self.arrow(d), self.can_go(d), self.arrow_hot == d, p.th);
        let (rad, glyph) = ((r.bottom - r.top) / 2.0, if d < 0 { '\u{E76B}' } else { '\u{E76C}' });
        if th.neon { // Crispy: translúcido; acende em laranja com neon ao passar o mouse
            let k = p.a(0x20 + d, if hot && on { 1.0 } else { 0.0 }, 200.0, false, false);
            p.fill(r, rad, rgba(0x101013, 0.55));
            p.neon(r, rad, k);
            p.fill(r, rad, rgba(neon_color(), 0.16 * k));
            p.stroke(r, rad, mix(rgba(0xFFFFFF, 0.14), th.accent, k), 1.0);
            return p.icon(glyph, r, 14.0, if on { mix(th.text, th.accent, k) } else { th.text2 });
        }
        p.fill(r, rad, if th.dark { rgba(0x1C1C1E, if hot { 0.85 } else { 0.6 }) } else { rgba(0xFFFFFF, if hot { 0.95 } else { 0.75 }) });
        p.stroke(r, rad, th.stroke, 1.0);
        p.icon(glyph, r, 14.0, if on { th.text } else { th.text2 });
    }

    /// Conta-gotas: cartão claro com a cor, o HEX e, embaixo, CMYK e PANTONE aproximados (clique copia só o HEX).
    fn picker(&self, p: &Painter, size: D2D_SIZE_F) {
        let Some((c, at)) = self.pick.filter(|_| cfg().picker && !self.dragging) else { return };
        let (s, hex) = (p.s, hex(c));
        let lead = t("Sugestão: ", "Suggestion: ", "Sugerencia: ");
        let (cmyk, pms) = color_info::of(c).map(|i| (format!("{lead}{}", i.cmyk),
            format!("{lead}{}", if i.pantone.is_empty() { t("PANTONE sem equivalente próximo", "no close PANTONE match", "sin PANTONE cercano").into() } else { format!("PANTONE {}", i.pantone) }))).unwrap_or_default();
        let (w, h) = (p.measure(&hex, 13.0, BOLD).max(p.measure(&cmyk, 11.0, NORMAL)).max(p.measure(&pms, 11.0, NORMAL)) + 50.0 * s, 64.0 * s);
        let (x, y) = ((at.x as f32 + 18.0 * s).min(size.width - w - 8.0 * s), (at.y as f32 + 18.0 * s).min(size.height - h - 8.0 * s));
        let r = rect(x, y, x + w, y + h);
        for i in (1..=4).rev() { let g = i as f32 * 2.5 * s; p.fill(rect(r.left - g, r.top - g + 4.0 * s, r.right + g, r.bottom + g + 4.0 * s), 12.0 * s + g, rgba(0, 0.05)); }
        p.fill(r, 12.0 * s, rgba(0xFFFFFF, 0.96));
        let dot = rect(x + 10.0 * s, y + 13.0 * s, x + 28.0 * s, y + 31.0 * s);
        p.fill(dot, 9.0 * s, rgb(c));
        p.stroke(dot, 9.0 * s, rgba(0, 0.15), 1.0);
        let line = |top: f32, bottom: f32| rect(x + 36.0 * s, y + top * s, r.right - 10.0 * s, y + bottom * s);
        p.text(&hex, line(9.0, 27.0), 13.0, rgb(0x141413), BOLD, LEFT);
        p.text(&cmyk, line(28.0, 43.0), 11.0, rgb(0x4A4F57), NORMAL, LEFT);
        p.text(&pms, line(43.0, 58.0), 11.0, rgb(0x4A4F57), NORMAL, LEFT);
    }

    fn zoom_text(&self) -> String { format!("{:.0}%", self.scale * 100.0 / self.one()) }
    fn page_text(&self) -> Option<String> { (self.pages > 1).then(|| format!("{} / {}", self.page + 1, self.pages)) }
    /// O aviso passageiro ou "Carregando…". O bool: é aviso.
    fn status(&self) -> Option<(&str, bool)> {
        if !self.flash.is_empty() { Some((&self.flash, true)) } else { self.loading.then(|| (t("Carregando…", "Loading…", "Cargando…"), false)) }
    }

    /// Engrenagem, nome, zoom e página em cima; cápsula flutuante com as informações embaixo.
    fn glass_bars(&self, p: &mut Painter, size: D2D_SIZE_F) {
        let (s, th, w) = (p.s, p.th, size.width);
        p.circle_button(self.gear(), '\u{E713}', self.gear_hot, 0x10, false);
        let side = 170.0 * s;
        p.text(&self.name, rect(side, 12.0 * s, w - side, 44.0 * s), 14.0, th.text, SEMI_BOLD, CENTER);
        let mut x = w - 14.0 * s;
        for (i, label) in [Some(self.zoom_text()), self.page_text()].into_iter().flatten().enumerate() {
            let r = rect(x - p.measure(&label, 12.0, SEMI_BOLD) - 24.0 * s, 14.0 * s, x, 42.0 * s);
            p.glass(r, 14.0 * s, false, 0x11 + i as i32);
            p.text(&label, r, 12.0, th.text, SEMI_BOLD, CENTER);
            x = r.left - 8.0 * s;
        }
        if let Some((m, note)) = self.status() { p.text(m, rect(54.0 * s, 12.0 * s, side, 44.0 * s), 12.0, if note { th.accent } else { th.text2 }, NORMAL, LEFT); }

        let (gap, pad, max) = (22.0 * s, 18.0 * s, w - 40.0 * s);
        let (mut total, mut shown) = (pad * 2.0, vec![]);
        for (i, c) in chips(self.info.as_ref(), self.file_size).into_iter().enumerate() {
            let (cw, space) = (p.measure(&c, 12.0, if i == 0 { SEMI_BOLD } else { NORMAL }) + 4.0 * s, if i == 0 { 0.0 } else { gap });
            if total + cw + space > max { break; } // o que não cabe fica de fora
            total += cw + space;
            shown.push((c, cw));
        }
        let (bottom, h) = (size.height - 14.0 * s, 36.0 * s);
        let orn = rect((w - total) / 2.0, bottom - h, (w + total) / 2.0, bottom);
        p.glass(orn, h / 2.0, false, 0x13);
        let mut x = orn.left + pad;
        for (i, (c, cw)) in shown.iter().enumerate() {
            if i > 0 { // separador fino
                p.fill(rect(x + gap / 2.0 - 0.5 * s, orn.top + 11.0 * s, x + gap / 2.0 + 0.5 * s, orn.bottom - 11.0 * s), 0.0, th.stroke);
                x += gap;
            }
            p.text(c, rect(x, orn.top, x + cw + 2.0, orn.bottom), 12.0, if i == 0 { th.text } else { th.text2 }, if i == 0 { SEMI_BOLD } else { NORMAL }, LEFT);
            x += cw;
        }
        self.font_strip(p, w, orn.top - 8.0 * s, pad, max, false, [th.text, th.text2, th.danger]);
    }

    /// Vizu Classic: barras chapadas em cima e embaixo, informações em etiquetas e atalhos à direita.
    fn classic_bars(&self, p: &Painter, size: D2D_SIZE_F) {
        let (s, w, h) = (p.s, size.width, size.height);
        let (bar, ink, ink2, line, hair, orange) = (rgb(0x2E333B), rgb(0xFFFFFF), rgb(0xBCC2CC), rgb(0x9AA1AD), rgb(0x5C6472), rgb(0xFF6633));
        let (chip, ctrl) = (Tokens::R_CHIP, Tokens::R_CONTROL);
        let width = |t: &str| p.measure(t, 11.0, MEDIUM);
        let tag = |x: f32, cy: f32, t: &str| {
            let r = rect(x, cy - 11.0 * s, x + width(t) + 16.0 * s, cy + 11.0 * s);
            p.fill(r, chip, rgb(0x23272E));
            p.text(t, r, 11.0, ink, MEDIUM, CENTER);
            r.right - x
        };
        let key = |right: f32, cy: f32, t: &str| { // tecla com contorno, alinhada pela direita
            let kw = (width(t) + 12.0 * s).max(22.0 * s);
            let r = rect(right - kw, cy - 11.0 * s, right, cy + 11.0 * s);
            p.stroke(r, chip, line, 1.0);
            p.text(t, r, 11.0, ink, MEDIUM, CENTER);
            kw
        };
        // barra de cima: configurações, nome, zoom e botões
        p.fill(rect(0.0, 0.0, w, 48.0 * s), 0.0, bar);
        let gear = self.gear();
        if self.gear_hot { p.fill(gear, ctrl, rgba(0xFFFFFF, 0.08)); }
        p.stroke(gear, ctrl, if self.gear_hot { line } else { hair }, 1.0);
        p.icon('\u{E713}', gear, 12.0, ink);
        for (id, icon) in [(1, "copy"), (2, "external-link"), (3, "x")] {
            let (r, hot) = (self.bar_button(id), self.bar_hot == id);
            if hot { p.fill(r, ctrl, if id == 3 { orange } else { rgba(0xFFFFFF, 0.08) }); }
            p.stroke(r, ctrl, match (hot, id) { (true, 3) => orange, (true, _) => line, _ => hair }, 1.0);
            p.feather_icon(icon, r, 18.0 * s, if hot && id == 3 { rgb(0) } else { ink });
        }
        let zoom = self.zoom_text();
        let mut x = self.bar_button(1).left - 8.0 * s - width(&zoom) - 16.0 * s;
        tag(x, 24.0 * s, &zoom);
        if let Some(n) = self.page_text() { x -= width(&n) + 24.0 * s; tag(x, 24.0 * s, &n); }
        let side = (w - x).max(gear.right) + 12.0 * s;
        p.text(&self.name, rect(side, 0.0, w - side, 48.0 * s), 14.0, ink, MEDIUM, CENTER);
        if let Some((m, note)) = self.status() { p.text(m, rect(gear.right + 12.0 * s, 0.0, side, 48.0 * s), 12.0, if note { orange } else { ink2 }, NORMAL, LEFT); }
        // barra de baixo: etiquetas à esquerda, atalhos à direita (somem se a janela for estreita)
        let (top, cy) = (h - 52.0 * s, h - 26.0 * s);
        p.fill(rect(0.0, top, w, h), 0.0, bar);
        let (mut kx, hints) = (w - 16.0 * s, w > 640.0 * s);
        if hints {
            for (keys, text) in [(&["→", "←"][..], t("arquivos", "files", "archivos")), (&["Z"], "100%"), (&[t("Espaço", "Space", "Espacio")], t("fecha", "closes", "cierra"))] {
                let tw = p.measure(text, 12.0, NORMAL) + 2.0 * s;
                p.text(text, rect(kx - tw, top, kx, h), 12.0, ink2, NORMAL, LEFT);
                kx -= tw + 6.0 * s;
                for k in keys { kx -= key(kx, cy, k) + 4.0 * s; }
                kx -= 8.0 * s;
            }
        }
        let (mut x, limit) = (16.0 * s, if hints { kx - 8.0 * s } else { w - 16.0 * s });
        for c in chips(self.info.as_ref(), self.file_size) {
            if x + width(&c) + 16.0 * s > limit { break; } // o que não cabe fica de fora
            x += tag(x, cy, &c) + 8.0 * s;
        }
        self.font_strip(p, w, top - 8.0 * s, 16.0 * s, w - 32.0 * s, true, [ink, ink2, rgb(0xFF6961)]);
    }

    /// Faixa com as fontes do documento, logo acima de `bottom`; as que faltam no PC aparecem em vermelho.
    #[allow(clippy::too_many_arguments)]
    fn font_strip(&self, p: &Painter, width: f32, bottom: f32, pad: f32, max: f32, flat: bool, [ink, ink2, danger]: [Color; 3]) {
        let Some(i) = self.info.as_ref().filter(|i| !i.fonts.is_empty()) else { return };
        let label = t("Fontes", "Fonts", "Fuentes");
        let len = |s: &str| s.encode_utf16().count() as u32;
        let (mut line, mut missing) = (format!("{label}   "), vec![]);
        for (n, f) in i.fonts.iter().enumerate() {
            if n > 0 { line += "  \u{B7}  "; }
            let ok = i.font_families.get(n).is_none_or(|f| font_here(f));
            if !ok { missing.push(DWRITE_TEXT_RANGE { startPosition: len(&line), length: len(f) + 2 }); }
            line += f;
            if !ok { line += " \u{26A0}"; }
        }
        let (s, h) = (p.s, 30.0 * p.s);
        let w = (p.measure(&line, 11.5, NORMAL) * 1.15 + 2.0 * pad).min(max); // folga para os nomes em negrito
        let r = rect((width - w) / 2.0, bottom - h, (width + w) / 2.0, bottom);
        if flat { p.fill(r, 8.0 * s, rgb(0x2E333B)); } else { p.fill(r, h / 2.0, p.th.panel); p.stroke(r, h / 2.0, p.th.stroke, 1.0); }
        let draw = || -> Result<()> {
            unsafe {
                let l = p.layout(&line, &p.format(11.5, NORMAL, CENTER, None, false)?, r.right - r.left - 2.0 * pad, h)?;
                let (txt, red, lbl) = (p.rt.CreateSolidColorBrush(&ink, None)?, p.rt.CreateSolidColorBrush(&danger, None)?, p.rt.CreateSolidColorBrush(&ink2, None)?);
                l.SetDrawingEffect(&lbl, DWRITE_TEXT_RANGE { startPosition: 0, length: len(label) })?;
                for m in missing { l.SetDrawingEffect(&red, m)?; l.SetFontWeight(SEMI_BOLD, m)?; }
                p.rt.DrawTextLayout(Vector2 { X: r.left + pad, Y: r.top }, &l, &txt, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            Ok(())
        };
        let _ = draw();
    }
}
fn bitmap_props() -> D2D1_BITMAP_PROPERTIES { D2D1_BITMAP_PROPERTIES { pixelFormat: target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT).pixelFormat, dpiX: 96.0, dpiY: 96.0 } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn informacoes() {
        vizu_core::i18n::set_override(Some(vizu_core::i18n::Lang::Pt));
        assert_eq!([500, 1 << 20, 3 << 29].map(file_size), ["1 KB", "1,0 MB", "1,5 GB"]);
        assert_eq!(chips(None, 1).len(), 1);
        let i = Info { w: 3000, h: 1500, dpi: 300.0, color: "CMYK".into(), bits: 8, pages: 2, app: "Photoshop".into(), ..Default::default() };
        assert_eq!(chips(Some(&i), 2048), ["3000 × 1500 px", "300 dpi · 25,4 × 12,7 cm", "2 páginas", "CMYK · 8 bits", "2 KB", "Photoshop"]);
        assert_eq!(chips(Some(&Info { note: "nota".into(), ..i }), 0)[1], "2 páginas");
    }
}
