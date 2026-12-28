//! O painel de visualização (Alt+P), dentro do prevhost.exe. Gera a imagem uma vez, já composta sobre o fundo do painel,
//! e só gera de novo se o painel crescer bastante.
//! Ler uma página pode rodar o laço de mensagens (o PDF do Windows faz isso): nenhum RefCell fica emprestado durante a leitura.
use crate::{guard, my_module, stream_ext, Alive};
use std::{cell::{Cell, RefCell}, ffi::c_void, rc::Rc};
use vizu_core::{dib::Dib, formats, canvas::Canvas, error::Res, ui::{d2d, rgba}};
use windows::{core::{implement, w, Error, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::*, Gdi::*},
    System::{Com::IStream, Ole::*}, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, Shell::{PropertiesSystem::*, *}, WindowsAndMessaging::*}}};
use windows_numerics::{Matrix3x2, Vector2};

const CLASS: PCWSTR = w!("DesignThumbsPreview");

#[implement(IPreviewHandler, IInitializeWithStream, IObjectWithSite, IOleWindow, IPreviewHandlerVisuals)]
pub struct Preview { me: Rc<Pane>, site: RefCell<Option<IUnknown>>, _alive: Alive }
impl Preview {
    pub fn new() -> Self { Self { me: Rc::default(), site: RefCell::new(None), _alive: Alive::new() } }
}
impl Drop for Preview { fn drop(&mut self) { self.me.unload(); } }

/// O que o objeto do COM e a janela dividem. Só na thread do painel.
#[derive(Default)]
struct Pane {
    stream: RefCell<Option<IStream>>, ext: RefCell<String>,
    parent: Cell<Option<HWND>>, wnd: Cell<Option<HWND>>, rect: Cell<RECT>,
    /// Opaco, já composto sobre `bg`.
    bmp: RefCell<Option<Dib>>,
    /// Fundo do painel, 0x00BBGGRR; o padrão é branco.
    bg: Cell<Option<COLORREF>>,
    page: Cell<i32>, pages: Cell<i32>,
    /// -1 seta esquerda, 1 seta direita.
    hot: Cell<i32>,
    /// Onde a imagem foi desenhada: as setas ficam no canto dela.
    img: Cell<RECT>,
    busy: Cell<bool>,
    /// Pediram outra imagem durante uma leitura.
    again: Cell<bool>,
}
fn size(r: RECT) -> (i32, i32) { (r.right - r.left, r.bottom - r.top) }

impl Pane {
    fn background(&self) -> COLORREF { self.bg.get().unwrap_or(COLORREF(0xFF_FFFF)) }
    /// Setas só em documentos de várias páginas: PDF e InDesign.
    fn paged(&self) -> bool { self.pages.get() > 1 && matches!(self.ext.borrow().as_str(), ".pdf" | ".indd" | ".indt") }
    fn redraw(&self) { if let Some(h) = self.wnd.get() { unsafe { let _ = InvalidateRect(Some(h), None, false); } } }

    fn render(&self) {
        if self.busy.replace(true) { return self.again.set(true); }
        struct Free<'a>(&'a Cell<bool>);
        impl Drop for Free<'_> { fn drop(&mut self) { self.0.set(false); } }
        let _free = Free(&self.busy);
        loop {
            self.again.set(false);
            self.render_once();
            if !self.again.get() { return; }
        }
    }
    fn render_once(&self) {
        let (w, h) = size(self.rect.get());
        let want = w.max(h).max(256) as u32;
        if self.bmp.borrow().as_ref().is_some_and(|b| b.w.max(b.ht) * 5 >= want * 4) { return; } // ainda nítido o bastante
        let Some(s) = self.stream.borrow().clone() else { return };
        let (ext, page) = (self.ext.borrow().clone(), self.page.get() as u32);
        let Ok(mut r) = formats::render(&s, &ext, want, page, true) else { return };
        self.pages.set(r.pages as i32);
        let bg = self.background().0.to_be_bytes(); // 0, B, G, R
        for p in r.dib.pixels_mut().chunks_exact_mut(4) { // pré-multiplicado sobre o fundo
            for c in 0..3 { p[c] = p[c].saturating_add((bg[c + 1] as u32 * (255 - p[3] as u32) / 255) as u8); }
        }
        if self.stream.borrow().is_some() { self.bmp.replace(Some(r.dib)); } // Unload durante a leitura: joga fora
    }
    fn go(&self, page: i32) {
        if self.busy.get() { return; } // clique durante a leitura de uma página: ignora
        let p = page.min(self.pages.get() - 1).max(0);
        if p == self.page.replace(p) { return; }
        self.bmp.replace(None);
        self.render();
        self.redraw();
    }

    /// Setas de página: dois círculos discretos no canto inferior direito da imagem.
    fn arrow(&self, dir: i32) -> D2D1_ELLIPSE {
        let (r, m, img) = (12.0, 8.0, self.img.get());
        let right = img.right as f32 - m - r;
        D2D1_ELLIPSE { point: Vector2 { X: if dir > 0 { right } else { right - 2.0 * r - 6.0 }, Y: img.bottom as f32 - m - r }, radiusX: r, radiusY: r }
    }
    fn enabled(&self, dir: i32) -> bool { if dir < 0 { self.page.get() > 0 } else { self.page.get() < self.pages.get() - 1 } }
    fn arrow_at(&self, lp: LPARAM) -> i32 {
        if !self.paged() { return 0; }
        let (x, y) = (lp.0 as i16 as f32, (lp.0 >> 16) as i16 as f32);
        [-1, 1].into_iter().find(|d| { let e = self.arrow(*d); (x - e.point.X).hypot(y - e.point.Y) <= e.radiusX + 4.0 && self.enabled(*d) }).unwrap_or(0)
    }
    fn set_hot(&self, hot: i32) { if self.hot.replace(hot) != hot { self.redraw(); } }

    fn message(&self, h: HWND, m: u32, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match m {
                WM_ERASEBKGND => return Some(LRESULT(1)),
                WM_PAINT => self.paint(h),
                WM_MOUSEMOVE => {
                    self.set_hot(self.arrow_at(lp));
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                }
                WM_MOUSELEAVE => self.set_hot(0),
                WM_SETCURSOR => { SetCursor(LoadCursorW(None, if self.hot.get() != 0 { IDC_HAND } else { IDC_ARROW }).ok()); return Some(LRESULT(1)); }
                WM_LBUTTONUP => { let d = self.arrow_at(lp); if d != 0 { self.go(self.page.get() + d); } }
                _ => return None,
            }
        }
        Some(LRESULT(0))
    }

    fn paint(&self, h: HWND) {
        unsafe {
            let (mut ps, mut rc) = (PAINTSTRUCT::default(), RECT::default());
            let wdc = BeginPaint(h, &mut ps);
            let _ = GetClientRect(h, &mut rc);
            let dc = CreateCompatibleDC(Some(wdc)); // sem piscar
            let buf = CreateCompatibleBitmap(wdc, rc.right, rc.bottom);
            let old = SelectObject(dc, buf.into());
            self.draw(dc, rc);
            let _ = BitBlt(wdc, 0, 0, rc.right, rc.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, old);
            let _ = DeleteObject(buf.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(h, &ps);
        }
    }
    fn draw(&self, dc: HDC, rc: RECT) {
        unsafe {
            let br = CreateSolidBrush(self.background());
            FillRect(dc, &rc, br);
            let _ = DeleteObject(br.into());
            if let Some(b) = &*self.bmp.borrow() {
                let k = ((rc.right - 16) as f64 / b.w as f64).min((rc.bottom - 16) as f64 / b.ht as f64).min(1.0);
                let (w, hh) = (((b.w as f64 * k) as i32).max(1), ((b.ht as f64 * k) as i32).max(1));
                let (x, y) = ((rc.right - w) / 2, (rc.bottom - hh) / 2);
                self.img.set(RECT { left: x, top: y, right: x + w, bottom: y + hh });
                let mem = CreateCompatibleDC(Some(dc));
                let was = SelectObject(mem, b.handle().into());
                SetStretchBltMode(dc, HALFTONE);
                let _ = SetBrushOrgEx(dc, 0, 0, None);
                let _ = StretchBlt(dc, x, y, w, hh, Some(mem), 0, 0, b.w as i32, b.ht as i32, SRCCOPY);
                SelectObject(mem, was);
                let _ = DeleteDC(mem);
            }
            if self.paged() { let _ = self.paint_arrows(dc); }
        }
    }
    /// Setas cinza translúcidas (Direct2D, antisserrilhado), sobre a imagem. Desenhadas à parte e misturadas ao fundo pelo GDI:
    /// o alvo de DC que o C++ usa apaga a imagem no wine.
    unsafe fn paint_arrows(&self, dc: HDC) -> Res<()> {
        const PAD: f32 = 2.0;
        let (l, r) = (self.arrow(-1), self.arrow(1));
        let (x, y) = ((l.point.X - l.radiusX - PAD) as i32, (l.point.Y - l.radiusY - PAD) as i32);
        let c = Canvas::new((r.point.X - l.point.X + 2.0 * (r.radiusX + PAD)) as u32, (2.0 * (l.radiusY + PAD)) as u32)?;
        let rt = &c.rt;
        rt.SetTransform(&Matrix3x2::translation(-x as f32, -y as f32));
        let fill = rt.CreateSolidColorBrush(&rgba(0x6E6E73, 0.55), None)?;
        let white = rt.CreateSolidColorBrush(&rgba(0xFFFFFF, 1.0), None)?;
        let round = d2d()?.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() }, None)?;
        for d in [-1, 1] {
            let (e, on, s) = (self.arrow(d), self.enabled(d), d as f32);
            fill.SetOpacity(if !on { 0.3 } else if self.hot.get() == d { 0.9 } else { 0.6 });
            rt.FillEllipse(&e, &fill);
            let (cx, cy, k) = (e.point.X + s, e.point.Y, 4.2); // < ou >
            white.SetOpacity(if on { 1.0 } else { 0.55 });
            let (back, tip) = (cx - s * k * 0.55, Vector2 { X: cx + s * k * 0.55, Y: cy });
            rt.DrawLine(Vector2 { X: back, Y: cy - k }, tip, &white, 1.8, &round);
            rt.DrawLine(tip, Vector2 { X: back, Y: cy + k }, &white, 1.8, &round);
        }
        let (d, mem) = (c.finish()?, CreateCompatibleDC(Some(dc)));
        let old = SelectObject(mem, d.handle().into());
        let _ = AlphaBlend(dc, x, y, d.w as i32, d.ht as i32, mem, 0, 0, d.w as i32, d.ht as i32, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() });
        SelectObject(mem, old);
        let _ = DeleteDC(mem);
        Ok(())
    }

    fn place(&self, rc: RECT) {
        self.rect.set(rc);
        if self.wnd.get().is_none() { return; }
        self.render();
        let Some(h) = self.wnd.get() else { return }; // fechou durante a leitura
        let (w, ht) = size(self.rect.get());
        unsafe { let _ = SetWindowPos(h, None, rc.left, rc.top, w, ht, SWP_NOZORDER | SWP_NOACTIVATE); }
        self.redraw();
    }
    fn open(self: &Rc<Self>) -> Result<()> {
        let (None, Some(parent)) = (self.wnd.get(), self.parent.get()) else { return Err(E_FAIL.into()) };
        let inst = HINSTANCE(my_module().unwrap_or_default().0);
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: inst, hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: CLASS, ..Default::default() }); // já registrada: segue
            self.render();
            let (rc, (w, h)) = (self.rect.get(), size(self.rect.get()));
            let wnd = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, None, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, rc.left, rc.top, w, h, Some(parent), None, Some(inst), None)?;
            SetWindowLongPtrW(wnd, GWLP_USERDATA, Rc::into_raw(self.clone()) as isize); // a janela tem a sua parte; WM_NCDESTROY devolve
            self.wnd.set(Some(wnd));
        }
        self.redraw();
        if self.bmp.borrow().is_some() { Ok(()) } else { Err(E_FAIL.into()) }
    }
    fn unload(&self) {
        if let Some(h) = self.wnd.take() { unsafe { let _ = DestroyWindow(h); } }
        self.bmp.replace(None);
        self.stream.replace(None);
    }
}

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Pane;
    if p.is_null() { return DefWindowProcW(h, m, wp, lp); }
    if m == WM_NCDESTROY { SetWindowLongPtrW(h, GWLP_USERDATA, 0); drop(Rc::from_raw(p)); return DefWindowProcW(h, m, wp, lp); }
    Rc::increment_strong_count(p); // a mensagem pode acabar fechando a janela e o painel
    let me = Rc::from_raw(p);
    match guard(|| Ok(me.message(h, m, lp))) {
        Ok(Some(r)) => r,
        r => { if r.is_err() && m == WM_PAINT { let _ = ValidateRect(Some(h), None); } DefWindowProcW(h, m, wp, lp) }
    }
}

fn no() -> Error { Error::from_hresult(S_FALSE) }
fn rect_of(p: *const RECT) -> Result<RECT> { unsafe { p.as_ref() }.copied().ok_or_else(|| E_POINTER.into()) }

impl IInitializeWithStream_Impl for Preview_Impl {
    fn Initialize(&self, s: Ref<IStream>, _mode: u32) -> Result<()> {
        guard(|| {
            if self.me.stream.borrow().is_some() { return Err(HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0).into()); }
            let s = s.ok()?.clone();
            self.me.ext.replace(stream_ext(&s));
            self.me.pages.set(1);
            self.me.stream.replace(Some(s));
            Ok(())
        })
    }
}
impl IPreviewHandler_Impl for Preview_Impl {
    fn SetWindow(&self, hwnd: HWND, prc: *const RECT) -> Result<()> {
        guard(|| {
            let rc = rect_of(prc)?;
            self.me.parent.set(Some(hwnd));
            if let Some(h) = self.me.wnd.get() { unsafe { let _ = SetParent(h, Some(hwnd)); } }
            self.me.place(rc);
            Ok(())
        })
    }
    fn SetRect(&self, prc: *const RECT) -> Result<()> { guard(|| { self.me.place(rect_of(prc)?); Ok(()) }) }
    fn DoPreview(&self) -> Result<()> { guard(|| self.me.open()) }
    fn Unload(&self) -> Result<()> { guard(|| { self.me.unload(); Ok(()) }) }
    fn SetFocus(&self) -> Result<()> { Err(no()) }
    fn QueryFocus(&self) -> Result<HWND> { Ok(unsafe { GetFocus() }) }
    fn TranslateAccelerator(&self, _m: *const MSG) -> Result<()> { Err(no()) }
}
impl IObjectWithSite_Impl for Preview_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> { let old = self.site.replace(site.clone()); drop(old); Ok(()) }
    fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        unsafe { *out = std::ptr::null_mut(); }
        let site = self.site.borrow().clone().ok_or(E_FAIL)?;
        unsafe { site.query(iid, out) }.ok()
    }
}
impl IOleWindow_Impl for Preview_Impl {
    fn GetWindow(&self) -> Result<HWND> { self.me.wnd.get().ok_or_else(|| E_FAIL.into()) }
    fn ContextSensitiveHelp(&self, _enter: BOOL) -> Result<()> { Err(E_NOTIMPL.into()) }
}
/// O fundo segue o tema do Explorer.
impl IPreviewHandlerVisuals_Impl for Preview_Impl {
    fn SetBackgroundColor(&self, c: COLORREF) -> Result<()> {
        guard(|| {
            self.me.bg.set(Some(c));
            self.me.bmp.replace(None);
            if self.me.wnd.get().is_some() { self.me.render(); self.me.redraw(); }
            Ok(())
        })
    }
    fn SetFont(&self, _f: *const LOGFONTW) -> Result<()> { Ok(()) }
    fn SetTextColor(&self, _c: COLORREF) -> Result<()> { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn picture(p: &Pane) -> Dib {
        let d = Dib::new(300, 300).unwrap();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, d.handle().into());
            p.draw(dc, p.rect.get());
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
        }
        d
    }
    fn pixel(d: &Dib, x: i32, y: i32) -> [u8; 3] { d.pixels()[(y * 300 + x) as usize * 4..][..3].try_into().unwrap() }

    /// A janela, as setas e a contagem de referências, com a imagem já pronta (os leitores são de vizu_core::formats).
    #[test]
    fn painel_com_paginas() {
        let _com = vizu_core::win::Com::sta();
        unsafe {
            let parent = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 300, 300, None, None, None, None).unwrap();
            let me = Rc::new(Pane::default());
            assert!(me.open().is_err()); // sem SetWindow
            me.parent.set(Some(parent));
            me.rect.set(RECT { left: 0, top: 0, right: 300, bottom: 300 });
            let mut d = Dib::new(260, 260).unwrap();
            d.pixels_mut().chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 255, 255]));
            me.bmp.replace(Some(d));
            me.ext.replace(".pdf".into());
            me.pages.set(3);
            me.bg.set(Some(COLORREF(0x00_FF00)));
            me.open().unwrap();
            assert!(me.open().is_err()); // já aberta
            assert_eq!(Rc::strong_count(&me), 2);
            let h = me.wnd.get().unwrap();
            let _ = UpdateWindow(h);
            let pic = picture(&me);
            assert_eq!((pixel(&pic, 2, 2), pixel(&pic, 150, 150)), ([0, 255, 0], [0, 0, 255])); // fundo e imagem
            assert_eq!(me.img.get(), RECT { left: 20, top: 20, right: 280, bottom: 280 });
            let e = me.arrow(1);
            assert_ne!(pixel(&pic, e.point.X as i32 - 7, e.point.Y as i32), [0, 0, 255]); // a seta foi desenhada
            let at = |d: i32| { let e = me.arrow(d); LPARAM((e.point.Y as isize) << 16 | e.point.X as isize) };
            assert_eq!((me.arrow_at(at(-1)), me.arrow_at(at(1)), me.arrow_at(LPARAM(0))), (0, 1, 0)); // na primeira página não dá para voltar
            SendMessageW(h, WM_LBUTTONUP, None, Some(at(1)));
            assert_eq!((me.page.get(), me.arrow_at(at(-1))), (1, -1));
            me.busy.set(true);
            me.go(2);
            assert_eq!(me.page.get(), 1); // lendo: ignora o clique
            me.busy.set(false);
            me.go(99);
            assert_eq!(me.page.get(), 2);
            me.unload();
            assert_eq!(Rc::strong_count(&me), 1); // a janela devolveu a parte dela
            assert!(!IsWindow(Some(h)).as_bool());
            let _ = DestroyWindow(parent);
        }
    }
}
