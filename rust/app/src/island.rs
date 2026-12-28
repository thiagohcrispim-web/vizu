//! Fonte: Island.inc.h (janela, sombra, animação, monitores). Dono: B.
//! Ilha na borda da tela. Fechada: hora e data ou a atividade ao vivo (a ordem está em vizu_core::island_live). Aberta (island_open.rs): as
//! abas. Um arquivo arrastado até ela abre os alvos Guardar e Converter (island_files.rs). Protótipo: docs/design/prototipo/Configuracoes-e-Ilha.html.
//! Há uma ilha por monitor escolhido, com os mesmos dados. Cada uma são duas janelas: a de baixo só tem a sombra e deixa o clique passar; a de cima
//! tem a ilha, que nunca recebe o foco do teclado. Escondida, sobra uma faixa invisível, que percebe o cursor sem consultar a posição o tempo todo.
mod draw;
pub use draw::{bars, inset, Colors, Pen};
use crate::{agenda, ai_battery, ai_notch, app, batches, claude_ui, clock::{self, Phase}, island_files as files, island_open as open, music_ui, record_ui, settings, widgets::{draw::canvas, kit::{destroy, item, popup_quiet, track_leave}}, win::{self, Window, HANDLED}};
use draw::{Blob, Curve, Motion, Tween};
use std::cell::{Cell, RefCell};
use vizu_core::{config::lite, dib::Dib, error::Res, i18n::t, island_live::*, media::Player, reg::{read_bool, read_dword, read_str, write_dword, write_str}, tf, ui::*, win::Target};
use windows::{core::{w, BOOL, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, Gdi::*}, System::SystemInformation::GetTickCount64, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

// ---------- ajustes ----------
pub fn on() -> bool { !lite() && read_bool("Island", false) }
/// Mostra atividades com a ilha fechada.
pub fn live() -> bool { read_bool("IslandLive", true) }
/// Tamanho em %, de 80 a 120.
pub fn size() -> u32 { read_dword("IslandSize", 100).clamp(80, 120) }
/// Pílula solta em vez de Notch colado na borda.
pub fn pill() -> bool { read_dword("IslandForm", 0) == 1 }
/// Some sozinha (padrão na Pílula).
pub fn hides() -> bool { read_bool("IslandHide", pill()) }
/// Lugar na borda: o gravado ou, enquanto é arrastada, o do cursor.
pub fn place() -> Place {
    if let Some(p) = DRAG_AT.get() { return p; }
    let edge = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right][read_dword("IslandEdge", 0).min(3) as usize];
    Place { edge, pos: read_dword("IslandPos", 500).min(1000) as i32 }
}
pub fn save_place(p: Place) { write_dword("IslandEdge", p.edge as u32); write_dword("IslandPos", p.pos as u32); }
/// 0 lenta, 1 normal, 2 rápida.
pub fn speed() -> u32 { read_dword("IslandSpeed", 1).min(2) }
/// Relê IslandSpeed sem dar salto no que está em movimento.
pub fn apply_speed() { let now = ms(); CLOCK.set((now, anim_ms(), [0.6, 1.0, 1.6][speed() as usize])); }
/// Relógio das animações da ilha: o do programa vezes a velocidade dela.
pub fn ms() -> f64 { let (base, at, k) = CLOCK.get(); base + (anim_ms() - at) * k }
fn rate() -> f64 { anim_speed() as f64 * CLOCK.get().2 }

// ---------- estado ----------
/// O que o desenho lê e anima.
#[derive(Default)]
pub struct Look {
    pub open: bool, pub open_t0: f64, pub tab_t0: f64, pub tab: usize, pub tab_from: usize,
    /// 0 = segunda desta semana.
    pub day: i64,
    pub lens_x: Tween, pub lens_w: Tween,
    w: Tween, h: Tween, rad: Tween,
    /// Pílula à vista (1) ou escondida (0).
    show: Tween,
    /// Andamento da conversão.
    prog: Tween,
    /// Opacidade de cada camada: 0 fechada, 1 aberta, 2 recebendo arquivo.
    lay: [Tween; 3],
}
struct Isle {
    h: HWND, shadow: HWND, mon: HMONITOR, dev: String,
    look: Look, an: Motion, hits: Vec<(i32, Rect)>,
    kind: Kind,
    /// Quando trocou (o conteúdo novo entra esmaecendo).
    kind_t0: f64,
    /// Assinatura do último desenho: igual = não redesenha.
    drawn: String, shadow_drawn: String,
    /// Última vez que a música estava tocando.
    played: Option<u64>,
    /// Programa em tela cheia.
    hidden: bool,
    /// Ids de island_open (0 = nada). press -1: a ilha fechada; -2: um espaço vazio da aberta. Os dois servem para arrastar.
    hot: i32, press: i32, press_at: POINT,
    /// Recebe arquivos (RegisterDragDrop deu certo).
    drop: bool,
    menu: bool,
    /// Escondida, foi chamada pelo cursor; prestes a abrir.
    near: bool, arming: bool,
    /// Sendo arrastada; acabou de ser solta: só abre depois que o cursor sair.
    drag: bool, still: bool,
    /// A ilha, sem as abas nem a sombra, na tela.
    body: RECT,
    /// Ao trocar de aba a ilha muda de tamanho: onde ela estava ainda conta como dentro.
    keep: RECT,
}
impl Isle {
    fn new(h: HWND, shadow: HWND, mon: HMONITOR, dev: String) -> Self {
        Self { h, shadow, mon, dev, look: Look::default(), an: Motion::default(), hits: vec![], kind: Kind::None, kind_t0: 0.0, drawn: String::new(), shadow_drawn: String::new(), played: None, hidden: false,
            hot: 0, press: 0, press_at: POINT::default(), drop: false, menu: false, near: false, arming: false, drag: false, still: false, body: RECT::default(), keep: RECT::default() }
    }
    fn hit(&self, p: POINT) -> i32 { self.hits.iter().find(|x| hit(&x.1, p)).map_or(0, |x| x.0) }
}
thread_local! {
    static ISLES: RefCell<Vec<Isle>> = const { RefCell::new(vec![]) };
    static DRAG_AT: Cell<Option<Place>> = const { Cell::new(None) }; // enquanto arrasta, vale este lugar; ao soltar, grava
    static CLOCK: Cell<(f64, f64, f64)> = const { Cell::new((0.0, 0.0, 1.0)) };
    static SEEN: RefCell<Option<claude_ui::Notice>> = const { RefCell::new(None) }; // aviso do Claude que a pessoa já viu ao abrir a ilha
}
/// Mexe na ilha desta janela. Não chame o Windows aqui dentro (desenhar em memória pode).
fn with<T>(h: HWND, f: impl FnOnce(&mut Isle) -> T) -> Option<T> { ISLES.with_borrow_mut(|v| v.iter_mut().find(|n| n.h == h).map(f)) }
fn handles() -> Vec<HWND> { ISLES.with_borrow(|v| v.iter().map(|n| n.h).collect()) }
pub fn is_open(h: HWND) -> bool { with(h, |n| n.look.open).unwrap_or(false) }
/// O menu ou um arraste para fora está aberto: a ilha não fecha.
pub fn set_menu(h: HWND, on: bool) { with(h, |n| n.menu = on); }
/// Onde a ilha está na tela, e a escala dela.
pub fn body(h: HWND) -> (RECT, f32) { (with(h, |n| n.body).unwrap_or_default(), scale(h)) }
fn scale(h: HWND) -> f32 { win::scale(h) * size() as f32 / 100.0 }
/// A ilha mostra a música agora (ou pode mostrar a qualquer momento).
pub fn wants_music() -> bool { let live = live(); ISLES.with_borrow(|v| v.iter().any(|n| live || n.look.open)) }
/// Há uma ilha neste monitor.
pub fn on_monitor(m: HMONITOR) -> bool { ISLES.with_borrow(|v| v.iter().any(|n| n.mon == m)) }
/// Altura que a ilha fechada ocupa no topo do monitor (0 = não há ilha nele).
pub fn room(m: HMONITOR) -> i32 {
    if place().edge != Edge::Top { return 0; }
    let Some(h) = ISLES.with_borrow(|v| v.iter().find(|n| n.mon == m).map(|n| n.h)) else { return 0 };
    (if pill() { 44.0 } else { 34.0 } * scale(h)) as i32
}

// ---------- o que mostrar ----------
#[derive(Default)]
pub struct Feed { pub kind: Kind, pub mid: String, pub right: String, pub playing: bool, pub player: Option<Player>, /** Feitos e total, com mais de um arquivo. */ pub job: Option<(u32, u32)>, /** Gravando de verdade (nem pausada, nem salvando). */ pub rec_live: bool }
impl Feed {
    /// `music`: a aba precisa do player mesmo sem atividades ao vivo.
    fn read(music: bool, played: &mut Option<u64>) -> Self {
        let live = live();
        let mut f = Self { kind: Kind::Clock, ..Default::default() };
        if live || music { f.player = music_ui::pick(&music_ui::snapshot()).cloned(); }
        if live {
            let now = unsafe { GetTickCount64() };
            let next = if clock::opts().agenda_on { agenda::next() } else { None };
            if f.player.as_ref().is_some_and(|p| p.playing) { *played = Some(now); }
            let (rec, job, pomo) = (record_ui::state(), batches::progress(), clock::pomodoro());
            f.kind = pick(&Activity {
                rec: rec != record_ui::State::Idle, conv: job.is_some(), focus: pomo.is_some(), event: next.as_ref().map(|n| n.1),
                music: f.player.is_some() && played.is_some_and(|t| now - t < 60_000), // pausada: fica mais 1 minuto
            });
            f.job = job.as_ref().filter(|j| f.kind == Kind::Job && j.total > 1).map(|j| (j.done, j.total)); // um arquivo só não tem andamento para mostrar
            (f.mid, f.right) = match f.kind {
                Kind::Rec => match rec {
                    record_ui::State::Recording { paused, seconds: e } => {
                        f.rec_live = !paused;
                        (if paused { t("Gravação pausada", "Recording paused", "Grabación en pausa") } else { t("Gravando", "Recording", "Grabando") }.into(),
                         if e >= 3600 { format!("{}:{:02}:{:02}", e / 3600, e / 60 % 60, e % 60) } else { format!("{}:{:02}", e / 60, e % 60) })
                    }
                    _ => (t("Salvando o vídeo", "Saving the video", "Guardando el video").into(), String::new()),
                },
                Kind::Job => (job.map(|j| j.label).unwrap_or_default(), f.job.map_or(String::new(), |(d, n)| tf!(("{} de {}", "{} of {}", "{} de {}"), d, n))),
                Kind::Focus => pomo.map(|p| {
                    let left = p.left_ms.div_ceil(1000);
                    (if p.paused { t("Foco em pausa", "Focus paused", "Foco en pausa") } else if p.phase == Phase::Focus { t("Foco", "Focus", "Foco") } else { t("Pausa", "Break", "Pausa") }.into(), format!("{}:{:02}", left / 60, left % 60))
                }).unwrap_or_default(),
                Kind::Event => next.map(|(e, m)| (e.title, if m > 0 { format!("{m} min") } else { t("Agora", "Now", "Ahora").into() })).unwrap_or_default(),
                Kind::Music => (f.player.as_ref().map(|p| if p.title.is_empty() { music_ui::app_name(&p.app) } else { p.title.clone() }).unwrap_or_default(), String::new()),
                _ => Default::default(),
            };
        }
        let notice = claude_ui::notice();
        if notice.is_none() { SEEN.set(None); }
        if let Some(c) = notice.filter(|n| SEEN.with_borrow(|s| s.as_ref() != Some(n))) {
            f.kind = Kind::Claude;
            f.mid = if c.needs { t("Claude precisa de você", "Claude needs you", "Claude te necesita") } else { t("Claude terminou", "Claude finished", "Claude terminó") }.into();
            f.right = if c.place.chars().count() > 16 { c.place.chars().take(15).chain(['…']).collect() } else { c.place };
        }
        if f.kind == Kind::Clock { let n = agenda::now(); (f.mid, f.right) = (agenda::hm(n), format!("{} {}", open::day_short(agenda::dow(agenda::today())), vizu_core::ical::from_civil(agenda::today()).2)); }
        f.playing = f.kind == Kind::Music && f.player.as_ref().is_some_and(|p| p.playing);
        f
    }
}

// ---------- desenho ----------
/// Um quadro pronto: a ilha, a sombra (None = igual à que está na tela), onde fica e o próximo quadro (None = parada).
struct Frame { isle: Option<Dib>, shadow: Option<Dib>, x: i32, y: i32, next: Option<u32> }
struct Set { s: f32, work: RECT, full: RECT, th: Theme }
fn fit(v: f32, lo: f32, hi: f32) -> f32 { if lo > hi { (lo + hi) / 2.0 } else { v.min(hi).max(lo) } }
impl Isle {
    fn frame(&mut self, f: &Feed, set: &Set, receiving: bool, force: bool) -> Res<Option<Frame>> {
        let (s, rw, rm, th) = (set.s, set.work, set.full, &set.th);
        (self.an.now, self.an.busy, self.an.reduced) = (ms(), false, reduced_motion());
        let (now, red) = (self.an.now, self.an.reduced);
        if f.kind != self.kind { self.kind_t0 = if self.kind == Kind::None { -1e9 } else { now }; self.kind = f.kind; }
        let n = &mut self.look;
        // ---------- medidas ----------
        let pl = f.player.as_ref();
        let (ww, wh) = ((rw.right - rw.left) as f32, (rw.bottom - rw.top) as f32);
        let (pill, max_w) = (pill(), ww / s - 40.0);
        let (open_w, open_h) = (open::panel_w(n.tab).min(max_w), 32.0 + open::panel_h(n.tab, n.day, pl.is_some()));
        let mut moving = false;
        let st = if receiving { 2 } else if n.open { 1 } else { 0 }; // o que está na tela
        let big = st != 0;
        let target = if n.open { (open_w, open_h) } else { (if files::can() == 2 { 600.0 } else { 440.0f32 }.min(max_w), 166.0) }; // já aberta: não encolhe, senão o cursor ficaria de fora
        let (ds, cv) = (if red { 0.0 } else if big { 480.0 } else { 300.0 }, if big { Curve::Spring } else { Curve::Out });
        let w = n.w.get(if st == 2 { target.0 } else if n.open { open_w } else { match f.kind { Kind::Clock => 184.0, Kind::Claude => 340.0, _ => 272.0 } }, now, ds, cv, 0.0, &mut moving) * s;
        let h = n.h.get(if st == 2 { target.1 } else if n.open { open_h } else { 34.0 }, now, ds, cv, 0.0, &mut moving) * s;
        let rad = (h / 2.0).min(n.rad.get(if big { 30.0 } else if pill { 17.0 } else { 15.0 }, now, ds, Curve::Out, 0.0, &mut moving) * s);
        let mut lay = [0.0f32; 3]; // a camada que sai esmaece em 120 ms; a que entra, em 240 ms, depois de 90
        for (i, a) in lay.iter_mut().enumerate() { *a = n.lay[i].get(if st == i { 1.0 } else { 0.0 }, now, if red { 150.0 } else if st == i { 240.0 } else { 120.0 }, Curve::Linear, if st == i && !red { 90.0 } else { 0.0 }, &mut moving); }
        let [a_live, a_open, a_drop] = lay;
        let since = (now - self.kind_t0) as f32;
        let fade_in = a_live * if red { (since / 150.0).min(1.0) } else { ((since - 90.0) / 240.0).clamp(0.0, 1.0) };
        if !big && since < 330.0 { moving = true; }
        let hides = hides();
        let shown = !hides || big || self.near || self.drag;
        let show = n.show.get(if shown { 1.0 } else { 0.0 }, now, if red { 0.0 } else if shown { 260.0 } else { 200.0 }, Curve::Out, 0.0, &mut moving);
        let prog = match f.job { Some((d, t)) => n.prog.get(d as f32 / t as f32, now, if red { 0.0 } else { 240.0 }, Curve::Out, 0.0, &mut moving), None => { n.prog.set = false; 0.0 } };
        // ---------- lugar na borda, em pixels da área de trabalho ----------
        let at = place();
        let (side, up, pos) = (at.edge.side(), at.edge == Edge::Bottom, at.pos as f32 / 1000.0); // up: as abas ficam em cima
        let (tabs, names) = (n.open || a_open > 0.0, max_w >= 520.0);
        let (tabs_half, tabs_room) = (max_w.min(520.0) / 2.0 * s, (draw::TABS_GAP + draw::TABS_H) * s);
        let off = (if pill { 10.0 } else { 0.0 } - (1.0 - show) * if pill { 44.0 } else { 36.0 }) * s; // da borda até a ilha; negativo: saindo da tela
        let (x, y) = if side { // canto da ilha
            (if at.edge == Edge::Left { off } else { ww - off - w }, fit(wh * pos, h / 2.0 + 14.0 * s, wh - h / 2.0 - 14.0 * s - a_open * tabs_room) - h / 2.0)
        } else {
            let half = (w / 2.0 + 14.0 * s).max(a_open * (tabs_half + 8.0 * s));
            (fit(ww * pos, half, ww - half).round() - w / 2.0, if up { wh - off - h } else { off })
        };
        // Faixa que percebe o cursor na borda (menor que a ilha fechada). Na borda do monitor o cursor para, e 2 px bastam;
        // na barra de tarefas ou ao lado de outro monitor ele passa direto: faixa mais grossa.
        let strip_w = if side { 120.0 } else { 240.0 } * s;
        let len = if side { wh } else { ww };
        let mid0 = fit(len * pos, strip_w / 2.0, len - strip_w / 2.0) - strip_w / 2.0;
        let m = (mid0 + strip_w / 2.0) as i32;
        let (beyond, flush) = match at.edge {
            Edge::Left => (POINT { x: rm.left - 1, y: rw.top + m }, rw.left == rm.left), Edge::Right => (POINT { x: rm.right, y: rw.top + m }, rw.right == rm.right),
            Edge::Top => (POINT { x: rw.left + m, y: rm.top - 1 }, rw.top == rm.top), Edge::Bottom => (POINT { x: rw.left + m, y: rm.bottom }, rw.bottom == rm.bottom),
        };
        let thick = if flush && unsafe { MonitorFromPoint(beyond, MONITOR_DEFAULTTONULL) }.is_invalid() { 2.0 } else { (8.0 * s).ceil() };
        let (a0, a1) = (mid0.floor(), (mid0 + strip_w).ceil());
        let strip = match at.edge { Edge::Left => rect(0.0, a0, thick, a1), Edge::Right => rect(ww - thick, a0, ww, a1), Edge::Top => rect(a0, 0.0, a1, thick), Edge::Bottom => rect(a0, wh - thick, a1, wh) };
        let closed = !big && a_open <= 0.0 && a_drop <= 0.0;
        let waving = !red && if closed { f.playing } else { n.tab == open::MUSIC_TAB && pl.is_some_and(|p| p.playing) }; // as barrinhas andam
        let sig = format!("{:?}|{}|{}|{pill}{hides}{}{at:?}{s}{rw:?}{:?}", f.kind, f.mid, f.right, f.playing, pl.and_then(|p| p.cover.as_ref()).map(std::sync::Arc::as_ptr));
        if !force && closed && !moving && !waving && sig == self.drawn { return Ok(None); } // parada: só o relógio de 1 s
        self.drawn = if moving || !closed { String::new() } else { sig };

        if hides && show <= 0.0 { // escondida: só a faixa invisível, sem sombra
            let (w0, h0) = ((strip.right - strip.left) as u32, (strip.bottom - strip.top) as u32);
            let mut d = Dib::new(w0, h0).ok_or_else(|| vizu_core::error::Error::msg("sem memória"))?;
            for p in d.pixels_mut().chunks_exact_mut(4) { p[3] = 1; } // com 0 o cursor passaria direto
            self.hits.clear();
            self.shadow_drawn.clear();
            let (hx, hy) = (rw.left + strip.left as i32, rw.top + strip.top as i32);
            self.body = RECT { left: hx, top: hy, right: hx + w0 as i32, bottom: hy + h0 as i32 };
            return Ok(Some(Frame { isle: Some(d), shadow: Dib::new(2, 2), x: hx, y: hy, next: None })); // sombra vazia em vez de escondida: esconder e mostrar de novo a deixaria por cima da ilha
        }
        // ---------- a janela cobre a ilha, as abas e a sombra, sem passar da borda onde a ilha está ----------
        let (mx, mid1) = (36.0 * s, x + w / 2.0);
        let (mut wl, mut wr, mut wt, mut wb) = (x, x + w, y, y + h);
        if tabs {
            let c = fit(mid1, tabs_half, ww - tabs_half);
            (wl, wr) = (wl.min(c - tabs_half), wr.max(c + tabs_half));
            if up { wt -= tabs_room; } else { wb += tabs_room; }
        }
        let (mut y0w, mut y1w) = (((wt - 24.0 * s).floor() as i32).max(0), (wb + 34.0 * s).ceil() as i32);
        let (x0w, x1w) = match at.edge {
            Edge::Left => (0, (wr + mx).ceil() as i32), Edge::Right => ((wl - mx).floor() as i32, ww as i32),
            _ => { // o centro da janela é o da ilha: não treme durante a animação
                let (c, half) = (mid1.round() as i32, ((mid1 - wl).max(wr - mid1) + mx).ceil() as i32);
                if up { y1w = wh as i32; y0w = y0w.min(y1w - 4); } else { y0w = 0; y1w = y1w.max(4); }
                (c - half, c + half)
            }
        };
        let (wt, ht) = ((x1w - x0w).max(4) as u32, (y1w - y0w).max(4) as u32);
        let cvs = canvas(wt as f32, ht as f32)?;
        let rt = cvs.rt.clone();
        let p = Painter::new(&rt, th, s)?;
        let col = Colors::of(th);
        let edge = if th.neon { rgba(0xFFFFFF, 0.55) } else if th.dark { rgba(0xFFFFFF, 0.28) } else { rgba(0, 0.40) };
        let (l, top) = (x - x0w as f32, y - y0w as f32);
        let (r, bot, cx) = (l + w, top + h, l + w / 2.0);
        let body = rect(l, top, r, bot);
        let tabs_y = if up { top - tabs_room } else { bot + draw::TABS_GAP * s };
        // o vão entre a pílula e a borda, e entre a ilha e as abas: quase transparente, para o cursor não "sair" no caminho
        let veil = |a: f32, b: f32, c: f32, d: f32| p.fill(rect(a, b, c, d), 0.0, rgba(0, 1.0 / 255.0));
        if hides { veil(strip.left - x0w as f32, strip.top - y0w as f32, strip.right - x0w as f32, strip.bottom - y0w as f32); }
        if off > 0.0 {
            match at.edge {
                Edge::Top => veil((l + rad).floor(), 0.0, (r - rad).ceil(), (top + rad).ceil()), Edge::Bottom => veil((l + rad).floor(), (bot - rad).floor(), (r - rad).ceil(), ht as f32),
                Edge::Left => veil(0.0, top.floor(), (l + rad).ceil(), bot.ceil()), Edge::Right => veil((r - rad).floor(), top.floor(), wt as f32, bot.ceil()),
            }
        }
        if n.open {
            let (a, b, gap) = ((cx - 200.0 * s).floor(), (cx + 200.0 * s).ceil(), (draw::TABS_GAP + 4.0) * s);
            if up { veil(a, (top - gap).floor(), b, (top + 1.0).ceil()); } else { veil(a, (bot - 1.0).floor(), b, (bot + gap).ceil()); }
        }
        if pill { p.fill(body, rad, col.bg); p.stroke(body, rad, edge, 0.8 * s); }
        else if let (Ok(g), Some(b)) = (draw::shape(&p.fac, &body, rad, 12.0 * s, at.edge), p.brush(edge)) { p.fill_geometry(&g, col.bg); unsafe { rt.DrawGeometry(&g, &b, 0.8 * s, None); } }
        if th.neon && (big || f.job.is_none()) { // Crispy: fio de luz embaixo, que some nas pontas
            let y = if up { top } else { bot - s };
            let q = rect(l + w * 0.12, y, r - w * 0.12, y + s);
            let c = |a| Color { a, ..th.accent };
            if let Some(b) = p.gradient(&q, 90.0, &[(0.0, c(0.0)), (0.5, c(0.75)), (1.0, c(0.0))]) { p.fill_brush(&q, 0.0, &b); }
        }
        self.hits.clear();
        unsafe { rt.PushAxisAlignedClip(&body, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
        let mut pen = Pen { p: &p, c: &col, s, a: a_open, live: st == 1, hits: &mut self.hits, hot: self.hot, an: &mut self.an };
        if a_open > 0.0 { // o painel já nasce no lugar final: a ilha cresce em volta dele
            let (oh, ow) = (open_h * s, open_w * s);
            let pcx = match at.edge { Edge::Left => l + ow / 2.0, Edge::Right => r - ow / 2.0, _ => cx };
            draw::panels(&mut pen, n, pcx, if up { bot - oh } else if side { (top + bot - oh) / 2.0 } else { top }, max_w, pl, &mut moving);
        }
        if a_drop > 0.0 { (pen.a, pen.live) = (a_drop, false); files::draw_drop(&mut pen, &body); }
        if fade_in > 0.0 {
            let bh = h.min(34.0 * s);
            draw::line(&p, pen.an, th, f, l, r, if up { bot - bh } else { top }, bh, fade_in); // a linha fechada fica junto da borda enquanto a ilha cresce
            if f.job.is_some() { // andamento, embaixo da linha
                let (a, z, y0) = (l + 18.0 * s, r - 18.0 * s, if up { bot } else { top + bh } - 5.0 * s);
                p.fill(rect(a, y0, z, y0 + 2.0 * s), s, rgba(if th.dark { 0xFFFFFF } else { 0 }, 0.14 * fade_in));
                if prog > 0.0 { p.fill(rect(a, y0, a + (2.0 * s).max((z - a) * prog), y0 + 2.0 * s), s, fade(th.accent, fade_in)); }
            }
        }
        unsafe { rt.PopAxisAlignedClip(); }
        let mut tabs_blob = Blob { cx, w: 0.0, h: 0.0, top: tabs_y, rad: 22.0 * s, a: a_open };
        if tabs {
            (pen.a, pen.live) = (a_open, st == 1);
            let at = draw::TabsAt { c: cx, lo: 8.0 * s - x0w as f32, hi: ww - 8.0 * s - x0w as f32, y: tabs_y, up, names };
            (tabs_blob.cx, tabs_blob.w) = draw::tabs(&mut pen, n, &at, edge, &mut moving);
            tabs_blob.h = draw::TABS_H * s;
        }
        let next = if moving || self.an.busy { Some(15) } else if waving { Some(if closed { 40 } else { 66 }) } else { None };
        drop(p);
        let mut isle = cvs.finish()?;
        if moving && !closed { draw::trim_corners(&mut isle, &body, rad, if pill { 15 } else { match at.edge { Edge::Top => 12, Edge::Bottom => 3, Edge::Left => 10, Edge::Right => 5 } }); }
        let (px, py) = (rw.left + x0w, rw.top + y0w);
        self.body = RECT { left: px + l as i32, top: py + top as i32, right: px + r as i32, bottom: py + bot as i32 };
        let blobs = [Blob { cx, w, h, top, rad, a: 1.0 }, tabs_blob];
        let key = format!("{px} {py} {wt} {ht} {} {s} {blobs:.1?}", th.neon);
        let shadow = if key == self.shadow_drawn { None } else { draw::shadow(wt, ht, &blobs, s, th.neon) };
        if shadow.is_some() { self.shadow_drawn = key; }
        Ok(Some(Frame { isle: Some(isle), shadow, x: px, y: py, next }))
    }
}
/// `force`: redesenha mesmo que nada pareça ter mudado.
pub fn render(h: HWND, force: bool) {
    let Some((hidden, music, mut played, mon, shadow)) = with(h, |n| (n.hidden, n.look.open || n.look.lay[1].cur > 0.0, n.played, n.mon, n.shadow)) else { return };
    if hidden { return; }
    let mi = win::monitor_info(mon);
    if mi.rcMonitor.right <= mi.rcMonitor.left { return; } // monitor desligado: sync() cuida
    let feed = Feed::read(music, &mut played);
    let set = Set { s: scale(h), work: mi.rcWork, full: mi.rcMonitor, th: (*app::theme()).clone() };
    let receiving = files::receiving(h);
    let Some(done) = with(h, |n| { n.played = played; n.frame(&feed, &set, receiving, force) }) else { return };
    match done {
        Ok(Some(f)) => {
            match f.next { Some(ms) => win::timer(h, ANIMATE, ms), None => win::kill_timer(h, ANIMATE) }
            if let Some(d) = &f.shadow { win::present(shadow, d, f.x, f.y, 255); }
            if let Some(d) = &f.isle { win::present(h, d, f.x, f.y, 255); }
        }
        Ok(None) => win::kill_timer(h, ANIMATE),
        Err(e) => vizu_core::diag::log(&format!("ilha: {e}")),
    }
}
pub fn render_all() { for h in handles() { render(h, true); } }

fn both(h: HWND) -> [HWND; 2] { let sh = with(h, |n| n.shadow).unwrap_or_default(); [sh, h] }
fn top(h: HWND) { for w in both(h) { unsafe { let _ = SetWindowPos(w, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } } }
/// false = fica fora da gravação de tela, como a barra da gravação.
pub fn show_in_capture(show: bool) { for h in handles() { capture(h, show); } }
fn capture(h: HWND, show: bool) { for w in both(h) { unsafe { let _ = SetWindowDisplayAffinity(w, if show { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE }); } } }

/// Some em tela cheia (vídeo, jogo, apresentação) no monitor dela e volta depois.
fn update_visible(h: HWND) {
    let Some((mon, hidden)) = with(h, |n| (n.mon, n.hidden)) else { return };
    let hide = ai_notch::fullscreen_on(mon);
    if hide == hidden { return; }
    with(h, |n| {
        n.hidden = hide;
        if hide { (n.look.open, n.near) = (false, false); for a in [&mut n.look.w, &mut n.look.h, &mut n.look.rad, &mut n.look.show].into_iter().chain(&mut n.look.lay) { *a = Tween::default(); } }
    });
    if hide {
        for i in [ANIMATE, OPEN, CLOSE, OUTSIDE, HIDE] { win::kill_timer(h, i); }
        for w in [h, both(h)[0]] { unsafe { let _ = ShowWindow(w, SW_HIDE); } }
        return;
    }
    render(h, true);
    for w in both(h) { unsafe { let _ = ShowWindow(w, SW_SHOWNOACTIVATE); } }
    top(h);
}

// ---------- abrir, fechar, trocar de aba e arrastar ----------
/// O cursor está na ilha; `keep`: ou onde ela estava antes de trocar de aba.
fn over(h: HWND, keep: bool) -> bool {
    let c = win::cursor();
    unsafe { WindowFromPoint(c) == h || (keep && with(h, |n| n.keep).is_some_and(|r| PtInRect(&r, c).as_bool())) }
}
/// Arrastar: a ilha acompanha o cursor pela borda mais perto dele e fica onde for solta.
fn drag_to(h: HWND) {
    let Some((mon, dragging)) = with(h, |n| (n.mon, n.drag)) else { return };
    let (c, r) = (win::cursor(), win::monitor_info(mon).rcWork);
    if !dragging {
        if is_open(h) { set_open(h, false, None); }
        win::kill_timer(h, OPEN);
        with(h, |n| (n.drag, n.near, n.arming) = (true, true, false));
    }
    let p = snap((r.right - r.left) as f32, (r.bottom - r.top) as f32, (c.x - r.left) as f32, (c.y - r.top) as f32, 24.0 * win::scale(h));
    if DRAG_AT.replace(Some(p)) != Some(p) { render(h, true); }
}
/// `keep`: foi solta (senão, desistiu: volta ao lugar de antes).
fn drag_end(h: HWND, keep: bool) {
    if !with(h, |n| std::mem::take(&mut n.drag)).unwrap_or(false) { return; }
    if let Some(p) = DRAG_AT.take().filter(|_| keep) { save_place(p); }
    render_all();
    let still = over(h, false);
    with(h, |n| n.still = still);
    if hides() { win::timer(h, HIDE, 900); }
    ai_notch::render(); // o trilho de IA abre espaço para ela
}
/// Onde fica o centro do trilho de IA (comprimento `rail`) para não cobrir a ilha na mesma borda: o lado mais perto em que cabe. `c`: centro pedido.
pub fn out_of_way(edge: Edge, lo: i32, hi: i32, rail: i32, s: f32, c: i32) -> i32 { step_aside(place(), size(), edge, lo, hi, rail, s, c) }
#[allow(clippy::too_many_arguments)]
fn step_aside(p: Place, size: u32, edge: Edge, lo: i32, hi: i32, rail: i32, s: f32, c: i32) -> i32 {
    if p.edge != edge { return c; }
    let half = (if edge.side() { 45.0 } else { 160.0 } * s * size as f32 / 100.0) as i32;
    let (mid, away) = ((lo + (hi - lo) * p.pos / 1000).min(hi - half).max(lo + half), rail / 2 + half);
    if (c - mid).abs() >= away { return c; }
    let (before, after) = (mid - away - rail / 2 >= lo, mid + away + rail / 2 <= hi);
    if (c < mid && before) || !after { mid - away } else { mid + away }
}
/// Mostra as ilhas escondidas por um instante.
pub fn peek(ms: u32) { for h in handles() { peek_one(h, ms); } }
pub fn peek_one(h: HWND, ms: u32) { with(h, |n| n.near = true); render(h, true); win::timer(h, HIDE, ms); }
/// Aviso (Claude): aparece mesmo escondida.
pub fn alert(ms: u32) {
    SEEN.set(None);
    for h in handles() { if hides() { peek_one(h, ms); } else { render(h, true); } }
}
/// `tab`: aba em que abre (None: a última).
pub fn set_open(h: HWND, on: bool, tab: Option<usize>) {
    if !with(h, |n| !n.hidden && n.look.open != on).unwrap_or(false) { return; }
    for i in [OPEN, CLOSE, OUTSIDE, HIDE] { win::kill_timer(h, i); }
    let now = ms();
    let tab = with(h, |n| {
        n.look.open = on;
        (n.near, n.arming, n.keep, n.hot, n.press) = (false, false, RECT::default(), 0, 0);
        if on {
            let l = &mut n.look;
            if let Some(t) = tab { l.tab = t; } else if !open::tab_on(l.tab) { l.tab = open::first_tab(); }
            let today = agenda::today();
            (l.day, l.open_t0, l.tab_t0, l.tab_from) = (today - agenda::monday(today), now, -1e9, l.tab);
            (l.lens_x.set, l.lens_w.set) = (false, false);
        }
        n.look.tab
    }).unwrap_or(0);
    files::set_formats(false);
    if on {
        SEEN.set(claude_ui::notice()); // o aviso foi visto
        files::load();
        if tab == open::FILES_TAB { files::pictures(h, true); }
        music_ui::sync();
        open::read(Target::new(h), tab, true);
        top(h);
        for k in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON] { unsafe { GetAsyncKeyState(k.0 as i32); } } // esquece o clique que abriu
        win::timer(h, OUTSIDE, 50); // sem o foco, o Windows não avisa do clique fora: só enquanto aberta
    } // ao fechar, o motor de música para depois, no tempo 1
    render(h, true);
}
fn go_to_tab(h: HWND, tab: usize) {
    if tab >= open::TABS || with(h, |n| n.look.tab) == Some(tab) { return; }
    let (now, keep) = (ms(), win::window_rect(h));
    with(h, |n| { n.look.tab_from = std::mem::replace(&mut n.look.tab, tab); n.look.tab_t0 = now; n.keep = keep; });
    files::set_formats(false);
    if tab == open::AI_TAB || tab == open::HOME_TAB { open::read(Target::new(h), tab, false); }
    if tab == open::FILES_TAB { files::pictures(h, true); }
    render(h, true);
}
/// Um arquivo foi solto em Guardar: mostra a aba Arquivos.
pub fn show_files(h: HWND) {
    if !is_open(h) { return set_open(h, true, Some(open::FILES_TAB)); }
    with(h, |n| (n.look.tab_from, n.look.tab, n.look.tab_t0) = (open::FILES_TAB, open::FILES_TAB, -1e9));
    files::pictures(h, false);
    render(h, true);
}
/// Depois de soltar em Converter: fecha e mostra o andamento.
pub fn show_job(h: HWND) {
    if is_open(h) { set_open(h, false, None); }
    with(h, |n| n.still = true); // o cursor ainda está em cima: não reabre sozinha
    if hides() { peek_one(h, 2500); } else { render(h, true); }
}
/// Clique em `id`, na posição horizontal `x` (só a barra de posição usa).
fn act(h: HWND, id: i32, x: i32) {
    match id {
        i if (open::TAB0..open::TAB0 + open::TABS as i32).contains(&i) => return go_to_tab(h, (i - open::TAB0) as usize),
        i if (open::DAY0..open::DAY0 + 7).contains(&i) => { with(h, |n| n.look.day = (i - open::DAY0) as i64); return render(h, true); }
        _ if files::act(h, id) => return,
        open::TO_AGENDA => return go_to_tab(h, open::AGENDA_TAB),
        open::TO_MUSIC => return go_to_tab(h, open::MUSIC_TAB),
        open::TO_AI => return go_to_tab(h, open::AI_TAB),
        open::FOCUS => { app::show(clock::pomodoro_toggle()); return render(h, true); }
        open::GEAR => { set_open(h, false, None); return app::show(settings::open_island()); }
        open::EVENT => { // abre no dia escolhido aqui
            let day = agenda::monday(agenda::today()) + with(h, |n| n.look.day).unwrap_or(0);
            set_open(h, false, None);
            return app::show(agenda::open_at(day));
        }
        open::SIGN => { set_open(h, false, None); return app::show(ai_notch::claude_install_and_login()); }
        _ => {}
    }
    use vizu_core::media::Cmd;
    let snap = music_ui::snapshot();
    let Some(pl) = music_ui::pick(&snap) else { return };
    let cmd = match id {
        open::PREV => Cmd::Prev, open::NEXT => Cmd::Next, open::PLAY => pl.toggle_cmd(),
        open::SEEK => match with(h, |n| n.hits.iter().find(|r| r.0 == id).map(|r| r.1)).flatten() { Some(r) => music_ui::seek_to(&r, x, pl.duration), None => return },
        _ => return,
    };
    music_ui::send(&pl.app, cmd);
    win::timer(h, REPLY, 400); // redesenha logo que o player responder
}

const SECOND: usize = 1;
const ANIMATE: usize = 2;
/// Abrir ao passar o cursor.
const OPEN: usize = 3;
/// Fechar ao sair.
const CLOSE: usize = 4;
/// Resposta do player.
const REPLY: usize = 5;
/// Clique fora.
const OUTSIDE: usize = 6;
/// Esconder a pílula.
const HIDE: usize = 7;
const MENU: usize = 8;
const SYNC: u32 = WM_APP + 70;
fn held(k: VIRTUAL_KEY, mask: i32) -> bool { unsafe { GetAsyncKeyState(k.0 as i32) as i32 & mask != 0 } }
fn far(a: POINT, b: POINT) -> bool { unsafe { (a.x - b.x).abs() > GetSystemMetrics(SM_CXDRAG) || (a.y - b.y).abs() > GetSystemMetrics(SM_CYDRAG) } }

struct Wnd;
impl Window for Wnd {
    const CLASS: PCWSTR = w!("VizuIsland");
    const ARROW: bool = false;
    fn message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if msg == files::PICTURE { // antes de tudo: o pacote é solto mesmo que a ilha já tenha fechado
            files::arrived(lp);
            render(h, true);
            return HANDLED;
        }
        let menu = with(h, |n| n.menu)?; // sombra, ou ainda sendo criada
        let p = win::point(lp);
        match msg {
            WM_TIMER => { timer(h, wp.0, menu); HANDLED }
            ai_battery::FRESH => { open::read(Target::new(h), with(h, |n| n.look.tab)?, false); render(h, false); HANDLED } // bateria ou uso de IA lidos
            WM_MOUSEWHEEL => {
                if with(h, |n| n.look.open && n.look.tab == open::FILES_TAB)? { files::scroll(if (wp.0 >> 16) as i16 > 0 { 1 } else { -1 }); files::pictures(h, false); render(h, true); }
                HANDLED
            }
            WM_MOUSEMOVE => { moved(h, p, wp.0 & 1 != 0); HANDLED } // MK_LBUTTON
            WM_MOUSELEAVE => {
                win::kill_timer(h, OPEN);
                let (drag, opened, near, hot) = with(h, |n| { (n.arming, n.still) = (false, false); (n.drag, n.look.open, n.near, if n.drag { 0 } else { std::mem::take(&mut n.hot) }) })?;
                if drag { return HANDLED; }
                if opened && open::hover() { win::timer(h, CLOSE, 400); } else if !opened && near { win::timer(h, HIDE, 400); }
                if hot != 0 { render(h, true); }
                HANDLED
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_LBUTTONDOWN => {
                let press = with(h, |n| {
                    n.press_at = p;
                    let id = if n.look.open { n.hit(p) } else { 0 };
                    n.press = if id != 0 { id } else if n.look.open { -2 } else { -1 };
                    if n.press < 0 { n.arming = false; }
                    n.press
                })?;
                if press < 0 { win::kill_timer(h, OPEN); unsafe { SetCapture(h); } }
                HANDLED
            }
            WM_CAPTURECHANGED => { with(h, |n| n.press = 0); drag_end(h, false); HANDLED } // outro programa tomou o mouse: volta ao lugar de antes
            WM_LBUTTONUP => {
                let (was, dragged, opened, id) = with(h, |n| (std::mem::take(&mut n.press), n.drag, n.look.open, n.hit(p)))?;
                drag_end(h, true);
                unsafe { if GetCapture() == h { let _ = ReleaseCapture(); } }
                if dragged {} else if !opened { if was == -1 { set_open(h, true, None); } } else if id != 0 && id == was { act(h, id, p.x); }
                HANDLED
            }
            WM_SETCURSOR => { win::set_cursor(with(h, |n| if n.drag { IDC_SIZEALL } else if !n.look.open || n.hot != 0 { IDC_HAND } else { IDC_ARROW })?); Some(LRESULT(1)) }
            WM_RBUTTONUP => {
                set_menu(h, true);
                win::timer(h, MENU, 30);
                let cmd = popup_quiet(h, &[item(1, t("Configurações", "Settings", "Configuración")), item(2, t("Ocultar a ilha", "Hide the island", "Ocultar la isla"))]);
                win::kill_timer(h, MENU);
                set_menu(h, false);
                if with(h, |n| n.near && !n.look.open)? { win::timer(h, HIDE, 400); }
                match cmd {
                    1 => { set_open(h, false, None); app::show(settings::open_island()); }
                    2 => { write_dword("Island", 0); Target::new(h).post(SYNC, 0, 0); } // fecha fora do laço do menu
                    _ => {}
                }
                HANDLED
            }
            SYNC => { sync(); HANDLED }
            WM_DISPLAYCHANGE => { Target::new(h).post(SYNC, 0, 0); None } // monitor ligado, desligado ou trocado
            WM_SETTINGCHANGE | WM_DPICHANGED => { render(h, true); None }
            _ => None,
        }
    }
}
fn timer(h: HWND, id: usize, menu: bool) {
    let opened = is_open(h);
    match id {
        SECOND => {
            update_visible(h);
            if opened {
                let Some((tab, t0)) = with(h, |n| (n.look.tab, n.look.open_t0)) else { return };
                open::read(Target::new(h), tab, false);
                // o cursor pode sair sem avisar, ao soltar um arquivo: quem fecha é este tempo
                if open::hover() && !menu && !files::receiving(h) && ms() - t0 > 1500.0 * rate() && !over(h, true) { set_open(h, false, None); }
            } else if with(h, |n| n.look.lay[1].cur <= 0.0) == Some(true) { music_ui::sync(); }
        }
        OPEN => {
            win::kill_timer(h, OPEN);
            with(h, |n| n.arming = false);
            if !menu && over(h, false) { set_open(h, true, None); }
            return;
        }
        CLOSE => {
            if over(h, false) || menu || files::receiving(h) { win::kill_timer(h, CLOSE); }
            else if !over(h, true) { set_open(h, false, None); } // no lugar antigo: espera e confere de novo
            return;
        }
        OUTSIDE => { // clique fora fecha
            let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().fold(false, |a, k| held(k, 0x8001) || a);
            if down && !menu && !files::receiving(h) && !over(h, false) { set_open(h, false, None); }
            return;
        }
        HIDE => {
            win::kill_timer(h, HIDE);
            if over(h, false) || menu { return; } // ao sair, WM_MOUSELEAVE conta de novo
            with(h, |n| n.near = false);
            return render(h, true);
        }
        MENU => { // o menu, sem o foco, não fecha sozinho ao clicar fora
            let on_menu = win::class_of(unsafe { WindowFromPoint(win::cursor()) }) == "#32768";
            if held(VK_ESCAPE, 0x8000) || (!on_menu && (held(VK_LBUTTON, 0x8000) || held(VK_RBUTTON, 0x8000))) { unsafe { let _ = EndMenu(); } }
            return;
        }
        REPLY => win::kill_timer(h, REPLY),
        _ => {}
    }
    render(h, id == REPLY);
}
fn moved(h: HWND, p: POINT, left: bool) {
    let Some((press, at, opened, drag)) = with(h, |n| (n.press, n.press_at, n.look.open, n.drag)) else { return };
    if left && opened && (open::FILE0..open::FILE0 + files::SHOWN as i32).contains(&press) && far(p, at) {
        with(h, |n| n.press = 0);
        return files::drag_out(h, (press - open::FILE0) as usize);
    }
    if drag || (left && press < 0 && far(p, at)) { return drag_to(h); }
    track_leave(h);
    win::kill_timer(h, CLOSE);
    if !opened {
        win::kill_timer(h, HIDE);
        if hides() && with(h, |n| !std::mem::replace(&mut n.near, true)) == Some(true) { render(h, true); }
        if open::hover() && with(h, |n| { let go = !n.menu && !n.arming && !n.still && n.press == 0; n.arming |= go; go }) == Some(true) { win::timer(h, OPEN, 150); }
        return;
    }
    let old = ms() - 600.0 * rate();
    if with(h, |n| { if n.look.tab_t0 < old { n.keep = RECT::default(); } let hot = n.hit(p); std::mem::replace(&mut n.hot, hot) != hot }) == Some(true) { render(h, true); }
}

// ---------- monitores ----------
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor { pub handle: HMONITOR, pub dev: String, pub primary: bool, pub x: i32 }
impl Monitor {
    fn key(&self) -> &str { if self.primary { "principal" } else { &self.dev } } // "principal" acompanha a troca do monitor principal
    pub fn chosen(&self) -> bool { read_str("IslandMonitors", "principal").split(';').any(|k| k == self.key()) }
}
/// O principal primeiro, depois da esquerda para a direita.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut all: Vec<HMONITOR> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize)); }
    let mut v: Vec<Monitor> = all.into_iter().filter_map(|handle| {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe { GetMonitorInfoW(handle, &mut i as *mut _ as *mut MONITORINFO) }.as_bool()
            .then(|| Monitor { handle, dev: vizu_core::text::from_wide(&i.szDevice), primary: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0, x: i.monitorInfo.rcMonitor.left })
    }).collect();
    v.sort_by_key(|m| (!m.primary, m.x));
    v
}
/// Pelo menos um fica escolhido; os que estão fora da tomada continuam na lista.
pub fn toggle_monitor(i: usize) {
    let all = monitors();
    let Some(m) = all.get(i) else { return };
    let saved = read_str("IslandMonitors", "principal");
    let mut keys: Vec<&str> = saved.split(';').filter(|k| !k.is_empty()).collect();
    if !m.chosen() { keys.push(m.key()); }
    else if all.iter().filter(|m| m.chosen()).count() < 2 { return; }
    else { keys.retain(|k| *k != m.key()); }
    write_str("IslandMonitors", &keys.join(";"));
}

fn close(h: HWND) {
    let Some(n) = ISLES.with_borrow_mut(|v| v.iter().position(|n| n.h == h).map(|i| v.remove(i))) else { return };
    if n.drop { files::unregister(h); }
    destroy(h);
    destroy(n.shadow);
}
fn create(m: &Monitor) -> Res<()> {
    let r = win::monitor_info(m.handle).rcWork;
    let at = win::Place::new((r.left + r.right) / 2, r.top, 10, 10); // já nasce no monitor dela: a escala é a de lá
    let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE;
    let shadow = win::create::<Wnd>(ex | WS_EX_TRANSPARENT, "", WS_POPUP, at, None)?;
    let h = match win::create::<Wnd>(ex, "Vizu", WS_POPUP, at, None) { Ok(h) => h, Err(e) => { destroy(shadow); return Err(e); } };
    let mut n = Isle::new(h, shadow, m.handle, m.dev.clone());
    n.near = hides();
    n.drop = files::register(h);
    let near = n.near;
    ISLES.with_borrow_mut(|v| v.push(n));
    if record_ui::state() != record_ui::State::Idle { capture(h, false); }
    render(h, true);
    for w in [shadow, h] { unsafe { let _ = ShowWindow(w, SW_SHOWNOACTIVATE); } }
    win::timer(h, SECOND, 1000);
    if near { win::timer(h, HIDE, 2500); } // a pílula se apresenta e depois se esconde
    Ok(())
}
/// Deixa uma ilha em cada monitor escolhido. Se nenhum dos escolhidos está ligado, usa o principal.
pub fn sync() {
    apply_speed();
    let mut want = vec![];
    if on() {
        let all = monitors();
        want = all.iter().filter(|m| m.chosen()).cloned().collect();
        if want.is_empty() { want.extend(all.into_iter().next()); }
    }
    for h in handles() {
        let Some(dev) = with(h, |n| n.dev.clone()) else { continue };
        let Some(i) = want.iter().position(|m| m.dev == dev) else { close(h); continue };
        let m = want.remove(i);
        with(h, |n| n.mon = m.handle);
        render(h, true);
    }
    for m in want { if let Err(e) = create(&m) { app::show(Err(e)); } }
    music_ui::sync();
    ai_notch::render(); // o trilho de IA na mesma borda abre espaço para a ilha
}

#[cfg(test)]
mod tests {
    use super::*;
    fn isle() -> Isle { Isle::new(HWND::default(), HWND::default(), HMONITOR::default(), String::new()) }
    #[test]
    fn trilho_de_ia_sai_da_frente() {
        let go = |pos, c| step_aside(Place { edge: Edge::Top, pos }, 100, Edge::Top, 0, 1920, 168, 1.0, c);
        assert_eq!((go(500, 100), go(500, 960), go(500, 900), go(500, 1100)), (100, 1204, 716, 1204));
        assert_eq!((go(0, 10), go(1000, 1900)), (404, 1516)); // no canto só cabe de um lado
        assert_eq!(step_aside(Place { edge: Edge::Left, pos: 500 }, 100, Edge::Top, 0, 1920, 168, 1.0, 960), 960);
    }
    #[test]
    fn desenha_em_todas_as_bordas() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        let area = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
        let feed = |kind| Feed { kind, mid: "Reunião".into(), right: "5 min".into(), job: (kind == Kind::Job).then_some((1, 3)), ..Default::default() };
        for mode in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::Crispy, ThemeMode::Classic] {
            let set = Set { s: 1.25, work: area, full: area, th: make_theme(mode, false) };
            for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { for form in 0..2 {
                save_place(Place { edge, pos: 500 });
                write_dword("IslandForm", form);
                for k in [Kind::Clock, Kind::Focus, Kind::Event, Kind::Music, Kind::Rec, Kind::Job, Kind::Claude] {
                    let mut n = isle();
                    n.near = true;
                    assert!(n.frame(&feed(k), &set, false, true).unwrap().unwrap().isle.unwrap().pixels().iter().any(|b| *b != 0));
                    assert!(n.hits.is_empty() && n.body.right > n.body.left);
                    n.look.show = Tween::default();
                    n.near = false;
                    let f = n.frame(&feed(k), &set, false, true).unwrap().unwrap();
                    if form == 1 { let d = f.isle.unwrap(); assert!([2, 10].contains(&d.size().cx.min(d.size().cy)) && d.pixels().chunks(4).all(|p| p == [0, 0, 0, 1])); } // só a faixa invisível (mais grossa se o monitor de verdade continua ali)
                }
                for tab in 0..open::TABS {
                    let mut n = isle();
                    (n.look.open, n.look.tab, n.look.tab_from, n.look.open_t0, n.look.tab_t0) = (true, tab, tab, -1e9, -1e9);
                    let f = n.frame(&feed(Kind::Clock), &set, false, true).unwrap().unwrap();
                    assert!(f.shadow.is_some() && n.hits.iter().any(|h| h.0 == open::GEAR) && (0..5).all(|i| n.hits.iter().any(|h| h.0 == open::TAB0 + i)), "{edge:?} {tab}");
                    assert!(n.body.left >= 0 && n.body.right <= 1280 && n.body.top >= 0 && n.body.bottom <= 720, "{edge:?} {tab}: {:?}", n.body);
                }
            } }
        }
    }
    #[test]
    fn parada_nao_redesenha() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let _com = vizu_core::win::Com::sta();
        let area = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
        let set = Set { s: 1.0, work: area, full: area, th: make_theme(ThemeMode::Dark, false) };
        let mut n = isle();
        let f = |mid: &str| Feed { kind: Kind::Clock, mid: mid.into(), right: "Qua 6".into(), ..Default::default() };
        assert!(n.frame(&f("10:00"), &set, false, false).unwrap().is_some_and(|f| f.next.is_none()));
        assert!(n.frame(&f("10:00"), &set, false, false).unwrap().is_none());
        assert!(n.frame(&f("10:01"), &set, false, false).unwrap().is_some_and(|f| f.shadow.is_none()));
        n.look.open = true; // a sombra acompanha e pede outro quadro
        assert!(n.frame(&f("10:01"), &set, false, false).unwrap().is_some_and(|f| f.next == Some(15)));
    }
}
