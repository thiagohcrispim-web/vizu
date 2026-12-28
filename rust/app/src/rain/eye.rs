//! The_Eye: campo procedural (núcleo oval, fenda vertical, coroa de chamas com ruído subindo) amostrado numa grade e desenhado em
//! pontos com dithering ordenado (Bayer 4x4) em tons de fogo. A íris e a fenda seguem o cursor.
use super::{Config, Layer, Rand};
use crate::win;
use vizu_core::ui::{rect, rgb};
use windows::{core::Result, Win32::{Foundation::RECT, Graphics::{Direct2D::{Common::*, *}, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM}}};

const BACK: u32 = 0x0A0505;
/// De vez em quando ele fica bravo (treme); raramente dá um susto (cresce, treme, olha os cantos, encara o meio e volta).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood { Calm, Angry, Scare }
pub struct Eye { pix: Vec<u32>, size: (u32, u32), look: (f32, f32), last: f32, mood: Mood, since: f32, next: Option<f32>, /** Tempo do fogo. */ fire: f32, rand: Rand }

/// O que muda de um quadro para o outro. Tempos em segundos desde que a camada ligou.
#[derive(Debug, Default, PartialEq, Clone, Copy)]
struct Pose { anger: f32, scale: f32, shake: f32, look_speed: f32, /** Olhar forçado, em vez do cursor. */ look: Option<(f32, f32)> }

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393).wrapping_add((y as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ h >> 16) & 0xFFFF) as f32 / 65535.0
}
fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (fx, fy, ix, iy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy), ix as i32, iy as i32);
    let (a, b, c, d) = (hash(ix, iy), hash(ix + 1, iy), hash(ix, iy + 1), hash(ix + 1, iy + 1));
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}
fn fbm(x: f32, y: f32) -> f32 { noise(x, y) * 0.55 + noise(x * 2.1, y * 2.1) * 0.3 + noise(x * 4.3, y * 4.3) * 0.15 }
/// Brilho (0 a 1) no ponto (x, y), em unidades do raio do núcleo; (lx, ly) = olhar (-1 a 1).
fn field(x: f32, y: f32, t: f32, (lx, ly): (f32, f32), ang: f32, ft: f32) -> f32 {
    let r = x.hypot(y);
    let (cs, sn) = if r > 0.0 { (x / r, y / r) } else { (1.0, 0.0) }; // ângulo sem emenda
    let mut v = 0.0f32;
    if r < 1.0 {
        // íris: veios escuros girando devagar, deslocados na direção do olhar
        let (ix, iy) = (x - lx * 0.18, y - ly * 0.14);
        let ir = ix.hypot(iy) + 1e-4;
        let streak = fbm(ix / ir * 3.0 + ir * 1.5 + t * 0.15, iy / ir * 3.0 - ir * 2.5 + 7.0);
        v = 0.22 + 0.15 * ang + 0.5 * streak + 0.45 * r.powi(4); // centro vermelho, borda amarela; bravo = mais quente
        // fenda: a largura afina até a ponta e acompanha o olhar
        let (sx, sy) = (((x - lx * 0.32) / (0.085 * (1.0 - 0.5 * ang))).abs(), (y - ly * 0.22) / 0.8);
        let w = 1.0 - sy * sy;
        if w > 0.0 && sx < w { v = 0.0; } else if w > -0.1 && sx < w + 1.4 { v = v.max(0.97 - (sx - w) * 0.35); } // brilho na beira
    }
    if r > 0.85 { // chamas: línguas pontudas, comprimento por ângulo, ruído subindo para fora
        let long = fbm(cs * 2.2 + 5.0 + ft * 0.35, sn * 2.2 + 5.0);
        let spike = fbm(cs * 7.0 + 11.0, sn * 7.0 - ft * 0.9);
        let len = (0.18 + 0.75 * long * long + 0.35 * spike * spike) * (1.0 + 0.7 * ang);
        let n = fbm(cs * 5.0 + r * 3.0 - ft * 1.6, sn * 5.0 + r * 3.0 - ft * 1.6 + 31.0);
        let f = ((1.0 - (r - 0.92) / len) * (0.45 + 0.85 * n)).max(0.0).powf(0.8);
        v = if r < 1.0 { v.max(f) } else { f };
    }
    v.clamp(0.0, 1.0)
}
/// Vermelho escuro -> laranja -> amarelo -> quase branco.
fn color(v: f32) -> u32 {
    const K: [(f32, [f32; 3]); 5] = [(0.0, [0.45, 0.03, 0.0]), (0.35, [0.85, 0.18, 0.02]), (0.65, [1.0, 0.55, 0.05]), (0.88, [1.0, 0.85, 0.3]), (1.0, [1.0, 0.97, 0.8])];
    let i = (0..3).find(|&i| v <= K[i + 1].0).unwrap_or(3);
    let u = ((v - K[i].0) / (K[i + 1].0 - K[i].0)).clamp(0.0, 1.0);
    (0..3).fold(0xFF, |c, j| c << 8 | ((K[i].1[j] + (K[i + 1].1[j] - K[i].1[j]) * u) * 255.0) as u32)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 { let x = ((x - a) / (b - a)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }

/// `u`: segundos desde que o humor começou.
fn pose(mood: Mood, u: f32) -> Pose {
    let p = Pose { scale: 1.0, look_speed: 4.0, ..Default::default() };
    match mood {
        Mood::Calm => p,
        Mood::Angry => { let anger = smooth(0.0, 0.3, u) * (1.0 - smooth(2.0, 2.6, u)); Pose { anger, shake: anger * 0.012, ..p } }
        Mood::Scare => {
            let grow = smooth(0.0, 0.35, u) * (1.0 - smooth(4.6, 5.6, u));
            let (look, look_speed) = if u > 0.5 && u < 3.0 { (Some([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][((u - 0.5) / 0.62) as usize & 3]), 14.0) } // olha os quatro cantos, rápido
                else if (3.0..4.8).contains(&u) { (Some((0.0, 0.0)), 8.0) } else { (None, 4.0) }; // encara o meio
            Pose { anger: (smooth(0.0, 0.2, u) * (1.0 - smooth(1.2, 3.0, u))).max(0.4 * grow), scale: 1.0 + 1.2 * grow, shake: smooth(0.0, 0.2, u) * (1.0 - smooth(0.9, 1.6, u)) * 0.03, look_speed, look }
        }
    }
}
impl Eye {
    pub(super) fn new(rand: Rand) -> Self { Self { pix: vec![], size: (0, 0), look: (0.0, 0.0), last: 0.0, mood: Mood::Calm, since: 0.0, next: None, fire: 0.0, rand } }
    fn step(&mut self, t: f32) -> Pose {
        let next = match self.next { Some(n) => n, None => t + 20.0 + self.rand.unit() * 40.0 };
        self.next = Some(next);
        if self.mood == Mood::Calm && t >= next { self.mood = if self.rand.unit() < 0.15 { Mood::Scare } else { Mood::Angry }; self.since = t; }
        let u = t - self.since;
        let p = pose(self.mood, u);
        if u > match self.mood { Mood::Calm => f32::MAX, Mood::Angry => 2.6, Mood::Scare => 5.6 } {
            self.mood = Mood::Calm;
            self.next = Some(t + 45.0 + self.rand.unit() * 105.0); // próximo evento: 45 s a 2,5 min
        }
        p
    }
    /// Pinta o quadro do monitor inteiro: no susto o olho cresce sem cortar as chamas. `radius`: do núcleo.
    fn paint(&mut self, w: u32, h: u32, radius: f32, t: f32, anger: f32, coarse: bool) {
        const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
        self.pix.clear();
        self.pix.resize(w as usize * h as usize, 0xFF000000 | BACK);
        let (cell, reach) = (if coarse { 12usize } else { 5 }, radius * 1.95); // além disso não há chama
        let half = cell as f32 / 2.0;
        for gy in 0..h as usize / cell {
            let py = (gy * cell) as f32 + half - h as f32 / 2.0;
            if py.abs() > reach { continue; }
            for gx in 0..w as usize / cell {
                let px = (gx * cell) as f32 + half - w as f32 / 2.0;
                if px * px + py * py > reach * reach { continue; }
                let v = field(px / radius, py / radius, t, self.look, anger, self.fire);
                if v < 0.03 { continue; }
                let dot = if coarse { cell as f32 * 0.5 * v.sqrt() } // meio-tom: o tamanho do ponto acompanha o brilho
                    else if v * 1.15 <= (BAYER[(gy & 3) * 4 + (gx & 3)] + 0.5) / 16.0 { continue } else { cell as f32 * 0.38 }; // dithering: ponto aceso ou apagado
                if coarse && dot < 1.0 { continue; }
                let c = color(v);
                for y in 0..cell {
                    let line = &mut self.pix[(gy * cell + y) * w as usize + gx * cell..][..cell];
                    let dy = y as f32 + 0.5 - half;
                    for (x, p) in line.iter_mut().enumerate() { let dx = x as f32 + 0.5 - half; if dx * dx + dy * dy <= dot * dot { *p = c; } }
                }
            }
        }
    }
}

impl Layer {
    pub(super) unsafe fn draw_eye(&mut self, rt: &ID2D1RenderTarget, c: &Config, t: f32) -> Result<()> {
        let m: RECT = win::monitor_info(win::primary_monitor()).rcMonitor;
        let (w, h) = ((m.right - m.left) as u32 & !1, (m.bottom - m.top) as u32 & !1);
        if w < 64 || h < 64 { return Ok(()); }
        let (mw, mh, screen) = (w as f32, h as f32, self.local(&m));
        rt.FillRectangle(&screen, &rt.CreateSolidColorBrush(&rgb(BACK), None)?); // fundo preto no monitor principal (os outros mantêm o papel de parede)
        let e = &mut self.eye;
        let dt = (t - std::mem::replace(&mut e.last, t)).clamp(0.0, 0.2);
        let p = e.step(t);
        e.fire += dt * (1.0 + 1.8 * p.anger); // o fogo acelera quando está bravo
        let (sx, sy) = (p.shake * mw * (e.rand.unit() * 2.0 - 1.0), p.shake * mh * (e.rand.unit() * 2.0 - 1.0));
        let (cx, cy) = (m.left as f32 + mw / 2.0 + (t * 0.37).sin() * mw * 0.006 + sx, m.top as f32 + mh / 2.0 + (t * 0.29 + 1.0).sin() * mh * 0.008 + sy); // oscila sem sair do centro
        // olhar: segue o cursor com suavização; o mouse longe satura em 1
        let at = win::cursor();
        let (tx, ty) = ((at.x as f32 - cx) / (mw * 0.45), (at.y as f32 - cy) / (mh * 0.45));
        let far = tx.hypot(ty).max(1.0);
        let (tx, ty) = p.look.unwrap_or((tx / far, ty / far));
        let k = 1.0 - (-dt * p.look_speed).exp();
        e.look = (e.look.0 + (tx - e.look.0) * k, e.look.1 + (ty - e.look.1) * k);
        let radius = mw.min(mh) * 0.92 * 0.27 * (c.eye_size as f32 / 100.0) * p.scale * (1.0 + 0.015 * (t * 1.3).sin());
        e.paint(w, h, radius, t, p.anger, c.eye_coarse);
        if e.size != (w, h) || self.wall.eye.is_none() {
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
            self.wall.eye = Some(rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &bp)?);
            e.size = (w, h);
        }
        let Some(b) = &self.wall.eye else { return Ok(()) };
        b.CopyFromMemory(None, e.pix.as_ptr() as _, w * 4)?;
        let (x, y) = (cx - mw / 2.0 - self.origin.x as f32, cy - mh / 2.0 - self.origin.y as f32);
        rt.PushAxisAlignedClip(&screen, D2D1_ANTIALIAS_MODE_ALIASED);
        rt.DrawBitmap(b, Some(&rect(x, y, x + mw, y + mh)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        rt.PopAxisAlignedClip();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn campo_e_cores() {
        assert_eq!(field(0.0, 0.0, 0.0, (0.0, 0.0), 0.0, 0.0), 0.0); // a fenda é escura
        assert!(field(0.6, 0.0, 0.0, (0.0, 0.0), 0.0, 0.0) > 0.2 && field(1.95, 0.0, 3.0, (0.0, 0.0), 0.0, 3.0) < 0.05);
        assert!(field(0.3, 0.0, 0.0, (1.0, 0.0), 0.0, 0.0) == 0.0); // segue o olhar
        assert_eq!((color(0.0), color(1.0)), (0xFF720700, 0xFFFFF7CC));
    }
    #[test]
    fn humor() {
        let mut e = Eye::new(Rand(0xC0FFEE));
        e.step(0.0);
        let first = e.next.unwrap();
        assert!((20.0..60.0).contains(&first) && e.mood == Mood::Calm);
        e.step(first);
        assert_ne!(e.mood, Mood::Calm);
        e.step(first + 6.0);
        assert!(e.mood == Mood::Calm && (45.0..150.1).contains(&(e.next.unwrap() - first - 6.0)));
        assert_eq!(pose(Mood::Scare, 0.6).look, Some((-1.0, -1.0)));
        assert_eq!((pose(Mood::Scare, 3.5).look, pose(Mood::Scare, 5.0).look, pose(Mood::Scare, 5.6).scale), (Some((0.0, 0.0)), None, 1.0));
    }
    #[test]
    fn quadro() {
        for coarse in [false, true] {
            let mut e = Eye::new(Rand(1));
            e.paint(202, 154, 40.0, 1.0, 0.0, coarse);
            let lit = e.pix.iter().filter(|&&p| p != 0xFF0A0505).count();
            assert!(e.pix.len() == 202 * 154 && lit > 1000 && e.pix[0] == 0xFF0A0505, "{lit}");
        }
    }
}
