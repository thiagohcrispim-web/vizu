// ask_text.rs - caixinha com um campo de texto (AskText: botão do ChatGPT, link do Google Agenda, programas ignorados).
use super::*;
use vizu_core::text::hs;
use windows::Win32::UI::HiDpi::*;

thread_local! { static ANSWER: RefCell<Option<String>> = const { RefCell::new(None) }; }
/// Apaga da memória um texto que não pode ficar nela.
pub fn wipe(s: &mut String) { for b in unsafe { s.as_bytes_mut() } { unsafe { std::ptr::write_volatile(b, 0); } } s.clear(); }

struct Box_;
impl Window for Box_ {
    const CLASS: PCWSTR = w!("VizuChatEdit");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
        let id = win::lo(wp.0 as isize) as i32;
        match m {
            WM_COMMAND if id == IDOK.0 || id == IDCANCEL.0 => unsafe {
                if id == IDOK.0 {
                    let mut b = [0u16; 2048];
                    let n = GetDlgItemTextW(h, 100, &mut b) as usize;
                    ANSWER.set(Some(String::from_utf16_lossy(&b[..n.min(b.len())])));
                    for c in &mut b { std::ptr::write_volatile(c, 0); }
                }
                let _ = DestroyWindow(h);
            },
            WM_CLOSE => unsafe { let _ = DestroyWindow(h); },
            WM_ERASEBKGND => unsafe { FillRect(HDC(wp.0 as _), &client(h), GetSysColorBrush(COLOR_BTNFACE)); return Some(LRESULT(1)); },
            _ => return None,
        }
        HANDLED
    }
}
/// None = cancelou. `secret`: o texto aparece coberto, como senha.
pub fn ask(owner: Option<HWND>, title: &str, label: &str, hint: &str, text: &str, secret: bool) -> Option<String> {
    let dpi = owner.map_or(96, |h| unsafe { GetDpiForWindow(h) }) as i32;
    let px = |v: i32| (v * dpi + 48) / 96;
    let o = owner.map_or(RECT { left: 0, top: 0, right: 800, bottom: 600 }, win::window_rect);
    let mut rc = RECT { left: 0, top: 0, right: px(460), bottom: px(150) };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, WS_CAPTION | WS_SYSMENU, false, WS_EX_DLGMODALFRAME, dpi as u32);
        let (w, hh) = (rc.right - rc.left, rc.bottom - rc.top);
        let d = win::create::<Box_>(WS_EX_DLGMODALFRAME | WS_EX_TOPMOST, title, WS_CAPTION | WS_SYSMENU | WS_POPUP, win::Place::new((o.left + o.right - w) / 2, (o.top + o.bottom - hh) / 2, w, hh), owner).ok()?;
        let mut ncm = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, ncm.cbSize, Some(&mut ncm as *mut _ as _), 0, dpi as u32);
        let font = CreateFontIndirectW(&ncm.lfMessageFont);
        let child = |ex, class: PCWSTR, text: &str, style: u32, x, y, w, h, id: i32| {
            let c = CreateWindowExW(ex, class, &hs(text), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), px(x), px(y), px(w), px(h), Some(d), Some(HMENU(id as isize as _)), Some(app::inst()), None).unwrap_or_default();
            SendMessageW(c, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            c
        };
        let none = WINDOW_EX_STYLE(0);
        child(none, w!("STATIC"), label, 0, 16, 14, 428, 20, 0);
        let ed = child(WS_EX_CLIENTEDGE, w!("EDIT"), text, WS_TABSTOP.0 | (ES_AUTOHSCROLL | if secret { ES_PASSWORD } else { 0 }) as u32, 16, 40, 428, 26, 100);
        child(none, w!("STATIC"), hint, 0, 16, 72, 428, 20, 0);
        child(none, w!("BUTTON"), t("Salvar", "Save", "Guardar"), WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, 248, 106, 96, 30, IDOK.0);
        child(none, w!("BUTTON"), t("Cancelar", "Cancel", "Cancelar"), WS_TABSTOP.0, 348, 106, 96, 30, IDCANCEL.0);
        SendMessageW(ed, windows::Win32::UI::Controls::EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        ANSWER.set(None);
        if let Some(o) = owner { let _ = EnableWindow(o, false); }
        let _ = ShowWindow(d, SW_SHOW); let _ = SetForegroundWindow(d); let _ = SetFocus(Some(ed));
        let mut m = MSG::default();
        let mut quit = false;
        while IsWindow(Some(d)).as_bool() {
            if GetMessageW(&mut m, None, 0, 0).0 <= 0 { quit = true; break; }
            if m.message == WM_KEYDOWN && m.wParam.0 == VK_ESCAPE.0 as usize { SendMessageW(d, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), None); continue; }
            if !IsDialogMessageW(d, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } // Enter = Salvar (botão padrão)
        }
        if let Some(o) = owner { let _ = EnableWindow(o, true); let _ = SetForegroundWindow(o); }
        let _ = DeleteObject(font.into());
        if quit { PostQuitMessage(m.wParam.0 as i32); return None; }
    }
    ANSWER.take()
}
