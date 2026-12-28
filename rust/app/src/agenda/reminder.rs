// reminder.rs - avisos no canto da tela (DesignThumbsReminder): 10 min antes, 5 min antes e na hora.
use super::{all, hm, now, today, Item, ALERT_0, ALERT_10, ALERT_5};
use crate::{app, widgets::kit::*, win::{self, Window, HANDLED}};
use std::{cell::RefCell, collections::HashSet};
use vizu_core::{canvas::Canvas, dib::Dib, error::Res, i18n::t, tf, ui::{kit::{accent_of, on_accent_of}, *}, win::now_ms};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::Direct2D::*, System::Diagnostics::Debug::MessageBeep, UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForSystem, WindowsAndMessaging::*}}};

/// `level`: 10, 5 ou 0 (na hora). O de 10 é discreto e some sozinho em 20 s.
struct Shown { wnd: HWND, item: Item, level: i64, since: f64, hot: Option<usize>, btn: [Rect; 3] }
#[derive(Default)]
struct Fired(HashSet<(i64, i64, String)>);
impl Fired {
    /// O aviso devido agora, se ainda não foi dado. Os mais urgentes primeiro; dado um, os mais folgados não voltam.
    fn due(&mut self, items: &[Item], now: i64) -> Option<(Item, i64)> {
        const LEVELS: [(i64, u32); 3] = [(0, ALERT_0), (5, ALERT_5), (10, ALERT_10)];
        for a in items {
            for (k, (level, bit)) in LEVELS.iter().enumerate() {
                if a.alerts & bit == 0 || !(0..=1).contains(&(now - (a.at - level))) { continue; } // janela de 2 minutos
                let key = |level: i64| (a.at, level, a.title.clone());
                if !self.0.insert(key(*level)) { continue; }
                for (l, _) in &LEVELS[k + 1..] { self.0.insert(key(*l)); } // o C++ marcava os mais urgentes: depois do aviso de 10 min, o de 5 nunca vinha
                return Some((a.clone(), *level));
            }
        }
        None
    }
}
#[derive(Default)]
struct St { shown: Option<Shown>, fired: Fired, /** Minuto em que avisa de novo. */ snooze: Vec<(i64, Item)>, cache: Vec<Item>, read: f64 }
thread_local! { static ST: RefCell<St> = RefCell::default(); }
fn upd<R>(f: impl FnOnce(&mut St) -> R) -> R { ST.with_borrow_mut(f) }
fn shown<R>(f: impl FnOnce(&mut Shown) -> R) -> Option<R> { upd(|s| s.shown.as_mut().map(f)) }

fn draw(item: &Item, level: i64, left: i64, age: f64, hot: Option<usize>, s: f32) -> Res<(Dib, [Rect; 3])> {
    let th = &*app::theme();
    let (w, h, m) = (400.0 * s, 118.0 * s, 14.0 * s);
    let cv = Canvas::new((w + 2.0 * m) as u32, (h + 2.0 * m) as u32)?;
    let rt = cv.rt.clone();
    unsafe { rt.Clear(None); rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
    let mut p = Painter::new(&rt, th, s)?;
    let (acc, on_acc, urgent) = (accent_of(th), on_accent_of(th), level <= 5);
    let ink = |a: f32, b: f32| if th.dark { rgba(0xFFFFFF, a) } else { rgba(0, b) };
    let (card, rad) = (rect(m, m, m + w, m + h), 14.0 * s);
    p.shadow(card, rad);
    p.fill(card, rad, if th.classic { rgb(0x4A4F57) } else if th.neon { rgba(0x0E0E10, 0.97) } else if th.dark { rgba(0x161618, 0.98) } else { rgba(0xFAFAFC, 0.98) });
    p.stroke(card, rad, if urgent { acc } else if th.classic { rgb(0x5C6472) } else if th.neon { rgba(neon_color(), 0.42) } else { th.stroke }, if urgent { 1.3 } else { 1.0 } * s);
    let (x, y) = (card.left + 20.0 * s, card.top + 16.0 * s);
    let ic = rect(x, y, x + 42.0 * s, y + 42.0 * s);
    p.fill(ic, 21.0 * s, if urgent { acc } else if th.classic { rgb(0x23272E) } else if th.neon { rgba(neon_color(), 0.14) } else { ink(0.08, 0.06) });
    p.feather_icon(if urgent { "timer" } else { "calendar" }, ic, 16.0, if urgent { on_acc } else { acc });
    let (tx, at) = (x + 40.0 * s, hm(item.at));
    let label = if left <= 0 { tf!(("AGORA · {}", "NOW · {}", "AHORA · {}"), at) } else if left == 1 { tf!(("EM 1 MINUTO · {}", "IN 1 MINUTE · {}", "EN 1 MINUTO · {}"), at) } else { tf!(("EM {} MINUTOS · {}", "IN {} MINUTES · {}", "EN {} MINUTOS · {}"), left, at) };
    p.text(&label, rect(tx, y, card.right - 44.0 * s, y + 16.0 * s), 10.5, acc, BOLD, LEFT);
    p.text(&item.title, rect(tx, y + 18.0 * s, card.right - 20.0 * s, y + 42.0 * s), 15.5, th.text, SEMI_BOLD, LEFT);
    let x_btn = rect(card.right - 38.0 * s, card.top + 10.0 * s, card.right - 14.0 * s, card.top + 34.0 * s);
    if hot == Some(2) { p.fill(x_btn, 5.4 * s, ink(0.1, 0.06)); }
    p.feather_icon("x", x_btn, 14.0 * s, th.text2);
    let labels = if urgent { ["Ok", t("Adiar 5 min", "Snooze 5 min", "Posponer 5 min")] } else { [t("Dispensar", "Dismiss", "Descartar"), t("Abrir agenda", "Open agenda", "Abrir agenda")] };
    let (w1, w2, by) = (p.measure(labels[0], 12.5, BOLD) + 32.0 * s, p.measure(labels[1], 12.5, SEMI_BOLD) + 32.0 * s, y + 52.0 * s);
    let btn = [rect(tx, by, tx + w1, by + 30.0 * s), rect(tx + w1 + 8.0 * s, by, tx + w1 + 8.0 * s + w2, by + 30.0 * s), x_btn];
    p.pill(btn[0], labels[0], hot == Some(0), urgent, 0);
    p.pill(btn[1], labels[1], hot == Some(1), false, 0);
    if !urgent { // tempo até sumir (20 s)
        let k = 1.0 - (age as f32 / 20000.0).min(1.0);
        let clip = unsafe { d2d()?.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: card, radiusX: rad, radiusY: rad })? };
        clipped(&rt, &clip.into(), || p.fill(rect(card.left, card.bottom - 3.0 * s, card.left + (card.right - card.left) * k, card.bottom), 0.0, acc));
    }
    drop(p);
    Ok((cv.finish()?, btn))
}
fn render() {
    let Some((h, item, level, since, hot)) = shown(|r| (r.wnd, r.item.clone(), r.level, r.since, r.hot)) else { return };
    let (s, age) = (unsafe { GetDpiForSystem() } as f32 / 96.0, now_ms() - since);
    let Ok((d, btn)) = draw(&item, level, item.at - now(), age, hot, s) else { return };
    shown(|r| r.btn = btn);
    let (a, e) = (work_area(), 1.0 - (1.0 - (age as f32 / 220.0).min(1.0)).powi(3)); // desliza para cima
    win::present(h, &d, a.right - d.size().cx - (4.0 * s) as i32, a.bottom - d.size().cy - (4.0 * s) as i32 + ((1.0 - e) * 40.0 * s) as i32, (255.0 * e) as u8);
}
fn close() { if let Some(r) = upd(|s| s.shown.take()) { destroy(r.wnd); } }

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("DesignThumbsReminder");
    fn message(h: HWND, m: u32, _wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_TIMER => {
                let (level, age, hot) = shown(|r| (r.level, now_ms() - r.since, r.hot))?;
                if level > 5 && age > 20000.0 && hot.is_none() { close(); return HANDLED; }
                render();
                if age > 260.0 { win::timer(h, 1, 250); } // depois da animação, só atualiza a barra
            }
            WM_MOUSEMOVE => {
                let hot = shown(|r| r.btn.iter().position(|b| hit(b, win::point(lp))))?;
                if shown(|r| std::mem::replace(&mut r.hot, hot)) != Some(hot) { render(); }
                track_leave(h);
            }
            WM_MOUSELEAVE => { shown(|r| r.hot = None); render(); }
            WM_SETCURSOR => { win::set_cursor(if shown(|r| r.hot.is_some()) == Some(true) { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_LBUTTONUP => {
                let (hot, urgent, item) = shown(|r| (r.hot, r.level <= 5, r.item.clone()))?;
                if hot.is_some() { close(); }
                if hot == Some(1) { if urgent { upd(|s| s.snooze.push((now() + 5, item))); } else { app::show(super::open()); } }
            }
            _ => return None,
        }
        HANDLED
    }
}
fn show(item: Item, level: i64) -> Res<()> {
    close();
    let wnd = layered::<Wnd>(WS_EX_TOPMOST, "Vizu")?;
    upd(|s| s.shown = Some(Shown { wnd, item, level, since: now_ms(), hot: None, btn: Default::default() }));
    render();
    unsafe { let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE); let _ = MessageBeep(MB_ICONASTERISK); }
    win::timer(wnd, 1, 15);
    Ok(())
}
/// Uma vez por segundo, pelo relógio: dispara os avisos devidos, cada um uma vez.
pub fn check() {
    let (m, open) = (now(), super::window().is_some());
    if upd(|s| s.read == 0.0 || now_ms() - s.read > 10000.0) || open { let v = all(today(), 2); upd(|s| (s.cache, s.read) = (v, now_ms())); } // aberta: a agenda pode ter acabado de mudar
    let due = upd(|s| match s.snooze.iter().position(|z| m >= z.0) { Some(i) => Some((s.snooze.remove(i).1, 5)), None => s.fired.due(&s.cache, m) });
    if let Some((item, level)) = due { app::show(show(item, level)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(at: i64, alerts: u32) -> Item { Item { at, title: "x".into(), dur: 30, alerts, google: false, all_day: false, cont: false } }
    #[test]
    fn cada_aviso_uma_vez() {
        let v = [item(100, 7)];
        let mut f = Fired::default();
        let mut run = |v: &[Item], m| f.due(v, m).map(|d| d.1);
        assert_eq!([89, 90, 90, 91, 92, 95, 96, 100, 101, 102].map(|m| run(&v, m)), [None, Some(10), None, None, None, Some(5), None, Some(0), None, None]);
        let v = [item(200, 0), item(201, ALERT_10)];
        assert_eq!([200, 191, 192].map(|m| run(&v, m)), [None, Some(10), None]);
    }
    #[test]
    fn desenha() {
        let _r = vizu_core::testutil::IsolatedRegistry::new(); // lê o tema, e o d3d do wine não aguenta duas threads desenhando
        let _com = vizu_core::win::Com::sta();
        for (level, left) in [(10, 10), (5, 1), (0, 0)] {
            let (d, b) = draw(&item(0, 7), level, left, 100.0, Some(0), 1.0).unwrap();
            assert!((d.w, d.ht) == (428, 146) && b.iter().all(|r| r.right > r.left) && d.pixels().iter().any(|p| *p != 0));
        }
    }
}
