// draw.rs - o que a ilha usa para desenhar: valores que andam, o quadro (Pen), o contorno, a sombra e a pílula das abas.
use super::Kind;
use crate::island_open::{self as open, tab_name, tab_on, TAB_ICONS};
use std::collections::HashMap;
use vizu_core::{dib::Dib, island_live::Edge, ui::*};
use windows::{core::Result, Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::*}};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Curve { #[default] Linear, Out, Spring }
/// Valor que caminha até o alvo; mudar o alvo no meio continua de onde estava.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tween { from: f32, to: f32, pub cur: f32, dur: f32, delay: f32, t0: f64, curve: Curve, pub set: bool }
impl Tween {
    /// Marca `busy` enquanto estiver andando.
    pub fn get(&mut self, target: f32, now: f64, dur: f32, curve: Curve, delay: f32, busy: &mut bool) -> f32 {
        if !self.set { *self = Self { from: target, to: target, cur: target, set: true, ..Self::default() }; return target; }
        if self.to != target { (self.from, self.to, self.t0, self.dur, self.curve, self.delay) = (self.cur, target, now, dur, curve, delay); }
        let k = if self.dur > 0.0 { ((now - self.t0 - self.delay as f64) / self.dur as f64) as f32 } else { 1.0 };
        if k >= 1.0 { self.cur = self.to; return self.cur; }
        *busy = true;
        let e = if k <= 0.0 { 0.0 } else { match self.curve { Curve::Linear => k, Curve::Out => ease_out(k), Curve::Spring => cubic_bezier(0.3, 1.25, 0.4, 1.0, k) } };
        self.cur = self.from + (self.to - self.from) * e;
        self.cur
    }
}
/// Transições de cor e opacidade no relógio da ilha (que tem velocidade própria).
#[derive(Default)]
pub struct Motion { v: HashMap<i32, Tween>, pub now: f64, pub busy: bool, pub reduced: bool }
impl Motion {
    pub fn get(&mut self, key: i32, target: f32) -> f32 { self.v.entry(key).or_default().get(target, self.now, 140.0, Curve::Out, 0.0, &mut self.busy) }
}

pub struct Colors { pub bg: Color, pub text: Color, pub text2: Color, pub acc: Color, pub on_acc: Color, pub card: Color, pub card2: Color, pub line: Color, pub track: Color, pub light: bool }
impl Colors {
    pub fn of(th: &Theme) -> Self {
        Self {
            light: !th.dark, bg: rgb(if th.neon { 0x0E0F12 } else if th.classic { 0x1B1E23 } else if th.dark { 0x17171A } else { 0xFFFFFF }),
            text: th.text, text2: th.text2, acc: th.accent, on_acc: th.on_accent, track: th.track,
            card: if th.dark { rgba(0xFFFFFF, if th.neon { 0.045 } else { 0.055 }) } else { rgb(0xF5F6F8) },
            card2: if th.dark { rgba(0xFFFFFF, 0.09) } else { rgb(0xECEEF1) }, line: if th.dark { rgba(0xFFFFFF, 0.10) } else { rgb(0xDFE3E8) },
        }
    }
}
/// Retângulo para um fio de 1,5 px por dentro da borda.
pub fn inset(r: Rect, d: f32) -> Rect { rect(r.left + d, r.top + d, r.right - d, r.bottom - d) }

/// Um quadro do desenho: tamanhos em px a 100 % (multiplicados por `s` aqui dentro), opacidade geral `a` e registro de cliques (só se `live`).
pub struct Pen<'a> { pub p: &'a Painter<'a>, pub c: &'a Colors, pub s: f32, pub a: f32, pub live: bool, pub hits: &'a mut Vec<(i32, Rect)>, pub hot: i32, pub an: &'a mut Motion }
impl Pen<'_> {
    pub fn k(&self, c: Color, m: f32) -> Color { fade(c, self.a * m) }
    pub fn sq(&self, x: f32, y: f32, w: f32, h: f32) -> Rect { rect(x, y, x + w * self.s, y + h * self.s) }
    /// Registra a área e devolve o quanto o cursor está sobre ela (0 a 1, com transição).
    pub fn hit(&mut self, id: i32, r: Rect) -> f32 {
        if !self.live { return 0.0; }
        self.hits.push((id, r));
        self.an.get(1000 + id, if self.hot == id { 1.0 } else { 0.0 })
    }
    pub fn card(&self, r: Rect, rad: f32, hot: f32) {
        self.p.fill(r, rad, self.k(mix(self.c.card, self.c.card2, hot), 1.0));
        if self.c.light { self.p.stroke(r, rad, self.k(self.c.line, 1.0), self.s); }
    }
    /// `h` em px a 100 %; `x`, `y` e `w` já em pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, t: &str, x: f32, y: f32, w: f32, h: f32, size: f32, c: Color, weight: Weight, al: Align) { self.p.text(t, rect(x, y, x + w, y + h * self.s), size, self.k(c, 1.0), weight, al); }
    pub fn icon(&self, d: &str, x: f32, y: f32, size: f32, c: Color, stroke: f32) { self.p.feather(d, self.sq(x, y, size, size), size * self.s, self.k(c, 1.0), stroke); }
    pub fn bar(&self, x: f32, y: f32, w: f32, f: f64, c: Color) {
        let s = self.s;
        self.p.fill(rect(x, y, x + w, y + 4.0 * s), 2.0 * s, self.k(self.c.track, 1.0));
        let v = w * f.clamp(0.0, 1.0) as f32;
        if v > 0.0 { self.p.fill(rect(x, y, x + v.max(4.0 * s), y + 4.0 * s), 2.0 * s, self.k(c, 1.0)); }
    }
    /// Devolve a largura. `x`: borda direita, ou o centro. Sem `id`: desativado.
    pub fn button(&mut self, id: Option<i32>, t: &str, x: f32, y: f32, ic: Option<&str>, center: bool) -> f32 {
        let (s, c, extra) = (self.s, self.c, if ic.is_some() { 21.0 } else { 0.0 });
        let w = self.p.measure(t, 13.0, MEDIUM) + (28.0 + extra) * s;
        let x = if center { x - w / 2.0 } else { x - w };
        let r = rect(x, y, x + w, y + 32.0 * s);
        let keep = self.a;
        if id.is_none() { self.a *= 0.42; }
        let hv = id.map_or(0.0, |id| self.hit(id, r));
        self.p.fill(r, 10.0 * s, self.k(mix(c.card2, fade(c.text, 0.17), hv), 1.0));
        if let Some(d) = ic { self.icon(d, x + 14.0 * s, y + 9.0 * s, 14.0, c.text, 2.0); }
        self.text(t, x + (14.0 + extra) * s, y, w - (28.0 + extra) * s + 2.0 * s, 32.0, 13.0, c.text, MEDIUM, LEFT);
        self.a = keep;
        w
    }
    /// Contorno tracejado de 1,5 px.
    pub fn dashed(&self, r: Rect, rad: f32, c: Color) {
        let Some(b) = self.p.brush(c) else { return };
        let o = D2D1_STROKE_STYLE_PROPERTIES { lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default() };
        let i = 0.75 * self.s;
        unsafe {
            let st = self.p.fac.CreateStrokeStyle(&o, Some(&[3.0, 3.0])).ok();
            self.p.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: inset(r, i), radiusX: rad - i, radiusY: rad - i }, &b, 1.5 * self.s, st.as_ref());
        }
    }
    /// Estado vazio: contorno tracejado, ícone, título e uma linha de explicação. `extra`: sobra lugar para um botão.
    #[allow(clippy::too_many_arguments)]
    pub fn empty(&self, x: f32, y: f32, w: f32, h: f32, ic: &str, t: &str, sub: &str, extra: bool) {
        let (s, c) = (self.s, self.c);
        self.dashed(rect(x, y, x + w, y + h * s), 16.0 * s, self.k(c.line, 1.0));
        let yy = y + (h - if extra { 114.0 } else { 74.0 }) / 2.0 * s;
        self.icon(ic, x + w / 2.0 - 13.0 * s, yy, 26.0, c.text2, 1.4);
        self.text(t, x + 16.0 * s, yy + 34.0 * s, w - 32.0 * s, 20.0, 14.0, c.text, MEDIUM, CENTER);
        self.text(sub, x + 16.0 * s, yy + 56.0 * s, w - 32.0 * s, 18.0, 12.0, c.text2, NORMAL, CENTER);
    }
}
/// Barrinhas do som: `x` = esquerda, `cy` = centro. Só andam tocando e com as animações do Windows ligadas.
#[allow(clippy::too_many_arguments)]
pub fn bars(p: &Painter, an: &Motion, x: f32, cy: f32, s: f32, playing: bool, on: Color, off: Color) {
    for (i, ph) in [0.0, 500.0, 250.0, 700.0].into_iter().enumerate() {
        let k = (an.now + ph).rem_euclid(1800.0) / 900.0;
        let k = if k > 1.0 { 2.0 - k } else { k };
        let hh = 14.0 * s * if !playing { 0.3 } else if an.reduced { 0.65 } else { 0.3 + 0.7 * (k * k * (3.0 - 2.0 * k)) as f32 };
        let bx = x + i as f32 * 4.5 * s;
        p.fill(rect(bx, cy - hh / 2.0, bx + 2.5 * s, cy + hh / 2.0), 1.2 * s, if playing { on } else { off });
    }
}

/// Contorno do Notch: colado na borda, com as curvas de encontro (ear). A Pílula é um retângulo redondo solto.
pub fn shape(f: &ID2D1Factory, r: &Rect, rad: f32, ear: f32, edge: Edge) -> Result<ID2D1PathGeometry> {
    // u corre ao longo da borda e v se afasta dela: a mesma forma serve às quatro bordas
    let (u0, u1, v1) = if edge.side() { (r.top, r.bottom, r.right - r.left) } else { (r.left, r.right, r.bottom - r.top) };
    let at = |u: f32, v: f32| match edge { Edge::Top => Vector2 { X: u, Y: r.top + v }, Edge::Bottom => Vector2 { X: u, Y: r.bottom - v }, Edge::Left => Vector2 { X: r.left + v, Y: u }, Edge::Right => Vector2 { X: r.right - v, Y: u } };
    unsafe {
        let g = f.CreatePathGeometry()?;
        let k = g.Open()?;
        // Quarto de volta em Bézier: sai de `a` na direção do canto `c` e chega em `b`.
        let arc = |a: (f32, f32), c: (f32, f32), b: (f32, f32)| {
            const K: f32 = 0.5523;
            let to = |p: (f32, f32)| at(p.0 + (c.0 - p.0) * K, p.1 + (c.1 - p.1) * K);
            k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: to(a), point2: to(b), point3: at(b.0, b.1) });
        };
        k.BeginFigure(at(u0 - ear, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        arc((u0 - ear, 0.0), (u0, 0.0), (u0, ear));
        k.AddLine(at(u0, v1 - rad));
        arc((u0, v1 - rad), (u0, v1), (u0 + rad, v1));
        k.AddLine(at(u1 - rad, v1));
        arc((u1 - rad, v1), (u1, v1), (u1, v1 - rad));
        k.AddLine(at(u1, ear));
        arc((u1, ear), (u1, 0.0), (u1 + ear, 0.0));
        k.EndFigure(D2D1_FIGURE_END_OPEN); // preenche fechado, mas o fio não passa pela borda da tela
        k.Close()?;
        Ok(g)
    }
}

/// Uma forma da sombra: a ilha ou a pílula das abas. `a`: opacidade.
#[derive(Clone, Copy, Debug)]
pub struct Blob { pub cx: f32, pub w: f32, pub h: f32, pub top: f32, pub rad: f32, pub a: f32 }
/// Sombra direto nos pixels: distância até o contorno arredondado, desfoque de 22 px, 10 px para baixo.
pub fn shadow(w: u32, h: u32, shapes: &[Blob], s: f32, strong: bool) -> Option<Dib> {
    let mut d = Dib::new(w, h)?;
    let (wn, blur) = (w as usize, 22.0 * s);
    let px = d.pixels_mut();
    for b in shapes.iter().filter(|b| b.a > 0.0 && b.w > 0.0) {
        let (cy, peak) = (b.top + 10.0 * s + b.h / 2.0, if strong { 140.0 } else { 70.0 } * b.a);
        let lut: [u8; 257] = std::array::from_fn(|i| (peak * (0.5 + 0.5 * (std::f32::consts::PI * i as f32 / 256.0).cos()) + 0.5) as u8);
        let even = (b.cx * 2.0 - w as f32).abs() < 0.01; // no meio da janela: calcula meia linha e espelha
        for (y, row) in px.chunks_exact_mut(wn * 4).enumerate() {
            let dy = (y as f32 + 0.5 - cy).abs() - (b.h / 2.0 - b.rad);
            if dy - b.rad >= blur { continue; }
            for x in 0..if even { wn.div_ceil(2) } else { wn } {
                let ex = b.rad - (b.w / 2.0 - (b.cx - x as f32 - 0.5).abs()); // ex > 0: na faixa do canto
                let out = if ex > 0.0 && dy > 0.0 { (ex * ex + dy * dy).sqrt() } else { ex.max(dy) } - b.rad;
                if out >= blur { continue; }
                let a = row[x * 4 + 3].max(lut[(((out + blur) / (2.0 * blur)).clamp(0.0, 1.0) * 256.0) as usize]);
                row[x * 4 + 3] = a;
                if even { row[(wn - 1 - x) * 4 + 3] = a; }
            }
        }
    }
    Some(d)
}
/// O recorte do desenho é reto: enquanto a ilha muda de tamanho, o conteúdo passaria pelos cantos redondos. Apara nos pixels.
/// `round`: um bit por canto redondo (0 e 1 em cima; 2 e 3 embaixo).
pub fn trim_corners(d: &mut Dib, r: &Rect, rad: f32, round: u32) {
    let (w, h, stride, n) = (d.w as i32, d.ht as i32, d.stride(), rad.ceil() as i32 + 1);
    let px = d.pixels_mut();
    for c in (0..4).filter(|c| round >> c & 1 != 0) {
        let (right, low) = (c & 1 != 0, c >= 2);
        let (ox, oy) = (if right { r.right - rad } else { r.left + rad }, if low { r.bottom - rad } else { r.top + rad });
        let (x0, y0) = (if right { ox } else { r.left }.floor() as i32, if low { oy } else { r.top }.floor() as i32);
        for y in y0.max(0)..h.min(y0 + n) { for x in x0.max(0)..w.min(x0 + n) {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let (dx, dy) = (if right { fx - ox } else { ox - fx }, if low { fy - oy } else { oy - fy });
            if dx <= 0.0 || dy <= 0.0 { continue; }
            let k = rad + 0.5 - (dx * dx + dy * dy).sqrt();
            if k >= 1.0 { continue; }
            let i = y as usize * stride + x as usize * 4;
            for b in &mut px[i..i + 4] { *b = (*b as f32 * k.max(0.0)) as u8; }
        } }
    }
}

pub const TABS_GAP: f32 = 8.0;
pub const TABS_H: f32 = 44.0; // px a 100 %
const GEAR: &str = "M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0M12 2v3M12 19v3M4.93 4.93l2.12 2.12M16.95 16.95l2.12 2.12M2 12h3M19 12h3M4.93 19.07l2.12-2.12M16.95 7.05l2.12-2.12";
/// Lugar da pílula das abas: o centro pedido (`c`) é corrigido para caber entre `lo` e `hi`; `y` = topo dela, já com o vão; `up`: em cima da ilha.
pub struct TabsAt { pub c: f32, pub lo: f32, pub hi: f32, pub y: f32, pub up: bool, pub names: bool }
/// Devolve (centro, largura). As abas com `n.open` falso (recebendo um arquivo) somem, mas o lugar delas continua sendo da ilha.
pub fn tabs(d: &mut Pen, n: &mut super::Look, at: &TabsAt, edge: Color, busy: &mut bool) -> (f32, f32) {
    let (s, all, c, now) = (d.s, d.a, d.c, d.an.now);
    let has = |i: usize| tab_on(i) || i == n.tab; // a aba aberta por um arquivo solto ou por um bloco aparece mesmo desligada
    let mut w = 5.0 * s; // tela estreita: só os ícones
    let mut t = [(0.0f32, 0.0f32); open::TABS];
    for (i, t) in t.iter_mut().enumerate() {
        *t = (w, 0.0);
        if has(i) { t.1 = if at.names { 49.0 * s + d.p.measure(tab_name(i), 13.0, MEDIUM) } else { 44.0 * s }; w += t.1 + 2.0 * s; }
    }
    let gx = w + 2.0 * s; // engrenagem
    let w = gx + 39.0 * s;
    let centre = at.c.min(at.hi - w / 2.0).max(at.lo + w / 2.0);
    let x = centre - w / 2.0;
    d.p.fill(rect(x, at.y, x + w, at.y + TABS_H * s), 22.0 * s, rgba(0, if n.open { 1.0 / 255.0 } else { 0.0 }));
    if all <= 0.0 { return (centre, w); }
    let k = ((now - n.open_t0 - 120.0) / 380.0) as f32; // ao abrir, desce 8 px logo depois da ilha
    if k < 1.0 { *busy = true; }
    let k = if d.an.reduced { 1.0 } else { ease_out(k) };
    let y = at.y - if at.up { -8.0 } else { 8.0 } * (1.0 - k) * s;
    d.a = all * k;
    let r = rect(x, y, x + w, y + TABS_H * s);
    d.p.fill(r, 22.0 * s, d.k(c.bg, 1.0));
    d.p.stroke(r, 22.0 * s, d.k(edge, 1.0), 0.8 * s);
    let ld = if d.an.reduced || !n.open { 0.0 } else { 380.0 };
    let lx = n.lens_x.get(t[n.tab].0 / s, now, ld, Curve::Spring, 0.0, busy) * s + x;
    let lw = n.lens_w.get(t[n.tab].1 / s, now, ld, Curve::Spring, 0.0, busy) * s;
    let lens = rect(lx, y + 5.0 * s, lx + lw, y + 39.0 * s);
    d.p.neon(lens, 17.0 * s, 0.45 * d.a);
    d.p.fill(lens, 17.0 * s, d.k(c.acc, 1.0));
    for i in (0..open::TABS).filter(|i| has(*i)) {
        let sel = i == n.tab;
        let r = rect(x + t[i].0, y + 5.0 * s, x + t[i].0 + t[i].1, y + 39.0 * s);
        let (hv, on) = (d.hit(open::TAB0 + i as i32, r), d.an.get(900 + i as i32, if sel { 1.0 } else { 0.0 }));
        if !sel && hv > 0.0 { d.p.fill(r, 17.0 * s, d.k(c.card2, hv)); }
        let col = mix(mix(c.text2, c.text, hv), c.on_acc, on);
        d.icon(TAB_ICONS[i], r.left + if at.names { 13.0 } else { 14.0 } * s, y + 14.0 * s, 16.0, col, 1.8);
        if at.names { d.text(tab_name(i), r.left + 36.0 * s, y + 5.0 * s, t[i].1 - 40.0 * s, 34.0, 13.0, col, if sel { MEDIUM } else { NORMAL }, LEFT); }
    }
    let g = rect(x + gx, y + 5.0 * s, x + gx + 34.0 * s, y + 39.0 * s);
    let hv = d.hit(open::GEAR, g);
    if hv > 0.0 { d.p.fill(g, 17.0 * s, d.k(c.card2, hv)); }
    d.icon(GEAR, g.left + 8.5 * s, g.top + 8.5 * s, 17.0, mix(c.text2, c.text, hv), 1.8);
    d.a = all;
    (centre, w)
}

/// A linha da ilha fechada: o que há à esquerda, o texto do meio e o da direita. `x0..x1` já com a margem.
#[allow(clippy::too_many_arguments)]
pub fn line(p: &Painter, an: &Motion, th: &Theme, f: &super::Feed, l: f32, r: f32, lt: f32, bh: f32, k: f32) {
    use crate::{ai_notch, music_ui};
    let (s, lb, cy) = (p.s, lt + bh, lt + bh / 2.0);
    let (text, text2, acc) = (fade(th.text, k), fade(th.text2, k), fade(th.accent, k));
    let (mut x0, mut x1) = (l + 14.0 * s, r - 14.0 * s);
    let icon = |d: &str, x: f32| p.feather(d, rect(x, lt, x + 17.0 * s, lb), 16.5 * s, text, 1.8);
    match f.kind {
        Kind::Clock | Kind::None => { p.fill(rect(x0, cy - 3.0 * s, x0 + 7.0 * s, cy + 3.0 * s), 3.0 * s, rgba(0xFF6633, k)); x0 += 7.0 * s; }
        Kind::Music => {
            if let Some(pl) = &f.player { music_ui::cover(p, pl, rect(x0, cy - 11.0 * s, x0 + 22.0 * s, cy + 11.0 * s), 4.8 * s, rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.12 * k), text, k); }
            x0 += 22.0 * s;
        }
        Kind::Claude => { ai_notch::logo(p, 0, x0 + 8.5 * s, cy, 16.0 * s, rgba(0xD97757, k)); x0 += 17.0 * s; }
        Kind::Rec => { // bolinha vermelha; pausada, só o contorno
            let (q, red) = (rect(x0 + 2.0 * s, cy - 5.0 * s, x0 + 12.0 * s, cy + 5.0 * s), rgba(0xE5372B, k));
            if f.rec_live { p.fill(q, 5.0 * s, red); } else { p.stroke(q, 5.0 * s, red, 1.6 * s); }
            x0 += 14.0 * s;
        }
        Kind::Job => { icon("M23 4v6h-6M1 20v-6h6M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15", x0); x0 += 17.0 * s; }
        Kind::Focus => { icon(open::BLOCK_ICONS[open::B_FOCUS], x0); x0 += 17.0 * s; }
        Kind::Event => { icon(TAB_ICONS[open::AGENDA_TAB], x0); x0 += 17.0 * s; }
    }
    if f.kind == Kind::Music { x1 -= 16.0 * s; bars(p, an, x1, cy, s, f.playing, acc, text2); }
    else {
        let wt = if f.kind == Kind::Clock { NORMAL } else { MEDIUM };
        let rw = p.measure(&f.right, 12.5, wt) + s;
        p.text(&f.right, rect(x1 - rw, lt, x1 + s, lb), 12.5, if f.kind == Kind::Clock { text2 } else { text }, wt, DWRITE_TEXT_ALIGNMENT_TRAILING);
        x1 -= rw;
    }
    p.text(&f.mid, rect(x0 + 10.0 * s, lt, x1 - 10.0 * s, lb), 12.5, text, MEDIUM, CENTER); // entre o que há dos dois lados
}

/// Painel da aba, dentro da ilha: o antigo sai para um lado e o novo entra pelo outro, cada um com a sua largura.
pub fn panels(d: &mut Pen, n: &super::Look, cx: f32, top: f32, max_w: f32, pl: Option<&vizu_core::media::Player>, busy: &mut bool) {
    let (s, all, now, red) = (d.s, d.a, d.an.now, d.an.reduced);
    let k = ((now - n.open_t0 - 90.0) / 380.0) as f32;
    if k < 1.0 { *busy = true; }
    let k = if red { 1.0 } else { ease_out(k) };
    let (y, t) = (top + (16.0 - 8.0 * (1.0 - k)) * s, (now - n.tab_t0) as f32);
    let slide = if red { 0.0 } else { 28.0 * s * if n.tab > n.tab_from { 1.0 } else { -1.0 } };
    let ko = (t / if red { 100.0 } else { 160.0 }).min(1.0);
    let kn = if red { (t / 150.0).min(1.0) } else { ease_out((t - 60.0) / 360.0) };
    if t < 420.0 { *busy = true; }
    let mut panel = |tab: usize, dx: f32, a: f32, live: bool| {
        let w = (open::panel_w(tab).min(max_w) - 32.0) * s;
        let keep = (d.a, d.live);
        d.a = a;
        d.live &= live;
        open::panel(d, tab, n.day, cx - w / 2.0 + dx, y, w, pl);
        (d.a, d.live) = keep;
    };
    if ko < 1.0 && n.tab_from != n.tab { panel(n.tab_from, -slide * ko, all * k * (1.0 - ko), false); }
    panel(n.tab, slide * (1.0 - kn), all * k * kn, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anda_ate_o_alvo() {
        let (mut t, mut busy) = (Tween::default(), false);
        assert_eq!(t.get(10.0, 0.0, 100.0, Curve::Linear, 50.0, &mut busy), 10.0);
        assert!(!busy);
        assert_eq!((t.get(20.0, 0.0, 100.0, Curve::Linear, 50.0, &mut busy), t.get(20.0, 100.0, 9.0, Curve::Out, 0.0, &mut busy)), (10.0, 15.0));
        assert!(busy);
        assert_eq!((t.get(0.0, 100.0, 100.0, Curve::Linear, 0.0, &mut busy), t.get(0.0, 200.0, 0.0, Curve::Linear, 0.0, &mut busy)), (15.0, 0.0)); // o alvo mudou no meio
    }
    #[test]
    fn sombra_e_cantos() {
        let one = |cx| shadow(200, 120, &[Blob { cx, w: 100.0, h: 34.0, top: 10.0, rad: 17.0, a: 1.0 }], 1.0, false).unwrap();
        let (a, b) = (one(100.0), one(100.02)); // espelhada e linha inteira: iguais
        assert!(a.pixels().iter().zip(b.pixels()).all(|(a, b)| a.abs_diff(*b) <= 1));
        let at = |x: usize, y: usize| a.pixels()[(y * 200 + x) * 4 + 3];
        assert!(at(100, 37) >= 60 && at(0, 0) == 0 && at(20, 37) == at(179, 37));
        let mut d = Dib::new(40, 40).unwrap();
        d.pixels_mut().fill(200);
        trim_corners(&mut d, &rect(0.0, 0.0, 40.0, 40.0), 10.0, 0b0001);
        let px = |x: usize, y: usize| d.pixels()[(y * 40 + x) * 4 + 3];
        assert_eq!((px(0, 0), px(20, 20), px(39, 0), px(0, 39)), (0, 200, 200, 200));
    }
}
