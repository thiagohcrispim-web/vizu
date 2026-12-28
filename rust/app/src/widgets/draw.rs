// draw.rs - cartões do disco, do desempenho e da bateria, soltos e anexados à barra de tarefas.
use super::{perf::{self, culprit, disk_low, Cause, Perf, Tip}, Layout, View};
use crate::{ai_battery::{self, Device}, app, clean_ui::program_name, win};
use vizu_core::{canvas::Canvas, config::cfg, dib::Dib, disks::{self, size_text, Disk}, error::Res, i18n::t, reg::*, tf, ui::{kit::*, *}};
use windows::Win32::{Foundation::RECT, Graphics::Direct2D::*};

/// Margem para a sombra, sem a escala.
pub const MARGIN: f32 = 14.0;
const DISK: &str = "M22 12H2M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01";
pub const PULSE: &str = "M22 12h-4l-3 9L9 3l-3 9H2";
fn smooth() -> &'static str { t("Tudo leve", "All smooth", "Todo fluido") }
fn slow() -> &'static str { t("Lento", "Slow", "Lento") }

pub fn canvas(w: f32, h: f32) -> Res<Canvas> {
    let cv = Canvas::new(w.max(1.0) as u32, h.max(1.0) as u32)?;
    unsafe { cv.rt.Clear(None); cv.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
    Ok(cv)
}
/// Fundo dos cartões flutuantes.
pub fn surface(th: &Theme) -> Color { if th.classic { rgb(0x353A42) } else if th.neon { rgba(0x121215, 0.96) } else if th.dark { rgba(0x1F1F22, 0.97) } else { rgba(0xFFFFFF, 0.97) } }
/// Cor de aviso: no Escuro, a do texto.
pub fn highlight(th: &Theme, c: &Palette) -> Color { if cfg().theme_mode == ThemeMode::Dark as u32 { th.text } else { c.accent } }
pub fn bar(p: &Painter, c: &Palette, r: Rect, pct: f64, col: Color) {
    let hh = r.bottom - r.top;
    p.fill(r, hh / 2.0, c.track);
    let w = (r.right - r.left) * (pct / 100.0).clamp(0.0, 1.0) as f32;
    if w > 0.0 { unsafe {
        p.rt.PushAxisAlignedClip(&rect(r.left, r.top, r.left + w.max(hh), r.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
        p.fill(r, hh / 2.0, col);
        p.rt.PopAxisAlignedClip();
    } }
}
/// Título na fonte dos títulos.
pub fn title(p: &Painter, text: &str, r: Rect, size: f32, c: Color) {
    if let (Ok(f), Some(b)) = (p.format(size, BOLD, LEFT, Some("Space Grotesk"), false), p.brush(c)) {
        unsafe { p.rt.DrawText(&vizu_core::text::hs(text), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL); }
    }
}

// ---------- anexados: cabem na altura da barra de tarefas e seguem a cor dela, como o relógio ----------
/// Escala, texto e texto fraco da barra de tarefas.
pub struct Bar { pub s: f32, pub dark: bool, pub text: Color, pub text2: Color }
impl Bar {
    pub fn new(tb: &RECT) -> Self {
        let dark = win::taskbar_dark();
        Self { s: (tb.bottom - tb.top) as f32 / 48.0, dark, text: if dark { rgba(0xFFFFFF, 0.95) } else { rgb(0x1D1D1F) }, text2: if dark { rgba(0xFFFFFF, 0.62) } else { rgba(0x000000, 0.58) } }
    }
    /// Fundo quase invisível: a barra aparece por trás e o clique funciona.
    pub fn back(&self, p: &Painter, w: u32, h: u32, lit: f32) { p.fill(rect(0.0, 0.0, w as f32, h as f32), 8.0 * self.s, if lit > 0.0 { rgba(if self.dark { 0xFFFFFF } else { 0 }, lit) } else { rgba(0, 0.006) }); }
}
pub fn bar_height(tb: &RECT) -> f32 { (tb.bottom - tb.top) as f32 * 0.86 }
pub fn perf_docked(v: &View, perf: &Perf, tb: &RECT) -> Res<Dib> {
    let (th, b) = (app::theme(), Bar::new(tb));
    let s = b.s;
    let hi = match cfg().theme_mode { m if m == ThemeMode::Dark as u32 => b.text, m if m == ThemeMode::Windows as u32 => th.accent, _ => rgb(0xFF6633) };
    let mut line2 = culprit(perf);
    if line2.is_empty() { line2 = tf!(("CPU {:.0}% · Mem. {:.0}%", "CPU {:.0}% · Mem {:.0}%", "CPU {:.0}% · Mem. {:.0}%"), perf.cpu, perf.mem); }
    let cv = canvas(176.0 * s, bar_height(tb))?;
    let (rt, w, h) = (cv.rt.clone(), cv.w as f32, cv.h as f32);
    let p = Painter::new(&rt, &th, s)?;
    b.back(&p, cv.w, cv.h, if v.lit { 0.08 } else { 0.0 });
    let (cy, mut x, c) = (h / 2.0, 10.0 * s, if perf.slow { hi } else { b.text2 });
    p.feather(PULSE, rect(x, cy - 9.0 * s, x + 18.0 * s, cy + 9.0 * s), 17.0 * s, c, 2.0);
    x += 26.0 * s;
    p.fill(rect(x, cy - 10.0 * s, x + 7.0 * s, cy - 3.0 * s), 3.5 * s, c);
    p.text(if perf.slow { slow() } else { smooth() }, rect(x + 12.0 * s, cy - 16.0 * s, w - 6.0 * s, cy + s), 12.5, b.text, SEMI_BOLD, LEFT);
    p.text(&line2, rect(x, cy + s, w - 6.0 * s, cy + 17.0 * s), 11.5, b.text2, NORMAL, LEFT);
    drop(p);
    cv.finish()
}
/// Ícone e porcentagem de cada aparelho numa linha.
pub fn bat_docked(v: &View, bat: &[Device], tb: &RECT) -> Res<Dib> {
    let (th, b) = (app::theme(), Bar::new(tb));
    let (s, bat) = (b.s, &bat[..bat.len().min(4)]);
    let hi = if cfg().theme_mode == ThemeMode::Windows as u32 { th.accent } else { rgb(0xFF6633) };
    let cv = canvas(if bat.is_empty() { 120.0 } else { 14.0 + bat.len() as f32 * 70.0 } * s, bar_height(tb))?;
    let rt = cv.rt.clone();
    let p = Painter::new(&rt, &th, s)?;
    b.back(&p, cv.w, cv.h, if v.lit { 0.08 } else { 0.0 });
    let (cy, mut x) = (cv.h as f32 / 2.0, 10.0 * s);
    let line = |l: f32, r: f32| rect(l, cy - 9.0 * s, r, cy + 9.0 * s);
    if bat.is_empty() { p.text(t("Sem aparelhos", "No devices", "Sin dispositivos"), line(x, cv.w as f32 - 6.0 * s), 12.0, b.text2, NORMAL, LEFT); }
    for d in bat {
        let low = d.pct <= 15;
        p.feather(ai_battery::icon(&d.name), line(x, x + 18.0 * s), 17.0 * s, if low { hi } else { b.text2 }, 2.0);
        p.text(&format!("{}%", d.pct), line(x + 22.0 * s, x + 66.0 * s), 12.5, if low { hi } else { b.text }, SEMI_BOLD, LEFT);
        x += 70.0 * s;
    }
    drop(p);
    cv.finish()
}

// ---------- soltos ----------
/// Cartão com sombra e contorno (só `alert` destaca). Devolve o desenho pronto para receber o conteúdo.
struct Card { cv: Canvas, r: Rect }
impl Card {
    fn new(open: bool, w: f32, h: f32, s: f32) -> Res<(Self, f32)> {
        let m = MARGIN * s;
        Ok((Self { cv: canvas(w * s + 2.0 * m, h * s + 2.0 * m)?, r: rect(m, m, m + w * s, m + h * s) }, if open { 14.0 } else { 12.0 } * s))
    }
}
pub fn shown_disks() -> Vec<Disk> {
    let v = if read_bool("DiskAll", false) { disks::all() } else { vec![] };
    if v.is_empty() { disks::system().into_iter().collect() } else { v }
}
pub fn disk(v: &View, s: f32) -> Res<(Dib, Layout)> {
    let th = app::theme();
    let (c, mut lay, all) = (Palette::of(&th), Layout::default(), shown_disks());
    let (hi, n) = (highlight(&th, &c), all.len().max(1) as f32);
    let alert = all.iter().any(disk_low);
    let (cd, rad) = Card::new(v.open, if v.open { 260.0 } else { 220.0 }, if v.open { 16.0 + n * 44.0 + 12.0 + 22.0 + 10.0 + 36.0 + 16.0 } else { 56.0 + (n - 1.0) * 30.0 }, s)?;
    let (rt, r) = (cd.cv.rt.clone(), cd.r);
    let mut p = Painter::new(&rt, &th, s)?;
    p.shadow(r, rad);
    p.fill(r, rad, surface(&th));
    if alert { p.stroke(r, rad, hi, 1.5 * s); } else { p.stroke(r, rad, c.line, s); }
    let (x, xr) = (r.left + 14.0 * s, r.right - 14.0 * s);
    let used = |d: &Disk| if d.total > 0 { 100.0 * d.total.saturating_sub(d.free) as f64 / d.total as f64 } else { 0.0 };
    if !v.open {
        p.feather(DISK, rect(x, r.top, x + 16.0 * s, r.top + 56.0 * s), 16.0 * s, if alert { hi } else { th.text2 }, 2.0);
        let tx = x + 28.0 * s;
        for (i, d) in all.iter().enumerate() {
            let (low, y) = (disk_low(d), r.top + i as f32 * 30.0 * s);
            let line = rect(tx, y + 11.0 * s, xr, y + 29.0 * s);
            p.text(&format!("{}:", d.letter), line, 13.0, th.text, SEMI_BOLD, LEFT);
            let free = size_text(d.free);
            p.text(&tf!(("{} livres", "{} free", "{} libres"), free), line, 13.0, if low { th.text } else { th.text2 }, if low { SEMI_BOLD } else { NORMAL }, RIGHT);
            bar(&p, &c, rect(tx, y + 35.0 * s, xr, y + 41.0 * s), used(d), if low { hi } else { c.used });
        }
    } else {
        let mut y = r.top + 16.0 * s;
        for d in &all {
            let line = rect(x, y, xr, y + 18.0 * s);
            p.text(&format!("{}:", d.letter), line, 13.0, th.text, SEMI_BOLD, LEFT);
            let (free, total) = (size_text(d.free), size_text(d.total));
            p.text(&tf!(("{} livres de {}", "{} free of {}", "{} libres de {}"), free, total), line, 13.0, th.text2, NORMAL, RIGHT);
            bar(&p, &c, rect(x, y + 24.0 * s, xr, y + 30.0 * s), used(d), if disk_low(d) { hi } else { c.used });
            y += 44.0 * s;
        }
        y += 2.0 * s;
        p.fill(rect(x, y, xr, y + s), 0.0, c.line);
        y += 10.0 * s;
        let found = match read_dword("CleanLastFound", u32::MAX) {
            u32::MAX => t("Ainda sem análise", "Not scanned yet", "Aún sin análisis").into(),
            0 => t("Tudo limpo na última análise", "All clean at the last scan", "Todo limpio en el último análisis").into(),
            mb => { let m = size_text((mb as u64) << 20); tf!(("Última análise: {} para liberar", "Last scan: {} to free up", "Último análisis: {} para liberar"), m) }
        };
        p.text(&found, rect(x, y, xr, y + 20.0 * s), 12.5, th.text2, NORMAL, LEFT);
        y += 32.0 * s;
        lay.btn = rect(x, y, xr, y + 36.0 * s);
        button(&mut p, &c, lay.btn, t("Abrir a Limpeza", "Open Cleanup", "Abrir Limpieza"), Button { primary: true, hot: v.hot == super::BTN, ..Default::default() });
    }
    drop(p);
    Ok((cd.cv.finish()?, lay))
}
/// `tips`: a lista do Otimizar, quando ela está aberta.
pub fn perf(v: &View, perf: &Perf, tips: Option<&[Tip]>, s: f32) -> Res<(Dib, Layout)> {
    let th = app::theme();
    let (c, mut lay, alert) = (Palette::of(&th), Layout::default(), perf.slow);
    let hi = highlight(&th, &c);
    let h = match tips {
        _ if !v.open => 60.0,
        Some(o) => 16.0 + 48.0 + if o.is_empty() { 40.0 } else { o.len() as f32 * 54.0 } + 14.0 + 36.0 + 16.0,
        None => 16.0 + 48.0 + 4.0 * 40.0 + 22.0 + perf.top.len() as f32 * 32.0 + 14.0 + 36.0 + 16.0,
    };
    let (cd, rad) = Card::new(v.open, if v.open { 280.0 } else { 220.0 }, h, s)?;
    let (rt, r) = (cd.cv.rt.clone(), cd.r);
    let mut p = Painter::new(&rt, &th, s)?;
    p.shadow(r, rad);
    p.fill(r, rad, surface(&th));
    if alert { p.stroke(r, rad, hi, 1.5 * s); } else { p.stroke(r, rad, c.line, s); }
    let (x, xr, mut y, state) = (r.left + 14.0 * s, r.right - 14.0 * s, r.top + 16.0 * s, if alert { hi } else { th.text2 });
    if !v.open {
        p.feather(PULSE, rect(x, r.top, x + 16.0 * s, r.bottom), 16.0 * s, state, 2.0);
        let tx = x + 28.0 * s;
        p.fill(rect(tx, r.top + 17.0 * s, tx + 8.0 * s, r.top + 25.0 * s), 4.0 * s, state);
        p.text(if alert { slow() } else { smooth() }, rect(tx + 14.0 * s, r.top + 11.0 * s, xr, r.top + 31.0 * s), 13.0, th.text, SEMI_BOLD, LEFT);
        let mut sub = culprit(perf);
        if sub.is_empty() { sub = tf!(("CPU {:.0}% · Memória {:.0}%", "CPU {:.0}% · Memory {:.0}%", "CPU {:.0}% · Memoria {:.0}%"), perf.cpu, perf.mem); }
        p.text(&sub, rect(tx, r.top + 31.0 * s, xr, r.top + 49.0 * s), 12.5, th.text2, NORMAL, LEFT);
    } else if let Some(tips) = tips {
        title(&p, t("Otimizar", "Optimize", "Optimizar"), rect(x, y, xr, y + 20.0 * s), 16.0, th.text);
        p.text(t("Marque o que fazer agora.", "Choose what to do now.", "Marca qué hacer ahora."), rect(x, y + 24.0 * s, xr, y + 42.0 * s), 12.5, th.text2, NORMAL, LEFT);
        y += 48.0 * s;
        if tips.is_empty() {
            p.text(t("Nada a melhorar agora.", "Nothing to improve right now.", "Nada que mejorar ahora."), rect(x, y, xr, y + 30.0 * s), 13.0, th.text, NORMAL, LEFT);
            y += 40.0 * s;
        }
        for (i, o) in tips.iter().enumerate() {
            let line = rect(x - 6.0 * s, y, xr + 6.0 * s, y + 50.0 * s);
            lay.items.push(line);
            if v.hot == super::ITEM + i { p.fill(line, 8.0 * s, c.hover); }
            checkbox(&mut p, &c, rect(x, y + 9.0 * s, x + 18.0 * s, y + 27.0 * s), if o.on { Check::On } else { Check::Off });
            p.text(&o.title, rect(x + 28.0 * s, y + 6.0 * s, xr, y + 26.0 * s), 13.5, th.text, MEDIUM, LEFT);
            p.text(&o.sub, rect(x + 28.0 * s, y + 26.0 * s, xr, y + 44.0 * s), 12.0, th.text2, NORMAL, LEFT);
            y += 54.0 * s;
        }
        y += 14.0 * s;
        let half = if tips.is_empty() { xr - x } else { (xr - x - 8.0 * s) / 2.0 }; // nada a fazer: só Voltar
        lay.back = rect(x, y, x + half, y + 36.0 * s);
        button(&mut p, &c, lay.back, t("Voltar", "Back", "Volver"), Button { hot: v.hot == super::BACK, ..Default::default() });
        if !tips.is_empty() {
            let any = tips.iter().any(|o| o.on);
            let at = rect(x + half + 8.0 * s, y, xr, y + 36.0 * s);
            button(&mut p, &c, at, t("Aplicar", "Apply", "Aplicar"), Button { primary: true, hot: v.hot == super::APPLY && any, disabled: !any, ..Default::default() });
            if any { lay.apply = at; }
        }
    } else {
        p.fill(rect(x, y + 6.0 * s, x + 8.0 * s, y + 14.0 * s), 4.0 * s, state);
        title(&p, if alert { t("O PC está lento", "Your PC is slow", "El PC está lento") } else { smooth() }, rect(x + 16.0 * s, y, xr, y + 20.0 * s), 16.0, th.text);
        let why = if !alert { t("Nada pesando agora.", "Nothing heavy right now.", "Nada pesado ahora.") } else { match perf.cause {
            Some(Cause::Mem) => t("A memória está quase cheia.", "Memory is almost full.", "La memoria está casi llena."),
            Some(Cause::Disk) => t("O disco está ocupado o tempo todo.", "The disk is busy all the time.", "El disco está ocupado todo el tiempo."),
            _ => t("Um programa está usando quase toda a CPU.", "An app is using almost all the CPU.", "Un programa usa casi toda la CPU."),
        } };
        p.text(why, rect(x, y + 24.0 * s, xr, y + 42.0 * s), 12.5, th.text2, NORMAL, LEFT);
        y += 48.0 * s;
        let whole = |v: f64| format!("{}%", (v + 0.5) as i32);
        let hot = |cause| alert && perf.cause == Some(cause);
        let d = disks::system().unwrap_or(Disk { letter: 'C', total: 0, free: 0 });
        for (name, value, pct, hot) in [
            ("CPU", whole(perf.cpu), perf.cpu, hot(Cause::Cpu)), (t("Memória", "Memory", "Memoria"), whole(perf.mem), perf.mem, hot(Cause::Mem)),
            (t("Disco (atividade)", "Disk (activity)", "Disco (actividad)"), whole(perf.disk), perf.disk, hot(Cause::Disk)),
            (t("Espaço livre em C:", "Free space on C:", "Espacio libre en C:"), size_text(d.free), if d.total > 0 { 100.0 * d.free as f64 / d.total as f64 } else { 0.0 }, disk_low(&d)),
        ] {
            let line = rect(x, y, xr, y + 18.0 * s);
            p.text(name, line, 13.0, th.text, if hot { SEMI_BOLD } else { MEDIUM }, LEFT);
            p.text(&value, line, 13.0, if hot { th.text } else { th.text2 }, if hot { SEMI_BOLD } else { NORMAL }, RIGHT);
            bar(&p, &c, rect(x, y + 24.0 * s, xr, y + 30.0 * s), pct, if hot { hi } else { c.used });
            y += 40.0 * s;
        }
        p.text_spaced(t("O QUE ESTÁ PESANDO", "WHAT'S HEAVY", "LO QUE PESA"), rect(x, y, x + 150.0 * s, y + 18.0 * s), 11.0, th.text2, SEMI_BOLD, 0.08);
        y += 22.0 * s;
        for (i, u) in perf.top.iter().enumerate() {
            p.fill(rect(x, y, xr, y + s), 0.0, c.line);
            let value = match perf.cause { Some(Cause::Mem) => size_text(u.mem), Some(Cause::Disk) => size_text(u.io) + "/s", _ => format!("{} CPU", whole(u.cpu)) };
            let mut right = xr;
            if i == 0 && alert && perf::closable(u) { // só programas com janela, nunca processos do Windows
                let label = t("Fechar", "Close", "Cerrar");
                lay.close = rect(xr - p.measure(label, 12.5, NORMAL) - 20.0 * s, y + 5.0 * s, xr, y + 27.0 * s);
                if v.hot == super::CLOSE { p.fill(lay.close, 7.0 * s, c.hover); }
                p.stroke(lay.close, 7.0 * s, c.line, s);
                p.text(label, lay.close, 12.5, th.text, NORMAL, CENTER);
                right = lay.close.left - 10.0 * s;
            }
            let w = p.measure(&value, 13.0, NORMAL) + 4.0 * s;
            p.text(&value, rect(right - w, y, right, y + 32.0 * s), 13.0, th.text2, NORMAL, RIGHT);
            p.text(&program_name(&u.exe), rect(x, y, right - w - 8.0 * s, y + 32.0 * s), 13.0, th.text, NORMAL, LEFT);
            y += 32.0 * s;
        }
        y += 14.0 * s;
        let half = (xr - x - 8.0 * s) / 2.0;
        (lay.btn, lay.opt) = (rect(x, y, x + half, y + 36.0 * s), rect(x + half + 8.0 * s, y, xr, y + 36.0 * s));
        button(&mut p, &c, lay.btn, t("Limpeza", "Cleanup", "Limpieza"), Button { hot: v.hot == super::BTN, ..Default::default() });
        button(&mut p, &c, lay.opt, t("Otimizar", "Optimize", "Optimizar"), Button { primary: true, hot: v.hot == super::OPT, ..Default::default() });
    }
    drop(p);
    Ok((cd.cv.finish()?, lay))
}
/// Fechado mostra até 4 aparelhos; aberto, todos e "Atualizar".
pub fn bat(v: &View, bat: &[Device], s: f32) -> Res<(Dib, Layout)> {
    let th = app::theme();
    let (c, mut lay) = (Palette::of(&th), Layout::default());
    let (hi, n) = (highlight(&th, &c), if v.open { bat.len() } else { bat.len().min(4) });
    let (cd, rad) = Card::new(v.open, if v.open { 260.0 } else { 220.0 }, 12.0 + n.max(1) as f32 * 34.0 + 8.0 + if v.open { 8.0 + 36.0 + 8.0 } else { 0.0 }, s)?;
    let (rt, r) = (cd.cv.rt.clone(), cd.r);
    let mut p = Painter::new(&rt, &th, s)?;
    p.shadow(r, rad);
    p.fill(r, rad, surface(&th));
    if bat.iter().any(|d| d.pct <= 15) { p.stroke(r, rad, hi, 1.5 * s); }
    let (x, xr, mut y) = (r.left + 14.0 * s, r.right - 14.0 * s, r.top + 12.0 * s);
    if bat.is_empty() {
        let text = if ai_battery::scanning() { t("Procurando aparelhos…", "Looking for devices…", "Buscando dispositivos…") } else { t("Nenhum aparelho com bateria", "No device with a battery", "Ningún dispositivo con batería") };
        p.text(text, rect(x, y, xr, y + 34.0 * s), 12.5, th.text2, NORMAL, LEFT);
        y += 34.0 * s;
    }
    for d in &bat[..n] {
        let (low, value) = (d.pct <= 15, format!("{}%", d.pct));
        p.feather(ai_battery::icon(&d.name), rect(x, y + s, x + 15.0 * s, y + 16.0 * s), 15.0 * s, if low { hi } else { th.text2 }, 2.0);
        let w = p.measure(&value, 13.0, NORMAL) + 4.0 * s;
        p.text(&value, rect(xr - w, y, xr, y + 18.0 * s), 13.0, if low { th.text } else { th.text2 }, if low { SEMI_BOLD } else { NORMAL }, RIGHT);
        p.text(&d.name, rect(x + 24.0 * s, y, xr - w - 6.0 * s, y + 18.0 * s), 13.0, th.text, MEDIUM, LEFT);
        bar(&p, &c, rect(x + 24.0 * s, y + 23.0 * s, xr, y + 28.0 * s), d.pct as f64, if low { hi } else { c.used });
        y += 34.0 * s;
    }
    if v.open {
        y += 16.0 * s;
        lay.btn = rect(x, y, xr, y + 36.0 * s);
        button(&mut p, &c, lay.btn, t("Atualizar", "Refresh", "Actualizar"), Button { hot: v.hot == super::BTN, ..Default::default() });
    }
    drop(p);
    Ok((cd.cv.finish()?, lay))
}
