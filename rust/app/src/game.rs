//! Fonte: Game.inc.h (recursos 310 a 313). Dono: D.
//! Segredo: o rolê do Tobias e do Joaquim (clique em "Primão" no Agradecimento especial). Dois cachorrinhos pegam um carro emprestado;
//! pule lombadas, fuja das poças (o carro desliza) e dos buracos que os meteoros abrem no asfalto. Ossos devolvem uma vida.
//! Só existe enquanto está aberto: 360 x 120 pontos, um retângulo por ponto, ampliados por um fator inteiro.
use crate::win::{self, Place, Window};
use std::cell::RefCell;
use vizu_core::{canvas, error::Res, i18n::t, reg, ui::{rect, rgb, rgba, Surface}, win::{now_ms, resource}};
use windows::{core::{w, Result, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Gdi::*, Imaging::*}, UI::{Input::KeyboardAndMouse::*, Shell::SHCreateMemStream, WindowsAndMessaging::*}}};

const W: f32 = 360.0;
const H: f32 = 120.0;
const GROUND: f32 = 100.0;
const CAR_X: f32 = 44.0;
const CAR_W: f32 = 48.0;
const CAR_H: f32 = 16.0;
/// Faixa dos prédios: de GROUND - 64 até GROUND, e se repete a cada 480.
const SKY_W: f32 = 480.0;
const SKY_H: f32 = 64.0;

/// Esportivo vermelho conversível, de perfil, com um raio amarelo (1 caractere = 1 ponto).
const CAR: [&[u8; 48]; 16] = [
    b"...................................WW...........",
    b"..................................WWk...........",
    b"rr...............................WWk............",
    b"RRr.............................WWk.............",
    b"RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRr......",
    b"rRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRr...",
    b"rRRRRRRRRRRRRRRRRRRRRRRYYYRRRRRRRRRRRRRRRRRRRRRr",
    b"TRRRRRRRRRRRRRRRRRRRRRYYYRRRRRRRRRRRRRRRRRRRRRRL",
    b"TRRRRRRRRRRRRRRRYYYYYYYYYRRRRRRRRRRRRRRRRRRRRRRL",
    b"rRRRRRRRRRRRRRRRRRRRYYYRRRRRRRRRRRRRRRRRRRRRRRRr",
    b"rRRRRRRkkkkkkRRRRRRYYYRRRRRRRRRRRRRRRkkkkkkRRRRr",
    b".rrrrrkkkkkkkkrrrrYrrrrrrrrrrrrrrrrkkkkkkkkrrrr.",
    b"......kkGGGGkk.....................kkGGGGkk.....",
    b"......kkGkkGkk.....................kkGkkGkk.....",
    b"......kkGGGGkk.....................kkGGGGkk.....",
    b".......kkkkkk.......................kkkkkk......",
];
fn car_color(c: u8) -> Option<u32> {
    Some(match c { b'R' => 0xE3262E, b'r' => 0x9E1A20, b'Y' => 0xFFD21F, b'k' => 0x141414, b'G' => 0x7A7A7A, b'W' => 0x4A6E8C, b'T' => 0xFF5A3C, b'L' => 0xFFF2B0, _ => return None })
}
/// Fonte 3x5 (bits da esquerda para a direita, linha a linha). 0: sem desenho.
fn letter(c: char) -> u16 {
    const AZ: [u16; 26] = [0x2BED, 0x6BAE, 0x3923, 0x6B6E, 0x79A7, 0x79A4, 0x396B, 0x5BED, 0x7497, 0x126A, 0x5BAD, 0x4927, 0x5FED, 0x6B6D, 0x2B6A, 0x6BA4, 0x2B73, 0x6BAD, 0x388E, 0x7492, 0x5B6F, 0x5B6A, 0x5BFD, 0x5AAD, 0x5A92, 0x72A7];
    const DIGITS: [u16; 10] = [0x7B6F, 0x2C97, 0x62A7, 0x628E, 0x5BC9, 0x798E, 0x39EF, 0x7292, 0x7BEF, 0x7BCE];
    match c { 'A'..='Z' => AZ[c as usize - 'A' as usize], '0'..='9' => DIGITS[c as usize - '0' as usize], '!' => 0x2482, ':' => 0x0410, '.' => 0x0002, '-' => 0x01C0, _ => 0 }
}

/// Retângulo em pontos: x, y, largura, altura e cor.
type Px = (f32, f32, f32, f32, u32);
/// `spin`: a outra posição das rodas.
fn car_pixels(spin: bool) -> Vec<Px> {
    let mut v = vec![];
    for (r, line) in CAR.iter().enumerate() {
        for (c, &ch) in line.iter().enumerate() {
            let ch = if r == 13 && spin && [9, 10, 37, 38].contains(&c) { if ch == b'k' { b'G' } else { b'k' } } else { ch };
            if let Some(color) = car_color(ch) { v.push((c as f32, r as f32, 1.0, 1.0, color)); }
        }
    }
    v
}
/// Prédios: só o contorno, em cinza de pouco contraste. A faixa fecha certinho e se repete sem emenda.
fn sky_pixels(near: bool) -> Vec<Px> {
    let (c, base, mut r) = if near { (0x34343A, SKY_H - 4.0, 77u32) } else { (0x232327, SKY_H - 10.0, 31) };
    let (mut v, mut x, mut prev, mut first) = (vec![], 0.0f32, 0.0f32, None);
    while x < SKY_W {
        r = r.wrapping_mul(1103515245).wrapping_add(12345);
        let (mut w, h) = (14.0 + ((r >> 16) % 22) as f32, 8.0 + ((r >> 8) % if near { 18 } else { 30 }) as f32);
        if x + w > SKY_W - 10.0 { w = SKY_W - x; }
        first.get_or_insert(h);
        v.push((x, base - h, w, 1.0, c));
        if x > 0.0 { v.push((x, base - h.max(prev), 1.0, (h - prev).abs() + 1.0, c)); }
        if h > 14.0 { // janelas
            let mut wy = base - h + 4.0;
            while wy < base - 3.0 { let mut wx = x + 3.0; while wx < x + w - 2.0 { v.push((wx, wy, 1.0, 1.0, c)); wx += 5.0; } wy += 5.0; }
        }
        if !near && (r >> 4) % 9 == 0 && w > 12.0 { // caixa d'água
            let (m, top) = (x + w / 2.0, base - h);
            v.extend([(m - 3.0, top - 9.0, 6.0, 4.0, c), (m - 2.0, top - 5.0, 1.0, 5.0, c), (m + 1.0, top - 5.0, 1.0, 5.0, c)]);
        }
        prev = h;
        x += w;
    }
    let first = first.unwrap_or(0.0);
    v.push((SKY_W - 1.0, base - prev.max(first), 1.0, (prev - first).abs() + 1.0, c)); // parede da emenda
    v
}

// ---------- regras ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind { Bump, Puddle, Hole, Bone }
#[derive(Debug, Clone, Copy)]
struct Ob { kind: Kind, x: f32, w: f32, hit: bool }
/// `tx`: ponto do asfalto onde cai; `k`: 0 a 1 da queda.
#[derive(Debug, Clone, Copy)]
struct Meteor { tx: f32, k: f32 }
#[derive(Debug, Clone, Copy)]
struct Part { x: f32, y: f32, vx: f32, vy: f32, life: f32, c: u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase { #[default] Ready, Playing, Paused, Over }

#[derive(Debug, Default)]
struct Ride {
    phase: Phase, car_y: f32, vy: f32, speed: f32, dist: f32, t: f32, gap: f32, meteor_in: f32, bone_in: f32,
    slide: f32, invuln: f32, hurt: f32, shake: f32, look_in: f32, look_left: f32, look_who: usize, dust_in: f32, dim: f32, countdown: f32,
    lives: usize, best: u32, holding: bool, obs: Vec<Ob>, mets: Vec<Meteor>, parts: Vec<Part>, rng: u32,
}
impl Ride {
    fn new(best: u32, seed: u32) -> Self {
        let mut g = Self { best, countdown: 2.4, rng: seed.max(1), ..Default::default() }; // 3, 2, 1 e começa sozinho
        g.reset();
        g
    }
    fn unit(&mut self) -> f32 { let x = &mut self.rng; *x ^= *x << 13; *x ^= *x >> 17; *x ^= *x << 5; (*x & 0xFFFFFF) as f32 / 16777216.0 }
    fn rand(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.unit() }
    fn reset(&mut self) {
        let (meteor_in, bone_in, look_in) = (self.rand(9.0, 13.0), self.rand(14.0, 20.0), self.rand(4.0, 8.0));
        let old = std::mem::take(self);
        *self = Self { phase: old.phase, speed: 95.0, gap: 120.0, meteor_in, bone_in, look_in, lives: 3, best: old.best, dim: old.dim, countdown: old.countdown, rng: old.rng, ..Default::default() };
    }
    fn burst(&mut self, x: f32, y: f32, n: usize, c: u32, spread: f32, up: f32) {
        for _ in 0..n { let p = Part { x, y, vx: self.rand(-spread, spread), vy: -self.rand(up * 0.4, up), life: self.rand(0.3, 0.7), c }; self.parts.push(p); }
    }
    fn damage(&mut self) {
        if self.invuln > 0.0 || self.phase != Phase::Playing { return; }
        self.lives -= 1;
        (self.invuln, self.hurt, self.shake) = (1.4, 0.7, 0.25);
        self.burst(CAR_X + 40.0, GROUND - 8.0 - self.car_y, 8, 0xFFD21F, 50.0, 60.0);
        if self.lives == 0 { self.phase = Phase::Over; self.best = self.best.max(self.meters()); }
    }
    fn meters(&self) -> u32 { (self.dist / 10.0) as u32 }
    fn jump(&mut self) {
        match self.phase {
            Phase::Ready | Phase::Over => { self.reset(); self.phase = Phase::Playing; }
            Phase::Paused => self.phase = Phase::Playing,
            Phase::Playing => if self.car_y <= 0.0 && self.slide <= 0.0 { self.vy = 150.0; self.holding = true; }
        }
    }
    fn update(&mut self, dt: f32) {
        self.dim = (self.dim + dt * 4.0).min(1.0);
        for p in &mut self.parts { p.x += p.vx * dt; p.y += p.vy * dt; p.vy += 220.0 * dt; p.life -= dt; }
        self.parts.retain(|p| p.life > 0.0);
        if self.phase == Phase::Ready { self.countdown -= dt; if self.countdown <= 0.0 { self.reset(); self.phase = Phase::Playing; } }
        if self.phase != Phase::Playing { return; }
        self.t += dt;
        self.speed = (95.0 + self.t * 2.2).min(230.0);
        let dx = self.speed * dt;
        self.dist += dx;
        if self.car_y > 0.0 || self.vy > 0.0 { // segurar deixa o pulo mais alto
            self.vy -= if self.holding && self.vy > 0.0 { 300.0 } else { 600.0 } * dt;
            self.car_y += self.vy * dt;
            if self.car_y <= 0.0 { (self.car_y, self.vy) = (0.0, 0.0); self.burst(CAR_X + 10.0, GROUND - 1.0, 3, 0x55555A, 25.0, 25.0); }
        }
        let ground = self.car_y <= 0.0;
        for v in [&mut self.slide, &mut self.invuln, &mut self.hurt, &mut self.shake] { *v = (*v - dt).max(0.0); }
        if ground { // poeira atrás do carro
            self.dust_in -= dt;
            if self.dust_in <= 0.0 { self.dust_in = 0.09; let p = Part { x: CAR_X + 2.0, y: GROUND - 2.0, vx: -self.rand(20.0, 40.0), vy: -self.rand(5.0, 15.0), life: 0.35, c: 0x3A3A40 }; self.parts.push(p); }
        }
        if self.look_left > 0.0 { self.look_left -= dt; } else { // um dos dois olha para trás de vez em quando
            self.look_in -= dt;
            if self.look_in <= 0.0 { self.look_who = (self.unit() >= 0.5) as usize; self.look_left = 0.5; self.look_in = self.rand(4.0, 9.0); }
        }
        // obstáculos andam com o asfalto; meteoros caem e abrem buracos
        for o in &mut self.obs { o.x -= dx; }
        for m in &mut self.mets { m.tx -= dx; m.k += dt / 1.3; }
        self.obs.retain(|o| o.x + o.w >= -10.0);
        let (fallen, falling): (Vec<_>, Vec<_>) = std::mem::take(&mut self.mets).into_iter().partition(|m| m.k >= 1.0);
        self.mets = falling;
        for m in fallen {
            self.obs.push(Ob { kind: Kind::Hole, x: m.tx - 10.0, w: 20.0, hit: false });
            self.burst(m.tx, GROUND - 1.0, 10, 0x6A6A70, 60.0, 70.0);
            if m.tx > CAR_X && m.tx < CAR_X + CAR_W && self.car_y < 10.0 { self.damage(); } // caiu em cima do carro
        }
        // novos obstáculos: a distância entre eles cresce com a velocidade
        let last = self.obs.iter().filter(|o| o.kind != Kind::Bone).fold(-1000.0f32, |a, o| a.max(o.x + o.w));
        if W - last > self.gap {
            let (kind, w) = if self.t > 6.0 && self.unit() < 0.35 { (Kind::Puddle, 24.0) } else { (Kind::Bump, 14.0) };
            self.obs.push(Ob { kind, x: W + 4.0, w, hit: false });
            self.gap = self.rand(110.0, 210.0) + self.speed * 0.35;
        }
        if self.t > 10.0 {
            self.meteor_in -= dt;
            if self.meteor_in <= 0.0 { // cai bem à frente: dá para ver o aviso e pular
                let tx = CAR_X + CAR_W + 60.0 + self.speed * 1.3 + self.rand(0.0, 40.0);
                self.mets.push(Meteor { tx, k: 0.0 });
                self.meteor_in = self.rand(5.0, 9.0);
            }
        }
        self.bone_in -= dt;
        if self.bone_in <= 0.0 { self.obs.push(Ob { kind: Kind::Bone, x: W + 4.0, w: 9.0, hit: false }); self.bone_in = self.rand(16.0, 26.0); }
        self.collide(ground);
    }
    fn collide(&mut self, ground: bool) {
        for i in 0..self.obs.len() {
            let o = self.obs[i];
            if o.hit { continue; }
            let wheel = |pad: f32| ground && [CAR_X + 7.0, CAR_X + 40.0].iter().any(|&w| w > o.x + pad && w < o.x + o.w - pad);
            let over = o.x < CAR_X + CAR_W - 2.0 && o.x + o.w > CAR_X + 2.0;
            let hit = match o.kind { Kind::Bump => over && self.car_y < 4.0, Kind::Puddle => wheel(0.0), Kind::Hole => wheel(3.0), Kind::Bone => over };
            if !hit { continue; }
            self.obs[i].hit = true;
            match o.kind {
                Kind::Bump | Kind::Hole => self.damage(),
                Kind::Puddle => { self.slide = 0.8; self.burst(CAR_X + 40.0, GROUND - 1.0, 8, 0x4B6F8F, 40.0, 50.0); } // desliza, sem pular
                Kind::Bone => { if self.lives < 3 { self.lives += 1; } else { self.dist += 300.0; } self.burst(o.x + 4.0, GROUND - 22.0, 8, 0xFFD21F, 40.0, 50.0); }
            }
        }
        self.obs.retain(|o| !(o.kind == Kind::Bone && o.hit));
    }
}

// ---------- desenho ----------

/// O carro (duas posições das rodas) e os prédios (duas camadas), desenhados uma vez; cada quadro só copia.
struct Cache { /** Tobias, Joaquim, nuca do Tobias, nuca do Joaquim. */ heads: [Option<ID2D1Bitmap>; 4], car: [Option<ID2D1Bitmap>; 2], sky: [Option<ID2D1Bitmap>; 2] }
unsafe fn sprite(rt: &ID2D1RenderTarget, sc: f32, w: f32, h: f32, px: &[Px]) -> Result<ID2D1Bitmap> {
    let bt = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w * sc, height: h * sc }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
    let br = bt.CreateSolidColorBrush(&rgb(0), None)?;
    bt.BeginDraw();
    bt.Clear(Some(&D2D1_COLOR_F::default()));
    bt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    for &(x, y, w, h, c) in px { br.SetColor(&rgb(c)); bt.FillRectangle(&rect(x.floor() * sc, y.floor() * sc, (x.floor() + w) * sc, (y.floor() + h) * sc), &br); }
    bt.EndDraw(None, None)?;
    bt.GetBitmap()
}
unsafe fn head(rt: &ID2D1RenderTarget, id: u16) -> Result<ID2D1Bitmap> {
    let st = resource(id).and_then(|d| SHCreateMemStream(Some(d))).ok_or(E_FAIL)?;
    let wic = canvas::wic()?;
    let cv = wic.CreateFormatConverter()?;
    cv.Initialize(&wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?, &canvas::PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    rt.CreateBitmapFromWicBitmap(&cv, None)
}
impl Cache {
    unsafe fn new(rt: &ID2D1RenderTarget, sc: f32) -> Self {
        Self { heads: [310, 311, 312, 313].map(|id| head(rt, id).ok()), car: [false, true].map(|s| sprite(rt, sc, CAR_W, CAR_H, &car_pixels(s)).ok()), sky: [false, true].map(|n| sprite(rt, sc, SKY_W, SKY_H, &sky_pixels(n)).ok()) }
    }
}
struct Pen { rt: ID2D1RenderTarget, br: ID2D1SolidColorBrush, sc: f32, ox: f32, oy: f32 }
impl Pen {
    fn px(&self, x: f32, y: f32, w: f32, h: f32, c: u32) { self.fade(x, y, w, h, c, 1.0); }
    fn fade(&self, x: f32, y: f32, w: f32, h: f32, c: u32, a: f32) {
        let (sc, x, y) = (self.sc, self.ox + x.floor() * self.sc, self.oy + y.floor() * self.sc);
        unsafe { self.br.SetColor(&rgba(c, a)); self.rt.FillRectangle(&rect(x, y, x + w * sc, y + h * sc), &self.br); }
    }
    /// Texto com o canto em (x, y), `z` pontos por ponto da letra.
    fn text(&self, s: &str, mut x: f32, y: f32, z: f32, c: u32) {
        for ch in s.chars().flat_map(char::to_uppercase) {
            let (base, below, above) = match ch { 'Ç' => ('C', true, false), 'Ê' | 'É' => ('E', false, true), 'Ô' | 'Ó' => ('O', false, true), 'Í' => ('I', false, true), 'Ú' => ('U', false, true), 'Á' | 'Ã' => ('A', false, true), c => (c, false, false) };
            let m = letter(base);
            for i in 0..15 { if m >> (14 - i) & 1 != 0 { self.px(x + (i % 3) as f32 * z, y + (i / 3) as f32 * z, z, z, c); } }
            if below { self.px(x + z, y + 5.0 * z, z, z, c); }
            if above { self.px(x + z, y - 2.0 * z, z, z, c); }
            x += 4.0 * z;
        }
    }
    fn width(s: &str, z: f32) -> f32 { (s.chars().count() as f32 * 4.0 - 1.0) * z }
    fn center(&self, s: &str, y: f32, z: f32, c: u32) { self.text(s, W / 2.0 - Self::width(s, z) / 2.0, y, z, c); }
    fn right(&self, s: &str, y: f32, z: f32, c: u32) { self.text(s, W - 8.0 - Self::width(s, z), y, z, c); }
    /// Bitmap do cache com o canto no ponto (x, y).
    fn blit(&self, b: &Option<ID2D1Bitmap>, x: f32, y: f32, w: f32, h: f32) {
        let (Some(b), sc) = (b, self.sc) else { return };
        let (x, y) = (self.ox + x.floor() * sc, self.oy + y.floor() * sc);
        unsafe { self.rt.DrawBitmap(b, Some(&rect(x, y, x + w * sc, y + h * sc)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
    }
}
fn flag(b: bool) -> f32 { b as u8 as f32 }

impl Ride {
    fn draw(&self, p: &Pen, cache: &Cache) {
        self.scenery(p, cache);
        for o in &self.obs { self.obstacle(p, o); }
        for m in &self.mets { // aviso piscando no asfalto e a pedra caindo com rastro
            if (m.k * 10.0) as i32 % 2 == 0 { for (x, y) in [(-2.0, 3.0), (2.0, 3.0), (0.0, 2.0), (-2.0, 1.0), (2.0, 1.0)] { p.px(m.tx + x, GROUND - y, 1.0, 1.0, 0x7A3A3A); } }
            let (x, y) = (m.tx + 90.0 * (1.0 - m.k), -6.0 + (GROUND + 6.0) * m.k);
            for k in 1..12 { let k = k as f32; p.fade(x + k * 2.0, y - k * 2.2, 2.0, 2.0, 0x6A6A70, 1.0 - k / 13.0); }
            p.px(x - 2.0, y - 1.0, 5.0, 3.0, 0x8A8A90); p.px(x - 1.0, y - 2.0, 3.0, 5.0, 0x8A8A90); p.px(x - 1.0, y - 1.0, 2.0, 2.0, 0xD0D0D4);
        }
        if !(self.phase == Phase::Playing && self.invuln > 0.0 && (self.invuln * 12.0) as i32 % 2 == 0) { self.car(p, cache); } // pisca só jogando (no fim, o carro fica)
        for q in &self.parts { p.fade(q.x, q.y, 1.0, 1.0, q.c, (q.life * 2.0).min(1.0)); }
        self.score(p);
    }
    fn scenery(&self, p: &Pen, cache: &Cache) {
        let (far, mid) = (self.dist * 0.15, self.dist * 0.35);
        for i in 0..22 { // estrelas
            let f = i as f32;
            p.fade((f * 97.3 - far * 0.2 + 4000.0) % W, 6.0 + f * 37.7 % 52.0, 1.0, 1.0, 0x3A3A40, if (i + (self.t * 2.0) as i32) % 7 != 0 { 1.0 } else { 0.4 });
        }
        for i in 0..3 { // nuvens
            let (x, y) = ((i as f32 * 150.0 + 40.0 - far * 0.5 + 6000.0) % (W + 60.0) - 30.0, 16.0 + i as f32 * 11.0);
            for (dx, dy, w, h) in [(0., 4., 26., 1.), (4., 1., 1., 3.), (4., 1., 7., 1.), (11., -1., 1., 2.), (11., -1., 7., 1.), (18., -1., 1., 3.), (18., 2., 4., 1.), (22., 2., 1., 2.)] { p.px(x + dx, y + dy, w, h, 0x26262A); }
        }
        for (b, off) in cache.sky.iter().zip([far, mid]) { for k in [0.0, SKY_W] { p.blit(b, k - off % SKY_W, GROUND - SKY_H, SKY_W, SKY_H); } }
        p.px(0.0, GROUND, W, 1.0, 0x4A4A50); // asfalto
        let mut x = -(self.dist % 16.0);
        while x < W { p.px(x, GROUND + 7.0, 8.0, 1.0, 0x2E2E33); x += 16.0; }
        p.px(0.0, GROUND + 14.0, W, 1.0, 0x232327);
    }
    fn obstacle(&self, p: &Pen, o: &Ob) {
        let (x, w, g) = (o.x, o.w, GROUND);
        match o.kind {
            Kind::Bump => { // lombada com faixas
                for r in 0..4 { let r = r as f32; p.px(x + 4.0 - r, g - 4.0 + r, w - 8.0 + 2.0 * r, 1.0, 0x6A6A70); }
                for k in 0..4 { p.px(x + 3.0 + k as f32 * 3.0, g - 3.0, 1.0, 2.0, 0x8C7A2E); }
            }
            Kind::Puddle => { p.px(x + 3.0, g - 1.0, w - 6.0, 1.0, 0x3A6284); p.px(x, g, w, 2.0, 0x3A6284); p.px(x + 5.0, g, 4.0, 1.0, 0x7FA6C8); p.px(x + 15.0, g - 1.0, 3.0, 1.0, 0x7FA6C8); }
            Kind::Hole => {
                p.px(x, g, w, 4.0, 0); p.px(x + 2.0, g + 4.0, w - 4.0, 1.0, 0); // corta o asfalto
                p.px(x - 2.0, g - 1.0, 4.0, 1.0, 0x6A6A70); p.px(x + w - 2.0, g - 1.0, 4.0, 1.0, 0x6A6A70); // borda levantada
                for dx in [-3.0, w + 2.0, 3.0, w - 4.0] { p.px(x + dx, g - 2.0, 1.0, 1.0, 0x55555A); } // lascas
                for dx in [-5.0, w + 4.0] { p.px(x + dx, g - 3.0, 1.0, 1.0, 0x3A3A40); }
            }
            Kind::Bone => {
                let y = g - 22.0 + flag((self.t * 6.0).sin() <= 0.0); // flutua
                p.px(x + 1.0, y, 7.0, 1.0, 0xCFC7B6);
                for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (7.0, -1.0), (7.0, 1.0)] { p.px(x + dx, y + dy, 2.0, 1.0, 0xCFC7B6); }
            }
        }
    }
    fn car(&self, p: &Pen, cache: &Cache) {
        let (sc, playing) = (p.sc, self.phase == Phase::Playing);
        let wobble = if self.slide > 0.0 { 3.0 + if (self.slide * 20.0) as i32 % 2 != 0 { 1.0 } else { -1.0 } } else { 0.0 };
        let bump = flag(self.car_y <= 0.0 && playing && (self.dist / 6.0) as i32 % 5 == 0); // suspensão
        let (x, y) = (CAR_X + wobble, GROUND - CAR_H - self.car_y - bump + 1.0);
        for i in 0..2 { // cabeças em meia escala, para os rostos aparecerem; balançam fora de fase e atrasam no pulo
            let back = self.hurt > 0.0 || self.look_left > 0.0 && self.look_who == i;
            let Some(b) = &cache.heads[if back { 2 + i } else { i }] else { continue };
            let z = unsafe { b.GetSize() };
            let (w, h) = (z.width * sc / 2.0, z.height * sc / 2.0);
            let bob = flag(playing && (self.t * 13.0 + i as f32 * 2.1).sin() > 0.3) + if self.vy > 30.0 { 1.0 } else if self.vy < -30.0 { -1.0 } else { 0.0 };
            let (hx, hy) = (p.ox + (x + if i == 1 { 19.0 } else { 7.0 }) * sc, p.oy + (y + 5.0 + bob) * sc - h);
            unsafe { p.rt.DrawBitmap(b, Some(&rect(hx.floor(), hy.floor(), (hx + w).floor(), (hy + h).floor())), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
        }
        p.blit(&cache.car[(self.dist / 4.0) as usize % 2], x, y, CAR_W, CAR_H);
    }
    fn score(&self, p: &Pen) {
        for i in 0..3 {
            let (c, x) = (if i < self.lives { 0xE3262E } else { 0x2A2A2E }, 8.0 + i as f32 * 10.0);
            for (dx, dy, w, h) in [(1., 0., 2., 1.), (4., 0., 2., 1.), (0., 1., 7., 2.), (1., 3., 5., 1.), (2., 4., 3., 1.), (3., 5., 1., 1.)] { p.px(x + dx, 7.0 + dy, w, h, c); }
        }
        p.right(&format!("{:06} M", self.meters()), 6.0, 2.0, 0xD8D8DC);
        if self.best > 0 { p.right(&format!("{} {:06}", t("REC", "BEST", "REC"), self.best), 19.0, 1.0, 0x55555A); }
        match self.phase {
            Phase::Ready => {
                p.center(t("O ROLÊ DO TOBIAS E DO JOAQUIM", "TOBIAS AND JOAQUIM GO FOR A RIDE", "EL PASEO DE TOBIAS Y JOAQUIM"), 30.0, 1.0, 0xD8D8DC);
                p.center(&(self.countdown.ceil() as i32).max(1).to_string(), 40.0, 2.0, 0xD8D8DC);
                p.center(t("ESPAÇO OU CLIQUE PULA · SEGURE PARA PULAR MAIS · ESC SAI", "SPACE OR CLICK TO JUMP · HOLD TO JUMP HIGHER · ESC QUITS", "ESPACIO O CLIC SALTA · MANTÉN PARA SALTAR MÁS · ESC SALE"), 54.0, 1.0, 0x55555A);
            }
            Phase::Playing => {}
            Phase::Paused => p.center(t("PAUSA", "PAUSED", "PAUSA"), 46.0, 2.0, 0xD8D8DC),
            Phase::Over => {
                p.center(t("FIM DO ROLÊ", "END OF THE RIDE", "FIN DEL PASEO"), 40.0, 2.0, 0xD8D8DC);
                p.center(t("ESPAÇO PARA OUTRA VOLTA", "SPACE FOR ANOTHER LAP", "ESPACIO PARA OTRA VUELTA"), 58.0, 1.0, 0x8A8A90);
            }
        }
    }
}

// ---------- janelas ----------

struct Game { wnd: HWND, dim: HWND, sc: i32, surf: Surface, cache: Option<Cache>, last: f64, ride: Ride }
thread_local! { static GAME: RefCell<Option<Game>> = const { RefCell::new(None) }; }
fn with<R>(f: impl FnOnce(&mut Game) -> R) -> Option<R> { GAME.with(|g| g.try_borrow_mut().ok()?.as_mut().map(f)) }
fn ride(f: impl FnOnce(&mut Ride)) { with(|g| f(&mut g.ride)); }

impl Game {
    fn paint(&mut self, h: HWND) {
        let Some(rt) = self.surf.begin(h) else { return };
        let sc = self.sc as f32;
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            let cache = self.cache.get_or_insert_with(|| Cache::new(&rt, sc));
            rt.Clear(Some(&rgb(0)));
            let half = |v: f32| (v as i32 * self.sc / 2) as f32;
            let (ox, oy) = if self.ride.shake > 0.0 { (half(self.ride.rand(-2.0, 3.0)), half(self.ride.rand(-1.0, 2.0))) } else { (0.0, 0.0) };
            if let Ok(br) = rt.CreateSolidColorBrush(&rgb(0), None) { self.ride.draw(&Pen { rt, br, sc, ox, oy }, cache); }
        }
        if !self.surf.end() { self.cache = None; } // alvo perdido: refaz tudo
    }
}
fn tick(h: HWND) {
    let Some((dim, a, record)) = with(|g| {
        let now = now_ms();
        let dt = (now - std::mem::replace(&mut g.last, now)) / 1000.0;
        let best = g.ride.best;
        g.ride.update((dt as f32).min(0.05));
        (g.dim, (200.0 * g.ride.dim) as u8, (g.ride.best != best).then_some(g.ride.best))
    }) else { return };
    if let Some(m) = record { reg::write_dword("GameBest", m); }
    unsafe { let _ = SetLayeredWindowAttributes(dim, COLORREF(0), a, LWA_ALPHA); } // a tela escurece aos poucos
    win::invalidate(h);
}
fn close() { if let Some(g) = GAME.take() { win::kill_timer(g.wnd, 1); unsafe { let _ = (DestroyWindow(g.wnd), DestroyWindow(g.dim)); } } }

impl Window for Game {
    const CLASS: PCWSTR = w!("VizuGame");
    const ARROW: bool = true;
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        const UP: u16 = VK_UP.0;
        const SPACE: u16 = VK_SPACE.0;
        const W_KEY: u16 = b'W' as u16;
        match (msg, wp.0 as u16) {
            (WM_TIMER, _) => tick(h),
            (WM_KEYDOWN, k) if k == VK_ESCAPE.0 => close(),
            (WM_KEYDOWN, SPACE | UP | W_KEY | 13 /* VK_RETURN */) => if lp.0 & 0x40000000 == 0 { ride(Ride::jump); }, // sem repetição de tecla
            (WM_KEYDOWN, 80 /* P */) => ride(|r| r.phase = match r.phase { Phase::Playing => Phase::Paused, Phase::Paused => Phase::Playing, p => p }),
            (WM_KEYDOWN, _) => {}
            (WM_KEYUP, k) => if [SPACE, UP, W_KEY].contains(&k) { ride(|r| r.holding = false); },
            (WM_LBUTTONDOWN, _) => { ride(Ride::jump); unsafe { SetCapture(h); } }
            (WM_LBUTTONUP, _) => { ride(|r| r.holding = false); unsafe { let _ = ReleaseCapture(); } }
            (WM_ACTIVATE, k) => if k as u32 == WA_INACTIVE { ride(|r| if r.phase == Phase::Playing { r.phase = Phase::Paused; }); }, // saiu da janela: pausa
            (WM_ERASEBKGND, _) => return Some(LRESULT(1)),
            (WM_PAINT, _) => return win::paint(h, || { with(|g| g.paint(h)); }),
            (WM_DESTROY, _) => if with(|g| g.wnd == h) == Some(true) { close(); },
            _ => return None,
        }
        win::HANDLED
    }
}
struct Dim;
impl Window for Dim {
    const CLASS: PCWSTR = w!("VizuGameDim");
    const ARROW: bool = true;
    fn message(h: HWND, msg: u32, wp: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_LBUTTONDOWN => { close(); win::HANDLED } // clicar fora fecha
            WM_ERASEBKGND => unsafe {
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                FillRect(HDC(wp.0 as _), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                Some(LRESULT(1))
            },
            _ => None,
        }
    }
}
pub fn start() -> Res<()> {
    if let Some(h) = with(|g| g.wnd) { unsafe { let _ = SetForegroundWindow(h); } return Ok(()); }
    unsafe {
        let m = win::monitor_info(MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST)).rcMonitor;
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        let sc = (mw * 8 / 10 / W as i32).min(mh * 6 / 10 / H as i32).max(1);
        let (w, h) = (W as i32 * sc, H as i32 * sc);
        let dim = win::create::<Dim>(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, "", WS_POPUP, Place::new(m.left, m.top, mw, mh), None)?;
        let _ = (SetLayeredWindowAttributes(dim, COLORREF(0), 0, LWA_ALPHA), ShowWindow(dim, SW_SHOWNOACTIVATE));
        let at = Place::new(m.left + (mw - w) / 2, m.top + (mh - h) / 2, w, h);
        let wnd = win::create::<Game>(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "Tobias e Joaquim", WS_POPUP, at, Some(dim)).inspect_err(|_| { let _ = DestroyWindow(dim); })?;
        let now = now_ms();
        GAME.set(Some(Game { wnd, dim, sc, surf: Surface::default(), cache: None, last: now, ride: Ride::new(reg::read_dword("GameBest", 0), 0x9E3779B9 ^ now as u32) }));
        let _ = (ShowWindow(wnd, SW_SHOW), SetForegroundWindow(wnd));
        win::timer(wnd, 1, 15);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 0.015;
    fn playing() -> Ride { let mut g = Ride::new(0, 7); g.jump(); assert_eq!((g.phase, g.lives, g.speed), (Phase::Playing, 3, 95.0)); g }
    fn put(g: &mut Ride, kind: Kind, x: f32, w: f32) { g.obs.push(Ob { kind, x, w, hit: false }); }
    #[test]
    fn contagem_pausa_e_pulo() {
        let mut g = Ride::new(12, 7);
        let mut n = 0;
        while g.phase == Phase::Ready { g.update(DT); n += 1; }
        assert!((159..=162).contains(&n) && g.best == 12, "{n}"); // 2,4 s
        let peak = |hold: bool| {
            let (mut g, mut top) = (playing(), 0.0f32);
            g.jump();
            g.holding = hold;
            for _ in 0..200 { g.update(DT); top = top.max(g.car_y); if g.car_y == 0.0 { break; } }
            assert_eq!(g.car_y, 0.0);
            top
        };
        assert!((15.0..20.0).contains(&peak(false)) && (33.0..38.5).contains(&peak(true)));
        g.phase = Phase::Paused;
        let d = g.dist;
        g.update(DT);
        assert_eq!(g.dist, d);
        g.jump();
        assert_eq!((g.phase, g.vy), (Phase::Playing, 0.0)); // sair da pausa não pula
    }
    #[test]
    fn vidas_e_recorde() {
        let mut g = playing();
        put(&mut g, Kind::Bump, 50.0, 14.0);
        put(&mut g, Kind::Bump, 60.0, 14.0);
        g.update(DT);
        assert_eq!(g.lives, 2); // a segunda batida não conta: ele acabou de bater
        put(&mut g, Kind::Bone, 60.0, 9.0);
        g.update(DT);
        assert!(g.lives == 3 && !g.obs.iter().any(|o| o.kind == Kind::Bone));
        let d = g.dist;
        put(&mut g, Kind::Bone, 60.0, 9.0);
        g.update(DT);
        assert!(g.dist > d + 299.0); // com três vidas o osso vale 30 m
        put(&mut g, Kind::Puddle, 40.0, 24.0);
        g.update(DT);
        g.jump();
        assert!(g.slide > 0.0 && g.vy == 0.0); // na poça não pula
        for _ in 0..3 { g.invuln = 0.0; put(&mut g, Kind::Hole, 40.0, 20.0); g.update(DT); }
        assert_eq!((g.phase, g.lives, g.best), (Phase::Over, 0, g.meters()));
        assert!(g.best >= 30);
        g.jump();
        assert_eq!((g.phase, g.lives, g.dist), (Phase::Playing, 3, 0.0));
    }
    #[test]
    fn rodada_longa() {
        let mut g = playing();
        let (mut holes, mut puddles, mut bones) = (false, false, false);
        for _ in 0..8000 { // dois minutos sem morrer
            (g.lives, g.invuln) = (3, 1.0);
            g.update(DT);
            assert!(g.obs.len() < 20 && g.mets.len() < 3 && g.parts.len() < 200);
            holes |= g.obs.iter().any(|o| o.kind == Kind::Hole);
            puddles |= g.obs.iter().any(|o| o.kind == Kind::Puddle);
            bones |= g.obs.iter().any(|o| o.kind == Kind::Bone);
        }
        assert!(holes && puddles && bones && g.speed == 230.0);
    }
    #[test]
    fn desenhos() {
        assert_ne!(car_pixels(false), car_pixels(true));
        for near in [false, true] {
            let v = sky_pixels(near);
            assert!(v.iter().all(|p| p.0 >= 0.0 && p.0 + p.2 <= SKY_W && p.1 >= 0.0 && p.1 + p.3 <= SKY_H + 1.0), "{near}");
            assert!(v.iter().any(|p| p.2 > 1.0 && p.0 + p.2 == SKY_W)); // fecha na emenda
        }
        assert_eq!((letter('T'), letter('·'), Pen::width("AB", 2.0)), (0x7492, 0, 14.0));
        assert!([310, 311, 312, 313].iter().all(|&id| resource(id).is_some_and(|d| d.starts_with(b"\x89PNG"))));
    }
}
