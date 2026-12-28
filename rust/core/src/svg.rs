// svg.rs - caminho SVG (subconjunto: M L H V C S A Z, absolutos e relativos) -> pontos, e daí para geometria do Direct2D.
// Parte pura separada da parte Direct2D para os testes não precisarem de janela.
use windows::{core::Result, Win32::Graphics::Direct2D::{Common::*, ID2D1Factory, ID2D1PathGeometry}};
use windows_numerics::Vector2;

pub type Pt = (f32, f32);
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg { Move(Pt), Line(Pt), Cubic(Pt, Pt, Pt), Close }
impl Seg {
    pub fn points(&self) -> Vec<Pt> { match *self { Self::Move(a) | Self::Line(a) => vec![a], Self::Cubic(a, b, c) => vec![a, b, c], Self::Close => vec![] } }
}

struct Scan<'a> { b: &'a [u8], i: usize }
impl Scan<'_> {
    fn peek(&self) -> u8 { self.b.get(self.i).copied().unwrap_or(0) }
    fn skip(&mut self) { while matches!(self.peek(), b' ' | b',' | b'\n') { self.i += 1; } }
    fn has_num(&mut self) -> bool { self.skip(); matches!(self.peek(), b'0'..=b'9' | b'-' | b'.' | b'+') }
    /// Como strtof: "1.65.33" são dois números, "2-3" também. Sem número: 0 e não anda.
    fn num(&mut self) -> f32 {
        self.skip();
        let (s, mut i) = (self.i, self.i);
        let at = |i: usize| self.b.get(i).copied().unwrap_or(0);
        if matches!(at(i), b'-' | b'+') { i += 1; }
        let first = i;
        while at(i).is_ascii_digit() { i += 1; }
        let mut digits = i - first;
        if at(i) == b'.' { let d = i + 1; i = d; while at(i).is_ascii_digit() { i += 1; } digits += i - d; }
        if digits == 0 { return 0.0; }
        if at(i) | 32 == b'e' {
            let mut j = i + 1;
            if matches!(at(j), b'-' | b'+') { j += 1; }
            if at(j).is_ascii_digit() { while at(j).is_ascii_digit() { j += 1; } i = j; }
        }
        self.i = i;
        std::str::from_utf8(&self.b[s..i]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }
}

pub fn parse(d: &str) -> Vec<Seg> {
    let mut p = Scan { b: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut cmd, mut last) = (0u8, 0u8);
    let (mut cx, mut cy, mut sx, mut sy, mut lcx, mut lcy) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32); // lc: último ponto de controle (para 's')
    loop {
        p.skip();
        if p.peek() == 0 { break; }
        if p.peek().is_ascii_alphabetic() { cmd = p.peek(); p.i += 1; }
        let rel = cmd >= b'a';
        let (bx, by) = if rel { (cx, cy) } else { (0.0, 0.0) };
        match cmd | 32 {
            b'm' => {
                (cx, cy) = (p.num() + bx, p.num() + by);
                (sx, sy) = (cx, cy);
                out.push(Seg::Move((cx, cy)));
                cmd = if rel { b'l' } else { b'L' };
            }
            b'l' => { (cx, cy) = (p.num() + bx, p.num() + by); out.push(Seg::Line((cx, cy))); }
            b'h' => { cx = p.num() + bx; out.push(Seg::Line((cx, cy))); }
            b'v' => { cy = p.num() + by; out.push(Seg::Line((cx, cy))); }
            k @ (b'c' | b's') => {
                let c1 = if k == b'c' { (p.num() + bx, p.num() + by) }
                    else if matches!(last | 32, b'c' | b's') { (2.0 * cx - lcx, 2.0 * cy - lcy) } else { (cx, cy) };
                (lcx, lcy) = (p.num() + bx, p.num() + by);
                (cx, cy) = (p.num() + bx, p.num() + by);
                out.push(Seg::Cubic(c1, (lcx, lcy), (cx, cy)));
            }
            b'a' => {
                let (rx, ry, rot, large, sweep) = (p.num(), p.num(), p.num(), p.num(), p.num());
                let to = (p.num() + bx, p.num() + by);
                arc(&mut out, (cx, cy), rx, ry, rot, large, sweep, to);
                (cx, cy) = to;
            }
            b'z' => { out.push(Seg::Close); (cx, cy) = (sx, sy); }
            _ => { p.i += 1; continue; }
        }
        last = cmd;
        if cmd | 32 == b'z' { continue; }
        if !p.has_num() && p.peek() != 0 && !p.peek().is_ascii_alphabetic() { p.i += 1; }
    }
    out
}

/// Arco SVG -> curvas Bézier (o mesmo resultado em qualquer renderizador).
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Seg>, (cx, cy): Pt, rx: f32, ry: f32, rot: f32, large: f32, sweep: f32, (x, y): Pt) {
    const PI: f32 = 3.14159265;
    if rx <= 0.0 || ry <= 0.0 || (x == cx && y == cy) { out.push(Seg::Line((x, y))); return; }
    let (si, co) = (rot * PI / 180.0).sin_cos();
    let (dx2, dy2) = ((cx - x) / 2.0, (cy - y) / 2.0);
    let (x1p, y1p) = (co * dx2 + si * dy2, -si * dx2 + co * dy2);
    let lam = x1p * x1p / (rx * rx) + y1p * y1p / (ry * ry);
    let q = if lam > 1.0 { lam.sqrt() } else { 1.0 };
    let (rx, ry) = (rx * q, ry * q);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let num = rx * rx * ry * ry - den;
    let coef = (if large != sweep { 1.0 } else { -1.0 }) * (if den > 0.0 { num / den } else { 0.0 }).max(0.0).sqrt();
    let (cxp, cyp) = (coef * rx * y1p / ry, -coef * ry * x1p / rx);
    let (ecx, ecy) = (co * cxp - si * cyp + (cx + x) / 2.0, si * cxp + co * cyp + (cy + y) / 2.0);
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1p - cxp) / rx, (y1p - cyp) / ry);
    let t1 = ang(1.0, 0.0, ux, uy);
    let mut dt = ang(ux, uy, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if sweep == 0.0 && dt > 0.0 { dt -= 2.0 * PI; } else if sweep != 0.0 && dt < 0.0 { dt += 2.0 * PI; }
    let n = ((dt.abs() / (PI / 2.0) - 0.001).ceil() as i32).max(1);
    let d = dt / n as f32;
    let tk = 4.0 / 3.0 * (d / 4.0).tan();
    let e = |t: f32| (ecx + rx * co * t.cos() - ry * si * t.sin(), ecy + rx * si * t.cos() + ry * co * t.sin());
    let dv = |t: f32| (-rx * co * t.sin() - ry * si * t.cos(), -rx * si * t.sin() + ry * co * t.cos());
    for i in 0..n {
        let a0 = t1 + i as f32 * d;
        let (a, da, db) = (e(a0), dv(a0), dv(a0 + d));
        let b = if i == n - 1 { (x, y) } else { e(a0 + d) };
        out.push(Seg::Cubic((a.0 + tk * da.0, a.1 + tk * da.1), (b.0 - tk * db.0, b.1 - tk * db.1), b));
    }
}

/// Geometria Direct2D do caminho, escalada e deslocada. `filled`: para FillGeometry; senão, só traço.
pub fn geometry(f: &ID2D1Factory, d: &str, sc: f32, ox: f32, oy: f32, filled: bool) -> Result<ID2D1PathGeometry> {
    let v = |p: Pt| Vector2 { X: ox + p.0 * sc, Y: oy + p.1 * sc };
    unsafe {
        let g = f.CreatePathGeometry()?;
        let k = g.Open()?;
        let mut open = false;
        let mut start = (0.0, 0.0);
        let begin = |p: Pt| k.BeginFigure(v(p), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
        for s in parse(d) {
            match s {
                Seg::Move(p) => { if open { k.EndFigure(D2D1_FIGURE_END_OPEN); } begin(p); open = true; start = p; }
                Seg::Close => { if open { k.EndFigure(D2D1_FIGURE_END_CLOSED); open = false; } }
                Seg::Line(_) | Seg::Cubic(..) => {
                    if !open { begin(start); open = true; } // desenho depois de 'z' sem 'm': continua do começo da figura (regra do SVG)
                    match s {
                        Seg::Line(p) => k.AddLine(v(p)),
                        Seg::Cubic(a, b, c) => k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a), point2: v(b), point3: v(c) }),
                        _ => {}
                    }
                }
            }
        }
        if open { k.EndFigure(D2D1_FIGURE_END_OPEN); }
        k.Close()?;
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeros_colados() {
        assert_eq!(parse("M1.5.5l-2-3"), [Seg::Move((1.5, 0.5)), Seg::Line((-0.5, -2.5))]);
        assert_eq!(parse("M1e1,2 3 4"), [Seg::Move((10.0, 2.0)), Seg::Line((3.0, 4.0))]); // depois do M vira L
        assert_eq!(parse("m1 1 1 1z l1 0"), [Seg::Move((1.0, 1.0)), Seg::Line((2.0, 2.0)), Seg::Close, Seg::Line((2.0, 1.0))]);
        assert_eq!(parse("M0 0?H5V6"), [Seg::Move((0.0, 0.0)), Seg::Line((5.0, 0.0)), Seg::Line((5.0, 6.0))]);
        assert!(!parse("M1 1 $$ x é").is_empty()); // lixo não trava
    }
    #[test]
    fn s_reflete_o_controle() {
        assert_eq!(parse("M0 0C0 1 2 3 4 4s2 2 3 3")[2], Seg::Cubic((6.0, 5.0), (6.0, 6.0), (7.0, 7.0)));
        assert_eq!(parse("M1 1s2 2 3 3")[1], Seg::Cubic((1.0, 1.0), (3.0, 3.0), (4.0, 4.0)));
    }
    #[test]
    fn arco_fica_na_circunferencia() {
        let s = parse("M2 12A10 10 0 1 0 22 12"); // meia volta em (12,12), raio 10
        assert_eq!(s.len(), 3);
        for x in &s[1..] { if let Seg::Cubic(_, _, p) = x { let r = ((p.0 - 12.0).powi(2) + (p.1 - 12.0).powi(2)).sqrt(); assert!((r - 10.0).abs() < 1e-3); } else { panic!() } }
        assert_eq!(s[2].points()[2], (22.0, 12.0));
        assert_eq!(parse("M0 0A0 5 0 0 1 3 3")[1], Seg::Line((3.0, 3.0)));
    }
}
