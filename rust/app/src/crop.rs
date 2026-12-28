// crop.rs - editor de recorte (VizuCrop): uma imagem por vez, com as proporções prontas. No fim, cada arquivo sai com o seu recorte.
use crate::{app, batches::{self, Batch}, win::{self, Place, Window, HANDLED}};
use std::{cell::{Cell, RefCell}, path::PathBuf};
use vizu_core::{convert, dib::Dib, error::Res, i18n::t, jobs::Action, ops::Edit, text::name_of, ui::{enable_glass, hit, rect, rgba, target_props, Painter, Rect, Surface, LEFT, NORMAL, RIGHT, SEMI_BOLD}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Gdi::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const APPLY: i32 = 2;
const SKIP: i32 = 3;
const ASPECT0: i32 = 10;
const ASPECTS: [f32; 6] = [0.0, 1.0, 4.0 / 5.0, 3.0 / 2.0, 16.0 / 9.0, 9.0 / 16.0]; // 0 = livre

/// O que o mouse segura. Os cantos dizem se mexem no lado direito e no de baixo.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab { Move, Corner { right: bool, bottom: bool } }
struct State {
    surf: Surface, gpu: Option<ID2D1Bitmap>, dib: Option<Dib>,
    files: Vec<PathBuf>, index: usize, done: Vec<(PathBuf, Edit)>,
    /// Recorte normalizado (0 a 1) e a proporção escolhida.
    sel: Rect, aspect: usize,
    drag: Option<(Grab, POINT, Rect)>,
    /// Onde a imagem está na janela.
    img: Rect, hot: i32, hits: Vec<(i32, Rect)>,
}
impl Default for State {
    fn default() -> Self { Self { surf: Surface::default(), gpu: None, dib: None, files: vec![], index: 0, done: vec![], sel: rect(0.1, 0.1, 0.9, 0.9), aspect: 0, drag: None, img: Rect::default(), hot: 0, hits: vec![] } }
}
thread_local! {
    static ST: RefCell<State> = RefCell::default();
    static WND: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Ajusta o recorte à proporção `a` (já em coordenadas normalizadas), pelo centro, sem sair da imagem.
fn fit_aspect(r: Rect, a: f32) -> Rect {
    let (mut w, mut h) = (r.right - r.left, r.bottom - r.top);
    if w / h > a { w = h * a; } else { h = w / a; }
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    let mut r = rect(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
    if r.left < 0.0 { r.right -= r.left; r.left = 0.0; }
    if r.top < 0.0 { r.bottom -= r.top; r.top = 0.0; }
    if r.right > 1.0 { r.left -= r.right - 1.0; r.right = 1.0; }
    if r.bottom > 1.0 { r.top -= r.bottom - 1.0; r.bottom = 1.0; }
    r
}
/// Recorte depois de arrastar (dx, dy). `a`: proporção normalizada, mantida a partir do canto oposto; se não couber, fica como estava (`now`).
fn drag(g: Grab, start: Rect, now: Rect, dx: f32, dy: f32, a: Option<f32>) -> Rect {
    let mut r = start;
    match g {
        Grab::Move => {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            r.left = (r.left + dx).min(1.0 - w).max(0.0); r.top = (r.top + dy).min(1.0 - h).max(0.0);
            r.right = r.left + w; r.bottom = r.top + h;
        }
        Grab::Corner { right, bottom } => {
            if right { r.right = (r.right + dx).max(r.left + 0.02).min(1.0); } else { r.left = (r.left + dx).min(r.right - 0.02).max(0.0); }
            if bottom { r.bottom = (r.bottom + dy).max(r.top + 0.02).min(1.0); } else { r.top = (r.top + dy).min(r.bottom - 0.02).max(0.0); }
            if let Some(a) = a {
                let h = (r.right - r.left) / a;
                if bottom { r.bottom = r.top + h; } else { r.top = r.bottom - h; }
                if r.top < 0.0 || r.bottom > 1.0 { return now; }
            }
        }
    }
    r
}
impl State {
    fn norm_aspect(&self) -> Option<f32> { (self.aspect != 0).then(|| ASPECTS[self.aspect] * (self.img.bottom - self.img.top) / (self.img.right - self.img.left)) }
    fn apply_aspect(&mut self) { if let (Some(a), Some(_)) = (self.norm_aspect(), &self.dib) { if a.is_finite() && a > 0.0 { self.sel = fit_aspect(self.sel, a); } } }
    /// Recorte em pixels da janela.
    fn sel_px(&self) -> Rect {
        let (i, s, w, h) = (&self.img, &self.sel, self.img.right - self.img.left, self.img.bottom - self.img.top);
        rect(i.left + s.left * w, i.top + s.top * h, i.left + s.right * w, i.top + s.bottom * h)
    }
    fn grab(&self, p: POINT) -> Option<Grab> {
        let (c, x, y) = (self.sel_px(), p.x as f32, p.y as f32);
        let near = |a: f32, b: f32| (x - a).abs() < 14.0 && (y - b).abs() < 14.0;
        for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
            if near(if right { c.right } else { c.left }, if bottom { c.bottom } else { c.top }) { return Some(Grab::Corner { right, bottom }); }
        }
        (x > c.left && x < c.right && y > c.top && y < c.bottom).then_some(Grab::Move)
    }
    fn at(&self, p: POINT) -> i32 { self.hits.iter().rev().find(|e| hit(&e.1, p)).map_or(0, |e| e.0) }
}
/// Abre a imagem atual; as que não abrem são puladas. O decodificador roda fora do empréstimo (pode bombear mensagens).
fn load() -> Res<bool> {
    ST.with_borrow_mut(|s| (s.gpu, s.dib, s.sel) = (None, None, rect(0.1, 0.1, 0.9, 0.9)));
    let mut last = Ok(false);
    while let Some(f) = ST.with_borrow(|s| s.files.get(s.index).cloned()) {
        match convert::render_file(&f, 2048, 0) {
            Ok(r) => { ST.with_borrow_mut(|s| s.dib = Some(r.dib)); last = Ok(true); break; }
            Err(e) => { last = Err(e); ST.with_borrow_mut(|s| s.index += 1); }
        }
    }
    if let Some(h) = WND.get() { win::invalidate(h); }
    last
}
fn next(apply: bool) {
    let more = ST.with_borrow_mut(|s| {
        if s.index >= s.files.len() { return false; }
        if apply { let e = Edit { crop: Some([s.sel.left.max(0.0), s.sel.top.max(0.0), s.sel.right.min(1.0), s.sel.bottom.min(1.0)]), ..Default::default() }; s.done.push((s.files[s.index].clone(), e)); }
        s.index += 1;
        s.index < s.files.len()
    });
    if more && load().unwrap_or(false) { return ST.with_borrow_mut(State::apply_aspect); }
    // terminou: executa os recortes, cada arquivo com o seu
    let list = ST.with_borrow_mut(|s| std::mem::take(&mut s.done)).into_iter().map(|(f, edit)| {
        let mut job = batches::base_job();
        (job.action, job.edit, job.suffix) = (Action::EditSame, edit, t("(recorte)", "(cropped)", "(recorte)").into());
        Batch { files: vec![f], job }
    }).collect::<Vec<_>>();
    if let Some(h) = WND.get() { unsafe { let _ = DestroyWindow(h); } }
    if !list.is_empty() { batches::start(list, t("Recortando", "Cropping", "Recortando")); }
}

fn paint(h: HWND, st: &mut State) {
    let Some(rt) = st.surf.begin(h) else { return };
    let (s, sz, th) = (win::scale(h), unsafe { rt.GetSize() }, app::theme());
    unsafe { rt.Clear(Some(&th.tint)); }
    st.hits.clear();
    if let Ok(mut p) = Painter::new(&rt, &th, s) {
        let name = st.files.get(st.index.min(st.files.len().saturating_sub(1))).map(|f| name_of(f)).unwrap_or_default();
        p.text(&format!("{}  ·  {name}", t("Recortar", "Crop", "Recortar")), rect(20.0 * s, 12.0 * s, sz.width - 140.0 * s, 40.0 * s), 14.0, th.text, SEMI_BOLD, LEFT);
        p.text(&format!("{} / {}", st.index + 1, st.files.len()), rect(sz.width - 140.0 * s, 12.0 * s, sz.width - 20.0 * s, 40.0 * s), 12.0, th.text2, NORMAL, RIGHT);
        if let (None, Some(d)) = (&st.gpu, &st.dib) {
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: target_props(D2D1_RENDER_TARGET_TYPE_DEFAULT).pixelFormat, dpiX: 96.0, dpiY: 96.0 };
            st.gpu = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: d.w, height: d.ht }, Some(d.pixels().as_ptr() as _), d.stride() as u32, &props) }.ok();
        }
        let area = rect(20.0 * s, 52.0 * s, sz.width - 20.0 * s, sz.height - 70.0 * s);
        if let Some(g) = &st.gpu {
            let b = unsafe { g.GetSize() };
            let k = ((area.right - area.left) / b.width).min((area.bottom - area.top) / b.height);
            let (w, hh, cx, cy) = (b.width * k, b.height * k, (area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
            let i = rect(cx - w / 2.0, cy - hh / 2.0, cx + w / 2.0, cy + hh / 2.0);
            st.img = i;
            unsafe { rt.DrawBitmap(g, Some(&i), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            let (c, dim, white) = (st.sel_px(), rgba(0, 0.55), rgba(0xFFFFFF, 0.95));
            unsafe {
                if let Some(d) = p.brush(dim) { for q in [rect(i.left, i.top, i.right, c.top), rect(i.left, c.bottom, i.right, i.bottom), rect(i.left, c.top, c.left, c.bottom), rect(c.right, c.top, i.right, c.bottom)] { rt.FillRectangle(&q, &d); } }
                if let Some(b) = p.brush(white) { rt.DrawRectangle(&c, &b, 1.5 * s, None); }
            }
            for n in 1..3 { // regra dos terços
                let (x, y, third) = (c.left + (c.right - c.left) * n as f32 / 3.0, c.top + (c.bottom - c.top) * n as f32 / 3.0, rgba(0xFFFFFF, 0.95 * 0.35));
                p.line(x, c.top, x, c.bottom, third, 1.0); p.line(c.left, y, c.right, y, third, 1.0);
            }
            for (x, y) in [(c.left, c.top), (c.right, c.top), (c.left, c.bottom), (c.right, c.bottom)] { p.circle(x, y, 7.0 * s, white); }
        }
        let (by, hot) = (sz.height - 52.0 * s, st.hot);
        let seg = rect(20.0 * s, by, 400.0 * s, by + 34.0 * s);
        let parts = p.segmented(seg, &[t("Livre", "Free", "Libre"), "1:1", "4:5", "3:2", "16:9", "9:16"], Some(st.aspect), (ASPECT0..ASPECT0 + 6).contains(&hot).then(|| (hot - ASPECT0) as usize), 0);
        st.hits.extend(parts.into_iter().zip(ASPECT0..).map(|(r, i)| (i, r)));
        let ok = rect(sz.width - 140.0 * s, by, sz.width - 20.0 * s, by + 34.0 * s);
        let skip = rect(ok.left - 110.0 * s, by, ok.left - 10.0 * s, by + 34.0 * s);
        st.hits.extend([(APPLY, ok), (SKIP, skip)]);
        p.pill(ok, t("Aplicar", "Apply", "Aplicar"), hot == APPLY, true, 0);
        p.pill(skip, t("Pular", "Skip", "Omitir"), hot == SKIP, false, 0);
        p.stroke(rect(0.0, 0.0, sz.width, sz.height), 8.0 * s, th.stroke, 1.0);
    }
    if !st.surf.end() { st.gpu = None; }
}

struct Crop;
impl Window for Crop {
    const CLASS: PCWSTR = w!("VizuCrop");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let client = || { let mut p = win::point(lp); unsafe { let _ = ScreenToClient(h, &mut p); } p };
        match m {
            WM_NCHITTEST => return Some(LRESULT(if (client().y as f32) < 46.0 * win::scale(h) { HTCAPTION } else { HTCLIENT } as isize)),
            WM_LBUTTONDOWN => {
                let p = win::point(lp);
                if ST.with_borrow_mut(|s| { s.drag = if s.at(p) != 0 { None } else { s.grab(p).map(|g| (g, p, s.sel)) }; s.drag.is_some() }) { unsafe { SetCapture(h); } }
            }
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                let redraw = ST.with_borrow_mut(|s| match s.drag {
                    Some((g, from, start)) => {
                        let (w, hh) = (s.img.right - s.img.left, s.img.bottom - s.img.top);
                        s.sel = drag(g, start, s.sel, (p.x - from.x) as f32 / w, (p.y - from.y) as f32 / hh, s.norm_aspect());
                        true
                    }
                    None => { let hot = s.at(p); std::mem::replace(&mut s.hot, hot) != hot }
                });
                if redraw { win::invalidate(h); }
            }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => {
                let mut p = win::cursor();
                unsafe { let _ = ScreenToClient(h, &mut p); }
                let (hot, g) = ST.with_borrow(|s| (s.hot, s.drag.map(|d| d.0).or_else(|| s.grab(p))));
                win::set_cursor(if hot != 0 { IDC_HAND } else { match g { None => IDC_ARROW, Some(Grab::Move) => IDC_SIZEALL, Some(Grab::Corner { right, bottom }) => if right == bottom { IDC_SIZENWSE } else { IDC_SIZENESW } } });
                return Some(LRESULT(1));
            }
            WM_LBUTTONUP => {
                if ST.with_borrow_mut(|s| s.drag.take()).is_some() { unsafe { let _ = ReleaseCapture(); } return HANDLED; }
                match ST.with_borrow(|s| s.at(win::point(lp))) {
                    id @ ASPECT0..=15 => { ST.with_borrow_mut(|s| { s.aspect = (id - ASPECT0) as usize; s.apply_aspect(); }); win::invalidate(h); }
                    APPLY => next(true),
                    SKIP => next(false),
                    _ => {}
                }
            }
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) { VK_ESCAPE => unsafe { let _ = DestroyWindow(h); }, VK_RETURN => next(true), _ => {} },
            WM_SIZE => ST.with_borrow(|s| s.surf.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || ST.with_borrow_mut(|s| paint(h, s))),
            WM_DESTROY => { WND.set(None); ST.with_borrow_mut(|s| { s.surf.release(); (s.gpu, s.dib) = (None, None); }); }
            _ => return None,
        }
        HANDLED
    }
}

/// Recorte de batches::files(), uma imagem por vez. Nenhuma abriu: volta o erro da última.
pub fn open() -> Res<()> {
    if let Some(h) = WND.get() { unsafe { let _ = DestroyWindow(h); } }
    ST.with_borrow_mut(|s| *s = State { files: batches::files(), ..Default::default() });
    if !load()? { return Ok(()); }
    let r = win::monitor_info(unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) }).rcWork;
    let (ww, wh) = (r.right - r.left, r.bottom - r.top);
    let (w, hh) = ((ww as f64 * 0.7) as i32, (wh as f64 * 0.8) as i32);
    let h = win::create::<Crop>(WS_EX_APPWINDOW, t("Vizu — Recortar", "Vizu — Crop", "Vizu — Recortar"), WS_POPUP, Place::new(r.left + (ww - w) / 2, r.top + (wh - hh) / 2, w, hh), None)?;
    WND.set(Some(h));
    enable_glass(h, app::theme().dark);
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: Rect, b: Rect) { for (x, y) in [(a.left, b.left), (a.top, b.top), (a.right, b.right), (a.bottom, b.bottom)] { assert!((x - y).abs() < 1e-4, "{a:?} {b:?}"); } }
    #[test]
    fn proporcao_pelo_centro_sem_sair() {
        near(fit_aspect(rect(0.1, 0.1, 0.9, 0.9), 0.5), rect(0.3, 0.1, 0.7, 0.9));
        near(fit_aspect(rect(0.1, 0.1, 0.9, 0.9), 2.0), rect(0.1, 0.3, 0.9, 0.7));
    }
    #[test]
    fn arrastar_dentro_da_imagem() {
        let r = rect(0.2, 0.2, 0.6, 0.6);
        near(drag(Grab::Move, r, r, 9.0, -9.0, None), rect(0.6, 0.0, 1.0, 0.4));
        near(drag(Grab::Corner { right: false, bottom: false }, r, r, 9.0, 9.0, None), rect(0.58, 0.58, 0.6, 0.6)); // nunca some
        near(drag(Grab::Corner { right: true, bottom: true }, r, r, 9.0, 9.0, None), rect(0.2, 0.2, 1.0, 1.0));
        near(drag(Grab::Corner { right: true, bottom: false }, r, r, 0.1, 0.0, Some(1.0)), rect(0.2, 0.1, 0.7, 0.6)); // proporção a partir do canto oposto
        near(drag(Grab::Corner { right: true, bottom: false }, r, r, 0.4, 0.0, Some(1.0)), r); // não cabe: fica como estava
    }
}
