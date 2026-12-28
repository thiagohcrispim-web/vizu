// toast.rs - o aviso no canto da tela (VizuToast): progresso, pronto, erro e "nova versão". ShowToast, ToastProc e RevealOutputs do Vizu.cpp.
use crate::{app, batches, msg, updater, win::{self, Window, HANDLED}};
use std::{cell::RefCell, path::PathBuf};
use vizu_core::{text::{dir_of, hp}, ui::{self, anim_ms, ease_out, enable_glass, reduced_motion, rect, rgb, Painter, Surface, LEFT, NORMAL, SEMI_BOLD}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, System::Com::CoTaskMemFree, UI::{HiDpi::GetDpiForWindow, Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::*}}};

const T_SLIDE: usize = 0x7A12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Busy, Done, Error }
/// O que o clique faz.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Action {
    #[default] Nothing,
    /// Mostra os arquivos na pasta.
    Reveal(Vec<PathBuf>),
    /// Baixa e instala a versão encontrada.
    Update,
    /// Abre um registro ou relatório.
    Open(PathBuf),
}
struct Toast { wnd: HWND, title: String, text: String, state: State, action: Action, done: u32, total: u32, at: POINT, t0: f64, hiding: bool, surf: Surface }
thread_local! { static ME: RefCell<Option<Toast>> = const { RefCell::new(None) }; }
fn with<R>(f: impl FnOnce(&mut Toast) -> R) -> Option<R> { ME.with_borrow_mut(|t| t.as_mut().map(f)) }

pub fn wnd() -> Option<HWND> { with(|t| t.wnd) }
pub fn create() -> vizu_core::error::Res<()> {
    let h = win::create::<Wnd>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, "Vizu", WS_POPUP, win::Place::new(0, 0, 100, 100), None)?;
    unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?; }
    ME.set(Some(Toast { wnd: h, title: String::new(), text: String::new(), state: State::Done, action: Action::Nothing, done: 0, total: 0, at: POINT::default(), t0: 0.0, hiding: false, surf: Surface::default() }));
    Ok(())
}
pub fn on_theme(dark: bool) -> bool { wnd().is_none_or(|h| { let g = enable_glass(h, dark); win::invalidate(h); g }) }

pub fn set_action(a: Action) { with(|t| t.action = a); }
/// Barra de progresso e a segunda linha, sem reabrir o aviso.
pub fn set_progress(done: u32, total: u32, text: &str) { if let Some(h) = with(|t| { (t.done, t.total) = (done, total); t.text = text.into(); t.wnd }) { win::invalidate(h); } }

fn alpha(h: HWND, a: f32) { unsafe { let _ = SetLayeredWindowAttributes(h, COLORREF(0), (255.0 * a) as u8, LWA_ALPHA); } }

/// Entra deslizando de baixo com fade (~240 ms). `hide_ms` 0 = fica até o próximo aviso. Não muda a ação do clique.
pub fn show(title: &str, text: &str, hide_ms: u32, state: State) {
    let from = app::file_list();
    let mon = from.map_or_else(win::primary_monitor, |v| unsafe { MonitorFromWindow(v, MONITOR_DEFAULTTONEAREST) });
    let work = win::monitor_info(mon).rcWork;
    let s = match unsafe { GetDpiForWindow(from.unwrap_or_else(|| GetDesktopWindow())) } { 0 => 1.0, d => d as f32 / 96.0 };
    let (w, h, m) = ((380.0 * s) as i32, (80.0 * s) as i32, (18.0 * s) as i32);
    let at = POINT { x: work.right - w - m, y: work.bottom - h - m };
    let Some((wnd, hiding)) = with(|t| { (t.title, t.text, t.state, t.at) = (title.into(), text.into(), state, at); (t.wnd, std::mem::take(&mut t.hiding)) }) else { return };
    let pos = |dy| unsafe { let _ = SetWindowPos(wnd, Some(HWND_TOPMOST), at.x, at.y + dy, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); };
    if win::visible(wnd) && !hiding {
        win::kill_timer(wnd, T_SLIDE);
        alpha(wnd, 1.0);
        pos(0);
    } else {
        with(|t| t.t0 = anim_ms());
        alpha(wnd, 0.0);
        pos(if reduced_motion() { 0 } else { (24.0 * s) as i32 });
        win::timer(wnd, T_SLIDE, 16);
    }
    win::invalidate(wnd);
    win::kill_timer(wnd, msg::T_TOAST);
    if hide_ms > 0 { win::timer(wnd, msg::T_TOAST, hide_ms); }
}
fn hide(h: HWND) {
    if !win::visible(h) || with(|t| t.hiding || { (t.hiding, t.t0) = (true, anim_ms()); false }) != Some(false) { return; }
    win::timer(h, T_SLIDE, 16);
}
fn slide(h: HWND) {
    let Some((hiding, t0, at)) = with(|t| (t.hiding, t.t0, t.at)) else { return };
    let red = reduced_motion();
    let t = (((anim_ms() - t0) as f32) / if hiding { 180.0 } else if red { 150.0 } else { 240.0 }).min(1.0);
    let k = ease_out(t);
    if hiding {
        alpha(h, 1.0 - k);
        if t >= 1.0 {
            win::kill_timer(h, T_SLIDE);
            unsafe { let _ = ShowWindow(h, SW_HIDE); }
            with(|t| t.hiding = false);
            alpha(h, 1.0);
        }
        return;
    }
    alpha(h, k);
    let dy = if red { 0 } else { ((1.0 - k) * 24.0 * win::scale(h)) as i32 };
    unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), at.x, at.y + dy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    if t >= 1.0 { win::kill_timer(h, T_SLIDE); }
}

/// Abre a pasta do primeiro arquivo com todos os daquela pasta selecionados.
pub fn reveal(files: &[PathBuf]) {
    let Some(dir) = files.first().map(|f| dir_of(f)) else { return };
    struct Pidl(*mut ITEMIDLIST);
    impl Drop for Pidl { fn drop(&mut self) { unsafe { CoTaskMemFree(Some(self.0 as _)); } } }
    let parse = |p: &std::path::Path| { let mut id = std::ptr::null_mut(); unsafe { SHParseDisplayName(&hp(p), None, &mut id, 0, None) }.ok().map(|_| Pidl(id)) };
    let Some(folder) = parse(&dir) else { return };
    let items: Vec<Pidl> = files.iter().filter(|f| dir_of(f) == dir).filter_map(|f| parse(f)).collect();
    unsafe {
        let kids: Vec<*const ITEMIDLIST> = items.iter().map(|p| ILFindLastID(p.0) as *const _).collect();
        let _ = SHOpenFolderAndSelectItems(folder.0, Some(&kids), 0);
    }
}

fn click(h: HWND) {
    if batches::busy() { return; }
    unsafe { let _ = ShowWindow(h, SW_HIDE); }
    match with(|t| t.action.clone()).unwrap_or_default() {
        Action::Update => { set_action(Action::Nothing); updater::install(); }
        Action::Reveal(f) => reveal(&f),
        Action::Open(p) => { win::open(&p.to_string_lossy(), ""); }
        Action::Nothing => {}
    }
}

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("VizuToast");
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_TIMER if wp.0 == T_SLIDE => slide(h),
            WM_TIMER => { win::kill_timer(h, wp.0); hide(h); }
            WM_SETCURSOR => { win::set_cursor(if batches::busy() { IDC_ARROW } else { IDC_HAND }); return Some(LRESULT(1)); }
            WM_LBUTTONUP => click(h),
            WM_RBUTTONUP => if !batches::busy() { hide(h); },
            WM_SIZE => { with(|t| t.surf.resize(win::lo(lp.0), win::hi(lp.0))); }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || { with(|t| t.draw(h)); }),
            _ => return None,
        }
        HANDLED
    }
}
impl Toast {
    fn draw(&mut self, h: HWND) {
        let th = app::theme();
        let Some(rt) = self.surf.begin(h) else { return };
        let (s, sz) = (win::scale(h), unsafe { rt.GetSize() });
        let (w, ht) = (sz.width, sz.height);
        let part = if self.total > 0 { self.done as f32 / self.total as f32 } else { 0.05 };
        if let Ok(p) = Painter::new(&rt, &th, s) {
            unsafe { rt.Clear(Some(&if th.classic { rgb(0x4A4F57) } else { th.tint })); }
            let busy = self.state == State::Busy;
            let bar = |x: f32, right: f32, top: f32, r: f32, min: f32, back: ui::Color, front: ui::Color| {
                let b = rect(x, ht - top * s, w - right * s, ht - 13.0 * s);
                p.fill(b, r * s, back);
                p.fill(rect(x, b.top, x + ((b.right - x) * part).max(min * s), b.bottom), r * s, front);
            };
            if th.classic { // cartão chapado com um ponto laranja (vermelho se deu erro)
                let cy = if busy { 33.0 * s } else { ht / 2.0 };
                p.fill(rect(18.0 * s, cy - 5.0 * s, 28.0 * s, cy + 5.0 * s), 5.0 * s, if self.state == State::Error { th.danger } else { rgb(0xFF6633) });
                let (x, ty) = (42.0 * s, if busy { 13.0 * s } else { ht / 2.0 - 22.0 * s });
                p.text(&self.title, rect(x, ty, w - 18.0 * s, ty + 22.0 * s), 15.0, rgb(0xFFFFFF), SEMI_BOLD, LEFT);
                p.text(&self.text, rect(x, ty + 23.0 * s, w - 18.0 * s, ty + 42.0 * s), 13.0, rgb(0xCDD2DA), NORMAL, LEFT);
                if busy { bar(x, 18.0, 17.0, 2.0, 4.0, rgb(0x23272E), rgb(0xFF6633)); }
            } else {
                p.stroke(rect(0.0, 0.0, w, ht), 8.0 * s, th.stroke, 1.0);
                let ic = rect(16.0 * s, (ht - 40.0 * s) / 2.0, 56.0 * s, (ht + 40.0 * s) / 2.0);
                p.fill(ic, 20.0 * s, if self.state == State::Error { th.danger } else { th.accent });
                p.icon(match self.state { State::Busy => '\u{E895}', State::Done => '\u{E73E}', State::Error => '\u{E783}' }, ic, 16.0, th.on_accent);
                let x = 70.0 * s;
                p.text(&self.title, rect(x, 14.0 * s, w - 16.0 * s, 36.0 * s), 13.5, th.text, SEMI_BOLD, LEFT);
                p.text(&self.text, rect(x, 36.0 * s, w - 16.0 * s, 56.0 * s), 12.0, th.text2, NORMAL, LEFT);
                if busy { bar(x, 18.0, 18.0, 2.5, 5.0, th.track, th.accent); }
            }
        }
        if !self.surf.end() { win::invalidate(h); } // o Windows perdeu a superfície: pinta de novo
    }
}
