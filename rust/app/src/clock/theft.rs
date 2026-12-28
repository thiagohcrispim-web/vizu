// theft.rs - Roubo de Tempo: roubo-de-tempo.csv (data;hora;segundos) e a janela do histórico (VizuTheft).
use crate::{agenda::{dm, dow, hm, number, today, DAY}, app, widgets::kit::*, win::{self, Place, Window, HANDLED}};
use std::{cell::{Cell, RefCell}, io::Write, path::Path};
use vizu_core::{error::{Error, Res}, i18n::t, ical, text::{data_path, hp}, tf, ui::*};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, Storage::FileSystem::CopyFileW, UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

/// Uma interrupção: quando começou (minutos desde 1970, hora local) e quanto durou, em segundos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theft { pub at: i64, pub sec: i32 }
impl Theft { fn day(&self) -> i64 { self.at.div_euclid(DAY) } }

fn file() -> Res<std::path::PathBuf> { data_path("roubo-de-tempo.csv").ok_or_else(|| Error::msg("LOCALAPPDATA")) }
fn parse_line(l: &str) -> Option<Theft> {
    let mut p = l;
    let mut v = [0; 7];
    for (x, end) in v.iter_mut().zip(["-", "-", ";", ":", ":", ";", ""]) { let (n, rest) = number(p)?; (*x, p) = (n, rest.strip_prefix(end)?); }
    let [y, m, d, h, mi, _, sec] = v;
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)).then(|| Theft { at: ical::civil(y, m, d) * DAY + h as i64 * 60 + mi as i64, sec })
}
fn load() -> Vec<Theft> { file().ok().and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).lines().filter_map(parse_line).collect()).unwrap_or_default() }
pub fn append(wall: &SYSTEMTIME, sec: i64) -> Res<()> { append_to(&file()?, wall, sec) }
fn append_to(p: &Path, w: &SYSTEMTIME, sec: i64) -> Res<()> {
    let head = if p.exists() { "" } else { "data;inicio;segundos\r\n" };
    let line = format!("{head}{:04}-{:02}-{:02};{:02}:{:02}:{:02};{sec}\r\n", w.wYear, w.wMonth, w.wDay, w.wHour, w.wMinute, w.wSecond);
    Ok(std::fs::OpenOptions::new().create(true).append(true).open(p)?.write_all(line.as_bytes())?)
}
/// Total do dia, em segundos, e quantas interrupções.
fn day_sum(all: &[Theft], day: i64) -> (i64, usize) { all.iter().filter(|t| t.day() == day).fold((0, 0), |(s, n), t| (s + t.sec as i64, n + 1)) }

// ---------- janela: total de hoje, barras dos últimos dias, as interrupções mais recentes e os botões ----------
#[derive(Clone, Copy, Default)]
struct View { wnd: Option<HWND>, week: bool, hot: usize, btn: [Rect; 2] }
thread_local! {
    static V: Cell<View> = Cell::default();
    static SURF: RefCell<Surface> = RefCell::default();
}
fn upd(f: impl FnOnce(&mut View)) -> View { let mut v = V.get(); f(&mut v); V.set(v); v }

fn rows(all: &[Theft], week: bool) -> usize { if week { 7 } else { day_sum(all, today()).1.clamp(1, 4) } }
fn height(week: bool) -> f32 { 106.0 + rows(&load(), week) as f32 * 30.0 + 14.0 + 34.0 + 20.0 }

fn export(h: HWND) {
    let src = file().ok().filter(|p| p.exists());
    let Some(src) = src else { message_box(Some(h), t("Ainda não há registros para exportar.", "There are no records to export yet.", "Todavía no hay registros para exportar."), MB_ICONINFORMATION); return };
    let Some(to) = pick_file(h, "CSV (*.csv)|*.csv", Some(("roubo-de-tempo.csv", "csv"))) else { return };
    if unsafe { CopyFileW(&hp(&src), &hp(&to), false) }.is_err() { message_box(Some(h), t("Não foi possível salvar o arquivo.", "Couldn't save the file.", "No se pudo guardar el archivo."), MB_ICONWARNING); }
}

fn week_short(d: usize) -> &'static str {
    t(["dom", "seg", "ter", "qua", "qui", "sex", "sáb"][d], ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d], ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"][d])
}
fn draw(rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget, s: f32, v: &View) -> Option<[Rect; 2]> {
    let th = app::theme();
    let c = th.classic;
    let pick = |classic, normal| if c { rgb(classic) } else { normal };
    let (bg, ink, ink2, track, sep) = (pick(0x4A4F57, th.tint), pick(0xFFFFFF, th.text), pick(0xCDD2DA, th.text2), pick(0x5C6472, th.track), pick(0x5C6472, th.stroke));
    let sz = unsafe { rt.Clear(Some(&bg)); rt.GetSize() };
    let p = Painter::new(rt, &th, s).ok()?;
    if !c { p.stroke(rect(0.0, 0.0, sz.width, sz.height), 12.0 * s, th.stroke, 1.0); }
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| rect(x0 * s, y0 * s, x1 * s, y1 * s);
    let (l, right) = (20.0, sz.width / s - 20.0);
    let (all, day) = (load(), today());
    let (total, n) = day_sum(&all, day);
    let head = if v.week { t("Últimos 7 dias · total perdido", "Last 7 days · total lost", "Últimos 7 días · total perdido").into() }
        else if n == 1 { tf!(("Total perdido hoje · {} interrupção", "Total lost today · {} interruption", "Total perdido hoy · {} interrupción"), n) }
        else { tf!(("Total perdido hoje · {} interrupções", "Total lost today · {} interruptions", "Total perdido hoy · {} interrupciones"), n) };
    p.text(&head, r(l, 18.0, right - 110.0, 36.0), 12.0, ink2, NORMAL, LEFT);
    // total grande: número em 40 px, unidade em 18 px
    let big = if v.week { (0..7).map(|k| day_sum(&all, day - k).0).sum() } else { total };
    let parts = if big >= 3600 { [(big / 3600).to_string(), " h ".into(), format!("{:02}", big / 60 % 60), " min".into()] } else { [(big / 60).to_string(), " min ".into(), (big % 60).to_string(), " s".into()] };
    let mut x = l;
    for (i, part) in parts.iter().enumerate() {
        let (size, weight, top, bottom, color) = if i % 2 == 0 { (40.0, SEMI_BOLD, 36.0, 84.0, ink) } else { (18.0, NORMAL, 52.0, 80.0, ink2) };
        let w = p.measure(part, size, weight) / s;
        p.text(part, r(x, top, x + w + 2.0, bottom), size, color, weight, LEFT);
        x += w;
    }
    // barras dos últimos 5 dias (hoje à direita, em vermelho)
    let days: Vec<i64> = (0..5).map(|k| day_sum(&all, day - 4 + k).0).collect();
    let max = days.iter().copied().max().unwrap_or(0).max(1);
    for (k, v) in days.iter().enumerate() {
        let (bx, h) = (right - (5 - k) as f32 * 20.0 + 6.0, (56.0 * *v as f32 / max as f32).max(4.0));
        p.fill(r(bx, 82.0 - h, bx + 14.0, 82.0), 4.0 * s, if k == 4 { rgb(0xFF3B5C) } else { track });
    }
    p.fill(r(l, 96.0, right, 97.0), 0.0, sep);
    // lista: interrupções de hoje (as mais recentes e o resto somado) ou os 7 dias
    let mut y = 104.0;
    let mut row = |a: &str, b: &str, muted: bool| {
        let c = if muted { ink2 } else { ink };
        p.text(a, r(l + 4.0, y, right, y + 30.0), 13.0, c, NORMAL, LEFT);
        if !muted { p.text("—", r(l, y, right, y + 30.0), 13.0, ink2, NORMAL, CENTER); }
        p.text(b, r(l, y, right - 4.0, y + 30.0), 13.0, c, if muted { NORMAL } else { SEMI_BOLD }, RIGHT);
        y += 30.0;
    };
    if v.week {
        for k in 0..7 {
            let sum = day_sum(&all, day - k).0;
            let name = if k == 0 { t("hoje", "today", "hoy") } else { week_short(dow(day - k)) };
            row(&format!("{name} {}", dm(day - k)), &if sum != 0 { duration(sum) } else { "—".into() }, sum == 0);
        }
    } else if n == 0 { row(t("Nenhum roubo de tempo hoje.", "No time theft today.", "Ningún robo de tiempo hoy."), "", true); }
    else {
        let shown = if n <= 4 { 4 } else { 3 };
        let mine: Vec<&Theft> = all.iter().rev().filter(|t| t.day() == day).collect();
        for t in mine.iter().take(shown) { row(&hm(t.at), &duration(t.sec as i64), false); }
        if n > 4 { row(&tf!(("+ {} mais", "+ {} more", "+ {} más"), n - 3), &duration(mine[shown..].iter().map(|t| t.sec as i64).sum()), true); }
    }
    y += 14.0;
    let bw = (right - l - 8.0) / 2.0;
    let labels = [t("Exportar CSV", "Export CSV", "Exportar CSV"), if v.week { t("Ver hoje", "Show today", "Ver hoy") } else { t("Ver semana", "Show week", "Ver semana") }];
    let btn = [0, 1].map(|i| { let bx = l + i as f32 * (bw + 8.0); r(bx, y, bx + bw, y + 34.0) });
    for (i, b) in btn.iter().enumerate() {
        if v.hot == i + 1 { p.fill(*b, 17.0 * s, if c { rgba(0xFFFFFF, 0.10) } else { th.panel_hot }); }
        p.stroke(*b, 17.0 * s, pick(0x9AA1AD, th.stroke), 1.0);
        p.text(labels[i], *b, 12.5, ink, SEMI_BOLD, CENTER);
    }
    Some(btn)
}

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("VizuTheft");
    const ARROW: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let v = V.get();
        match m {
            WM_PAINT => return win::paint(h, || SURF.with_borrow_mut(|f| {
                let Some(rt) = f.begin(h) else { return };
                if let Some(btn) = draw(&rt, win::scale(h), &v) { upd(|v| v.btn = btn); }
                if !f.end() { win::invalidate(h); }
            })),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SIZE => SURF.with_borrow(|f| f.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_NCHITTEST => unsafe {
                let r = DefWindowProcW(h, m, wp, lp);
                if r.0 != HTCLIENT as isize { return Some(r); }
                let mut p = win::point(lp);
                let _ = ScreenToClient(h, &mut p);
                return Some(LRESULT(if (p.y as f32) < 96.0 * win::scale(h) { HTCAPTION } else { HTCLIENT } as isize));
            },
            WM_MOUSEMOVE => {
                let hot = v.btn.iter().position(|b| hit(b, win::point(lp))).map_or(0, |i| i + 1);
                if hot != v.hot { upd(|v| v.hot = hot); track_leave(h); win::invalidate(h); }
            }
            WM_MOUSELEAVE => { upd(|v| v.hot = 0); win::invalidate(h); }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(if v.hot != 0 { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_LBUTTONUP => match v.hot {
                1 => export(h),
                2 => {
                    let week = upd(|v| v.week = !v.week).week;
                    let r = win::window_rect(h);
                    unsafe { let _ = SetWindowPos(h, None, 0, 0, r.right - r.left, (height(week) * win::scale(h)) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
                    win::invalidate(h);
                }
                _ => {}
            },
            WM_KEYDOWN => if wp.0 == VK_ESCAPE.0 as usize { destroy(h); },
            WM_ACTIVATE => {
                let other = HWND(lp.0 as _);
                let ours = || unsafe { GetWindow(other, GW_OWNER) }.is_ok_and(|o| o == h); // a caixa de salvar é desta janela
                if win::lo(wp.0 as isize) == WA_INACTIVE && unsafe { IsWindowEnabled(h) }.as_bool() && !other.is_invalid() && !ours() { destroy(h); }
            }
            WM_DESTROY => { SURF.with_borrow_mut(Surface::release); V.take(); }
            _ => return None,
        }
        HANDLED
    }
}
pub fn open(near: Option<HWND>) -> Res<()> {
    if let Some(h) = V.get().wnd { unsafe { let _ = SetForegroundWindow(h); } return Ok(()); }
    let s = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let (w, h) = ((380.0 * s) as i32, (height(false) * s) as i32);
    let c = near.map(win::window_rect).unwrap_or_default();
    let area = win::monitor_info(near.map_or_else(win::primary_monitor, |n| unsafe { MonitorFromWindow(n, MONITOR_DEFAULTTOPRIMARY) })).rcWork;
    let x = c.left.min(area.right - w - 8).max(area.left + 8);
    let y = if c.top - h - 8 >= area.top { c.top - h - 8 } else { (c.bottom + 8).min(area.bottom - h - 8) };
    let wnd = win::create::<Wnd>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, t("Roubo de tempo", "Time theft", "Robo de tiempo"), WS_POPUP, Place::new(x, y, w, h), None)?;
    V.set(View { wnd: Some(wnd), ..Default::default() });
    round_corners(wnd);
    unsafe { let _ = ShowWindow(wnd, SW_SHOW); }
    focus_window(wnd);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_vai_e_volta() {
        let p = vizu_core::text::temp_dir().join(format!("vizu-roubo-{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let w = SYSTEMTIME { wYear: 2026, wMonth: 11, wDay: 6, wHour: 16, wMinute: 5, wSecond: 9, ..Default::default() };
        append_to(&p, &w, 75).unwrap();
        append_to(&p, &SYSTEMTIME { wHour: 23, ..w }, 3700).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(text, "data;inicio;segundos\r\n2026-11-06;16:05:09;75\r\n2026-11-06;23:05:09;3700\r\n");
        let v: Vec<Theft> = text.lines().filter_map(parse_line).collect();
        assert_eq!((v.len(), hm(v[0].at), dm(v[0].day()), day_sum(&v, v[0].day()), day_sum(&v, 0)), (2, "16:05".into(), "06/11".into(), (3775, 2), (0, 0)));
        for bad in ["", "2026-13-01;1:1:1;5", "2026-11-06;16:05;75", "99999999999-1-1;1:1:1;1"] { assert!(parse_line(bad).is_none(), "{bad}"); }
    }
}
