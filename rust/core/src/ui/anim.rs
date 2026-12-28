// anim.rs - movimento: curvas, relógio com velocidade ajustável, molas e valores que deslizam até o alvo.
use crate::win::now_ms;
use std::{collections::HashMap, sync::Mutex};
use windows::{core::BOOL, Win32::{Foundation::HWND, UI::WindowsAndMessaging::*}};

/// "Mostrar animações no Windows" desligado = reduzir movimento.
pub fn reduced_motion() -> bool {
    let mut on = BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    !on.as_bool()
}

/// cubic-bezier(x1, y1, x2, y2) como no CSS.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 { return 0.0; }
    if x >= 1.0 { return 1.0; }
    let b = |t: f32, a: f32, c: f32| { let u = 1.0 - t; 3.0 * u * u * t * a + 3.0 * u * t * t * c + t * t * t };
    let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
    for _ in 0..24 {
        let v = b(t, x1, x2);
        if (v - x).abs() < 1e-4 { break; }
        if v < x { lo = t } else { hi = t }
        t = (lo + hi) / 2.0;
    }
    b(t, y1, y2)
}
/// Entradas.
pub fn ease_out(t: f32) -> f32 { cubic_bezier(0.23, 1.0, 0.32, 1.0, t) }
/// O que já está na tela.
pub fn ease_in_out(t: f32) -> f32 { cubic_bezier(0.77, 0.0, 0.175, 1.0, t) }

// Relógio das animações: mais devagar ou mais depressa conforme "Velocidade da animação" (Geral > Aparência).
// Todo começo e toda conta de animação usam anim_ms(); tempo de verdade (avisos, esperas) usa now_ms().
struct Clock { speed: f32, base: f64, real: f64 }
static CLOCK: Mutex<Clock> = Mutex::new(Clock { speed: 1.0, base: 0.0, real: 0.0 });
impl Clock { fn at(&self, now: f64) -> f64 { self.base + (now - self.real) * self.speed as f64 } }
fn clock() -> std::sync::MutexGuard<'static, Clock> { CLOCK.lock().unwrap_or_else(|p| p.into_inner()) }
pub fn anim_speed() -> f32 { clock().speed }
pub fn anim_ms() -> f64 { clock().at(now_ms()) }
/// Muda por config::update. Sem salto no que está em movimento.
pub fn set_anim_speed(v: f32) { let mut c = clock(); let now = now_ms(); *c = Clock { speed: v, base: c.at(now), real: now }; }

/// Mola interrompível. response: tempo da resposta em segundos; damping: 1 = sem oscilar, menos = com balanço.
/// Uso (GUIA-DESIGN): toque/interruptor 0,25/1; abrir Giro e Espiar 0,35/0,85; aviso 0,40/0,80.
#[derive(Clone, Copy, Debug)]
pub struct Spring { pub x: f32, pub v: f32, pub target: f32, pub response: f32, pub damping: f32, reduced: bool }
impl Default for Spring { fn default() -> Self { Self { x: 0.0, v: 0.0, target: 0.0, response: 0.35, damping: 0.85, reduced: false } } }
impl Spring {
    pub fn new(response: f32, damping: f32) -> Self { Self { response, damping, ..Default::default() } }
    /// Um passo da física, em ms.
    pub fn step(&mut self, dt: f32) {
        if self.reduced { self.x = self.target; self.v = 0.0; return; }
        if self.done() { return; }
        let dt = dt / 1000.0;
        let k = (std::f32::consts::TAU / self.response).powi(2);
        let c = 2.0 * self.damping * k.sqrt();
        self.v += (-k * (self.x - self.target) - c * self.v) * dt;
        self.x += self.v * dt;
        if (self.x - self.target).abs() < 0.001 && self.v.abs() < 0.001 { self.x = self.target; self.v = 0.0; }
    }
    pub fn done(&self) -> bool { self.x == self.target && self.v == 0.0 }
    pub fn set_reduced(&mut self, r: bool) { self.reduced = r; if r { self.x = self.target; self.v = 0.0; } }
}

#[derive(Clone, Copy, Debug, Default)]
struct Val { from: f32, to: f32, cur: f32, start: f64, dur: f32, inout: bool, pos: Spring, col: Spring }

/// Id de timer reservado para Anim::pump em todas as janelas.
pub const ANIM_TICK: usize = 0x7A11;

/// Valores que deslizam até o alvo. Cada janela tem um; frame() no começo do desenho, pump() no fim.
/// Nada anima sozinho: um valor só se move quando o alvo muda (ação ou mouse).
#[derive(Default)]
pub struct Anim { m: HashMap<i32, Val>, now: f64, pub busy: bool, pub reduced: bool }
impl Anim {
    pub fn new() -> Self { Self::default() }
    pub fn frame(&mut self) { self.now = anim_ms(); self.busy = false; self.reduced = reduced_motion(); }
    // Movimento some no "reduzir movimento"; opacidade e cor ficam, com no máximo 150 ms.
    fn dur(reduced: bool, dur: f32, motion: bool) -> f32 { if !reduced { dur } else if motion { 0.0 } else { dur.min(150.0) } }
    /// `motion`: posição ou escala; senão opacidade/cor. Primeira vez: já nasce no alvo.
    pub fn get(&mut self, key: i32, target: f32, dur: f32, inout: bool, motion: bool) -> f32 {
        let (now, reduced) = (self.now, self.reduced);
        let Some(v) = self.m.get_mut(&key) else {
            self.m.insert(key, Val { from: target, to: target, cur: target, start: now, inout, ..Default::default() });
            return target;
        };
        if v.to != target {
            (v.from, v.to, v.start, v.inout, v.dur) = (v.cur, target, now, inout, Self::dur(reduced, dur, motion));
            for s in [&mut v.pos, &mut v.col] { (s.target, s.response, s.damping) = (target, 0.25, 1.0); s.set_reduced(reduced); }
        }
        let k = if v.dur <= 0.0 { 1.0 } else { ((now - v.start) / v.dur as f64) as f32 };
        if k >= 1.0 { v.cur = v.to; return v.cur; }
        self.busy = true;
        let k = k.max(0.0);
        v.cur = v.from + (v.to - v.from) * if v.inout { ease_in_out(k) } else { ease_out(k) };
        v.cur
    }
    /// Alvo atual de um valor (None: nunca usado).
    pub fn target(&self, key: i32) -> Option<f32> { self.m.get(&key).map(|v| v.to) }
    /// Começa de `from` (entrada de janela ou aviso).
    pub fn start(&mut self, key: i32, from: f32, to: f32, dur: f32, motion: bool) {
        let mut sp = Spring::new(0.25, 1.0);
        sp.set_reduced(self.reduced);
        self.m.insert(key, Val { from, to, cur: from, start: anim_ms(), dur: Self::dur(self.reduced || reduced_motion(), dur, motion), inout: false, pos: sp, col: sp });
    }
    /// Ainda animando: pede outro quadro em ~16 ms (WM_TIMER com ANIM_TICK). Janela oculta ou minimizada não gasta nada.
    pub fn pump(&self, h: HWND) {
        unsafe {
            if self.busy && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() { SetTimer(Some(h), ANIM_TICK, 16, None); } else { let _ = KillTimer(Some(h), ANIM_TICK); }
        }
    }

    // Controles com mola (interruptor, segmentado, pílula): mesma sequência do C++, em que cada controle desenhado dá um
    // passo de 16 ms em TODAS as molas da janela, e o valor sai da curva comum enquanto a mola ainda está em zero.
    fn step_springs(&mut self) { let dt = 16.0 * anim_speed(); for v in self.m.values_mut() { v.pos.step(dt); v.col.step(dt); } }
    pub(super) fn spring(&mut self, key: i32, target: f32, dur: f32, inout: bool, motion: bool) -> f32 {
        self.step_springs();
        self.spring_read(key, target, dur, inout, motion, |v| &mut v.pos)
    }
    /// Posição e cor do interruptor: um passo só para as duas.
    pub(super) fn spring_toggle(&mut self, key: i32, on: f32) -> (f32, f32) {
        self.step_springs();
        (self.spring_read(key + 1, on, 220.0, true, true, |v| &mut v.pos), self.spring_read(key + 2, on, 220.0, true, false, |v| &mut v.col))
    }
    fn spring_read(&mut self, key: i32, target: f32, dur: f32, inout: bool, motion: bool, which: fn(&mut Val) -> &mut Spring) -> f32 {
        let s = which(self.m.entry(key).or_default());
        let x = s.x;
        s.target = target;
        if x == 0.0 { self.get(key, target, dur, inout, motion) } else { x }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curvas() {
        assert_eq!((ease_out(0.0), ease_out(1.0), ease_in_out(-1.0)), (0.0, 1.0, 0.0));
        assert!(ease_out(0.3) > 0.7 && (ease_in_out(0.5) - 0.5).abs() < 0.35);
        let mut last = 0.0;
        for i in 1..=100 { let v = ease_in_out(i as f32 / 100.0); assert!(v >= last - 1e-3); last = v; }
    }
    #[test]
    fn mola_chega_e_para() {
        for (r, d) in [(0.25, 1.0), (0.35, 0.85), (0.40, 0.80)] {
            let mut s = Spring::new(r, d);
            s.target = 1.0;
            let mut n = 0;
            while !s.done() && n < 1000 { s.step(16.0); n += 1; }
            assert!(s.x == 1.0 && n < 200, "{r}/{d}: {n} passos");
        }
        let mut s = Spring::default();
        s.target = 5.0;
        s.set_reduced(true);
        assert!(s.done() && s.x == 5.0);
    }
    #[test]
    fn valores() {
        let mut a = Anim { now: 1000.0, ..Default::default() };
        assert_eq!(a.get(1, 3.0, 200.0, false, false), 3.0); // nasce no alvo
        assert_eq!((a.get(1, 7.0, 200.0, false, false), a.busy), (3.0, true));
        a.now = 1100.0;
        let mid = a.get(1, 7.0, 200.0, false, false);
        assert!(mid > 3.0 && mid < 7.0);
        a.now = 1300.0; a.busy = false;
        assert_eq!((a.get(1, 7.0, 200.0, false, false), a.busy, a.target(1), a.target(9)), (7.0, false, Some(7.0), None));
        // reduzir movimento: posição pula, cor leva no máximo 150 ms
        a.reduced = true;
        assert_eq!(a.get(1, 0.0, 200.0, false, true), 0.0);
        a.get(1, 1.0, 400.0, false, false);
        a.now = 1451.0;
        assert_eq!(a.get(1, 1.0, 400.0, false, false), 1.0);
    }
    #[test]
    fn interruptor_vai_ate_o_fim() {
        let mut a = Anim { now: 0.0, ..Default::default() };
        let mut last = (0.0, 0.0);
        for i in 0..200 { a.now = i as f64 * 16.0; last = a.spring_toggle(40, 1.0); }
        assert_eq!(last, (1.0, 1.0));
        for i in 200..400 { a.now = i as f64 * 16.0; last = a.spring_toggle(40, 0.0); }
        assert_eq!(last, (0.0, 0.0));
    }
}
