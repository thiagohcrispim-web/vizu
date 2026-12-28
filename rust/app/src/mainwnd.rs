// mainwnd.rs - VizuWnd: recebe as mensagens do programa inteiro e entrega a cada dono. A pintura e o mouse são da prévia (preview.rs).
use crate::{app, batches, claude_ui, clean_ui, clipboard, global_keys, hotkeys, inspect, msg, preview, rain, record_ui, settings, theme, tray, updater, win::{self, Place, Window, HANDLED}};
use std::sync::OnceLock;
use vizu_core::{config::cfg, error::Res};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*}};

struct Main;
pub fn create() -> Res<()> {
    let h = win::create::<Main>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, "Vizu", WS_POPUP, Place::new(0, 0, 100, 100), None)?;
    app::set_main_wnd(h);
    Ok(())
}
/// O Explorer avisa com esta mensagem quando reinicia: o ícone precisa voltar.
fn taskbar_created() -> u32 { static ID: OnceLock<u32> = OnceLock::new(); *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }) }

impl Window for Main {
    const CLASS: PCWSTR = w!("VizuWnd");
    const STYLE: WNDCLASS_STYLES = CS_DBLCLKS;
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_HOTKEY => if !global_keys::run(wp.0 as i32) { hotkeys::preview_key(wp.0 as i32); },
            msg::CONV_PROGRESS => batches::on_progress(wp.0 as u32, lp.0 as u32),
            msg::CONV_DONE => batches::on_done(lp),
            msg::OPEN_SETTINGS => app::show(settings::open()),
            msg::OPEN_CLEAN => app::show(clean_ui::open()),
            msg::TRAY => tray::message(lp),
            msg::UPDATE_FOUND => updater::on_found(wp.0 != 0, lp),
            msg::UPDATE_NONE => updater::on_none(wp.0 != 0, lp),
            msg::UPDATE_PROGRESS => updater::on_progress(wp.0 as u32),
            msg::UPDATE_READY => updater::on_ready(wp.0 != 0, lp),
            WM_COPYDATA => { // qualquer programa pode mandar: claude_ui confere tudo
                if let Some(c) = unsafe { (lp.0 as *const COPYDATASTRUCT).as_ref() } {
                    let data = if c.lpData.is_null() || c.cbData > 4096 { &[][..] } else { unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) } };
                    claude_ui::arrived(c.dwData, data);
                }
                return Some(LRESULT(1));
            }
            WM_SETTINGCHANGE => if lp.0 != 0 && unsafe { PCWSTR(lp.0 as _).to_string() }.is_ok_and(|s| s == "ImmersiveColorSet") { theme::apply(); },
            WM_TIMER => match wp.0 {
                msg::T_ALT => hotkeys::alt_tick(),
                msg::T_FOCUS_POLL => hotkeys::update(),
                msg::T_SEL => { win::kill_timer(h, wp.0); hotkeys::selection_changed(); }
                msg::T_INSPECT => inspect::tick(),
                msg::T_UPDATE => { if cfg().auto_update { updater::check(false); } win::timer(h, wp.0, 6 * 3600 * 1000); }
                _ => return preview::message(h, m, wp, lp),
            },
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)), // o foco continua no Explorer (setas funcionam)
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_DESTROY => {
                rain::stop();
                record_ui::shutdown();
                clipboard::shutdown();
                clean_ui::close_before_quit();
                tray::remove();
                unsafe { PostQuitMessage(0); }
            }
            _ if m == taskbar_created() && m != 0 => tray::update(),
            _ => return preview::message(h, m, wp, lp),
        }
        HANDLED
    }
}
