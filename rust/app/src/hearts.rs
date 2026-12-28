//! Fonte: Hearts.inc.h. Dono: D.
//! Segredo (clique em "Ste" nas Configurações): corações sobem e somem pela tela por 6 segundos, numa janela transparente aos cliques.
use crate::win::{self, Place, Window};
use std::cell::RefCell;
use vizu_core::{dib::Dib, diag_hr, error::{Error, Res}, svg, ui::{d2d, rgb, rgba, target_props, Color}, win::now_ms};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::*, Gdi::*}, UI::WindowsAndMessaging::*}};
use windows_numerics::{Matrix3x2, Vector2};

const SECONDS: f32 = 6.0;
const SHAPE: &str = "M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z";

#[derive(Debug, Clone, Copy)]
struct Heart { x: f32, y: f32, size: f32, t0: f32, life: f32, drift: f32, sway: f32, phase: f32, rot: f32, color: Color }
struct Fx { wnd: HWND, area: RECT, start: f64, hearts: Vec<Heart>, rt: ID2D1DCRenderTarget, shape: ID2D1PathGeometry, dib: Dib }
thread_local! { static FX: RefCell<Option<Fx>> = const { RefCell::new(None) }; }

fn ease_out_back(t: f32) -> f32 { let (c, u) = (1.70158, t - 1.0); 1.0 + (c + 1.0) * u * u * u + c * u * u }
fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// `dpi`: escala da tela (1 = 100%).
fn scatter(w: f32, h: f32, dpi: f32, mut seed: u32) -> Vec<Heart> {
    const COLORS: [u32; 7] = [0xE0115F, 0xD81B60, 0xF0386B, 0xC2185B, 0xFF4D6D, 0xE91E63, 0xB0103F]; // magenta puxado para o vermelho
    let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; (seed % 10000) as f32 / 10000.0 };
    (0..70).map(|_| {
        let (x, y) = (w * (0.04 + 0.92 * rnd()), h * (0.25 + 0.70 * rnd()));
        let (size, t0) = ((16.0 + 34.0 * rnd() * rnd() + 8.0 * rnd()) * dpi, 3.6 * rnd());
        Heart { x, y, size, t0, life: (2.0 + 1.2 * rnd()).min(SECONDS - 0.1 - t0), drift: (70.0 + 150.0 * rnd()) * dpi, sway: 1.2 + 1.6 * rnd(), phase: 6.28 * rnd(), rot: -10.0 + 20.0 * rnd(), color: rgb(COLORS[(rnd() * 7.0) as usize % 7]) }
    }).collect()
}
impl Heart {
    /// Posição, escala, giro e opacidade em `now` (segundos). None: ainda não apareceu ou já sumiu.
    fn at(&self, now: f32) -> Option<(Matrix3x2, f32)> {
        let t = (now - self.t0) / self.life;
        if t <= 0.0 || t >= 1.0 { return None; }
        let pop = ease_out_back(smooth(t / 0.22)); // aparece com um leve "pulo"
        let alpha = smooth(t / 0.12) * (1.0 - smooth((t - 0.45) / 0.55)); // entra rápido, some devagar
        let k = self.size / 24.0 * (0.35 + 0.65 * pop) * (1.0 + 0.06 * (now * 6.0 + self.phase).sin());
        let (x, y) = (self.x + (now * self.sway + self.phase).sin() * 14.0, self.y - self.drift * smooth(t));
        let (s, c) = ((now * 1.7 + self.phase).sin() * 12.0 + self.rot).to_radians().sin_cos();
        Some((Matrix3x2 { M11: k * c, M12: k * s, M21: -k * s, M22: k * c, M31: x, M32: y }, alpha))
    }
}
impl Fx {
    fn draw(&self, now: f32) -> windows::core::Result<()> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, self.dib.handle().into());
            let r = self.rt.BindDC(dc, &RECT { left: 0, top: 0, right: self.dib.w as i32, bottom: self.dib.ht as i32 }).and_then(|()| self.paint(now));
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            r
        }
    }
    unsafe fn paint(&self, now: f32) -> windows::core::Result<()> {
        let rt = &self.rt;
        let br = rt.CreateSolidColorBrush(&Color::default(), None)?;
        rt.BeginDraw();
        rt.Clear(Some(&Color::default()));
        for h in &self.hearts {
            let Some((m, a)) = h.at(now) else { continue };
            br.SetColor(&Color { a: a * 0.16, ..h.color }); // brilho suave por trás
            rt.SetTransform(&Matrix3x2 { M11: m.M11 * 1.45, M12: m.M12 * 1.45, M21: m.M21 * 1.45, M22: m.M22 * 1.45, ..m });
            rt.FillGeometry(&self.shape, &br, None);
            br.SetColor(&Color { a: a * 0.92, ..h.color });
            rt.SetTransform(&m);
            rt.FillGeometry(&self.shape, &br, None);
            br.SetColor(&rgba(0xFFFFFF, a * 0.28)); // reflexo no alto
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: -4.5, Y: -4.0 }, radiusX: 2.6, radiusY: 1.8 }, &br);
        }
        rt.SetTransform(&Matrix3x2::identity());
        rt.EndDraw(None, None)
    }
}
fn stop() { if let Some(f) = FX.take() { win::kill_timer(f.wnd, 1); unsafe { let _ = DestroyWindow(f.wnd); } } }
fn frame() {
    let Some(f) = FX.take() else { return }; // sem empréstimo enquanto o Windows atualiza a janela
    let now = ((now_ms() - f.start) / 1000.0) as f32;
    let drawn = f.draw(now);
    if let Err(e) = &drawn { diag_hr!("corações: desenho falhou", e); }
    let more = drawn.is_ok() && now <= SECONDS;
    if more { win::present(f.wnd, &f.dib, f.area.left, f.area.top, 255); }
    FX.set(Some(f));
    if !more { stop(); }
}
impl Window for Fx {
    const CLASS: PCWSTR = w!("DesignThumbsHearts");
    fn message(_: HWND, msg: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_TIMER => { frame(); win::HANDLED }
            WM_NCHITTEST => Some(LRESULT(HTTRANSPARENT as isize)),
            _ => None,
        }
    }
}
fn open(owner: HWND) -> Res<()> {
    unsafe {
        let area = win::monitor_info(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST)).rcMonitor;
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let fac = d2d()?;
        let (shape, rt) = (svg::geometry(&fac, SHAPE, 1.0, -12.0, -12.0, true)?, fac.CreateDCRenderTarget(&target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT))?);
        let dib = Dib::new(w as u32, h as u32).ok_or_else(|| Error::msg("sem memória"))?;
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let wnd = win::create::<Fx>(ex, "", WS_POPUP, Place::new(area.left, area.top, w, h), None)?;
        let start = now_ms();
        FX.set(Some(Fx { wnd, area, start, hearts: scatter(w as f32, h as f32, win::scale(owner), start as u32 | 1), rt, shape, dib }));
        frame();
        let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE);
        win::timer(wnd, 1, 15);
    }
    Ok(())
}
/// Corações por cima do monitor da janela `owner`.
pub fn start(owner: HWND) {
    stop();
    if let Err(e) = open(owner) { vizu_core::diag::note("corações", "a janela não abriu", S_OK, &e.to_string()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn todos_somem_a_tempo() {
        let v = scatter(1920.0, 1080.0, 1.5, 7);
        assert_eq!(v.len(), 70);
        for h in &v {
            assert!(h.t0 + h.life <= SECONDS - 0.09 && h.life > 2.0 - 1e-3 && h.size >= 24.0);
            assert!(h.at(h.t0).is_none() && h.at(SECONDS).is_none());
            let (m, a) = h.at(h.t0 + h.life * 0.4).unwrap();
            assert!(a > 0.99 && m.M32 < h.y);
        }
    }
}
