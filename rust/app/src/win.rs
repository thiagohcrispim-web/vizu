// win.rs - janelas: registro da classe, procedimento protegido contra panic, pintura e ajudantes de tela.
// Janela nova: `struct Minha; impl Window for Minha { ... }` e `win::create::<Minha>(...)`. A classe se registra na primeira vez.
use crate::app;
use std::panic::{catch_unwind, AssertUnwindSafe};
use vizu_core::{dib::Dib, error::Res, reg::{dword_at, HKEY_CURRENT_USER}};
use windows::{core::{w, HSTRING, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*}}};

pub trait Window {
    /// Nome da classe: o mesmo do C++ (outros processos e o Windows procuram por ele).
    const CLASS: PCWSTR;
    const STYLE: WNDCLASS_STYLES = WNDCLASS_STYLES(0);
    /// Seta como cursor da classe e ícone do programa: iguais aos do WNDCLASSW original de cada janela.
    const ARROW: bool = false;
    const ICON: bool = false;
    /// None = não tratou: vai para o DefWindowProc. Panic aqui dentro vira registro no erros.log e o programa segue.
    /// Não segure RefCell emprestada ao chamar o Windows: SetWindowPos, DestroyWindow, SendMessage... voltam para cá na mesma hora.
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT>;
}
unsafe extern "system" fn proc_of<W: Window>(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match catch_unwind(AssertUnwindSafe(|| W::message(h, msg, wp, lp))) {
        Ok(Some(r)) => r,
        Ok(None) => DefWindowProcW(h, msg, wp, lp),
        Err(_) => { // o panic hook (crash.rs) já registrou
            if msg == WM_PAINT { let _ = ValidateRect(Some(h), None); } // senão o Windows pede a pintura sem parar
            DefWindowProcW(h, msg, wp, lp)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Place { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Place { pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self { Self { x, y, w, h } } }

pub fn create<W: Window>(ex: WINDOW_EX_STYLE, title: &str, style: WINDOW_STYLE, at: Place, owner: Option<HWND>) -> Res<HWND> {
    unsafe {
        let mut old = WNDCLASSW::default();
        if GetClassInfoW(Some(app::inst()), W::CLASS, &mut old).is_err() {
            let wc = WNDCLASSW {
                style: W::STYLE, lpfnWndProc: Some(proc_of::<W>), hInstance: app::inst(), lpszClassName: W::CLASS,
                hCursor: if W::ARROW { LoadCursorW(None, IDC_ARROW)? } else { HCURSOR::default() },
                hIcon: if W::ICON { LoadIconW(Some(app::inst()), PCWSTR(1 as _)).unwrap_or_default() } else { HICON::default() }, ..Default::default()
            };
            if RegisterClassW(&wc) == 0 { return Err(windows::core::Error::from_thread().into()); }
        }
        Ok(CreateWindowExW(ex, W::CLASS, &HSTRING::from(title), style, at.x, at.y, at.w, at.h, owner, None, Some(app::inst()), None)?)
    }
}

/// BeginPaint/EndPaint em volta de `f`, mesmo se ela der panic.
pub fn paint(h: HWND, f: impl FnOnce()) -> Option<LRESULT> {
    struct End(HWND, PAINTSTRUCT);
    impl Drop for End { fn drop(&mut self) { unsafe { let _ = EndPaint(self.0, &self.1); } } }
    let mut ps = PAINTSTRUCT::default();
    unsafe { BeginPaint(h, &mut ps); }
    let _end = End(h, ps);
    f();
    Some(LRESULT(0))
}

// ---------- ajudantes ----------
pub const HANDLED: Option<LRESULT> = Some(LRESULT(0));
/// Posição com sinal do LPARAM das mensagens de mouse.
pub fn point(lp: LPARAM) -> POINT { POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 } }
pub fn lo(v: isize) -> u32 { v as u32 & 0xFFFF }
pub fn hi(v: isize) -> u32 { v as u32 >> 16 }
pub fn scale(h: HWND) -> f32 { match unsafe { GetDpiForWindow(h) } { 0 => 1.0, d => d as f32 / 96.0 } }
pub fn invalidate(h: HWND) { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
pub fn visible(h: HWND) -> bool { unsafe { IsWindowVisible(h) }.as_bool() }
pub fn timer(h: HWND, id: usize, ms: u32) { unsafe { SetTimer(Some(h), id, ms, None); } }
pub fn kill_timer(h: HWND, id: usize) { unsafe { let _ = KillTimer(Some(h), id); } }
pub fn cursor() -> POINT { let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p }
pub fn set_cursor(id: PCWSTR) { unsafe { if let Ok(c) = LoadCursorW(None, id) { SetCursor(Some(c)); } } }
pub fn window_rect(h: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(h, &mut r); } r }
pub fn cursor_over(h: HWND) -> bool { visible(h) && unsafe { PtInRect(&window_rect(h), cursor()) }.as_bool() }
pub fn class_of(h: HWND) -> String { let mut b = [0u16; 64]; unsafe { GetClassNameW(h, &mut b); } vizu_core::text::from_wide(&b) }
pub fn find(class: PCWSTR) -> Option<HWND> { unsafe { FindWindowW(class, None) }.ok().filter(|h| !h.is_invalid()) }
/// Abre com o programa padrão (arquivo, pasta ou link). false = o Windows recusou.
pub fn open(what: &str, args: &str) -> bool {
    let (w, a) = (HSTRING::from(what), HSTRING::from(args));
    unsafe { ShellExecuteW(None, w!("open"), &w, &a, None, SW_SHOWNORMAL) }.0 as isize > 32
}

pub fn monitor_info(m: HMONITOR) -> MONITORINFO { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; unsafe { let _ = GetMonitorInfoW(m, &mut i); } i }
pub fn primary_monitor() -> HMONITOR { unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) } }

/// Mostra `d` numa janela em camadas (WidgetPresent): posição na tela e opacidade de 0 a 255.
pub fn present(h: HWND, d: &Dib, x: i32, y: i32, alpha: u8) {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let old = SelectObject(mem, d.handle().into());
        let (pos, zero, size) = (POINT { x, y }, POINT::default(), d.size());
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let _ = UpdateLayeredWindow(h, Some(screen), Some(&pos), Some(&size), Some(mem), Some(&zero), COLORREF(0), Some(&bf), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
}
/// Barra de tarefas horizontal, para anexar o relógio e os widgets. None na vertical ou sem barra.
pub fn taskbar_rect() -> Option<RECT> {
    let mut ab = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    if unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut ab) } == 0 { return None; }
    let (w, h) = (ab.rc.right - ab.rc.left, ab.rc.bottom - ab.rc.top);
    (w > h && h >= 24).then_some(ab.rc)
}
pub fn taskbar_dark() -> bool { dword_at(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme").unwrap_or(0) == 0 }

#[cfg(test)]
mod tests {
    use super::*;
    struct Boom;
    impl Window for Boom {
        const CLASS: PCWSTR = w!("VizuTesteBoom");
        fn message(_h: HWND, m: u32, _w: WPARAM, _l: LPARAM) -> Option<LRESULT> { match m { WM_APP => panic!("de propósito"), WM_USER => Some(LRESULT(7)), _ => None } }
    }
    #[test]
    fn panic_nao_sai_da_janela() {
        let h = create::<Boom>(WINDOW_EX_STYLE(0), "título", WS_POPUP, Place::new(1, 2, 30, 40), None).unwrap();
        let send = |m| unsafe { SendMessageW(h, m, None, None) }.0;
        assert_eq!((send(WM_APP), send(WM_USER)), (0, 7)); // continua viva depois do panic
        assert_eq!((class_of(h).as_str(), window_rect(h).right), ("VizuTesteBoom", 31));
        unsafe { DestroyWindow(h).unwrap(); }
        assert_eq!(point(LPARAM(0xFFFE_0003)), POINT { x: 3, y: -2 }); // coordenada negativa: monitor à esquerda ou acima
    }
}
