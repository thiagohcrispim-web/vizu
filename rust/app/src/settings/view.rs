// view.rs - o desenho das Configurações: menu lateral, barra do topo, peças das linhas (rótulo, chave, seletor, deslizante, atalho),
// grupos, "Avançado", dicas, aviso "Salvo" e a confirmação em vidro. O conteúdo de cada página fica em pages.rs.
use super::{actions::*, *};
use crate::{clock, global_keys::{self, Clash, KEYS}, presets};
use vizu_core::{config::{cfg, lite}, i18n::t, text::lower, tf, ui::*, win::now_ms, VERSION};
use windows::Win32::{Graphics::Direct2D::{Common::*, *}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::IsZoomed}};
use windows_numerics::{Matrix3x2, Vector2};

pub const ICO: [&str; PG_COUNT as usize] = [
    "M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6",
    "M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
    "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3",
    "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2",
    "M3 3h7v7H3zM14 3h7v7h-7zM14 14h7v7h-7zM3 14h7v7H3z",
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 3v2a2 2 0 0 0 2 2h4a2 2 0 0 0 2-2V3",
    "M13 2L3 14h9l-1 8 10-12h-9l1-8z",
    "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8M12 17v4",
    "M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"];
pub const SEARCH_ICO: &str = "M19 11a8 8 0 1 1-16 0a8 8 0 1 1 16 0M21 21l-4.35-4.35";

pub fn b2f(b: bool) -> f32 { b as u8 as f32 }
/// Menu recolhe sozinho, cartões em menos colunas.
pub fn is_narrow(w: f32, s: f32) -> bool { w < 720.0 * s }

/// Cores e medidas da tela, iguais em todas as páginas.
#[derive(Clone, Copy)]
pub struct Look {
    pub s: f32, pub claro: bool, pub narrow: bool, pub x0: f32, pub col_w: f32,
    pub acc: Color, pub line: Color, pub card_bg: Color, pub card2: Color, pub field: Color, pub rail: Color, pub rail_line: Color, pub danger: Color,
}
/// Linha de um grupo: desenha a si mesma. `k` < 1: "Avançado" abrindo ou fechando. `off`: esmaecida e sem resposta.
pub struct Row<'r> { h: f32, k: f32, off: bool, draw: Box<dyn Fn(&mut View, Rect) + 'r> }
pub fn row<'r>(h: f32, draw: impl Fn(&mut View, Rect) + 'r) -> Row<'r> { Row { h, k: 1.0, off: false, draw: Box::new(draw) } }
/// Linha que depende de outra ligada.
pub fn dep(on: bool, r: Row) -> Row { Row { off: !on, ..r } }
/// Linha que pertence à de cima (recuada).
pub fn sub(r: Row) -> Row { let Row { h, k, off, draw } = r; Row { h, k, off, draw: Box::new(move |v, q| draw(v, rect(q.left + 16.0 * v.c.s, q.top, q.right, q.bottom))) } }

struct Label { r: Rect, title: String, tip: String, crumb: String }
pub struct View<'a> {
    pub p: Painter<'a>, pub th: &'a Theme, pub st: &'a mut State, pub c: Look,
    pub y: f32,
    /// Quantos grupos já entraram nesta página.
    pub sec: i32,
    /// Seletor sendo desenhado e a opção escolhida nele (uma parada só no Tab).
    pub grp: i32, pub grp_sel: i32,
    /// Borda esquerda do controle da linha: o nome usa o espaço até ela.
    pub ctl: f32,
    now: f64, clip_top: f32, in_scroll: bool, no_hit: bool, ring: Option<(Rect, f32)>, label: Option<Label>,
}

fn layer(rt: &ID2D1RenderTarget, k: f32) {
    let all = D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX };
    let p = D2D1_LAYER_PARAMETERS { contentBounds: all, maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: k, ..Default::default() };
    unsafe { rt.PushLayer(&p, None); }
}
/// Desenha com outra transformação por cima da atual.
fn transformed(rt: &ID2D1RenderTarget, m: Matrix3x2, f: impl FnOnce()) {
    let mut old = Matrix3x2::identity();
    unsafe { rt.GetTransform(&mut old); rt.SetTransform(&(m * old)); }
    f();
    unsafe { rt.SetTransform(&old); }
}
fn center(r: Rect) -> Vector2 { Vector2 { X: (r.left + r.right) / 2.0, Y: (r.top + r.bottom) / 2.0 } }

impl<'a> View<'a> {
    fn an(&mut self) -> &mut Anim { self.p.an.as_deref_mut().expect("as Configurações sempre têm Anim") }
    fn reduced(&self) -> bool { self.p.an.as_deref().is_some_and(|a| a.reduced) }

    // ---------- clique e foco ----------
    /// Área que responde. `ring`/`rad`: contorno do foco do teclado. true = o cursor está nela.
    pub fn hit_r(&mut self, id: i32, mut r: Rect, ring: Rect, rad: f32) -> bool {
        if self.no_hit { return false; }
        self.st.focs.push(Foc { id, r, scroll: self.in_scroll, grp: self.grp, sel: self.grp != 0 && id == self.grp_sel });
        if id == self.st.focus { self.ring = Some((ring, rad)); }
        if r.bottom <= self.clip_top { return false; } // o que rolou para baixo da barra do topo não recebe clique
        r.top = r.top.max(self.clip_top);
        self.st.hits.push((id, r));
        self.st.hot == id
    }
    pub fn hit(&mut self, id: i32, r: Rect) -> bool { self.hit_r(id, r, r, 10.0 * self.c.s) }
    fn draw_ring(&mut self) {
        let s = self.c.s;
        if let Some((r, rad)) = self.ring.take() { self.p.stroke(rect(r.left - 4.0 * s, r.top - 4.0 * s, r.right + 4.0 * s, r.bottom + 4.0 * s), rad + 4.0 * s, self.th.text, 2.0 * s); }
    }

    // ---------- peças ----------
    pub fn card(&mut self, r: Rect, rad: f32, key: i32) {
        if self.th.neon { return self.p.card(r, rad, key); }
        self.p.fill(r, rad, self.c.card_bg);
        if !self.th.dark { self.p.stroke(r, rad, self.c.line, self.c.s); }
    }
    pub fn para(&mut self, src: &str, x: f32, y: f32, w: f32, size: f32, c: Color, draw: bool, line: f32) -> f32 { self.p.paragraph(src, x, y, w, size, c, Para { draw, line, ..Default::default() }) }
    /// Botão de texto alinhado pela direita; a largura segue o texto (até `max_w`). kind: 0 comum, 1 destaque, 2 perigo. Devolve a borda esquerda.
    pub fn button(&mut self, right: f32, cy: f32, id: i32, label: &str, kind: i32, max_w: f32) -> f32 {
        let (s, th) = (self.c.s, self.th);
        let w = max_w.min(self.p.measure(label, 13.0, MEDIUM) + 28.0 * s);
        let b = rect(right - w, cy - 16.0 * s, right, cy + 16.0 * s);
        let hh = self.hit(id, b);
        let k = self.p.a(id * 4 + 1, b2f(hh), 140.0, false, false);
        let q = self.p.press(b, id, hh);
        match kind {
            1 => { if th.neon { self.p.neon(q, 10.0 * s, 0.6 + 0.4 * k); } self.p.fill(q, 10.0 * s, self.c.acc); self.p.fill(q, 10.0 * s, rgba(0xFFFFFF, 0.14 * k)); }
            2 => self.p.fill(q, 10.0 * s, rgba(if th.dark { 0xFF6B5E } else { 0xB3261E }, 0.14 + 0.10 * k)),
            _ => { self.p.fill(q, 10.0 * s, self.c.card2); self.p.fill(q, 10.0 * s, rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.08 * k)); }
        }
        self.p.text(label, rect(q.left + 10.0 * s, q.top, q.right - 10.0 * s, q.bottom), 13.0, match kind { 1 => th.on_accent, 2 => self.c.danger, _ => th.text }, MEDIUM, CENTER);
        b.left
    }
    fn seg_width(&self, l: &[&str]) -> (Vec<f32>, f32) {
        let s = self.c.s;
        let w: Vec<f32> = l.iter().map(|x| self.p.measure(x, 12.5, MEDIUM) + if self.c.narrow { 18.0 } else { 24.0 } * s).collect();
        let sum = 6.0 * s + w.iter().sum::<f32>();
        (w, sum)
    }
    /// Seletor segmentado: cada parte tem a largura do próprio texto e a lente desliza.
    fn segment(&mut self, right: f32, cy: f32, l: &[&str], sel: usize, id0: i32) -> f32 {
        let (s, th, line) = (self.c.s, self.th, self.c.line);
        let (w, tot) = self.seg_width(l);
        let (mut x, b) = (right - tot + 3.0 * s, rect(right - tot, cy - 16.0 * s, right, cy + 16.0 * s));
        self.p.fill(b, 11.0 * s, self.c.field); self.p.stroke(b, 11.0 * s, line, s);
        if sel < w.len() {
            let off: f32 = w[..sel].iter().sum();
            let lx = x + self.p.a(id0 * 4 + 1, off / s, 260.0, false, true) * s;
            let lw = self.p.a(id0 * 4 + 2, w[sel] / s, 260.0, false, true) * s;
            let q = rect(lx, b.top + 3.0 * s, lx + lw, b.bottom - 3.0 * s);
            self.p.fill(q, 8.0 * s, th.seg_fill);
            if th.neon { self.p.stroke(q, 8.0 * s, Color { a: 0.5, ..self.c.acc }, s); } else if !th.dark && !self.c.claro { self.p.stroke(q, 8.0 * s, line, s); }
        }
        (self.grp, self.grp_sel) = (id0, id0 + sel as i32);
        for (i, label) in l.iter().enumerate() {
            let q = rect(x, b.top + 3.0 * s, x + w[i], b.bottom - 3.0 * s);
            let (hh, cur) = (self.hit_r(id0 + i as i32, rect(q.left, b.top - 6.0 * s, q.right, b.bottom + 6.0 * s), q, 8.0 * s), i == sel);
            self.p.text(label, q, 12.5, if cur { th.seg_text } else if hh { th.text } else { th.text2 }, if cur { MEDIUM } else { NORMAL }, CENTER);
            x += w[i];
        }
        self.grp = 0;
        b.left
    }
    /// Chave 42 x 26. Só o preenchimento muda: sem OFF/ON.
    fn switch_box(&mut self, q: Rect, id: i32, on: bool) {
        let (s, th) = (self.c.s, self.th);
        let (k, c) = (self.p.a(id * 4 + 1, b2f(on), 240.0, false, true), self.p.a(id * 4 + 2, b2f(on), 200.0, false, false));
        if th.neon { self.p.neon(q, 13.0 * s, 0.6 * c); }
        self.p.fill(q, 13.0 * s, self.c.rail); self.p.stroke(q, 13.0 * s, self.c.rail_line, s);
        self.p.fill(q, 13.0 * s, fade(self.c.acc, c));
        let x = q.left + 3.0 * s + 16.0 * s * k;
        self.p.fill(rect(x, q.top + 4.0 * s, x + 20.0 * s, q.top + 24.0 * s), 10.0 * s, rgba(0, 0.22));
        self.p.fill(rect(x, q.top + 3.0 * s, x + 20.0 * s, q.top + 23.0 * s), 10.0 * s, mix(if self.c.claro { rgb(0xFFFFFF) } else { th.knob }, th.knob_on, c));
    }
    /// Teclas desenhadas da direita para a esquerda; devolve a borda esquerda.
    pub fn keycaps(&mut self, right: f32, cy: f32, ks: &[&str]) -> f32 {
        let (s, mut x) = (self.c.s, right);
        for k in ks.iter().rev() {
            let w = (26.0 * s).max(self.p.measure(k, 12.0, MEDIUM) + 16.0 * s);
            let q = rect(x - w, cy - 13.0 * s, x, cy + 13.0 * s);
            let top = rect(q.left, q.top, q.right, q.bottom - 2.0 * s);
            self.p.fill(q, 7.0 * s, self.c.line); self.p.fill(top, 7.0 * s, self.c.field); self.p.stroke(q, 7.0 * s, self.c.line, s);
            self.p.text(k, top, 12.0, self.th.text, MEDIUM, CENTER);
            x = q.left - 4.0 * s;
        }
        x + 4.0 * s
    }

    // ---------- controles de uma linha ----------
    /// Nome e dica da linha: escritos depois do controle, no espaço que sobrar; a dica vira o "i".
    pub fn label(&mut self, r: Rect, title: &str, tip: &str) { self.label = Some(Label { r, title: title.into(), tip: tip.into(), crumb: String::new() }); }
    pub fn crumb(&mut self, c: &str) { if let Some(l) = &mut self.label { l.crumb = c.into(); } }
    fn flush_label(&mut self, off: bool) {
        let Some(l) = self.label.take() else { return };
        let (s, th) = (self.c.s, self.th);
        let x = l.r.left + 16.0 * s;
        let room = (self.ctl - 12.0 * s - x - if l.tip.is_empty() { 0.0 } else { 24.0 * s }).max(0.0);
        let w = room.min(self.p.measure(&l.title, 14.0, NORMAL) + s);
        self.p.text(&l.title, rect(x, l.r.top, x + w, l.r.bottom), 14.0, if off { fade(th.text, 0.42) } else { th.text }, NORMAL, LEFT);
        if !l.crumb.is_empty() { self.p.text(&l.crumb, rect(x + w + 10.0 * s, l.r.top, self.ctl - 12.0 * s, l.r.bottom), 12.5, th.text2, NORMAL, LEFT); }
        if l.tip.is_empty() || self.st.tips > TIP_LAST - TIP0 { return; }
        let (cx, cy) = (x + w + 15.0 * s, (l.r.top + l.r.bottom) / 2.0);
        let id = TIP0 + self.st.tips;
        self.st.tips += 1;
        let q = rect(cx - 9.0 * s, cy - 9.0 * s, cx + 9.0 * s, cy + 9.0 * s);
        let hh = self.hit_r(id, rect(cx - 14.0 * s, cy - 16.0 * s, cx + 14.0 * s, cy + 16.0 * s), q, 9.0 * s);
        self.p.tip_icon(q, hh);
        if hh || id == self.st.focus { self.st.tip = Tip { text: l.tip, at: q, side: false }; }
    }
    /// Espaço do controle, encostado à direita da linha.
    pub fn rbox(&mut self, r: Rect, w: f32, h: f32) -> Rect {
        let (s, cy) = (self.c.s, (r.top + r.bottom) / 2.0);
        self.ctl = r.right - 16.0 * s - w;
        rect(self.ctl, cy - h * s / 2.0, r.right - 16.0 * s, cy + h * s / 2.0)
    }
    pub fn toggle(&mut self, id: i32, r: Rect, on: bool) {
        let s = self.c.s;
        let q = self.rbox(r, 42.0 * s, 26.0);
        self.hit_r(id, rect(q.left - 6.0 * s, q.top - 9.0 * s, q.right + 6.0 * s, q.bottom + 9.0 * s), q, 13.0 * s);
        self.switch_box(q, id, on);
    }
    /// Deslizante com número. Só grava ao soltar.
    pub fn step(&mut self, r: Rect, id: i32, unit: &str) {
        let Some(d) = slider_for(id) else { return };
        let s = self.c.s;
        let cur = self.st.drag.filter(|x| x.0 == id).map_or_else(|| slider_get(id), |x| x.1);
        let num_w = (42.0 * s).max(self.p.measure(&format!("{}{unit}", d.hi), 13.0, NORMAL) + 4.0 * s);
        let tw = if self.c.narrow { 112.0 } else { 168.0 } * s;
        let q = self.rbox(r, tw + 12.0 * s + num_w, 28.0);
        let tr = rect(q.left, q.top, q.left + tw, q.bottom);
        let hh = self.hit_r(id, tr, tr, 8.0 * s) || self.st.drag.is_some_and(|x| x.0 == id);
        self.p.slider(tr, (cur - d.lo) as f32 / (d.hi - d.lo).max(1) as f32, hh && self.st.down, self.c.rail, if self.c.claro { rgb(0xFFFFFF) } else { self.th.knob }, id);
        self.p.text(&format!("{cur}{unit}"), rect(tr.right + 12.0 * s, r.top, q.right, r.bottom), 13.0, self.th.text, NORMAL, RIGHT);
    }
    pub fn seg(&mut self, r: Rect, l: &[&str], sel: usize, id0: i32) { self.ctl = self.segment(r.right - 16.0 * self.c.s, (r.top + r.bottom) / 2.0, l, sel, id0); }
    pub fn pill(&mut self, r: Rect, id: i32, label: &str, kind: i32) { self.ctl = self.button(r.right - 16.0 * self.c.s, (r.top + r.bottom) / 2.0, id, label, kind, (r.right - r.left) * 0.5); }
    /// Bolinha de cor de 22 px. `mark`: contorno quando escolhida ou sob o cursor. Devolve o centro em x da próxima.
    pub fn swatch(&self, cx: f32, cy: f32) -> (Rect, Rect) {
        let (s, d) = (self.c.s, 11.0 * self.c.s);
        (rect(cx - d, cy - d, cx + d, cy + d), rect(cx - d - 4.0 * s, cy - d - 4.0 * s, cx + d + 4.0 * s, cy + d + 4.0 * s))
    }

    // ---------- atalhos ----------
    /// As próprias teclas são o botão. Sem atalho: "Definir". Gravando: "Aperte o atalho…". Devolve a borda esquerda.
    pub fn hotkey_box(&mut self, id: i32, key: u32, right: f32, cy: f32) -> f32 {
        let s = self.c.s;
        if self.st.cap == id { return self.button(right, cy, id, t("Aperte o atalho…", "Press the shortcut…", "Pulsa el atajo…"), 1, 240.0 * s); }
        if key & 0xFFFF == 0 { return self.button(right, cy, id, t("Definir", "Set", "Definir"), 0, 160.0 * s); }
        let name = global_keys::name(key & 0xFFFF);
        let mut ks: Vec<&str> = [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")].iter().filter(|m| key >> 16 & m.0.0 != 0).map(|m| m.1).collect();
        ks.push(&name);
        let w: f32 = ks.iter().map(|k| (26.0 * s).max(self.p.measure(k, 12.0, MEDIUM) + 16.0 * s) + 4.0 * s).sum::<f32>() - 4.0 * s;
        let q = rect(right - w, cy - 13.0 * s, right, cy + 13.0 * s);
        if self.hit_r(id, rect(q.left - 6.0 * s, cy - 20.0 * s, q.right + 6.0 * s, cy + 20.0 * s), q, 7.0 * s) {
            self.p.fill(rect(q.left - 5.0 * s, q.top - 5.0 * s, q.right + 5.0 * s, q.bottom + 5.0 * s), 11.0 * s, self.c.card2);
        }
        self.keycaps(right, cy, &ks)
    }
    /// A combinação recusada para esta ação e quem já a usa.
    pub fn refused(&self, i: usize) -> Option<(u32, Clash)> { self.st.refused.filter(|x| x.0 == i).map(|x| (x.1, x.2)) }

    // ---------- grupos ----------
    /// Entrada da página: 340 ms, 40 ms entre os grupos.
    fn enter(&mut self, order: i32) -> f32 {
        let k = if self.reduced() { 1.0 } else { ((self.now - self.st.page_t0 - order as f64 * 40.0) / 340.0).clamp(0.0, 1.0) as f32 };
        if k < 1.0 { self.an().busy = true; }
        1.0 - (1.0 - k).powi(3)
    }
    /// Um grupo: título e cartão com as linhas. `bare` = sem cartão (grade de miniaturas).
    pub fn section(&mut self, title: &str, rows: Vec<Row>, bare: bool) {
        self.sec += 1;
        let ek = self.enter(self.sec);
        let (rt, s, x0, x1) = (self.p.rt.clone(), self.c.s, self.c.x0, self.c.x0 + self.c.col_w);
        transformed(&rt.clone(), Matrix3x2::translation(0.0, (1.0 - ek) * 10.0 * s), || {
            let fading = ek < 0.999;
            if fading { layer(&rt, ek); }
            if !title.is_empty() {
                self.p.text(title, rect(x0 + 16.0 * s, self.y, x1, self.y + 18.0 * s), 13.0, self.th.text, SEMI_BOLD, LEFT);
                self.y += 26.0 * s;
            }
            let mut yy = self.y;
            let ys: Vec<f32> = rows.iter().map(|r| { let y = yy; yy += r.h * r.k; y }).collect();
            if !rows.is_empty() && !bare { self.card(rect(x0, self.y, x1, yy), 16.0 * s, 0x1000 + self.sec); }
            for (i, (w, y)) in rows.iter().zip(ys).enumerate() {
                if w.k < 0.01 { continue; }
                if i > 0 { self.p.fill(rect(x0 + 16.0 * s, y, x1 - 16.0 * s, y + s), 0.0, self.c.line); }
                let part = w.k < 0.999;
                if part { // Avançado: a altura abre e o conteúdo esmaece
                    unsafe { rt.PushAxisAlignedClip(&rect(x0, y, x1, y + w.h * w.k), D2D1_ANTIALIAS_MODE_ALIASED); }
                    layer(&rt, w.k);
                }
                (self.label, self.ctl) = (None, x1 - 16.0 * s);
                if w.off { self.no_hit = true; layer(&rt, 0.42); }
                (w.draw)(self, rect(x0, y, x1, y + w.h));
                if w.off { unsafe { rt.PopLayer(); } self.no_hit = false; }
                self.flush_label(w.off);
                if part { unsafe { rt.PopLayer(); rt.PopAxisAlignedClip(); } }
            }
            self.y = yy + 26.0 * s;
            if fading { unsafe { rt.PopLayer(); } }
        });
    }
    /// "Avançado": recolhível; aberto, as linhas continuam no mesmo cartão.
    pub fn advanced<'r>(&mut self, rows: &mut Vec<Row<'r>>, sec: usize, extra: Vec<Row<'r>>) {
        let (n, id, open) = (extra.len(), ADV0 + sec as i32, self.st.adv[sec]);
        let k = self.an().get(id, b2f(open), 260.0, true, true);
        rows.push(row(48.0 * self.c.s, move |v, r| {
            let (s, th) = (v.c.s, v.th);
            let hh = v.hit_r(id, r, rect(r.left + 6.0 * s, r.top + 6.0 * s, r.right - 6.0 * s, r.bottom - 6.0 * s), 10.0 * s);
            let adv = t("Avançado", "Advanced", "Avanzado");
            v.p.text(adv, rect(r.left + 16.0 * s, r.top, r.right - 60.0 * s, r.bottom), 14.0, th.text, MEDIUM, LEFT);
            let count = if n == 1 { tf!(("{} ajuste", "{} setting", "{} ajuste"), n) } else { tf!(("{} ajustes", "{} settings", "{} ajustes"), n) }; // quantos há dentro
            let ax = r.left + 16.0 * s + v.p.measure(adv, 14.0, MEDIUM) + 8.0 * s;
            v.p.text(&count, rect(ax, r.top, r.right - 60.0 * s, r.bottom), 12.5, th.text2, NORMAL, LEFT);
            let ar = rect(r.right - 32.0 * s, r.top, r.right - 16.0 * s, r.bottom);
            v.spin(k * 180.0, "m6 9 6 6 6-6", ar, if hh { th.text } else { th.text2 });
        }));
        if k > 0.001 { rows.extend(extra.into_iter().map(|e| Row { k, ..e })); }
    }
    /// Ícone de 16 px girado em volta do próprio centro.
    fn spin(&self, deg: f32, d: &str, r: Rect, c: Color) { transformed(&self.p.rt, Matrix3x2::rotation_around(deg, center(r)), || self.p.feather(d, r, 16.0 * self.c.s, c, 1.7)); }
    /// Topo da página: ícone de linha de 56 px, título de 24 px e descrição.
    pub fn page_header(&mut self, ico: &str, title: &str, desc: &str) {
        let (s, x0, x1) = (self.c.s, self.c.x0, self.c.x0 + self.c.col_w);
        let (ek, tx) = (self.enter(0), x0 + 74.0 * s);
        let (c1, c2) = (fade(self.th.text, ek), fade(self.th.text2, ek));
        let dh = if desc.is_empty() { 0.0 } else { self.para(desc, tx, 0.0, x1 - tx, 14.0, c2, false, 1.43) + 3.0 * s };
        let hh = (56.0 * s).max(30.0 * s + dh);
        let ty = self.y + (hh - 30.0 * s - dh) / 2.0;
        self.p.feather(ico, rect(x0, self.y, x0 + 56.0 * s, self.y + hh), 56.0 * s, c1, 0.8);
        self.p.text(title, rect(tx, ty, x1, ty + 30.0 * s), 24.0, c1, SEMI_BOLD, LEFT);
        if dh > 0.0 { self.para(desc, tx, ty + 33.0 * s, x1 - tx, 14.0, c2, true, 1.43); }
        self.y += hh + 28.0 * s;
    }

    // ---------- menu lateral: 232 px, itens de 38 px; recolhido, 64 px ----------
    fn lens_at(&self) -> f32 { // passa um pouco do alvo e volta (380 ms)
        let l = &self.st.lens;
        let k = if self.reduced() { 1.0 } else { ((self.now - l.t0) / 380.0).min(1.0) as f32 };
        l.from + (l.to - l.from) * (1.0 + 2.2 * (k - 1.0).powi(3) + 1.2 * (k - 1.0).powi(2))
    }
    fn sidebar(&mut self, nav_w: f32, h: f32, side_bg: Color) {
        let (s, th, Look { claro: _, narrow, line, field, card2, acc, .. }) = (self.c.s, self.th, self.c);
        let mini = (232.0 * s - nav_w) / (168.0 * s); // 0 aberta .. 1 recolhida
        let wide = mini < 0.5;
        self.p.fill(rect(0.0, 0.0, nav_w, h), 0.0, side_bg);
        self.p.fill(rect(nav_w - s, 0.0, nav_w, h), 0.0, line);
        let (ix, ir) = (12.0 * s, nav_w - 12.0 * s);
        if wide {
            self.p.brand(20.0 * s, 21.0 * s, 22.0 * s);
            self.p.text(&format!("v{}", VERSION.split('.').next().unwrap_or("")), rect(ir - 48.0 * s, 20.0 * s, ir - 8.0 * s, 44.0 * s), 11.0, th.text2, NORMAL, RIGHT);
        } else {
            self.p.text("V", rect(0.0, 20.0 * s, nav_w - 6.0 * s, 44.0 * s), 18.0, th.text, SEMI_BOLD, CENTER);
            self.p.fill(rect(nav_w / 2.0 + 5.0 * s, 33.0 * s, nav_w / 2.0 + 11.0 * s, 38.0 * s), 2.5 * s, rgb(0xFF6633));
        }
        let sb = rect(ix, 62.0 * s, ir, 98.0 * s);
        let sh = self.hit_r(SEARCH_BOX, sb, sb, 11.0 * s);
        if wide {
            self.p.fill(sb, 11.0 * s, field); self.p.stroke(sb, 11.0 * s, if sh { th.text2 } else { line }, s);
            self.p.feather(SEARCH_ICO, rect(sb.left + 8.0 * s, sb.top, sb.left + 30.0 * s, sb.bottom), 16.0 * s, th.text2, 1.7);
            let tr = rect(sb.left + 36.0 * s, sb.top, sb.right - 10.0 * s, sb.bottom);
            let q = &self.st.query;
            if q.is_empty() { self.p.text(t("Buscar ajuste", "Search settings", "Buscar ajuste"), tr, 13.0, th.text2, NORMAL, LEFT); } else { self.p.text(q, tr, 13.0, th.text, NORMAL, LEFT); }
            if self.st.searching {
                let cx = tr.right.min(tr.left + if q.is_empty() { 0.0 } else { self.p.measure(q, 13.0, NORMAL) } + s);
                self.p.fill(rect(cx, sb.top + 10.0 * s, cx + 1.5 * s, sb.bottom - 10.0 * s), 0.0, th.text);
            }
        } else { if sh { self.p.fill(sb, 11.0 * s, card2); } self.p.feather(SEARCH_ICO, sb, 17.0 * s, th.text2, 1.7); }
        if self.st.searching { self.p.stroke(rect(sb.left - 2.0 * s, sb.top - 2.0 * s, sb.right + 2.0 * s, sb.bottom + 2.0 * s), 13.0 * s, th.text, 2.0 * s); } // foco visível
        let yy = 112.0 * s;
        let to = yy + self.st.nav as f32 * 40.0 * s;
        if self.st.lens.t0 < -1e8 { self.st.lens = Lens { from: to, to, t0: self.now - 1000.0 }; } else if to != self.st.lens.to { self.st.lens = Lens { from: self.lens_at(), to, t0: self.now }; }
        if !self.reduced() && self.now - self.st.lens.t0 < 380.0 { self.an().busy = true; }
        let home = self.st.query.is_empty();
        if home {
            let y = self.lens_at();
            let lens = rect(ix, y, ir, y + 38.0 * s);
            if th.neon { self.p.neon(lens, 11.0 * s, 0.6); }
            self.p.fill(lens, 11.0 * s, acc);
        }
        (self.grp, self.grp_sel) = (NAV0, NAV0 + self.st.nav);
        for i in 0..PG_COUNT {
            let y = yy + i as f32 * 40.0 * s;
            let it = rect(ix, y, ir, y + 38.0 * s);
            let (cur, hh) = (home && i == self.st.nav, self.hit_r(NAV0 + i, it, it, 11.0 * s));
            if hh && !cur { self.p.fill(it, 11.0 * s, card2); }
            let fg = if cur { th.on_accent } else { th.text };
            let ib = if wide { rect(it.left + 12.0 * s, it.top, it.left + 29.0 * s, it.bottom) } else { it };
            self.p.feather(ICO[i as usize], ib, 17.0 * s, fg, if cur { 2.0 } else { 1.7 });
            if wide { self.p.text(page_name(i), rect(it.left + 41.0 * s, it.top, it.right - 6.0 * s, it.bottom), 13.5, fg, if cur { MEDIUM } else { NORMAL }, LEFT); }
        }
        self.grp = 0;
        if wide { // rodapé
            self.p.text(t("Tudo atualizado", "All up to date", "Todo actualizado"), rect(24.0 * s, h - 44.0 * s, ir - 36.0 * s, h - 28.0 * s), 12.0, th.text2, NORMAL, LEFT);
            self.p.text("by CrispyPixel", rect(24.0 * s, h - 28.0 * s, ir - 36.0 * s, h - 12.0 * s), 12.0, th.text2, NORMAL, LEFT);
        }
        if !narrow { // recolher ou abrir (na janela estreita o menu já fica recolhido)
            let bx = if wide { ir - 32.0 * s } else { nav_w / 2.0 - 16.0 * s };
            let cb = rect(bx, h - 44.0 * s, bx + 32.0 * s, h - 12.0 * s);
            let hh = self.hit_r(NAV_TOGGLE, cb, cb, 16.0 * s);
            if hh { self.p.fill(cb, 16.0 * s, card2); }
            self.spin(mini * 180.0, "M15 18l-6-6 6-6", cb, if hh { th.text } else { th.text2 });
        }
    }
    // ---------- barra do topo, fixa: voltar e avançar, "Estilo de uso", maximizar e fechar ----------
    fn top_bar(&mut self, cl: f32, w: f32, top_h: f32, zoomed: bool) {
        let (s, th) = (self.c.s, self.th);
        self.p.fill(rect(cl, top_h - s, w, top_h), 0.0, self.c.line);
        if !lite() {
            let lab = t("Estilo de uso", "Usage style", "Estilo de uso");
            let names = [t("Essencial", "Essential", "Esencial"), t("Designer", "Designer", "Diseñador"), t("Personalizado", "Custom", "Personalizado")];
            let (seg_w, left) = (self.seg_width(&names).1, cl + 92.0 * s);
            let (mut lw, room) = (self.p.measure(lab, 13.0, MEDIUM) + 14.0 * s, w - 96.0 * s - left);
            if lw + seg_w > room { lw = 0.0; } // sem espaço: fica só o seletor
            let right = left + (room + lw + seg_w) / 2.0;
            if lw > 0.0 { self.p.text(lab, rect(right - seg_w - lw, 0.0, right - seg_w, top_h), 13.0, th.text2, MEDIUM, LEFT); }
            self.segment(right, top_h / 2.0, &names, presets::current() as usize, PRESET0);
        }
        let max = if zoomed { "M8 8h12v12H8zM16 8V4H4v12h4" } else { "M5 5h14v14H5z" };
        for (id, x, d, on) in [(NAV_BACK, cl + 14.0 * s, "M15 18l-6-6 6-6", self.st.can_step(-1)), (NAV_FWD, cl + 50.0 * s, "M9 18l6-6-6-6", self.st.can_step(1)),
            (BTN_MAX, w - 84.0 * s, max, true), (BTN_CLOSE, w - 48.0 * s, "M18 6L6 18M6 6l12 12", true)] { // redondos de 32 px; desativado não responde
            let q = rect(x, 14.0 * s, x + 32.0 * s, 46.0 * s);
            let hh = on && self.hit_r(id, q, q, 16.0 * s);
            if hh { self.p.fill(q, 16.0 * s, self.c.card2); }
            self.p.feather(d, q, 16.0 * s, fade(if hh { th.text } else { th.text2 }, if on { 1.0 } else { 0.35 }), 1.7);
        }
    }

    // ---------- por cima da página ----------
    fn box_color(&self) -> u32 { if self.th.neon { 0x1C1D22 } else if self.c.claro { 0x1E2126 } else { 0x14161A } }
    /// Dica: do "i", do nome da página com o menu recolhido ou dos botões do topo.
    fn tip(&mut self, nav_mini: bool, zoomed: bool, w: f32) {
        let (hot, focus) = (self.st.hot, self.st.focus);
        let is_tip = |id: i32| (TIP0..=TIP_LAST).contains(&id);
        let mut id = if is_tip(hot) { hot } else if is_tip(focus) { focus } else { 0 };
        let lit = |e: i32| e == hot || (hot == 0 && e == focus);
        if id == 0 {
            for &(e, r) in self.st.hits.iter().filter(|e| lit(e.0)) {
                let text = match e {
                    NAV0..=NAV_LAST if nav_mini => page_name(e - NAV0),
                    NAV_BACK => t("Voltar", "Back", "Atrás"),
                    NAV_FWD => t("Avançar", "Forward", "Adelante"),
                    BTN_MAX if zoomed => t("Restaurar", "Restore", "Restaurar"),
                    BTN_MAX => t("Maximizar", "Maximize", "Maximizar"),
                    HK_REST0..=HK_REST_LAST => { id = e; break; } // texto posto pela linha
                    _ => continue,
                };
                (id, self.st.tip) = (e, Tip { text: text.into(), at: r, side: (NAV0..=NAV_LAST).contains(&e) });
                break;
            }
        }
        let k = self.an().get(0x50010, b2f(id != 0), 120.0, false, false);
        if k > 0.01 && !self.st.tip.text.is_empty() { self.p.tip_box(&self.st.tip.text, self.st.tip.at, self.st.tip.side, w, self.box_color(), k); }
    }
    /// Aviso "Salvo": sobe da base e some em ~2 s, em tempo de verdade.
    fn saved(&mut self, cl: f32, w: f32, h: f32) {
        let age = (now_ms() - self.st.saved_t) as f32;
        if !(0.0..1900.0).contains(&age) || self.st.saved.is_empty() { return; }
        let (s, rt) = (self.c.s, self.p.rt.clone());
        let up = if self.reduced() { 1.0 } else { 1.0 - (1.0 - (age / 300.0).min(1.0)).powi(3) };
        self.an().busy = true;
        let k = if age > 1700.0 { (1900.0 - age) / 200.0 } else { (age / 150.0).min(1.0) };
        let tw = self.p.measure(&self.st.saved, 13.0, MEDIUM) + 53.0 * s;
        let (cx, ty) = (cl + (w - cl) / 2.0, h - 58.0 * s + (1.0 - up) * 14.0 * s);
        let q = rect(cx - tw / 2.0, ty, cx + tw / 2.0, ty + 38.0 * s);
        layer(&rt, k.max(0.0));
        self.p.fill(q, 19.0 * s, rgb(self.box_color())); self.p.stroke(q, 19.0 * s, rgba(0xFFFFFF, 0.14), s);
        self.p.feather("M20 6L9 17l-5-5", rect(q.left + 11.0 * s, q.top, q.left + 27.0 * s, q.bottom), 16.0 * s, if self.th.dark { self.c.acc } else { rgb(0xFF6633) }, 2.4);
        self.p.text(&self.st.saved, rect(q.left + 35.0 * s, q.top, q.right - 10.0 * s, q.bottom), 13.0, rgb(0xFFFFFF), MEDIUM, LEFT);
        unsafe { rt.PopLayer(); }
    }
    /// "Desinstalar o Vizu?", "Redefinir ajustes?" ou os avisos do Claude Code: só os dois botões respondem.
    fn ask(&mut self, w: f32, h: f32) {
        let Some(ask) = self.st.ask.clone() else { return };
        let s = self.c.s;
        self.st.hits.clear(); self.st.focs.clear();
        self.p.fill(rect(0.0, 0.0, w, h), 0.0, rgba(0x050608, 0.6));
        let (soft, white) = (rgb(0xBCC2CC), rgb(0xFFFFFF));
        let claude = if let Ask::Claude(code) = &ask { // o arquivo, o trecho exato e como desfazer
            let file = crate::claude_ui::settings_path().map(|p| p.display().to_string()).unwrap_or_default();
            Some((tf!(("Este trecho entra em {}. O resto do arquivo não muda. Desligar aqui, redefinir os ajustes ou desinstalar o Vizu tira só ele.",
                "This goes into {}. The rest of the file stays the same. Turning this off, resetting settings or uninstalling Vizu removes only this.",
                "Este fragmento entra en {}. El resto del archivo no cambia. Desactivarlo aquí, restablecer los ajustes o desinstalar Vizu quita solo esto."), file), code))
        } else { None };
        let (title, yes_text, yes_id, mut dh) = match ask {
            Ask::Claude(_) => (t("Ligar os avisos do Claude Code?", "Turn on Claude Code alerts?", "¿Activar los avisos de Claude Code?"), t("Ligar", "Turn on", "Activar"), CLAUDE_YES, 0.0),
            Ask::Reset => (t("Redefinir ajustes?", "Reset settings?", "¿Restablecer ajustes?"), t("Redefinir", "Reset", "Restablecer"), RESET_YES, 226.0 * s),
            Ask::Uninstall => (t("Desinstalar o Vizu?", "Uninstall Vizu?", "¿Desinstalar Vizu?"), t("Desinstalar", "Uninstall", "Desinstalar"), UNINST_YES, 200.0 * s),
        };
        let dw = (if claude.is_some() { 640.0 } else { 420.0 } * s).min(w - 32.0 * s);
        let (mut intro_h, mut code_h) = (0.0, 0.0);
        if let Some((intro, code)) = &claude {
            intro_h = self.para(intro, 0.0, 0.0, dw - 64.0 * s, 14.0, soft, false, 1.45);
            code_h = self.para(code, 0.0, 0.0, dw - 92.0 * s, 12.0, soft, false, 1.45);
            dh = 194.0 * s + intro_h + code_h;
        }
        let d = rect((w - dw) / 2.0, (h - dh) / 2.0, (w + dw) / 2.0, (h + dh) / 2.0);
        self.p.fill(d, 20.0 * s, rgb(0x202329)); self.p.stroke(d, 20.0 * s, rgba(0xFFFFFF, 0.14), s);
        self.p.text(title, rect(d.left + 32.0 * s, d.top + 32.0 * s, d.right - 32.0 * s, d.top + 60.0 * s), 22.0, white, SEMI_BOLD, LEFT);
        if let Some((intro, code)) = &claude {
            self.para(intro, d.left + 32.0 * s, d.top + 70.0 * s, dw - 64.0 * s, 14.0, soft, true, 1.45);
            let y = d.top + 86.0 * s + intro_h;
            self.p.fill(rect(d.left + 32.0 * s, y, d.right - 32.0 * s, y + code_h + 24.0 * s), 12.0 * s, rgba(0, 0.32));
            self.para(code, d.left + 46.0 * s, y + 12.0 * s, dw - 92.0 * s, 12.0, rgb(0xE6E8EC), true, 1.45);
        } else {
            let text = if yes_id == RESET_YES { t("Tudo volta ao padrão e o Vizu reinicia. Sua agenda, os arquivos da ilha, o idioma e os programas do menu do Alt continuam.",
                "Everything returns to the defaults and Vizu restarts. Your agenda, island files, language and Alt menu programs stay.",
                "Todo vuelve al estándar y Vizu se reinicia. Tu agenda, los archivos de la isla, el idioma y los programas del menú de Alt se quedan.") }
                else { t("Seus ajustes e atalhos serão apagados. Isso não pode ser desfeito.", "Your settings and shortcuts will be erased. This can't be undone.", "Tus ajustes y atajos se borrarán. Esto no se puede deshacer.") };
            self.para(text, d.left + 32.0 * s, d.top + 70.0 * s, dw - 64.0 * s, 14.0, soft, true, 1.45);
        }
        let yes = rect(d.right - 156.0 * s, d.bottom - 64.0 * s, d.right - 32.0 * s, d.bottom - 24.0 * s);
        let no = rect(yes.left - 120.0 * s, yes.top, yes.left - 10.0 * s, yes.bottom);
        let (hn, hy) = (self.hit(UNINST_NO, no), self.hit(yes_id, yes));
        self.p.fill(no, 10.0 * s, rgba(0xFFFFFF, if hn { 0.18 } else { 0.12 }));
        self.p.text(t("Cancelar", "Cancel", "Cancelar"), no, 14.0, white, MEDIUM, CENTER);
        self.p.fill(yes, 10.0 * s, if claude.is_some() { rgba(0xFFFFFF, if hy { 1.0 } else { 0.9 }) } else { rgb(if hy { 0xFF8A80 } else { 0xFF6B5E }) });
        self.p.text(yes_text, yes, 14.0, rgb(0), SEMI_BOLD, CENTER);
        self.ring = None;
        for (id, f) in [(UNINST_NO, no), (yes_id, yes)] { if self.st.focus == id { self.p.stroke(rect(f.left - 4.0 * s, f.top - 4.0 * s, f.right + 4.0 * s, f.bottom + 4.0 * s), 14.0 * s, white, 2.0 * s); } }
    }

    // ---------- Sobre o programa, Agradecimentos e Termos: fora do corpo da página ----------
    fn extra_page(&mut self, page: i32) {
        let (s, th, x0, w) = (self.c.s, self.th, self.c.x0, self.c.col_w);
        let bt = t("‹  Voltar", "‹  Back", "‹  Volver");
        self.button(x0 + self.p.measure(bt, 13.0, MEDIUM) + 28.0 * s, self.y + 16.0 * s, BACK, bt, 0, 160.0 * s);
        self.y += 52.0 * s;
        let title = match page { 1 => t("Sobre o programa", "About", "Acerca del programa"), 3 => t("Termos de uso e privacidade", "Terms of use and privacy", "Términos de uso y privacidad"), _ => t("Agradecimentos", "Thanks", "Agradecimientos") };
        self.p.text(title, rect(x0, self.y, x0 + w, self.y + 30.0 * s), 24.0, th.text, SEMI_BOLD, LEFT);
        self.y += 46.0 * s;
        let y = self.y;
        if page != 2 {
            let about = if page == 3 { t(TERMS, TERMS_EN, TERMS_EN) } else { t(ABOUT, ABOUT_EN, ABOUT_ES) };
            let ph = self.para(about, 0.0, 0.0, w - 40.0 * s, 14.0, th.text2, false, 1.45);
            self.card(rect(x0, y, x0 + w, y + ph + 36.0 * s), 16.0 * s, 0x1000);
            self.para(about, x0 + 20.0 * s, y + 18.0 * s, w - 40.0 * s, 14.0, th.text2, true, 1.45);
            self.y = y + ph + 60.0 * s;
            return;
        }
        let (lh, fs) = (22.0 * s, 13.5);
        let ste = rect(x0, y, x0 + self.p.measure("Ste", fs, BOLD), y + lh);
        let hs = self.hit(STE, rect(ste.left - 4.0 * s, ste.top - 2.0 * s, ste.right + 4.0 * s, ste.bottom + 2.0 * s));
        self.p.text("Ste", ste, fs, rgba(if hs { 0xF0386B } else { 0xD0205F }, 0.9), BOLD, LEFT);
        if hs { self.p.fill(rect(ste.left, ste.bottom - 2.0 * s, ste.right, ste.bottom - 0.8 * s), 0.0, rgba(0xF0386B, 0.8)); }
        self.p.text(" por você ser o amor da minha vida!", rect(ste.right, y, x0 + w, y + lh), fs, th.text2, NORMAL, LEFT);
        self.p.text("Gustavo (Primão), Eliza e Thais", rect(x0, y + lh, x0 + w, y + 2.0 * lh), fs, th.text2, NORMAL, LEFT);
        // "Primão" abre o joguinho; nada indica isso (sem cor, sem sublinhado, sem cursor de mão)
        let px = x0 + self.p.measure("Gustavo (", fs, NORMAL);
        self.hit(PRIMAO, rect(px, y + lh, px + self.p.measure("Primão", fs, NORMAL), y + 2.0 * lh));
        let h3 = self.para("Obrigado por me incentivarem e a darem ideias para melhorar nosso dia-a-dia!", x0, y + 2.0 * lh + 6.0 * s, w, 12.0, fade(th.text2, 0.75), true, 1.45);
        self.y = y + 2.0 * lh + 32.0 * s + h3;
    }
    /// Busca: procura em todas as páginas.
    fn search_results(&mut self) {
        let q = lower(&self.st.query);
        let found: Vec<Entry> = search_index().into_iter().filter(|e| lower(&format!("{} {} {}", e.title, e.parent, page_name(e.page))).contains(&q)).take(64).collect();
        self.st.found = found.iter().map(|e| (e.page, e.widget)).collect();
        let count = if found.is_empty() { String::new() } else { tf!(("{} ajuste(s) encontrados", "{} setting(s) found", "{} ajuste(s) encontrados"), found.len()) };
        self.page_header(SEARCH_ICO, t("Resultados", "Results", "Resultados"), &count);
        if found.is_empty() { // ícone e frase no centro
            let (s, x0, x1, y) = (self.c.s, self.c.x0, self.c.x0 + self.c.col_w, self.y);
            let none = tf!(("Nenhum ajuste encontrado para “{}”", "No setting found for “{}”", "Ningún ajuste encontrado para “{}”"), self.st.query);
            self.p.feather(SEARCH_ICO, rect(x0, y + 24.0 * s, x1, y + 52.0 * s), 28.0 * s, self.th.text2, 1.4);
            self.p.text(&none, rect(x0, y + 64.0 * s, x1, y + 88.0 * s), 14.0, self.th.text2, NORMAL, CENTER);
            self.y += 120.0 * s;
            return;
        }
        let rows = found.iter().zip(SEARCH0..).map(|(e, id)| row(48.0 * self.c.s, move |v, r| {
            v.label(r, e.title, "");
            v.crumb(&if e.parent.is_empty() { page_name(e.page).into() } else { format!("{} › {}", page_name(e.page), e.parent) });
            v.pill(r, id, t("Abrir", "Open", "Abrir"), 0);
        })).collect();
        self.section("", rows, false);
    }
}

/// Um quadro. false: a animação de fechar terminou.
pub fn paint(h: HWND, st: &mut State, an: &mut Anim, surf: &mut Surface, th: &Theme) -> bool {
    let Some(rt) = surf.begin(h) else { return true };
    let s = crate::win::scale(h);
    let (w, hh) = unsafe { let z = rt.GetSize(); (z.width, z.height) };
    an.frame();
    let now = anim_ms();
    // abrir: fade + escala 0,98 -> 1 (~220 ms); fechar: o inverso, mais rápido (~150 ms)
    let open_k = an.get(OPEN_KEY, b2f(!st.closing), if st.closing { 150.0 } else { 220.0 }, st.closing, false);
    if st.closing && open_k <= 0.001 { let _ = surf.end(); return false; }
    let sc = if an.reduced { 1.0 } else { 0.98 + 0.02 * open_k };
    unsafe {
        rt.Clear(Some(&if th.glass { fade(th.tint, open_k) } else { th.tint }));
        rt.SetTransform(&Matrix3x2::scale_around(sc, sc, Vector2 { X: w / 2.0, Y: hh / 2.0 }));
    }
    let opening = open_k < 0.999;
    if opening { layer(&rt, open_k); }
    let narrow = is_narrow(w, s);
    let zoomed = unsafe { IsZoomed(h) }.as_bool();
    let nav_mini = st.nav_mini || (narrow && !st.searching && st.query.is_empty()); // janela estreita: só ícones; a busca abre o menu
    let nav_w = an.get(0x50000, if nav_mini { 64.0 } else { 232.0 }, 260.0, true, true) * s;
    let Ok(p) = Painter::new(&rt, th, s) else { let _ = surf.end(); return true };
    let mut p = p.with_anim(an).with_mouse(st.mouse.x as f32, st.mouse.y as f32, st.down);
    if th.neon && !th.glass { backdrop(&rt, th, w, hh); } // sem o vidro do DWM: #08080A com manchas desfocadas

    let c = {
        let claro = !th.dark && cfg().theme_mode == ThemeMode::Light as u32;
        let ink = |a| rgba(if th.dark { 0xFFFFFF } else { 0 }, a);
        let col_w = (700.0 * s).min(w - nav_w - 64.0 * s);
        Look {
            s, claro, narrow, col_w, x0: nav_w + (w - nav_w - col_w) / 2.0, acc: th.accent,
            line: if th.classic { rgba(0xFFFFFF, 0.10) } else if claro { rgb(0xDFE3E8) } else { th.stroke },
            card_bg: if claro { rgb(0xF5F6F8) } else if th.dark { rgba(0xFFFFFF, 0.055) } else { rgba(0xFFFFFF, 0.62) },
            card2: if claro { rgb(0xECEEF1) } else if th.dark { rgba(0xFFFFFF, 0.09) } else { rgba(0, 0.06) },
            field: if th.neon { rgb(0x141416) } else if th.dark { rgba(0, 0.18) } else { rgb(0xFFFFFF) },
            rail: if claro { rgb(0xC3C9D2) } else if th.neon { rgb(0x303036) } else if th.classic { rgb(0x5C6472) } else { ink(0.20) },
            rail_line: if claro { rgb(0x868E9A) } else if th.neon { rgb(0x54545C) } else if th.classic { rgba(0xFFFFFF, 0.0) } else { ink(if th.dark { 0.12 } else { 0.30 }) },
            danger: if th.dark { rgb(0xFF8A80) } else { rgb(0xB3261E) },
        }
    };
    if th.neon { // grade de 56 px que some a partir do topo
        let (g, end) = (56.0 * s, hh * 0.6);
        let mut x = 0.0;
        while x < w {
            let mut y = 0.0;
            while y < end {
                let k = rgba(0xFFFFFF, 0.04 * (1.0 - y / end));
                p.fill(rect(x, y, x + 1.0, y + g), 0.0, k); p.fill(rect(x, y, x + g, y + 1.0), 0.0, k);
                y += g;
            }
            x += g;
        }
    }
    p.tk = Tokens::of(th);
    st.hits.clear(); st.focs.clear(); st.tips = 0;
    let top_h = 60.0 * s;
    let scroll = st.scroll;
    let side_bg = if c.claro { rgb(0xF7F8F9) } else { rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.035) };
    let mut v = View { p, th, st, c, y: top_h + 28.0 * s - scroll, sec: 0, grp: 0, grp_sel: 0, ctl: 0.0, now, clip_top: 0.0, in_scroll: false, no_hit: false, ring: None, label: None };
    v.sidebar(nav_w, hh, side_bg);
    v.top_bar(nav_w, w, top_h, zoomed);
    v.draw_ring();

    // ---------- conteúdo rolável ----------
    unsafe { rt.PushAxisAlignedClip(&rect(nav_w, top_h, w, hh), D2D1_ANTIALIAS_MODE_ALIASED); }
    (v.clip_top, v.in_scroll) = (top_h, true);
    if v.st.page != 0 { v.extra_page(v.st.page); } else if !v.st.query.is_empty() { v.search_results(); } else {
        let (cf, k) = (cfg(), clock::opts());
        pages::draw(&mut v, &cf, &k);
    }
    v.draw_ring();
    let content_h = v.y + 22.0 * s + scroll;
    v.st.content_h = content_h;
    unsafe { rt.PopAxisAlignedClip(); }
    (v.clip_top, v.in_scroll) = (0.0, false);
    let max_scroll = (content_h - hh).max(0.0);
    if v.st.scroll > max_scroll + 0.5 { v.st.scroll = max_scroll; v.an().busy = true; } // janela cresceu ou grupo recolheu
    if max_scroll > 1.0 { v.p.scroll_bar(rect(w - 10.0 * s, top_h + 8.0 * s, w - 6.0 * s, hh - 24.0 * s), (v.st.scroll / max_scroll).min(1.0), (hh - top_h) / (content_h - top_h)); }
    if !zoomed { for d in ["M23 6L6 23", "M23 14L14 23"] { v.p.feather(d, rect(w - 16.0 * s, hh - 16.0 * s, w - 4.0 * s, hh - 4.0 * s), 12.0 * s, th.text2, 2.6); } } // canto de redimensionar
    v.tip(nav_mini, zoomed, w);
    v.saved(nav_w, w, hh);
    v.ask(w, hh);
    v.p.window_frame(rect(0.0, 0.0, w, hh), if zoomed { 0.0 } else if th.neon && !th.glass { 20.0 * s } else { 8.0 * s });
    unsafe { if opening { rt.PopLayer(); } rt.SetTransform(&Matrix3x2::identity()); }
    drop(v);
    if !surf.end() { an.busy = true; }
    an.pump(h);
    true
}

/// Índice em KEYS do atalho com este número.
pub fn key_index(id: i32) -> Option<usize> { [HK_CLEAN, HK_OCR, HK_REC, HK_AGENDA, HK_FOCUS, HK_PLAY, HK_CLIP, HK_SETTINGS].iter().position(|x| *x == id).filter(|i| *i < KEYS.len()) }
