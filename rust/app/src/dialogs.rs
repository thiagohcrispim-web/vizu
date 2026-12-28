// dialogs.rs - Redimensionar e Extrair páginas (VizuDialog).
use crate::{app, batches, win::{self, Place, Window, HANDLED}};
use std::cell::{Cell, RefCell};
use vizu_core::{error::Res, i18n::t, jobs::Action, ops::Format, ui::{enable_glass, hit, rect, rgb, Painter, Rect, Surface, BOLD, LEFT, NORMAL}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::{EM_SETSEL, WM_MOUSELEAVE}, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode { #[default] Resize, Pages }
const CHOICES: [u32; 8] = [25, 50, 75, 1080, 1600, 1920, 2048, 3840]; // até 100: porcentagem; acima: maior lado em px
const CANCEL: i32 = 1;
const EXTRACT: i32 = 2;
const FORMAT0: i32 = 10; // manter, JPG, PNG e WEBP
const SIZE0: i32 = 20;

#[derive(Default)]
struct State { mode: Mode, format: usize, hot: i32, hits: Vec<(i32, Rect)>, surf: Surface }
thread_local! {
    static ST: RefCell<State> = RefCell::default();
    static WND: Cell<Option<HWND>> = const { Cell::new(None) };
    static EDIT: Cell<Option<(HWND, HFONT)>> = const { Cell::new(None) };
    static BRUSH: Cell<Option<HBRUSH>> = const { Cell::new(None) };
}
fn close() { if let Some(h) = WND.get() { unsafe { let _ = DestroyWindow(h); } } }

fn action(id: i32) {
    let (mode, format) = ST.with_borrow(|s| (s.mode, s.format));
    match (mode, id) {
        (_, CANCEL) => close(),
        (Mode::Resize, FORMAT0..=13) => { ST.with_borrow_mut(|s| s.format = (id - FORMAT0) as usize); if let Some(h) = WND.get() { win::invalidate(h); } }
        (Mode::Resize, SIZE0..=27) => {
            let (v, mut j) = (CHOICES[(id - SIZE0) as usize], batches::base_job());
            if v <= 100 { j.edit.scale_pct = v; j.suffix = format!("({v}%)"); } else { (j.edit.max_w, j.edit.max_h) = (v, v); j.suffix = format!("({v}px)"); }
            if format == 0 { j.action = Action::EditSame; } else { j.format = [Format::Jpg, Format::Png, Format::Webp][format - 1]; }
            close();
            batches::start_one(batches::files(), j, t("Redimensionando", "Resizing", "Redimensionando"));
        }
        (Mode::Pages, EXTRACT) => {
            let mut b = [0u16; 256];
            let n = EDIT.get().map_or(0, |e| unsafe { GetWindowTextW(e.0, &mut b) }) as usize;
            let mut j = batches::base_job();
            j.action = Action::PdfExtract;
            j.pages = String::from_utf16_lossy(&b[..n]);
            j.suffix = format!("(p{})", j.pages.replace(',', "_"));
            close();
            batches::start_one(batches::files(), j, t("Extraindo páginas", "Extracting pages", "Extrayendo páginas"));
        }
        _ => {}
    }
}

/// Caixa de texto das páginas, com a caixa arredondada em volta.
fn edit_box(w: f32, s: f32) -> Rect { rect(24.0 * s, 112.0 * s, w - 154.0 * s, 148.0 * s) }
fn paint(h: HWND, st: &mut State) {
    let Some(rt) = st.surf.begin(h) else { return };
    let (s, sz, th, files) = (win::scale(h), unsafe { rt.GetSize() }, app::theme(), batches::files().len());
    unsafe { rt.Clear(Some(&th.tint)); }
    st.hits.clear();
    if let Ok(mut p) = Painter::new(&rt, &th, s) {
        let (x, w, mut y, hot) = (24.0 * s, sz.width - 48.0 * s, 22.0 * s, st.hot);
        let mut add = |id, r| { st.hits.push((id, r)); hot == id };
        p.text(if st.mode == Mode::Resize { t("Redimensionar", "Resize", "Redimensionar") } else { t("Extrair páginas", "Extract pages", "Extraer páginas") }, rect(x, y, x + w, y + 28.0 * s), 18.0, th.text, BOLD, LEFT);
        p.text(&format!("{files}{}", if files == 1 { t(" arquivo", " file", " archivo") } else { t(" arquivos", " files", " archivos") }), rect(x, y + 28.0 * s, x + w, y + 46.0 * s), 12.0, th.text2, NORMAL, LEFT);
        y += 62.0 * s;
        if st.mode == Mode::Resize {
            let (bw, bh) = ((w - 24.0 * s) / 4.0, 38.0 * s);
            for (i, v) in CHOICES.into_iter().enumerate() {
                let (bx, by) = (x + (i % 4) as f32 * (bw + 8.0 * s), y + (i / 4) as f32 * (bh + 8.0 * s));
                let r = rect(bx, by, bx + bw, by + bh);
                let hh = add(SIZE0 + i as i32, r);
                p.pill(r, &format!("{v}{}", if v <= 100 { "%" } else { " px" }), hh, false, 0);
            }
            y += 2.0 * (bh + 8.0 * s) + 10.0 * s;
            p.text(t("Formato", "Format", "Formato"), rect(x, y, x + 120.0 * s, y + 32.0 * s), 13.0, th.text, NORMAL, LEFT);
            let seg = rect(x + w - 280.0 * s, y, x + w, y + 32.0 * s);
            let parts = p.segmented(seg, &[t("Manter", "Keep", "Mantener"), "JPG", "PNG", "WEBP"], Some(st.format), (FORMAT0..FORMAT0 + 4).contains(&hot).then(|| (hot - FORMAT0) as usize), 0);
            for (i, r) in parts.into_iter().enumerate() { add(FORMAT0 + i as i32, r); }
            y += 48.0 * s;
            p.text(t("Porcentagem reduz/amplia; px limita o maior lado.", "Percent scales; px limits the longest side.", "Porcentaje escala; px limita el lado mayor."), rect(x, y, x + w, y + 18.0 * s), 11.0, th.text2, NORMAL, LEFT);
        } else {
            p.text(t("Exemplos: 1-3   ·   2, 5, 9   ·   4-", "Examples: 1-3   ·   2, 5, 9   ·   4-", "Ejemplos: 1-3   ·   2, 5, 9   ·   4-"), rect(x, y, x + w, y + 20.0 * s), 12.0, th.text2, NORMAL, LEFT);
            let b = edit_box(sz.width, s);
            p.fill(b, 10.0 * s, rgb(edit_color(th.dark)));
            p.stroke(b, 10.0 * s, th.stroke, 1.0);
            let go = rect(x + w - 120.0 * s, b.top, x + w, b.bottom);
            let hh = add(EXTRACT, go);
            p.pill(go, t("Extrair", "Extract", "Extraer"), hh, true, 0);
        }
        let cancel = rect(sz.width - 134.0 * s, sz.height - 52.0 * s, sz.width - 24.0 * s, sz.height - 18.0 * s);
        let hh = add(CANCEL, cancel);
        p.pill(cancel, t("Cancelar", "Cancel", "Cancelar"), hh, false, 0);
        p.stroke(rect(0.0, 0.0, sz.width, sz.height), 8.0 * s, th.stroke, 1.0);
    }
    let _ = st.surf.end();
}
fn edit_color(dark: bool) -> u32 { if dark { 0x2C2C2E } else { 0xFFFFFF } }
fn at(p: POINT) -> i32 { ST.with_borrow(|s| s.hits.iter().rev().find(|e| hit(&e.1, p)).map_or(0, |e| e.0)) }
fn set_hot(h: HWND, id: i32) { if ST.with_borrow_mut(|s| std::mem::replace(&mut s.hot, id) != id) { win::invalidate(h); } }

struct Dialog;
impl Window for Dialog {
    const CLASS: PCWSTR = w!("VizuDialog");
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_NCHITTEST => {
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                return Some(LRESULT(if at(p) == 0 && (p.y as f32) < 70.0 * win::scale(h) { HTCAPTION } else { HTCLIENT } as isize));
            }
            WM_MOUSEMOVE => {
                set_hot(h, at(win::point(lp)));
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_MOUSELEAVE => set_hot(h, 0),
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(if ST.with_borrow(|s| s.hot) != 0 { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_LBUTTONUP => action(at(win::point(lp))),
            WM_CTLCOLOREDIT => unsafe {
                let (dc, dark) = (HDC(wp.0 as _), app::theme().dark);
                let bg = COLORREF(if dark { 0x2E2C2C } else { 0xFFFFFF });
                SetBkColor(dc, bg); SetTextColor(dc, COLORREF(if dark { 0xF5F5F5 } else { 0x1F1D1D }));
                let b = BRUSH.get().unwrap_or_else(|| CreateSolidBrush(bg));
                BRUSH.set(Some(b));
                return Some(LRESULT(b.0 as isize));
            },
            WM_KEYDOWN => if wp.0 == VK_ESCAPE.0 as usize { close(); },
            WM_SIZE => ST.with_borrow(|s| s.surf.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || ST.with_borrow_mut(|s| paint(h, s))),
            WM_DESTROY => {
                ST.with_borrow_mut(|s| { s.surf.release(); s.hits.clear(); });
                WND.set(None);
                unsafe {
                    if let Some(b) = BRUSH.take() { let _ = DeleteObject(b.into()); }
                    if let Some((_, f)) = EDIT.take() { let _ = DeleteObject(f.into()); }
                }
            }
            _ => return None,
        }
        HANDLED
    }
}

fn open(mode: Mode) -> Res<()> {
    close();
    ST.with_borrow_mut(|s| (s.mode, s.hot, s.format) = (mode, 0, 0));
    let c = win::cursor();
    let wk = win::monitor_info(unsafe { MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST) }).rcWork;
    let h = win::create::<Dialog>(WS_EX_TOPMOST, "Vizu", WS_POPUP, Place::new(c.x.clamp(wk.left, wk.right - 1), c.y.clamp(wk.top, wk.bottom - 1), 1, 1), None)?;
    WND.set(Some(h));
    let s = win::scale(h); // escala do monitor em que ele vai abrir
    let (w, hh) = ((460.0 * s) as i32, (if mode == Mode::Resize { 330.0 } else { 230.0 } * s) as i32);
    unsafe { let _ = SetWindowPos(h, None, (c.x - w / 2).min(wk.right - w).max(wk.left), (c.y - hh / 2).min(wk.bottom - hh).max(wk.top), w, hh, SWP_NOZORDER | SWP_NOACTIVATE); }
    enable_glass(h, app::theme().dark);
    unsafe {
        if mode == Mode::Pages {
            let b = edit_box(w as f32, s);
            let e = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), (b.left + 12.0 * s) as i32, (b.top + 8.0 * s) as i32, (b.right - b.left - 24.0 * s) as i32, (20.0 * s) as i32, Some(h), None, Some(app::inst()), None)?;
            let f = CreateFontW(-((14.0 * s) as i32), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            EDIT.set(Some((e, f)));
            SendMessageW(e, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
        }
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        if let Some((e, _)) = EDIT.get() { let _ = SetFocus(Some(e)); SendMessageW(e, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))); }
    }
    Ok(())
}
/// As duas usam batches::files().
pub fn open_resize() -> Res<()> { open(Mode::Resize) }
pub fn open_pages() -> Res<()> { open(Mode::Pages) }
/// Laço de mensagens: true = Enter ou Esc na caixa de texto do diálogo, já tratado aqui.
pub fn take_key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN || !EDIT.get().is_some_and(|e| e.0 == m.hwnd) { return false; }
    match VIRTUAL_KEY(m.wParam.0 as u16) { VK_RETURN => action(EXTRACT), VK_ESCAPE => close(), _ => return false }
    true
}
