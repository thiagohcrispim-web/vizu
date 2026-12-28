// kit.rs - o que as janelas da ilha, do relógio e dos widgets usam em comum.
use crate::win::{self, Place};
use std::path::PathBuf;
use vizu_core::{ui::*, text::{hs, wide_z}};
use windows_numerics::Matrix3x2;
use windows::{core::{w, BOOL, PWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::*, Dwm::*, Gdi::*}, UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

/// Pede o WM_MOUSELEAVE.
pub fn track_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe { let _ = TrackMouseEvent(&mut t); }
}
pub fn message_box(owner: Option<HWND>, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(owner, &hs(text), w!("Vizu"), style) } }
pub fn destroy(h: HWND) { unsafe { let _ = DestroyWindow(h); } }
/// Só posição: não muda tamanho, ordem nem foco.
pub fn move_to(h: HWND, x: i32, y: i32) { unsafe { let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); } }
pub fn on_monitor(x: i32, y: i32) -> bool { !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid() }
pub fn work_area() -> RECT { win::monitor_info(win::primary_monitor()).rcWork }
/// Cantos arredondados do Windows 11.
pub fn round_corners(h: HWND) { let v = DWMWCP_ROUND; unsafe { let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &v as *const _ as _, 4); } }
pub fn focus_window(h: HWND) { unsafe { let _ = SetForegroundWindow(h); let _ = SetFocus(Some(h)); } }
/// "h:mm:ss" a partir de uma hora; antes, "mm:ss".
pub fn duration(sec: i64) -> String { if sec >= 3600 { format!("{}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60) } else { format!("{:02}:{:02}", sec / 60, sec % 60) } }
pub fn grow(r: Rect, g: f32) -> Rect { rect(r.left - g, r.top - g, r.right + g, r.bottom + g) }
pub fn is_ctrl() -> bool { unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 } }

/// Caixa de abrir ou salvar. `filter`: pares nome|máscara, "Aplicativos (*.exe)|*.exe". None = cancelou.
pub fn pick_file(owner: HWND, filter: &str, save_as: Option<(&str, &str)>) -> Option<PathBuf> {
    let filter = wide_z(&(filter.to_owned() + "|")).into_iter().map(|c| if c == b'|' as u16 { 0 } else { c }).collect::<Vec<_>>();
    let mut file = [0u16; 1024];
    let mut of = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: owner, lpstrFilter: windows::core::PCWSTR(filter.as_ptr()), nMaxFile: file.len() as u32, ..Default::default() };
    let ext;
    if let Some((name, e)) = save_as {
        for (d, c) in file.iter_mut().zip(name.encode_utf16()) { *d = c; }
        ext = wide_z(e);
        of.lpstrDefExt = windows::core::PCWSTR(ext.as_ptr());
    }
    of.lpstrFile = PWSTR(file.as_mut_ptr());
    let ok: BOOL = unsafe {
        if save_as.is_some() { of.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR; GetSaveFileNameW(&mut of) } else { of.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR; GetOpenFileNameW(&mut of) }
    };
    ok.as_bool().then(|| vizu_core::text::path_from_wide(&file))
}

pub enum Entry<'a> { Item { id: usize, text: &'a str, checked: bool }, Line, Sub(&'a str, Vec<Entry<'a>>) }
pub fn item(id: usize, text: &str) -> Entry<'_> { Entry::Item { id, text, checked: false } }
pub fn check(id: usize, text: &str, checked: bool) -> Entry<'_> { Entry::Item { id, text, checked } }
fn build(entries: &[Entry]) -> windows::core::Result<HMENU> {
    unsafe {
        let m = CreatePopupMenu()?;
        for e in entries {
            match e {
                Entry::Item { id, text, checked } => AppendMenuW(m, if *checked { MF_STRING | MF_CHECKED } else { MF_STRING }, *id, &hs(text))?,
                Entry::Line => AppendMenuW(m, MF_SEPARATOR, 0, None)?,
                Entry::Sub(t, v) => AppendMenuW(m, MF_POPUP, build(v)?.0 as usize, &hs(t))?,
            }
        }
        Ok(m)
    }
}
/// Menu no ponto do mouse; 0 = nada escolhido. As mensagens da janela continuam correndo enquanto ele está aberto.
pub fn popup(h: HWND, entries: &[Entry]) -> usize { unsafe { let _ = SetForegroundWindow(h); } popup_quiet(h, entries) }
/// O mesmo sem tirar o foco de quem está digitando em outro programa: não fecha sozinho com um clique fora, quem chama cuida (EndMenu).
pub fn popup_quiet(h: HWND, entries: &[Entry]) -> usize {
    let Ok(m) = build(entries) else { return 0 };
    let p = win::cursor();
    unsafe {
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        c.0 as usize
    }
}
/// Janela em camadas que não pega o foco, como as do relógio e dos widgets.
pub fn layered<W: win::Window>(ex: WINDOW_EX_STYLE, title: &str) -> vizu_core::error::Res<HWND> {
    win::create::<W>(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | ex, title, WS_POPUP, Place::new(0, 0, 10, 10), None)
}
/// Desenha `f` recortado por `clip`.
pub fn clipped(rt: &ID2D1RenderTarget, clip: &ID2D1Geometry, f: impl FnOnce()) {
    let big = 1e9;
    let o = D2D1_LAYER_PARAMETERS { contentBounds: rect(-big, -big, big, big), geometricMask: std::mem::ManuallyDrop::new(Some(clip.clone())), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: 1.0, ..Default::default() };
    unsafe {
        rt.PushLayer(&o, None);
        f();
        rt.PopLayer();
    }
    drop(std::mem::ManuallyDrop::into_inner(o.geometricMask));
}
/// Camada com opacidade; termine com PopLayer.
pub fn push_opacity(rt: &ID2D1RenderTarget, k: f32) {
    let o = D2D1_LAYER_PARAMETERS { contentBounds: rect(-1e9, -1e9, 1e9, 1e9), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: k, ..Default::default() };
    unsafe { rt.PushLayer(&o, None); }
}
