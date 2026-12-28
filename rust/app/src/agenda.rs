//! Fonte: Agenda.inc.h (janela DesignThumbsAgenda) e a parte de agenda.txt do Clock.inc.h. Dono: B.
//! data.rs: o arquivo e as datas. reminder.rs: os avisos no canto. Aqui: a janela (dia, semana e novo evento).
mod data;
mod reminder;
pub use data::*;
pub use reminder::check as check_reminders;
use crate::{app, clock, gcal, widgets::kit::*, win::{self, Place, Window, HANDLED}};
use std::cell::RefCell;
use vizu_core::{error::Res, i18n::t, ical, tf, ui::{kit::{accent_of, on_accent_of}, *}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::*, Gdi::*}, System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT, SystemInformation::GetTickCount64}, UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};
use windows_numerics::{Matrix3x2, Vector2};

const PREV: i32 = 1;
const TODAY: i32 = 2;
const NEXT: i32 = 3;
const CLOSE: i32 = 4;
const WEEK: i32 = 10;
const FIELD: i32 = 20;
const DUR: i32 = 30;
const ALERT: i32 = 40;
const SAVE: i32 = 50;
const DELETE: i32 = 51;
const CANCEL: i32 = 52;
const MORE: i32 = 53;
const EVENT: i32 = 100;
const DURS: [i32; 3] = [15, 30, 60];
const BITS: [u32; 3] = [ALERT_10, ALERT_5, ALERT_0];
const AWAY: POINT = POINT { x: -100_000, y: -100_000 };
/// Letras que cabem no título.
const MAX_TITLE: usize = 80;

#[derive(Clone, Default)]
struct Ui {
    wnd: Option<HWND>,
    /// O dia na tela.
    day: i64,
    hits: Vec<(i32, Rect)>, hot: i32,
    /// Campo com foco: 0 título, 1 dia, 2 hora.
    field: Option<usize>, text: [String; 3], dur: i32, alerts: u32,
    /// Compromisso em edição (índice na lista do arquivo).
    edit: Option<usize>,
    /// Erro do formulário.
    msg: &'static str,
    /// Todos os de dia inteiro à mostra.
    all_open: bool,
    closing: bool, down: bool, mouse: POINT, light: (f32, f32),
}
#[derive(Default)]
struct Gfx { surf: Surface, an: Anim }
thread_local! {
    static UI: RefCell<Ui> = RefCell::default();
    static GFX: RefCell<Gfx> = RefCell::default();
}
fn upd<R>(f: impl FnOnce(&mut Ui) -> R) -> R { UI.with_borrow_mut(f) }
fn window() -> Option<HWND> { upd(|u| u.wnd) }
/// Redesenha a janela, se estiver aberta.
pub fn repaint() { if let Some(h) = window() { win::invalidate(h); } }

impl Ui {
    fn reset_form(&mut self) {
        let h = (now().rem_euclid(DAY) / 60 + 1).min(23);
        (self.edit, self.msg, self.text, self.dur, self.alerts, self.field) = (None, "", [String::new(), dm(self.day), format!("{h:02}:00")], 30, ALERT_10 | ALERT_5, Some(0));
    }
    /// O formulário vira um compromisso; Err = aviso e o campo com erro.
    fn read_form(&self) -> Result<Item, (&'static str, usize)> {
        let pair = |s: &str, sep: char| -> Option<(i32, i32)> { let (a, rest) = number(s)?; Some((a, number(rest.strip_prefix(sep)?)?.0)) };
        let title = self.text[0].trim_matches(' ');
        if title.is_empty() { return Err((t("Escreva um título.", "Type a title.", "Escribe un título."), 0)); }
        let Some((d, m)) = pair(&self.text[1], '/').filter(|(d, m)| (1..=31).contains(d) && (1..=12).contains(m)) else { return Err((t("Dia inválido (use dd/mm).", "Invalid day (use dd/mm).", "Día inválido (usa dd/mm)."), 1)) };
        let Some((h, mi)) = pair(&self.text[2], ':').filter(|(h, m)| (0..=23).contains(h) && (0..=59).contains(m)) else { return Err((t("Hora inválida (use hh:mm).", "Invalid time (use hh:mm).", "Hora inválida (usa hh:mm)."), 2)) };
        let y = ical::from_civil(self.day).0;
        if d > ical::days_in(y, m) { return Err((t("Essa data não existe.", "That date doesn't exist.", "Esa fecha no existe."), 1)); }
        Ok(Item { at: at(y, m, d, h, mi), title: title.into(), dur: self.dur, alerts: self.alerts, google: false, all_day: false, cont: false })
    }
    /// Letra digitada no campo com foco (dia e hora: só dígitos; o separador entra sozinho).
    fn type_char(&mut self, c: char) {
        let Some(i) = self.field else { return };
        let f = &mut self.text[i];
        let n = f.chars().count();
        if i == 0 { if n < MAX_TITLE { f.push(c); } return; }
        let sep = if i == 1 { '/' } else { ':' };
        if c == sep && n == 2 { f.push(c); return; }
        if !c.is_ascii_digit() || n >= 5 { return; }
        if n == 2 { f.push(sep); }
        f.push(c);
    }
}

// ---------- desenho ----------
/// Colunas dos compromissos que se sobrepõem na tela: (coluna, quantas). `v`: início e fim, em ordem de início.
fn columns(v: &[(f32, f32)]) -> Vec<(usize, usize)> {
    let mut r = vec![(0, 1); v.len()];
    let (mut first, mut end, mut cols) = (0, -1.0f32, Vec::<f32>::new());
    for (i, (y0, y1)) in v.iter().enumerate() {
        if i > first && *y0 >= end { for c in &mut r[first..i] { c.1 = cols.len(); } cols.clear(); first = i; }
        let c = cols.iter().position(|e| *e <= *y0).unwrap_or(cols.len());
        if c == cols.len() { cols.push(*y1); } else { cols[c] = *y1; }
        r[i].0 = c;
        end = end.max(*y1);
    }
    for c in &mut r[first..] { c.1 = cols.len(); }
    r
}
/// Desenha e devolve as áreas de clique; None = a animação de fechar acabou.
fn draw(rt: &ID2D1RenderTarget, an: &mut Anim, s: f32, u: &Ui) -> Option<(Vec<(i32, Rect)>, (f32, f32))> {
    let th = &*app::theme();
    let sz = unsafe { rt.Clear(Some(&th.tint)); rt.GetSize() };
    let (w, h) = (sz.width, sz.height);
    backdrop(rt, th, w, h);
    an.frame();
    let open = an.get(1, if u.closing { 0.0 } else { 1.0 }, if u.closing { 150.0 } else { 220.0 }, u.closing, false);
    if u.closing && open <= 0.001 { return None; }
    let zoom = if an.reduced { 1.0 } else { 0.98 + 0.02 * open };
    unsafe { rt.SetTransform(&Matrix3x2::scale_around(zoom, zoom, Vector2 { X: w / 2.0, Y: h / 2.0 })); }
    if open < 0.999 { push_opacity(rt, open); }
    let mut p = Painter::new(rt, th, s).ok()?.with_anim(an).with_mouse(u.mouse.x as f32, u.mouse.y as f32, u.down);
    let (acc, on_acc) = (accent_of(th), on_accent_of(th));
    let ink = |a: f32, b: f32| if th.dark { rgba(0xFFFFFF, a) } else { rgba(0, b) };
    let (sep, field, hov) = (if th.neon { rgb(0x232326) } else { ink(0.07, 0.07) }, ink(0.06, 0.045), ink(0.08, 0.05));
    let mut hits: Vec<(i32, Rect)> = vec![];
    let mut hit = |id: i32, r: Rect| { hits.push((id, r)); u.hot == id };
    let inner = inner_radius(Tokens::R_CARD, 8.0) * s; // raio de dentro dos cartões
    let (now, today) = (now(), today());

    // cabeçalho
    let (x, mut y) = (32.0 * s, 22.0 * s);
    let status = gcal::status();
    p.text(&if status.is_empty() { "AGENDA".to_owned() } else { format!("AGENDA · Google: {status}") }, rect(x, y, w - 260.0 * s, y + 16.0 * s), 11.0, th.text2, SEMI_BOLD, LEFT);
    p.text(&format!("{}, {}", week_name(dow(u.day)), day_text(u.day)), rect(x, y + 16.0 * s, w - 260.0 * s, y + 52.0 * s), 20.0, th.text, SEMI_BOLD, LEFT);
    let mut bx = w - 32.0 * s;
    let mut head = |wd: f32, step: f32| { let r = rect(bx - wd * s, y + 10.0 * s, bx, y + 44.0 * s); bx -= step * s; r };
    let r = head(34.0, 48.0);
    if hit(CLOSE, r) { p.fill(r, inner * 1.2, hov); }
    p.feather_icon("x", r, 12.0 * s, th.text2);
    let r = head(34.0, 42.0);
    p.circle_button(r, '\u{E76C}', hit(NEXT, r), NEXT, false);
    let r = head(66.0, 74.0);
    p.pill(r, t("Hoje", "Today", "Hoy"), hit(TODAY, r), false, TODAY);
    let r = head(34.0, 0.0);
    p.circle_button(r, '\u{E76B}', hit(PREV, r), PREV, false);
    y += 64.0 * s;

    // semana (segunda a domingo)
    let mon = monday(u.day);
    let items = all(mon, 7);
    let cw = (w - 2.0 * x - 48.0 * s) / 7.0;
    for i in 0..7 {
        let d = mon + i as i64;
        let l = x + i as f32 * (cw + 8.0 * s);
        let r = rect(l, y, l + cw, y + 62.0 * s);
        let (sel, hv) = (d == u.day, hit(WEEK + i, r));
        if sel { p.fill(r, inner, acc); } else if hv { p.fill(r, inner, hov); }
        p.text(week_short(dow(d)), rect(r.left, r.top + 6.0 * s, r.right, r.top + 20.0 * s), 10.5, if sel { Color { a: 0.8, ..on_acc } } else { th.text2 }, SEMI_BOLD, CENTER);
        p.text(&ical::from_civil(d).2.to_string(), rect(r.left, r.top + 20.0 * s, r.right, r.top + 44.0 * s), 16.0, if sel { on_acc } else if d == today { acc } else { th.text }, SEMI_BOLD, CENTER);
        if items.iter().any(|a| a.day() == d) { let cx = (r.left + r.right) / 2.0; p.fill(rect(cx - 2.5 * s, r.top + 48.0 * s, cx + 2.5 * s, r.top + 53.0 * s), 2.5 * s, if sel { on_acc } else { acc }); }
    }
    y += 76.0 * s;
    p.fill(rect(x, y, w - x, y + s), 0.0, sep);
    y += 14.0 * s;

    // linha do tempo (à esquerda) e formulário (à direita)
    let (fx, bottom, form_top) = (w - 300.0 * s, h - 24.0 * s, y + 6.0 * s);
    let (right, ex) = (fx - 8.0 * s, x + 40.0 * s);
    let (all_day, mut hours): (Vec<usize>, Vec<usize>) = (0..items.len()).filter(|i| items[*i].day() == u.day).partition(|i| items[*i].all_day);
    for (k, i) in all_day.iter().take(if u.all_open { 9 } else { 3 }).enumerate() { // dia inteiro: faixas acima das horas
        let more = !u.all_open && k == 2 && all_day.len() > 3;
        let r = rect(ex, y + 2.0 * s, right, y + 26.0 * s);
        let hv = hit(if more { MORE } else { EVENT + *i as i32 }, r);
        p.fill(r, inner * 0.7, if hv { hov } else { field });
        let label = if more { tf!(("Mais {} de dia inteiro", "{} more all-day events", "{} más de todo el día"), all_day.len() - 2) } else { items[*i].title.clone() };
        p.text(&label, rect(r.left + 12.0 * s, r.top, r.right - 8.0 * s, r.bottom), 12.5, if more { th.text2 } else { th.text }, SEMI_BOLD, LEFT);
        y += 28.0 * s;
    }
    let top = if all_day.is_empty() { form_top } else { y + 8.0 * s };
    hours.sort_by_key(|i| items[*i].at);
    let in_day = |i: usize| items[i].at.rem_euclid(DAY);
    let (mut h0, mut h1) = (8, 19);
    for i in &hours { let m = in_day(*i); (h0, h1) = (h0.min(m / 60), h1.max((m / 60 + (m % 60 + items[*i].dur as i64 + 59) / 60).min(24))); }
    let clock_min = now.rem_euclid(DAY);
    if u.day == today { (h0, h1) = (h0.min(clock_min / 60), h1.max((clock_min / 60 + 1).min(24))); }
    let hour_h = (bottom - top) / (h1 - h0) as f32;
    let y_of = |min: i64| top + (min - h0 * 60) as f32 / 60.0 * hour_h;
    for hh in h0..h1 {
        let yy = y_of(hh * 60);
        p.fill(rect(x, yy, right, yy + s), 0.0, sep);
        p.text(&format!("{hh:02}:00"), rect(x, yy + 2.0 * s, x + 50.0 * s, yy + 16.0 * s), 12.0, th.text2, NORMAL, LEFT);
    }
    let next = hours.iter().copied().find(|i| !items[*i].cont && items[*i].at >= now);
    let spans: Vec<(f32, f32)> = hours.iter().map(|i| { let y0 = y_of(in_day(*i)); (y0, (y0 + 26.0 * s).max(y0 + items[*i].dur as f32 / 60.0 * hour_h - 2.0 * s).min(bottom)) }).collect();
    for ((i, (y0, y1)), (col, cols)) in hours.iter().zip(&spans).zip(columns(&spans)) {
        let a = &items[*i];
        let wd = (right - ex - (cols - 1) as f32 * 4.0 * s) / cols as f32;
        let l = ex + col as f32 * (wd + 4.0 * s);
        let r = rect(l, y0 + s, l + wd, *y1);
        let (past, is_next, hv) = (a.at + (a.dur as i64) < now, Some(*i) == next, hit(EVENT + *i as i32, r));
        let strong = is_next || Some(*i) == u.edit;
        if is_next && th.neon { p.neon(r, 12.5 * s, 1.0); }
        p.fill(r, inner, if hv { ink(0.12, 0.08) } else if !strong { field } else if th.neon { rgba(neon_color(), 0.14) } else { ink(0.10, 0.07) });
        p.fill(rect(r.left, r.top + 4.0 * s, r.left + 3.0 * s, r.bottom - 4.0 * s), 1.5 * s, if strong { acc } else { ink(0.25, 0.25) });
        let k = if past { 0.5 } else { 1.0 };
        let (tc, t2) = (fade(th.text, k), fade(th.text2, k));
        let when = if a.dur != 0 { format!("{} – {}", hm(a.at), hm(a.at + a.dur as i64)) } else { hm(a.at) };
        let (tall, wide) = (r.bottom - r.top > 40.0 * s, r.right - r.left > 260.0 * s);
        // Diferente do C++, que multiplicava a altura (já em pixels) pela escala de novo: em telas acima de 100% o título baixo saía do lugar.
        p.text(&a.title, rect(r.left + 12.0 * s, r.top + 4.0 * s, r.right - if wide { 112.0 } else { 8.0 } * s, if tall { r.top + 22.0 * s } else { r.bottom - 4.0 * s }), 13.0, tc, if is_next { BOLD } else { SEMI_BOLD }, LEFT);
        if tall { p.text(&when, rect(r.left + 12.0 * s, r.top + 22.0 * s, r.right - 12.0 * s, r.top + 38.0 * s), 11.0, t2, NORMAL, LEFT); }
        else if wide { p.text(&when, rect(r.right - 110.0 * s, r.top, r.right - 10.0 * s, r.bottom), 11.0, t2, NORMAL, RIGHT); }
        if is_next && tall {
            let left = a.at - now;
            let b = if left < 60 { tf!(("EM {} MIN", "IN {} MIN", "EN {} MIN"), left) } else { tf!(("EM {} H", "IN {} H", "EN {} H"), left / 60) };
            p.text(&b, rect(r.right - 100.0 * s, r.top + 4.0 * s, r.right - 10.0 * s, r.top + 22.0 * s), 10.5, acc, BOLD, RIGHT);
        }
    }
    if hours.is_empty() && all_day.is_empty() { p.text(t("Nenhum evento neste dia.", "No events on this day.", "Ningún evento este día."), rect(ex, top + 20.0 * s, right, top + 44.0 * s), 14.0, th.text2, NORMAL, LEFT); }
    if u.day == today { // agora
        let (yy, red) = (y_of(clock_min), rgb(0xFF3B30));
        p.fill(rect(ex - 6.0 * s, yy - 4.5 * s, ex + 3.0 * s, yy + 4.5 * s), 4.5 * s, red);
        p.fill(rect(ex, yy - 0.75 * s, right, yy + 0.75 * s), 0.0, red);
    }

    // formulário
    p.fill(rect(fx, form_top - 6.0 * s, fx + s, bottom), 0.0, sep);
    let (x0, x1) = (fx + 24.0 * s, w - 24.0 * s);
    let mut fy = form_top + 4.0 * s;
    p.text(if u.edit.is_some() { t("EDITAR EVENTO", "EDIT EVENT", "EDITAR EVENTO") } else { t("NOVO EVENTO", "NEW EVENT", "NUEVO EVENTO") }, rect(x0, fy, x1, fy + 16.0 * s), 11.0, th.text2, SEMI_BOLD, LEFT);
    fy += 50.0 * s;
    let caret = unsafe { GetTickCount64() } / 530 % 2 == 0;
    let mut input = |i: usize, label: &str, r: Rect| {
        p.text(label, rect(r.left, r.top - 18.0 * s, r.right, r.top - 2.0 * s), 12.5, th.text2, NORMAL, LEFT);
        let (focus, hv) = (u.field == Some(i), hit(FIELD + i as i32, r));
        p.fill(r, inner * 0.85, if hv && !focus { hov } else { field });
        if focus { p.stroke(r, inner * 0.85, acc, 1.2 * s); }
        let q = rect(r.left + 12.0 * s, r.top, r.right - 10.0 * s, r.bottom);
        p.text(&u.text[i], q, 13.5, th.text, NORMAL, LEFT);
        if focus && caret { let cx = q.right.min(q.left + p.measure(&u.text[i], 13.5, NORMAL) + s); p.fill(rect(cx, r.top + 10.0 * s, cx + 1.4 * s, r.bottom - 10.0 * s), 0.0, acc); }
    };
    input(0, t("Título", "Title", "Título"), rect(x0, fy, x1, fy + 38.0 * s));
    fy += 70.0 * s;
    let half = (x1 - x0 - 10.0 * s) / 2.0;
    input(1, t("Dia (dd/mm)", "Day (dd/mm)", "Día (dd/mm)"), rect(x0, fy, x0 + half, fy + 38.0 * s));
    input(2, t("Hora", "Time", "Hora"), rect(x0 + half + 10.0 * s, fy, x1, fy + 38.0 * s));
    fy += 70.0 * s;
    p.text(t("Duração", "Duration", "Duración"), rect(x0, fy - 18.0 * s, x1, fy - 2.0 * s), 12.5, th.text2, NORMAL, LEFT);
    let r = rect(x0, fy, x1, fy + 34.0 * s);
    let sel = match u.dur { 15 => 0, 60 => 2, _ => 1 };
    let hot = (DUR..DUR + 3).contains(&u.hot).then(|| (u.hot - DUR) as usize);
    for (i, q) in p.segmented(r, &["15 min", "30 min", "1 h"], Some(sel), hot, 0x6000).into_iter().enumerate() { hit(DUR + i as i32, q); }
    fy += 66.0 * s;
    p.text(t("Avisar antes", "Remind me", "Avisar antes"), rect(x0, fy - 18.0 * s, x1, fy - 2.0 * s), 12.5, th.text2, NORMAL, LEFT);
    let mut cx = x0;
    for (i, label) in ["10 min", "5 min", t("Na hora", "On time", "A la hora")].into_iter().enumerate() {
        let wd = p.measure(label, 12.5, SEMI_BOLD) + 32.0 * s;
        let r = rect(cx, fy, cx + wd, fy + 30.0 * s);
        let (on, hv) = (u.alerts & BITS[i] != 0, hit(ALERT + i as i32, r));
        if on { p.fill(r, inner * 1.07, acc); }
        else { if hv { p.fill(r, inner * 1.07, hov); } p.stroke(r, inner * 1.07, if th.neon { rgba(neon_color(), 0.5) } else { ink(0.16, 0.12) }, s); }
        p.text(label, r, 12.5, if on { on_acc } else { th.text2 }, if on { BOLD } else { SEMI_BOLD }, CENTER);
        cx += wd + 6.0 * s;
    }
    fy += 52.0 * s;
    let r = rect(x0, fy, x1, fy + 40.0 * s);
    p.pill(r, if u.edit.is_some() { t("Salvar alterações", "Save changes", "Guardar cambios") } else { t("Adicionar à agenda", "Add to agenda", "Añadir a la agenda") }, hit(SAVE, r), true, SAVE);
    fy += 48.0 * s;
    if u.edit.is_some() {
        let hw = (x1 - x0 - 8.0 * s) / 2.0;
        let (d, c) = (rect(x0, fy, x0 + hw, fy + 34.0 * s), rect(x0 + hw + 8.0 * s, fy, x1, fy + 34.0 * s));
        p.pill(d, t("Excluir", "Delete", "Eliminar"), hit(DELETE, d), false, DELETE);
        p.pill(c, t("Cancelar", "Cancel", "Cancelar"), hit(CANCEL, c), false, CANCEL);
        fy += 42.0 * s;
    }
    if !u.msg.is_empty() { p.text(u.msg, rect(x0, fy, x1, fy + 18.0 * s), 12.5, rgb(0xFF453A), SEMI_BOLD, LEFT); fy += 22.0 * s; }
    p.paragraph(t("Clique num evento para editar ou excluir. Tab passa de campo, Enter salva.", "Click an event to edit or delete it. Tab moves between fields, Enter saves.", "Haz clic en un evento para editarlo o eliminarlo. Tab cambia de campo, Enter guarda."), x0, fy, x1 - x0, 12.5, th.text2, Para::default());
    let mut light = u.light;
    if th.neon { // a janela é o cartão: luz suave que segue o cursor (apaga em ~250 ms ao sair)
        let (r, rad) = (rect(0.0, 0.0, w, h), if th.glass { 8.0 } else { 20.0 } * s);
        let over = p.over(&r);
        if over { light = (u.mouse.x as f32, u.mouse.y as f32); }
        let k = p.a(2, over as u8 as f32, if over { 300.0 } else { 250.0 }, false, false);
        if k > 0.01 {
            if let Some(b) = p.radial(light.0, light.1, 220.0 * s, rgba(neon_color(), 0.09 * k), rgba(neon_color(), 0.0)) { p.fill_brush(&r, rad, &b); }
            if let Some(b) = p.radial(light.0, light.1, 140.0 * s, rgba(neon_color(), 0.55 * k), rgba(neon_color(), 0.0)) { p.stroke_brush(&r, rad, &b, s); } // borda mais intensa perto do cursor
        }
        p.window_frame(r, rad);
    }
    unsafe { if open < 0.999 { rt.PopLayer(); } rt.SetTransform(&Matrix3x2::identity()); }
    Some((hits, light))
}
fn paint(h: HWND) {
    let u = upd(|u| u.clone());
    let done = GFX.with_borrow_mut(|g| {
        let rt = g.surf.begin(h)?;
        let r = draw(&rt, &mut g.an, win::scale(h), &u);
        if !g.surf.end() { win::invalidate(h); }
        g.an.pump(h);
        Some(r)
    });
    match done {
        Some(Some((hits, light))) => upd(|u| (u.hits, u.light) = (hits, light)),
        Some(None) if u.closing => unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(1), LPARAM(0)); },
        _ => {}
    }
}

// ---------- ações ----------
fn save_form() {
    let (r, edit) = upd(|u| (u.read_form(), u.edit));
    let item = match r { Ok(i) => i, Err((msg, field)) => return upd(|u| (u.msg, u.field) = (msg, Some(field))) };
    let day = item.day();
    let saved = load().and_then(|mut v| {
        match edit.filter(|i| *i < v.len()) { Some(i) => v[i] = item, None => v.push(item) }
        save(&v)
    });
    if saved.is_err() { return save_failed(); } // o evento não some da tela
    upd(|u| { u.day = day; u.reset_form(); });
    clock::render();
}
fn save_failed() { upd(|u| u.msg = t("Não foi possível salvar a agenda. Verifique o disco e tente de novo.", "Couldn't save the agenda. Check the disk and try again.", "No se pudo guardar la agenda. Revisa el disco e inténtalo de nuevo.")); }
fn action(h: HWND, id: i32) {
    let day = match id {
        CLOSE => return close(h),
        PREV | NEXT => upd(|u| u.day + if id == NEXT { 1 } else { -1 }),
        TODAY => today(),
        WEEK..17 => upd(|u| monday(u.day)) + (id - WEEK) as i64,
        FIELD..23 => return upd(|u| u.field = Some((id - FIELD) as usize)),
        DUR..33 => return upd(|u| u.dur = DURS[(id - DUR) as usize]),
        ALERT..43 => return upd(|u| u.alerts ^= BITS[(id - ALERT) as usize]),
        SAVE => return save_form(),
        CANCEL => return upd(Ui::reset_form),
        MORE => return upd(|u| u.all_open = true),
        DELETE => {
            let Some(i) = upd(|u| u.edit) else { return };
            if load().and_then(|mut v| { if i < v.len() { v.remove(i); save(&v)?; } Ok(()) }).is_err() { return save_failed(); }
            clock::render();
            return upd(Ui::reset_form);
        }
        EVENT.. => {
            let (i, v) = ((id - EVENT) as usize, load().unwrap_or_default());
            return upd(|u| match v.into_iter().nth(i) {
                Some(a) => {
                    (u.edit, u.msg, u.alerts, u.field) = (Some(i), "", a.alerts, Some(0));
                    u.dur = if a.dur <= 15 { 15 } else if a.dur >= 60 { 60 } else { 30 };
                    u.text = [a.title, dm(a.at.div_euclid(DAY)), hm(a.at)];
                }
                None => u.msg = t("Evento do Google: só leitura.", "Google event: read only.", "Evento de Google: solo lectura."), // vêm depois dos seus
            });
        }
        _ => return,
    };
    upd(|u| { (u.day, u.all_open) = (day, false); if u.edit.is_none() { u.text[1] = dm(day); } });
}
fn clipboard_text(h: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(h)).ok()?;
        let r = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|d| {
            let g = HGLOBAL(d.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() { return None; }
            let s = vizu_core::text::from_wide(std::slice::from_raw_parts(p, GlobalSize(g) / 2));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        r
    }
}
fn on_char(h: HWND, c: u16) {
    if upd(|u| u.field.is_none()) { return; }
    upd(|u| u.msg = "");
    match c {
        8 => upd(|u| if let Some(i) = u.field { u.text[i].pop(); }),
        9 => { let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0; upd(|u| u.field = u.field.map(|f| (f + if back { 2 } else { 1 }) % 3)) }
        13 => save_form(),
        22 => if let Some(s) = clipboard_text(h) { upd(|u| if u.field == Some(0) { for c in s.chars().filter(|c| *c >= ' ') { u.type_char(c); } } else { for c in s.trim().chars() { u.type_char(c); } }); },
        32.. => type_unit(c),
        _ => {}
    }
}
/// O WM_CHAR manda um emoji em duas metades.
fn type_unit(c: u16) {
    thread_local! { static HIGH: std::cell::Cell<u16> = const { std::cell::Cell::new(0) }; }
    let high = HIGH.take();
    if (0xD800..0xDC00).contains(&c) { return HIGH.set(c); }
    let units = if (0xDC00..0xE000).contains(&c) { vec![high, c] } else { vec![c] };
    for c in char::decode_utf16(units).flatten().filter(|c| *c >= ' ') { upd(|u| u.type_char(c)); }
}
/// Some com fade e escala (~150 ms); fecha de verdade no fim (WM_CLOSE com wp = 1).
fn close(h: HWND) {
    if upd(|u| u.closing) { return; }
    if !win::visible(h) || unsafe { IsIconic(h) }.as_bool() { return destroy(h); }
    upd(|u| u.closing = true);
    win::invalidate(h);
}
/// Com foco num campo, o cursor pisca; senão, só a linha do "agora", uma vez por minuto.
fn set_timer(h: HWND) {
    let focus = upd(|u| u.field.is_some()) && unsafe { GetFocus() == h || GetForegroundWindow() == h };
    let now = unsafe { GetTickCount64() };
    win::timer(h, 1, if focus { 530 } else { (now.div_ceil(60000) * 60000 - now + 1).min(60000) as u32 });
}

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("DesignThumbsAgenda");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let at = |p: POINT| upd(|u| u.hits.iter().rev().find(|e| hit(&e.1, p)).map_or(0, |e| e.0));
        match m {
            WM_NCHITTEST => {
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                return Some(LRESULT(if (p.y as f32) < 78.0 * win::scale(h) && at(p) == 0 { HTCAPTION } else { HTCLIENT } as isize));
            }
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                let hot = at(p);
                if upd(|u| { u.mouse = p; std::mem::replace(&mut u.hot, hot) }) != hot || app::theme().neon { win::invalidate(h); }
                track_leave(h);
            }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(match upd(|u| u.hot) { FIELD..23 => IDC_IBEAM, 0 => IDC_ARROW, _ => IDC_HAND }); return Some(LRESULT(1)); }
            WM_MOUSELEAVE => { upd(|u| (u.hot, u.mouse, u.down) = (0, AWAY, false)); win::invalidate(h); }
            WM_LBUTTONUP => { upd(|u| u.down = false); win::invalidate(h); }
            WM_LBUTTONDOWN => {
                upd(|u| u.down = true);
                match at(win::point(lp)) { 0 => upd(|u| u.field = None), id => action(h, id) }
                if window().is_some() { set_timer(h); win::invalidate(h); }
            }
            WM_CHAR => { on_char(h, wp.0 as u16); win::invalidate(h); }
            WM_KEYDOWN => if wp.0 == VK_ESCAPE.0 as usize { if upd(|u| u.edit.is_some()) { upd(Ui::reset_form); win::invalidate(h); } else { close(h); } },
            WM_TIMER => { if wp.0 == ANIM_TICK { win::kill_timer(h, wp.0); } else { set_timer(h); } win::invalidate(h); }
            WM_SIZE => GFX.with_borrow(|g| g.surf.resize(win::lo(lp.0), win::hi(lp.0))),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || paint(h)),
            WM_CLOSE => if wp.0 == 1 { destroy(h) } else { close(h) },
            WM_DESTROY => { win::kill_timer(h, ANIM_TICK); GFX.take(); UI.take(); }
            _ => return None,
        }
        HANDLED
    }
}
/// Abre a janela da Agenda, ou traz para a frente (OpenAgendaWindow).
pub fn open() -> Res<()> {
    if let Some(h) = window() { unsafe { let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); } return Ok(()); }
    let mon = unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) };
    let area = win::monitor_info(mon).rcWork;
    let (mut dx, mut dy) = (96, 96);
    unsafe { let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy); }
    let s = dx as f32 / 96.0;
    let (w, h) = ((880.0 * s) as i32, ((700.0 * s) as i32).min(area.bottom - area.top - 40));
    let mut u = Ui { day: today(), mouse: AWAY, ..Default::default() };
    u.reset_form();
    UI.set(u);
    GFX.with_borrow_mut(|g| g.an.start(1, 0.0, 1.0, 220.0, false)); // janela nova: fade + escala 0,98 -> 1
    let wnd = win::create::<Wnd>(WS_EX_APPWINDOW, "Agenda — Vizu", WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU, Place::new(area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2, w, h), None)?;
    upd(|u| u.wnd = Some(wnd));
    enable_glass(wnd, app::theme().dark);
    unsafe { let _ = ShowWindow(wnd, SW_SHOW); let _ = SetForegroundWindow(wnd); }
    set_timer(wnd);
    Ok(())
}
/// Abre num dia, com ele já no formulário se nada estiver em edição.
pub fn open_at(day: i64) -> Res<()> {
    open()?;
    upd(|u| { u.day = day; if u.edit.is_none() { u.text[1] = dm(day); } });
    repaint();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn form(a: &str, b: &str, c: &str) -> Ui { Ui { day: ical::civil(2026, 2, 10), text: [a.into(), b.into(), c.into()], dur: 30, alerts: 1, ..Default::default() } }
    #[test]
    fn formulario() {
        let i = form("  Reunião ", "28/02", "09:05").read_form().unwrap();
        assert_eq!((i.title.as_str(), dm(i.day()), hm(i.at), i.dur, i.alerts), ("Reunião", "28/02".into(), "09:05".into(), 30, 1));
        let field = |a, b, c| form(a, b, c).read_form().err().map(|e| e.1);
        assert_eq!((field(" ", "28/02", "09:05"), field("x", "28", "09:05"), field("x", "29/02", "09:05"), field("x", "28/02", "24:00"), field("x", "32/01", "1:1")), (Some(0), Some(1), Some(1), Some(2), Some(1)));
    }
    #[test]
    fn digitar() {
        let mut u = form("", "", "");
        u.field = Some(1);
        for c in "0x611999".chars() { u.type_char(c); }
        u.field = Some(2);
        for c in "9:16:30".chars() { u.type_char(c); }
        u.field = Some(0);
        for _ in 0..200 { u.type_char('é'); }
        assert_eq!((u.text[1].as_str(), u.text[2].as_str(), u.text[0].chars().count()), ("06/11", "91:63", MAX_TITLE));
    }
    #[test]
    fn colunas() {
        assert_eq!(columns(&[(0.0, 10.0), (5.0, 8.0), (8.0, 12.0), (12.0, 20.0)]), [(0, 2), (1, 2), (1, 2), (0, 1)]);
        assert!(columns(&[]).is_empty());
    }
}
