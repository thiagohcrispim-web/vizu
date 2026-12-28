// painter.rs - o pintor: formas, texto, ícones e controles. Um por desenho (WM_PAINT ou quadro), com as medidas em pixels
// e tamanhos de fonte em px a 100% (multiplicados por `s`).
// `key`: número do controle na janela; anima com 4 valores internos (key*4 .. key*4+3). 0 = sem animação.
use super::{inner_radius, mix, neon_color, over, rect, rgb, rgba, fade, Anim, Color, Rect, Theme, Tokens};
use crate::{feather, fonts, svg, text::hs};
use windows::{core::{Interface, Result}, Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::*}};
use windows_numerics::Vector2;

pub type Weight = DWRITE_FONT_WEIGHT;
pub const NORMAL: Weight = DWRITE_FONT_WEIGHT_NORMAL;
pub const MEDIUM: Weight = DWRITE_FONT_WEIGHT_MEDIUM;
pub const SEMI_BOLD: Weight = DWRITE_FONT_WEIGHT_SEMI_BOLD;
pub const BOLD: Weight = DWRITE_FONT_WEIGHT_BOLD;
pub type Align = DWRITE_TEXT_ALIGNMENT;
pub const LEFT: Align = DWRITE_TEXT_ALIGNMENT_LEADING;
pub const CENTER: Align = DWRITE_TEXT_ALIGNMENT_CENTER;
pub const RIGHT: Align = DWRITE_TEXT_ALIGNMENT_TRAILING;

const fn v(x: f32, y: f32) -> Vector2 { Vector2 { X: x, Y: y } }
fn rr(r: &Rect, radius: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius } }
fn grow(r: &Rect, g: f32) -> Rect { rect(r.left - g, r.top - g, r.right + g, r.bottom + g) }
fn stop(position: f32, color: Color) -> D2D1_GRADIENT_STOP { D2D1_GRADIENT_STOP { position, color } }
fn b2f(b: bool) -> f32 { b as u8 as f32 }

/// Opções de Painter::paragraph. `line`: altura da linha em múltiplos do corpo (1,45 padrão; 1,12 para títulos).
#[derive(Clone, Copy)]
pub struct Para { pub draw: bool, pub line: f32, pub weight: Weight }
impl Default for Para { fn default() -> Self { Self { draw: true, line: 1.45, weight: NORMAL } } }

pub struct Painter<'a> {
    pub rt: ID2D1RenderTarget,
    pub dw: IDWriteFactory,
    pub fac: ID2D1Factory,
    pub th: &'a Theme,
    pub tk: Tokens,
    /// Escala de DPI.
    pub s: f32,
    /// Valores animados da janela (None: sem animação).
    pub an: Option<&'a mut Anim>,
    /// Mouse em coordenadas do cliente (luz que segue o cursor) e botão apertado (efeito de "afundar").
    pub mx: f32, pub my: f32, pub down: bool,
}

impl<'a> Painter<'a> {
    pub fn new(rt: &ID2D1RenderTarget, th: &'a Theme, s: f32) -> Result<Self> {
        let fac = unsafe { rt.GetFactory()? };
        Ok(Self { rt: rt.clone(), dw: fonts::dwrite()?, fac, th, tk: Tokens::of(th), s, an: None, mx: -1e6, my: -1e6, down: false })
    }
    pub fn with_anim(mut self, an: &'a mut Anim) -> Self { self.an = Some(an); self }
    pub fn with_mouse(mut self, x: f32, y: f32, down: bool) -> Self { (self.mx, self.my, self.down) = (x, y, down); self }

    /// Valor animado; sem Anim ou com key 0 vai direto ao alvo. `motion`: posição/escala (some no "reduzir movimento").
    pub fn a(&mut self, key: i32, target: f32, dur: f32, inout: bool, motion: bool) -> f32 {
        match &mut self.an { Some(an) if key != 0 => an.get(key, target, dur, inout, motion), _ => target }
    }
    pub fn over(&self, r: &Rect) -> bool { over(r, self.mx, self.my) }
    pub fn brush(&self, c: Color) -> Option<ID2D1SolidColorBrush> { unsafe { self.rt.CreateSolidColorBrush(&c, None) }.ok() }

    // ---------- formas ----------
    // Retângulo arredondado nativo do Direct2D: a v19.5 tentou "squircle" por Béziers, com cantos chanfrados e desenho quebrado.
    pub fn fill(&self, r: Rect, radius: f32, c: Color) { if let Some(b) = self.brush(c) { self.fill_brush(&r, radius, &b); } }
    pub fn stroke(&self, r: Rect, radius: f32, c: Color, w: f32) { if let Some(b) = self.brush(c) { self.stroke_brush(&r, radius, &b, w); } }
    pub fn fill_brush<'b>(&self, r: &Rect, radius: f32, b: impl windows::core::Param<ID2D1Brush> + 'b) { unsafe { self.rt.FillRoundedRectangle(&rr(r, radius), b) } }
    pub fn stroke_brush<'b>(&self, r: &Rect, radius: f32, b: impl windows::core::Param<ID2D1Brush> + 'b, w: f32) {
        unsafe { self.rt.DrawRoundedRectangle(&rr(&grow(r, -w / 2.0), radius), b, w, None) }
    }
    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color, w: f32) { if let Some(b) = self.brush(c) { unsafe { self.rt.DrawLine(v(x0, y0), v(x1, y1), &b, w, None) } } }
    pub fn circle(&self, x: f32, y: f32, r: f32, c: Color) {
        if let Some(b) = self.brush(c) { unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: v(x, y), radiusX: r, radiusY: r }, &b) } }
    }
    fn stops(&self, st: &[D2D1_GRADIENT_STOP]) -> Option<ID2D1GradientStopCollection> {
        unsafe { self.rt.CreateGradientStopCollection(st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }.ok()
    }
    /// Degradê linear em um ângulo CSS (0° para cima, 90° para a direita) cobrindo o retângulo. Paradas: (posição, cor).
    pub fn gradient(&self, r: &Rect, deg: f32, st: &[(f32, Color)]) -> Option<ID2D1LinearGradientBrush> {
        let (dx, dy) = { let (s, c) = (deg * 3.14159265 / 180.0).sin_cos(); (s, -c) };
        let half = (((r.right - r.left) * dx).abs() + ((r.bottom - r.top) * dy).abs()) / 2.0;
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let c = self.stops(&st.iter().map(|&(p, c)| stop(p, c)).collect::<Vec<_>>())?;
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(cx - dx * half, cy - dy * half), endPoint: v(cx + dx * half, cy + dy * half) };
        unsafe { self.rt.CreateLinearGradientBrush(&p, None, &c) }.ok()
    }
    pub fn radial(&self, x: f32, y: f32, radius: f32, inner: Color, outer: Color) -> Option<ID2D1RadialGradientBrush> {
        let c = self.stops(&[stop(0.0, inner), stop(1.0, outer)])?;
        let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v(x, y), gradientOriginOffset: v(0.0, 0.0), radiusX: radius, radiusY: radius };
        unsafe { self.rt.CreateRadialGradientBrush(&p, None, &c) }.ok()
    }
    /// Cartão de vidro: preenchimento translúcido + borda de luz. No Crispy, o cartão V2 (ver card).
    pub fn glass(&mut self, r: Rect, radius: f32, hot: bool, key: i32) {
        if self.th.neon { return self.card(r, radius, key); }
        self.fill(r, radius, if hot { self.th.panel_hot } else { self.th.panel });
        self.stroke(r, radius, self.th.stroke, 1.0);
    }
    /// Cartão Crispy V2: degradê de 115°, borda em degradê, filete no topo e luz que segue o mouse (só dentro do cartão).
    /// key != 0 anima a luz (apaga em ~250 ms).
    pub fn card(&mut self, r: Rect, radius: f32, key: i32) {
        if !self.th.neon {
            self.fill(r, radius, self.th.panel);
            return self.stroke(r, radius, self.th.stroke, 1.0);
        }
        let s = self.s;
        let over = self.over(&r);
        let hov = self.a(if key != 0 { key * 4 + 1 } else { 0 }, b2f(over), if over { 300.0 } else { 250.0 }, false, false);
        self.fill(r, radius, rgb(0x16171B));
        if let Some(b) = self.gradient(&r, 115.0, &[(0.0, rgba(0x0A0B0E, 0.94)), (0.45, rgba(0x121318, 0.94)), (0.75, rgba(0x16171B, 0.92)), (1.0, rgba(0x1E2028, 0.90))]) { self.fill_brush(&r, radius, &b); }
        let n = neon_color();
        let hi = if n == 0xFF6633 { 0xFF8A5C } else { n }; // outra cor do neon: o fim da borda segue a escolha
        if let Some(b) = self.gradient(&r, 115.0, &[(0.0, rgba(0xFFFFFF, 0.10)), (0.35, rgba(n, 0.18)), (0.70, rgba(n, 0.55)), (1.0, rgb(hi))]) { self.stroke_brush(&r, radius, &b, s); }
        self.fill(rect(r.left + radius, r.top + s, r.right - radius, r.top + 2.0 * s), 0.0, rgba(0xFFFFFF, 0.06)); // filete de luz no topo
        // luz que segue o cursor (guarda a última posição para apagar no lugar ao sair)
        if key != 0 && self.an.is_some() {
            let (mx, my) = (self.keep(key * 4 + 2, over, self.mx), self.keep(key * 4 + 3, over, self.my));
            if hov > 0.01 { self.cursor_light(&r, radius, mx, my, hov); }
        }
    }
    // Guarda `now` enquanto o mouse está em cima; fora, devolve o último valor.
    fn keep(&mut self, key: i32, over: bool, now: f32) -> f32 {
        let t = if over { now } else { self.an.as_ref().and_then(|a| a.target(key)).unwrap_or(now) };
        self.a(key, t, 0.0, false, false)
    }
    fn cursor_light(&self, r: &Rect, radius: f32, x: f32, y: f32, k: f32) {
        let n = neon_color();
        if let Some(b) = self.radial(x, y, 220.0 * self.s, rgba(n, 0.09 * k), rgba(n, 0.0)) { self.fill_brush(r, radius, &b); }
        if let Some(b) = self.radial(x, y, 140.0 * self.s, rgba(n, 0.55 * k), rgba(n, 0.0)) { self.stroke_brush(r, radius, &b, self.s); } // borda mais intensa perto do cursor
    }
    /// Moldura da janela Crispy: contorno interno fino, filete branco no topo e toque laranja embaixo.
    pub fn window_frame(&self, r: Rect, radius: f32) {
        if !self.th.neon { return self.stroke(r, radius, self.th.stroke, 1.0); }
        let (n, s) = (neon_color(), self.s);
        if let Some(b) = self.gradient(&r, 115.0, &[(0.0, rgba(0xFFFFFF, 0.10)), (0.35, rgba(n, 0.18)), (0.70, rgba(n, 0.40)), (1.0, rgba(n, 0.75))]) { self.stroke_brush(&r, radius, &b, s); }
        self.fill(rect(r.left + radius, r.top + s, r.right - radius, r.top + 2.0 * s), 0.0, rgba(0xFFFFFF, 0.10));
        let bl = rect(r.left + radius, r.bottom - 2.0 * s, r.right - radius, r.bottom - s);
        if let Some(b) = self.gradient(&bl, 90.0, &[(0.0, rgba(n, 0.0)), (0.5, rgba(n, 0.55)), (1.0, rgba(n, 0.0))]) { unsafe { self.rt.FillRectangle(&bl, &b) } }
    }
    /// Barra de rolagem; pos e len em fração 0..1.
    pub fn scroll_bar(&self, track: Rect, pos: f32, len: f32) {
        let (w, h) = (track.right - track.left, track.bottom - track.top);
        let t = (len * h).max(30.0 * self.s);
        let ty = track.top + (h - t) * pos;
        let k = rect(track.left, ty, track.right, ty + t);
        if self.th.neon {
            self.fill(track, w / 2.0, rgb(0x141416));
            self.neon(k, w / 2.0, 0.8);
            self.fill(k, w / 2.0, self.th.accent);
        } else { self.fill(k, w / 2.0, rgba(if self.th.dark { 0xFFFFFF } else { 0 }, 0.22)); }
    }
    /// Neon em duas camadas: próxima e intensa + larga e suave. k: 0..1. Só no Crispy.
    pub fn neon(&self, r: Rect, radius: f32, k: f32) {
        if !self.th.neon || k <= 0.01 { return; }
        for i in (1..=8).rev() { let g = i as f32 * 1.8 * self.s; self.fill(grow(&r, g), radius + g, rgba(neon_color(), k * 0.022)); } // larga (~14 px)
        for i in (1..=3).rev() { let g = i as f32 * 1.3 * self.s; self.stroke(grow(&r, g), radius + g, rgba(neon_color(), k * 0.16 * (4 - i) as f32), 1.4 * self.s); } // próxima (~4 px)
    }
    /// Sombra suave barata (camadas translúcidas).
    pub fn shadow(&self, r: Rect, radius: f32) {
        for i in (1..=4).rev() {
            let g = i as f32 * 3.0 * self.s;
            self.fill(rect(r.left - g, r.top - g + 2.0 * self.s, r.right + g, r.bottom + g + 4.0 * self.s), radius + g, rgba(0, if self.th.dark { 0.07 } else { 0.035 }));
        }
    }
    /// "Afundar" ao clicar: escala 0,97 por ~120 ms em volta do centro. Devolve o retângulo a usar.
    pub fn press(&mut self, r: Rect, key: i32, hot: bool) -> Rect {
        let k = self.a(if key != 0 { key * 4 + 3 } else { 0 }, if hot && self.down { 0.97 } else { 1.0 }, 120.0, true, true);
        if k >= 0.999 { return r; }
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let (w, h) = ((r.right - r.left) * k / 2.0, (r.bottom - r.top) * k / 2.0);
        rect(cx - w, cy - h, cx + w, cy + h)
    }

    // ---------- texto ----------
    /// `size` em px a 100%. `family` None: a fonte do tema. `wrap`: quebra linhas e alinha no topo; senão, uma linha com reticências.
    pub fn format(&self, size: f32, weight: Weight, align: Align, family: Option<&str>, wrap: bool) -> Result<IDWriteTextFormat> {
        unsafe {
            let f = fonts::format(family.unwrap_or(&self.th.font), weight, DWRITE_FONT_STYLE_NORMAL, size * self.s)?;
            f.SetTextAlignment(align)?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            if !wrap {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if let Ok(e) = self.dw.CreateEllipsisTrimmingSign(&f) { let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &e); }
            }
            Ok(f)
        }
    }
    pub fn layout(&self, t: &str, f: &IDWriteTextFormat, w: f32, h: f32) -> Result<IDWriteTextLayout> { unsafe { self.dw.CreateTextLayout(&hs(t), f, w, h) } }
    /// Uma linha, centralizada na vertical.
    pub fn text(&self, t: &str, r: Rect, size: f32, c: Color, w: Weight, align: Align) {
        let (Ok(f), Some(b)) = (self.format(size, w, align, None, false), self.brush(c)) else { return };
        unsafe { self.rt.DrawText(&hs(t), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }
    /// Texto com espaço extra entre as letras (fração do tamanho da fonte), centralizado no retângulo.
    pub fn text_spaced(&self, t: &str, r: Rect, size: f32, c: Color, w: Weight, em: f32) {
        let draw = || -> Result<()> {
            let l = self.layout(t, &self.format(size, w, CENTER, None, false)?, r.right - r.left, r.bottom - r.top)?;
            let sp = em * size * self.s;
            unsafe {
                if let Ok(l1) = l.cast::<IDWriteTextLayout1>() { l1.SetCharacterSpacing(sp / 2.0, sp / 2.0, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: hs(t).len() as u32 })?; }
                self.rt.DrawTextLayout(v(r.left, r.top), &l, &self.rt.CreateSolidColorBrush(&c, None)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            Ok(())
        };
        let _ = draw();
    }
    /// Texto com quebra de linha; **trecho** sai em negrito. Devolve a altura usada (com draw: false, só mede).
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(&self, src: &str, x: f32, y: f32, width: f32, size: f32, c: Color, o: Para) -> f32 {
        let (t, bold) = split_bold(src);
        let draw = || -> Result<f32> {
            let l = self.layout(&t, &self.format(size, o.weight, LEFT, None, true)?, width, 10000.0)?;
            unsafe {
                for r in bold { l.SetFontWeight(SEMI_BOLD, r)?; }
                l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * self.s * o.line, size * self.s * 1.1)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m)?;
                if o.draw { self.rt.DrawTextLayout(v(x, y), &l, &self.rt.CreateSolidColorBrush(&c, None)?, D2D1_DRAW_TEXT_OPTIONS_NONE); }
                Ok(m.height)
            }
        };
        draw().unwrap_or(0.0)
    }
    pub fn measure(&self, t: &str, size: f32, w: Weight) -> f32 {
        let m = || -> Result<f32> {
            let l = self.layout(t, &self.format(size, w, LEFT, None, false)?, 10000.0, 100.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { l.GetMetrics(&mut m)?; }
            Ok(m.widthIncludingTrailingWhitespace)
        };
        m().unwrap_or(0.0)
    }
    /// Texto com neon (links, "Encerrar processo"): cópias deslocadas e translúcidas atrás do texto.
    pub fn neon_text(&self, t: &str, r: Rect, size: f32, w: Weight, al: Align, k: f32) {
        if self.th.neon && k > 0.01 {
            for (i, (ox, oy)) in [(1, 0), (-1, 0), (0, 1), (0, -1), (2, 2), (-2, -2), (2, -2), (-2, 2)].into_iter().enumerate() {
                let (d, a) = if i < 4 { (1.2 * self.s, 0.22) } else { (2.4 * self.s, 0.10) };
                let (dx, dy) = (ox as f32 * d, oy as f32 * d);
                self.text(t, rect(r.left + dx, r.top + dy, r.right + dx, r.bottom + dy), size, rgba(neon_color(), a * k), w, al);
            }
        }
        self.text(t, r, size, if self.th.neon { self.th.accent } else { self.th.text }, w, al);
    }

    // ---------- ícones ----------
    /// Caminho Feather 24x24 centralizado em `r`, com lado `size` em pixels e traço em unidades do ícone (padrão 2).
    pub fn feather(&self, d: &str, r: Rect, size: f32, c: Color, stroke: f32) {
        let sc = size / 24.0;
        let (ox, oy) = ((r.left + r.right - size) / 2.0, (r.top + r.bottom - size) / 2.0);
        let (Ok(g), Some(b)) = (svg::geometry(&self.fac, d, sc, ox, oy, false), self.brush(c)) else { return };
        let p = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() };
        unsafe { let st = self.fac.CreateStrokeStyle(&p, None).ok(); self.rt.DrawGeometry(&g, &b, (stroke * sc).max(1.1), st.as_ref()); }
    }
    pub fn feather_icon(&self, name: &str, r: Rect, size: f32, c: Color) { if let Some(d) = feather::find(name) { self.feather(d, r, size, c, 2.0); } }
    /// Ícone cheio do Vizu, centralizado no retângulo.
    pub fn filled_icon(&self, name: &str, r: Rect, size: f32, c: Color) {
        let Some(d) = feather::find_filled(name) else { return };
        if let Ok(g) = svg::geometry(&self.fac, d, size / 24.0, (r.left + r.right - size) / 2.0, (r.top + r.bottom - size) / 2.0, true) { self.fill_geometry(&g, c); }
    }
    pub fn fill_geometry(&self, g: &ID2D1PathGeometry, c: Color) { if let Some(b) = self.brush(c) { unsafe { self.rt.FillGeometry(g, &b, None) } } }
    /// Glifo da fonte de ícones do Windows; os conhecidos saem como Feather.
    pub fn icon(&self, glyph: char, r: Rect, size: f32, c: Color) {
        if let Some(d) = feather::for_glyph(glyph) { return self.feather(d, r, size * 1.3 * self.s, c, 2.0); }
        static FONT: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
        let font = FONT.get_or_init(|| if crate::win::font_installed("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" });
        let (Ok(f), Some(b)) = (self.format(size, NORMAL, CENTER, Some(font), false), self.brush(c)) else { return };
        unsafe { self.rt.DrawText(&hs(&glyph.to_string()), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }

    // ---------- controles ----------
    /// Botão redondo de vidro com ícone (no Crispy acende em laranja com neon ao passar o mouse).
    pub fn circle_button(&mut self, r0: Rect, glyph: char, hot: bool, key: i32, accent: bool) {
        let r = self.press(r0, key, hot);
        let rad = (r.bottom - r.top) / 2.0;
        let k = self.a(if key != 0 { key * 4 + 1 } else { 0 }, b2f(hot), 200.0, false, false);
        let th = self.th;
        if th.neon {
            self.fill(r, rad, rgba(0xFFFFFF, 0.05));
            self.neon(r, rad, if accent { 0.6 + 0.4 * k } else { k });
            if k > 0.0 { self.fill(r, rad, rgba(neon_color(), 0.16 * k)); }
            self.stroke(r, rad, if accent { th.accent } else { mix(rgba(0xFFFFFF, 0.14), th.accent, k) }, 1.0);
            return self.icon(glyph, r, 13.0, if accent { th.accent } else { mix(th.text2, th.accent, k) });
        }
        if k > 0.0 { self.fill(r, rad, fade(th.panel_hot, k)); }
        self.stroke(r, rad, th.stroke, 1.0);
        self.icon(glyph, r, 13.0, mix(th.text2, th.icon, k));
    }
    /// Interruptor. A cor de destaque aparece só na trilha ligada; o botão tem raio concêntrico.
    pub fn toggle(&mut self, r: Rect, on: bool, hot: bool, key: i32) {
        let (s, th) = (self.s, self.th);
        let (track, knob) = (Tokens::R_CONTROL * s, inner_radius(Tokens::R_CONTROL, Tokens::SP) * s);
        let (pos, col) = match &mut self.an { Some(an) if key != 0 => an.spring_toggle(key * 4, b2f(on)), _ => (b2f(on), b2f(on)) };
        self.fill(r, track, th.track);
        if hot { self.fill(r, track, rgba(0xFFFFFF, 0.06)); }
        if col > 0.0 { self.fill(r, track, fade(th.accent, col)); }
        if th.neon && col < 1.0 { self.stroke(r, track, rgba(0xFFFFFF, 0.10 * (1.0 - col)), 1.0); }
        let k = r.bottom - r.top - 4.0 * s;
        let x = r.left + 2.0 * s + (r.right - r.left - 4.0 * s - k) * pos;
        let y = r.top + 2.0 * s;
        self.fill(rect(x, y + s, x + k, y + k + s), knob, rgba(0, 0.15)); // sombra sutil
        self.fill(rect(x, y, x + k, y + k), knob, th.knob);
    }
    /// Deslizante; k = 0..1. O botão cresce ao arrastar. O número ao lado, os limites e a gravação ficam com quem chama.
    pub fn slider(&mut self, r: Rect, k: f32, held: bool, rail: Color, knob: Color, key: i32) {
        let s = self.s;
        let (cy, kx) = ((r.top + r.bottom) / 2.0, r.left + 10.0 * s + (r.right - r.left - 20.0 * s) * k.clamp(0.0, 1.0));
        self.fill(rect(r.left, cy - 2.5 * s, r.right, cy + 2.5 * s), 2.5 * s, rail);
        self.fill(rect(r.left, cy - 2.5 * s, kx, cy + 2.5 * s), 2.5 * s, self.th.accent);
        let rad = (10.0 + 1.2 * self.a(if key != 0 { key * 4 + 1 } else { 0 }, b2f(held), 140.0, false, true)) * s;
        self.fill(rect(kx - rad - 0.5 * s, cy - rad + 0.5 * s, kx + rad + 0.5 * s, cy + rad + 1.5 * s), rad, rgba(0, 0.28));
        self.fill(rect(kx - rad, cy - rad, kx + rad, cy + rad), rad, knob);
    }
    /// Botão "i" (18 x 18) que mostra uma dica.
    pub fn tip_icon(&self, r: Rect, hot: bool) {
        self.feather("M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 16v-5M12 8h.01", r, 15.0 * self.s, if hot { self.th.text } else { self.th.text2 }, 1.8);
    }
    /// Balão da dica em cima do alvo (ou ao lado); não sai da janela `win` (largura). k = opacidade.
    pub fn tip_box(&self, t: &str, at: Rect, side: bool, win_w: f32, bg: u32, k: f32) {
        let (s, o) = (self.s, Para { line: 1.36, ..Default::default() });
        let tw = (self.measure(t, 12.5, NORMAL) + 2.0 * s).min(246.0 * s);
        let (w, h) = (tw + 24.0 * s, self.paragraph(t, 0.0, 0.0, tw, 12.5, self.th.text, Para { draw: false, ..o }) + 18.0 * s);
        let (x, mut y) = if side { (at.right + 10.0 * s, (at.top + at.bottom - h) / 2.0) } else { ((at.left + at.right - w) / 2.0, at.top - 8.0 * s - h) };
        if y < 8.0 * s { y = at.bottom + 8.0 * s; } // sem espaço em cima
        let x = x.min(win_w - 8.0 * s - w).max(8.0 * s);
        let q = rect(x, y, x + w, y + h);
        self.fill(q, 11.0 * s, rgba(bg, k));
        self.stroke(q, 11.0 * s, rgba(0xFFFFFF, 0.14 * k), s);
        self.paragraph(t, x + 12.0 * s, y + 9.0 * s, tw, 12.5, rgba(0xFFFFFF, k), o);
    }
    /// Cartão com miniatura (temas, formato da ilha): moldura do escolhido e nome embaixo. A miniatura é de quem chama e termina em `thumb_bottom`.
    pub fn thumb_card(&self, r: Rect, thumb_bottom: f32, name: &str, sel: bool, hot: bool, hover: Color) {
        let (s, th) = (self.s, self.th);
        if hot && !sel { self.fill(r, 14.0 * s, hover); }
        if sel { self.neon(r, 14.0 * s, 0.6); self.stroke(grow(&r, s), 15.0 * s, th.accent, 2.0 * s); }
        self.text(name, rect(r.left, thumb_bottom + 2.0 * s, r.right, r.bottom - 2.0 * s), 12.5, if sel { th.text } else { th.text2 }, if sel { MEDIUM } else { NORMAL }, CENTER);
    }
    /// Controle segmentado; devolve o retângulo de cada parte. `hot`: parte sob o mouse. O indicador desliza com key.
    pub fn segmented(&mut self, r: Rect, labels: &[&str], sel: Option<usize>, hot: Option<usize>, key: i32) -> Vec<Rect> {
        let (s, th) = (self.s, self.th);
        let (track, ind_r) = (Tokens::R_CONTROL * s, inner_radius(Tokens::R_CONTROL, Tokens::SP) * s);
        // Trilho translúcido e opção afastada 4 px da borda: o selecionado se destaca sem o trilho chamar atenção (v19.8).
        self.fill(r, track, if th.classic { rgba(0x5C6472, 0.45) } else if th.neon { rgba(0xFFFFFF, 0.035) } else if th.dark { rgba(0xFFFFFF, 0.06) } else { rgba(0, 0.05) });
        if th.neon { self.stroke(r, track, rgba(0xFFFFFF, 0.06), 1.0); }
        let inset = 4.0 * s;
        let w = (r.right - r.left - 2.0 * inset) / labels.len().max(1) as f32;
        let part = |x: f32| rect(r.left + inset + x * w, r.top + inset, r.left + inset + (x + 1.0) * w, r.bottom - inset);
        let parts: Vec<Rect> = (0..labels.len()).map(|i| part(i as f32)).collect();
        if let Some(h) = hot.filter(|h| sel != Some(*h) && *h < parts.len()) { self.fill(parts[h], ind_r, rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.06)); }
        if let Some(i) = sel.filter(|i| *i < parts.len()) {
            let x = match &mut self.an { Some(an) if key != 0 => an.spring(key * 4 + 1, i as f32, 220.0, true, true), _ => i as f32 };
            let ind = part(x);
            self.neon(ind, ind_r, 0.7);
            if th.neon { self.fill(ind, ind_r, rgb(0x1A1410)); }
            self.fill(ind, ind_r, th.seg_fill);
            if !th.classic { self.stroke(ind, ind_r, if th.neon { th.accent } else { th.stroke }, 1.0); }
        }
        for (i, l) in labels.iter().enumerate() {
            let on = sel == Some(i);
            self.text(l, parts[i], 12.5, if on { th.seg_text } else { th.text2 }, if on { SEMI_BOLD } else { NORMAL }, CENTER);
        }
        parts
    }
    /// [ − valor + ]; devolve os retângulos clicáveis de menos e mais. `hot`: Some(false) menos, Some(true) mais.
    pub fn stepper(&self, r: Rect, value: &str, hot: Option<bool>) -> (Rect, Rect) {
        let (s, th, h) = (self.s, self.th, r.bottom - r.top);
        let btn = inner_radius(Tokens::R_CONTROL, Tokens::SP) * s;
        self.fill(r, Tokens::R_CONTROL * s, th.track);
        let minus = rect(r.left + 2.0 * s, r.top + 2.0 * s, r.left + h - 2.0 * s, r.bottom - 2.0 * s);
        let plus = rect(r.right - h + 2.0 * s, r.top + 2.0 * s, r.right - 2.0 * s, r.bottom - 2.0 * s);
        if let Some(p) = hot { self.fill(if p { plus } else { minus }, btn, th.panel_hot); }
        self.icon('\u{E738}', minus, 11.0, th.text);
        self.icon('\u{E710}', plus, 11.0, th.text);
        self.text(value, rect(r.left + h, r.top, r.right - h, r.bottom), 12.5, th.text, SEMI_BOLD, CENTER);
        (minus, plus)
    }
    /// Botão "pílula" com texto: acende sob o mouse e afunda ao clicar.
    pub fn pill(&mut self, r0: Rect, label: &str, hot: bool, primary: bool, key: i32) {
        let r = self.press(r0, key, hot);
        let (th, rad) = (self.th, Tokens::R_CONTROL * self.s);
        let k = match &mut self.an { Some(an) if key != 0 => an.spring(key * 4 + 1, b2f(hot), 200.0, false, false), _ => b2f(hot) };
        if primary {
            self.neon(r, rad, 0.8 + 0.2 * k);
            self.fill(r, rad, th.accent);
            if k > 0.0 { self.fill(r, rad, rgba(0xFFFFFF, 0.14 * k)); }
        } else if th.neon {
            self.fill(r, rad, rgba(0xFFFFFF, 0.04));
            self.neon(r, rad, k);
            if k > 0.0 { self.fill(r, rad, rgba(neon_color(), 0.16 * k)); }
            self.stroke(r, rad, mix(rgba(0xFFFFFF, 0.12), th.accent, k), 1.0);
        } else {
            if k > 0.0 { self.fill(r, rad, fade(th.panel_hot, k)); }
            self.stroke(r, rad, th.stroke, 1.0);
        }
        self.text(label, r, 12.5, if primary { th.on_accent } else if th.neon { mix(th.text, th.accent, k) } else { th.text }, SEMI_BOLD, CENTER);
    }
    /// Nome "Vizu" oficial, com o ponto laranja (Configurações e instalador).
    pub fn brand(&self, x: f32, y: f32, height: f32) {
        const WORD: [&str; 5] = [
            "M-121.57-2069.57H102.46l256.87,572.16,256.88-572.16h224.03l-349.54,744.23H227.96l-349.54-744.23Z",
            "M887.14-1989.34c0-57.01,44.57-88.67,123.16-88.67s121.99,31.67,121.99,88.67-42.23,88.67-121.99,88.67-123.16-31.67-123.16-88.67ZM902.39-1871.11h215.82v545.77h-215.82v-545.77Z",
            "M1179.19-1455.18l364.79-289.25h-360.09v-125.62h609.93v125.62l-367.13,294.53h373v124.57h-620.49v-129.84Z",
            "M2577.32-1325.34h-215.82v-205.85c-10.56,80.23-72.72,210.07-235.76,216.41-168.9,6.33-279.16-100.29-279.16-235.41v-319.86h215.82v292.42c0,90.79,41.05,137.23,98.53,137.23,111.43,0,200.57-164.68,200.57-307.19v-122.46h215.82v544.71Z",
            "M2667.76-1485.87c0-102.03,71.8-158.72,198.4-158.72s196.51,56.68,196.51,158.72-68.02,158.72-196.51,158.72-198.4-56.69-198.4-158.72Z",
        ];
        let sc = height / 830.0;
        for (i, d) in WORD.iter().enumerate() {
            if let Ok(g) = svg::geometry(&self.fac, d, sc, x + 160.0 * sc, y + 2120.0 * sc, true) { self.fill_geometry(&g, if i == 4 { rgb(0xFF6633) } else { self.th.text }); }
        }
    }
}

/// Tira os ** e devolve os trechos em negrito, em unidades UTF-16 (o que o DirectWrite conta). ** sem par: ignorado.
fn split_bold(src: &str) -> (String, Vec<DWRITE_TEXT_RANGE>) {
    let (mut t, mut bold, mut at) = (String::new(), Vec::new(), 0u32);
    let n = src.matches("**").count();
    for (i, part) in src.split("**").enumerate() {
        let len = part.encode_utf16().count() as u32;
        if i % 2 == 1 && i < n { bold.push(DWRITE_TEXT_RANGE { startPosition: at, length: len }); }
        t += part;
        at += len;
    }
    (t, bold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, testutil::IsolatedRegistry, ui::*};
    #[test]
    fn negrito() {
        let r = |a: &str| { let (t, b) = split_bold(a); (t, b.iter().map(|r| (r.startPosition, r.length)).collect::<Vec<_>>()) };
        assert_eq!(r("a **🍎b** c"), ("a 🍎b c".into(), vec![(2, 3)]));
        assert_eq!(r("**a** e **b**"), ("a e b".into(), vec![(0, 1), (4, 1)]));
        assert_eq!(r("a ** b"), ("a  b".into(), vec![]));
    }
    /// Desenha todos os controles em cada tema. VIZU_IMAGENS=pasta grava os .bmp para conferir com o olho.
    #[test]
    fn controles_em_todos_os_temas() {
        let _r = IsolatedRegistry::new();
        let _com = crate::win::Com::sta();
        for m in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::Windows, ThemeMode::Crispy, ThemeMode::Classic] {
            let mut th = make_theme(m, false);
            th.font = "Inter".into();
            let c = Canvas::new(640, 420).unwrap();
            let mut an = Anim::new();
            an.frame();
            unsafe { c.rt.Clear(Some(&th.tint)); }
            backdrop(&c.rt, &th, 640.0, 420.0);
            let mut p = Painter::new(&c.rt, &th, 1.0).unwrap().with_anim(&mut an).with_mouse(60.0, 100.0, false);
            p.window_frame(rect(0.0, 0.0, 640.0, 420.0), 16.0);
            p.brand(20.0, 16.0, 40.0);
            p.shadow(rect(20.0, 70.0, 300.0, 190.0), 14.0);
            p.glass(rect(20.0, 70.0, 300.0, 190.0), 14.0, false, 1);
            let h = p.paragraph("Texto com **negrito** e quebra de linha para ocupar mais de uma linha no cartão.", 34.0, 84.0, 250.0, 14.0, th.text, Para::default());
            assert!(h > 14.0 * 1.45 * 1.5, "{m:?}: {h}");
            p.toggle(rect(330.0, 80.0, 374.0, 104.0), true, false, 2);
            p.toggle(rect(390.0, 80.0, 434.0, 104.0), false, true, 0);
            p.slider(rect(330.0, 120.0, 610.0, 150.0), 0.4, true, th.track, th.knob, 3);
            assert_eq!(p.segmented(rect(20.0, 210.0, 300.0, 246.0), &["Lenta", "Normal", "Rápida"], Some(1), Some(2), 4).len(), 3);
            p.stepper(rect(330.0, 210.0, 450.0, 240.0), "500 ms", Some(true));
            p.pill(rect(20.0, 270.0, 140.0, 306.0), "Salvar", false, true, 5);
            p.pill(rect(160.0, 270.0, 280.0, 306.0), "Cancelar", true, false, 0);
            p.circle_button(rect(330.0, 270.0, 366.0, 306.0), '\u{E713}', true, 0, false);
            p.feather_icon("broom", rect(380.0, 270.0, 416.0, 306.0), 24.0, th.icon);
            p.filled_icon("skull", rect(430.0, 270.0, 466.0, 306.0), 24.0, th.icon);
            p.scroll_bar(rect(620.0, 70.0, 626.0, 400.0), 0.3, 0.4);
            p.thumb_card(rect(480.0, 260.0, 600.0, 340.0), 312.0, "Crispy", true, false, th.panel_hot);
            p.tip_box("Dica curta", rect(100.0, 380.0, 118.0, 398.0), false, 640.0, 0x202024, 1.0);
            p.neon_text("Link", rect(330.0, 340.0, 450.0, 370.0), 14.0, SEMI_BOLD, LEFT, 1.0);
            assert!(p.measure("mmmm", 14.0, NORMAL) > p.measure("iiii", 14.0, NORMAL));
            drop(p);
            let d = c.finish().unwrap();
            let px = |x: usize, y: usize| { let i = (y * 640 + x) * 4; [d.pixels()[i + 2], d.pixels()[i + 1], d.pixels()[i]] };
            let near = |a: [u8; 3], c: Color| [c.r, c.g, c.b].iter().zip(a).all(|(f, a)| (f * 255.0 - a as f32).abs() < 4.0);
            assert!(near(px(30, 288), th.accent), "{m:?}: botão principal {:?}", px(30, 288));
            if let Ok(dir) = std::env::var("VIZU_IMAGENS") { save_bmp(&d, &format!("{dir}/controles-{m:?}.bmp")); }
        }
    }
    fn save_bmp(d: &crate::dib::Dib, path: &str) {
        let n = d.pixels().len() as u32;
        let mut b = b"BM".to_vec();
        for v in [54 + n, 0, 54, 40, d.w, (-(d.ht as i32)) as u32, 1 | 32 << 16, 0, n, 0, 0, 0, 0] { b.extend(v.to_le_bytes()); }
        b.extend(d.pixels());
        std::fs::write(path, b).unwrap();
    }
}
