// surface.rs - superfície Direct2D de uma janela (com transparência), vidro do DWM e halos do fundo.
use super::{neon_color, rgba, Theme};
use crate::diag_hr;
use std::{cell::RefCell, ffi::c_void};
use windows::{core::{s, Result, BOOL}, Win32::{
    Foundation::*, Graphics::{Direct2D::{Common::*, *}, Dwm::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM}, UI::{Controls::MARGINS, WindowsAndMessaging::GetClientRect}}};
use windows_numerics::Vector2;

pub(crate) const PBGRA: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
/// Trabalha em pixels: 96 DPI fixo.
pub fn target_props(kind: D2D1_RENDER_TARGET_TYPE) -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES { r#type: kind, pixelFormat: PBGRA, dpiX: 96.0, dpiY: 96.0, ..Default::default() }
}

thread_local! { static D2D: RefCell<Option<ID2D1Factory>> = const { RefCell::new(None) }; }
/// O factory do Direct2D desta thread (SINGLE_THREADED: não passe objetos dele para outra thread).
pub fn d2d() -> Result<ID2D1Factory> {
    if let Some(f) = D2D.with_borrow(Clone::clone) { return Ok(f); }
    let f: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
    D2D.set(Some(f.clone()));
    Ok(f)
}
/// Solta o factory desta thread (chamado pelo `Com` mais de fora).
pub(crate) fn release_thread() { drop(D2D.take()); }

#[derive(Default)]
pub struct Surface { rt: Option<ID2D1HwndRenderTarget> }
impl Surface {
    /// Começa o desenho. None: o Direct2D não abriu a janela (já registrado no erros.log).
    pub fn begin(&mut self, h: HWND) -> Option<ID2D1RenderTarget> {
        unsafe {
            if self.rt.is_none() {
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: h, pixelSize: D2D_SIZE_U { width: rc.right as u32, height: rc.bottom as u32 }, ..Default::default() };
                match d2d().and_then(|f| f.CreateHwndRenderTarget(&target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT), &hp)) {
                    Ok(rt) => { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); self.rt = Some(rt); } // ClearType não funciona sobre transparência
                    Err(e) => { diag_hr!("janela sem Direct2D", e); return None; }
                }
            }
            let rt = self.rt.as_ref()?;
            rt.BeginDraw();
            Some(rt.clone().into())
        }
    }
    /// false: recurso perdido; solte os bitmaps criados nesta superfície e peça outro desenho.
    #[must_use]
    pub fn end(&mut self) -> bool {
        let Some(rt) = &self.rt else { return true };
        match unsafe { rt.EndDraw(None, None) } {
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => { self.rt = None; false }
            Err(e) => { diag_hr!("desenho falhou", e); true }
            Ok(()) => true,
        }
    }
    pub fn resize(&self, w: u32, h: u32) { if let Some(rt) = &self.rt { unsafe { let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h }); } } }
    pub fn release(&mut self) { self.rt = None; }
}

/// Fundo de vidro: halos suaves de luz (no Crispy, laranja em cima à esquerda e azulado embaixo à direita).
pub fn backdrop(rt: &ID2D1RenderTarget, th: &Theme, w: f32, h: f32) {
    if th.classic { return; } // Vizu Classic: fundo chapado
    let m = w.max(h);
    let k = if th.glass { 0.6 } else { 1.0 }; // mais fortes sem o vidro do DWM
    let d = th.dark;
    let halos: &[(f32, f32, f32, u32, f32)] = if th.neon {
        &[(w * 0.08, h * 0.02, m * 0.60, neon_color(), 0.20 * k), (w * 0.95, h, m * 0.55, 0x3A5BFF, 0.12 * k)]
    } else {
        &[(w * 0.05, 0.0, m * 0.55, if d { 0x5A5A62 } else { 0xFFFFFF }, if d { 0.16 } else { 0.55 }),
          (w, h * 1.05, m * 0.55, if d { 0x3A3A40 } else { 0xD0D4DC }, if d { 0.14 } else { 0.35 }),
          (w * 0.85, h * 0.1, m * 0.30, th.glow, if d { 0.04 } else { 0.10 })]
    };
    const STEPS: i32 = 24; // anéis concêntricos com pouca opacidade = degradê radial suave
    for &(x, y, r, c, a) in halos {
        let Ok(b) = (unsafe { rt.CreateSolidColorBrush(&rgba(c, a / STEPS as f32 * 1.6), None) }) else { continue };
        for i in (1..=STEPS).rev() {
            let r = r * i as f32 / STEPS as f32;
            unsafe { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, &b); }
        }
    }
}

/// Desfoque "acrylic" atrás da janela (vale mesmo com ela inativa), cantos do Windows 11 e barra escura. false: indisponível.
pub fn enable_glass(h: HWND, dark: bool) -> bool {
    #[repr(C)] struct AccentPolicy { state: i32, flags: i32, color: u32, anim: i32 }
    #[repr(C)] struct CompositionData { attrib: i32, data: *mut c_void, size: usize }
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(h, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        // 33: cantos (2 = redondos); 20: modo escuro; 38: 3 = acrílico do Windows 11 22H2+. Ignorados nas versões antigas.
        for (attr, v) in [(33, 2u32), (20, dark as u32), (38, 3)] { let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(attr), &v as *const _ as _, 4); }
        let Some(set) = crate::win::proc::<SetWca>("user32.dll", s!("SetWindowCompositionAttribute")) else { return false };
        let mut ap = AccentPolicy { state: 4 /* ACRYLICBLURBEHIND */, flags: 0, color: 0x0100_0000, anim: 0 };
        set(h, &mut CompositionData { attrib: 19 /* WCA_ACCENT_POLICY */, data: &mut ap as *mut _ as _, size: size_of::<AccentPolicy>() }).as_bool()
    }
}
