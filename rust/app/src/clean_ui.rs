// clean_ui.rs - janela Limpeza (VizuClean): faixa no topo (número, barra do disco, ação) e a lista em três níveis (grupo › programa › pasta) ou o mapa.
// Análise e limpeza rodam numa thread; a janela só desenha. Quem decide o que pode sair é o vizu_core::clean.
use crate::{app, settings, widgets, win::{self, Place, Window, HANDLED}};
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Arc, Mutex, MutexGuard}, thread::JoinHandle, time::Duration};
use vizu_core::{clean::{self, split, Found, Group, GroupRes, Item, Kind, Leaf, Outcome, Risk, GROUPS}, clean_targets::TARGETS, config::{cfg, lite}, disks::{self, count_text, size_text, Disk}, error::Res, i18n::{current, t, Lang},
    reg::{read_bool, read_dword, write_dword}, text::eq_ignore_case, tf, ui::{kit::{button, checkbox, Button, Check, Palette}, *}, win::{now_ms, Com, Target}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Gdi::*}, UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};
use windows_numerics::{Matrix3x2, Vector2};

// Da thread para a janela; LPARAM = número do trabalho (aviso atrasado de um trabalho antigo é ignorado).
const WM_SCAN: u32 = WM_APP + 60;
const WM_SCANDONE: u32 = WM_APP + 61;
const WM_TICK: u32 = WM_APP + 62;
const WM_DONE: u32 = WM_APP + 63;
const T_NUMBER: usize = 1; // número grande e indicador girando
const HEAD: Option<&str> = Some("Space Grotesk");

// ---------- textos ----------
fn group_name(g: Group) -> &'static str {
    match g {
        Group::System => t("Sistema", "System", "Sistema"),
        Group::Browsers => t("Navegadores", "Browsers", "Navegadores"),
        Group::Adobe => "Adobe",
        Group::Messengers => t("Mensageiros", "Messengers", "Mensajería"),
        Group::Dev => t("Desenvolvimento", "Development", "Desarrollo"),
        Group::Games => t("Jogos", "Games", "Juegos"),
        Group::Other => t("Outros", "Other", "Otros"),
    }
}
/// Nomes da tabela (em português) nos outros idiomas.
fn name_of(pt: &'static str) -> &'static str {
    const TR: [(&str, &str, &str); 15] = [
        ("Temporários do Windows", "Windows temporary files", "Temporales de Windows"),
        ("Miniaturas do Windows", "Windows thumbnails", "Miniaturas de Windows"),
        ("Logs do Windows", "Windows logs", "Registros de Windows"),
        ("Sobras de atualizações", "Update leftovers", "Restos de actualizaciones"),
        ("Versões antigas de apps", "Old app versions", "Versiones antiguas de apps"),
        ("Lixeira", "Recycle Bin", "Papelera"),
        ("Shaders (DirectX)", "Shaders (DirectX)", "Sombreadores (DirectX)"),
        ("Temporários do usuário (mais de 24 h)", "User temporary files (over 24 h)", "Temporales del usuario (más de 24 h)"),
        ("Cache de miniaturas e ícones", "Thumbnail and icon cache", "Caché de miniaturas e iconos"),
        ("Cache de shaders da placa de vídeo", "Graphics card shader cache", "Caché de sombreadores de la tarjeta gráfica"),
        ("Despejos de falha e relatórios de erro", "Crash dumps and error reports", "Volcados de bloqueo e informes de errores"),
        ("Instaladores baixados por atualizadores", "Installers downloaded by updaters", "Instaladores descargados por actualizadores"),
        ("Cache", "Cache", "Caché"), ("Cache e logs", "Cache and logs", "Caché y registros"), ("Logs", "Logs", "Registros"),
    ];
    TR.iter().find(|r| r.0 == pt).map_or(pt, |r| t(r.0, r.1, r.2))
}
/// Nome do programa para mostrar: "chrome.exe" vira "Chrome".
pub fn program_name(exe: &str) -> String {
    let mut owners: Vec<&'static str> = vec![];
    for x in &TARGETS { if split(x.procs).any(|p| eq_ignore_case(p, exe)) && owners.last() != Some(&x.item) { owners.push(x.item); } }
    if let [one] = owners[..] { return name_of(one).into(); }
    let n = match exe.len().checked_sub(4) { Some(i) if i > 0 && exe.is_char_boundary(i) && exe[i..].eq_ignore_ascii_case(".exe") => &exe[..i], _ => exe }; // vários donos (Photoshop.exe usa Camera Raw, painéis…): o nome do programa
    if n.eq_ignore_ascii_case("AfterFX") { return "After Effects".into(); }
    let mut c = n.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect())
}

// ---------- estado ----------
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Phase { #[default] Scan, Result, Cleaning, Report }
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Overlay { #[default] None, Confirm, Program }
const CLOSE: i32 = 1;
const MIN: i32 = 2;
const SETTINGS: i32 = 3;
const RESCAN: i32 = 4;
const PRIMARY: i32 = 5;
const SECONDARY: i32 = 6;
const LIST: i32 = 7;
const MAP: i32 = 8;
const DLG_CANCEL: i32 = 9;
const DLG_OK: i32 = 10;
const ROW0: i32 = 1000; // + linha*4 + {0 seta, 1 caixa, 2 linha}
const CELL0: i32 = 20000; // + bloco do mapa
const OPEN_KEY: i32 = 0x3000;

/// Pasta na lista: grupo, programa e pasta.
type Key = (usize, usize, usize);
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row { Group(usize), Item(usize, usize), Leaf(usize, usize, usize) }
impl Row {
    fn depth(self) -> usize { match self { Self::Group(_) => 0, Self::Item(..) => 1, Self::Leaf(..) => 2 } }
    fn group(self) -> usize { match self { Self::Group(g) | Self::Item(g, _) | Self::Leaf(g, _, _) => g } }
    fn item(self) -> Option<usize> { match self { Self::Group(_) => None, Self::Item(_, i) | Self::Leaf(_, i, _) => Some(i) } }
}
/// Escrito pela thread, lido pela janela. Cada trabalho tem o seu.
#[derive(Default)]
struct Job { stop: AtomicBool, bytes: AtomicU64, live: Mutex<Live> }
#[derive(Default)]
struct Live { found: Found, status: String, group: Option<usize>, out: HashMap<Key, Outcome>, still_open: HashSet<Key> }
impl Job { fn live(&self) -> MutexGuard<'_, Live> { self.live.lock().unwrap_or_else(|e| e.into_inner()) } }

#[derive(Default)]
struct State {
    phase: Phase, overlay: Overlay, map: bool, res: Found,
    job: Arc<Job>, job_no: isize, worker: Option<JoinHandle<()>>,
    /// Grupos e programas abertos na lista.
    open_g: HashSet<usize>, open_i: HashSet<(usize, usize)>,
    scroll: f32, hits: Vec<(i32, Rect)>, rows: Vec<Row>, cells: Vec<(usize, usize)>, hot: i32,
    /// .exe abertos agora (minúsculas); a perguntar, a fechar e pulados.
    running: HashSet<String>, ask: Vec<String>, to_close: Vec<String>, skipped: Vec<String>, skipped_leaves: HashSet<Key>,
    plan: u64, removed: u64, kept: u64, recycled: u64, disk: Option<Disk>,
    /// Número grande, animado até `target`.
    shown: f32, target: u64,
    /// Fechou a janela durante a limpeza: fecha quando ela parar.
    close_after: bool, closing: bool, down: bool, mouse: Option<POINT>,
}
#[derive(Default)]
struct Ui { st: State, an: Anim, surf: Surface }
thread_local! {
    static UI: RefCell<Ui> = RefCell::default();
    static WND: Cell<Option<HWND>> = const { Cell::new(None) };
}
/// Só para ler ou mudar o estado: nada aqui dentro pode chamar o Windows.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R { UI.with_borrow_mut(|u| f(&mut u.st)) }

fn is_running(it: &Item, running: &HashSet<String>) -> bool { it.procs.iter().any(|p| running.contains(&p.to_lowercase())) }
fn age_days() -> u32 { match read_dword("CleanAgeDays", 1) { d @ (7 | 30) => d, _ => 1 } }
fn permanent() -> bool { cfg().temp_permanent }
/// Grupo de um programa só, com uma pasta só (a Lixeira): sem seta.
fn leaf_only(g: usize, r: &GroupRes) -> bool { matches!(&r.items[..], [i] if i.leaves.len() == 1 && name_of(i.name) == group_name(GROUPS[g])) }
fn leaves(r: &GroupRes, item: Option<usize>) -> impl Iterator<Item = &Leaf> { r.items.iter().enumerate().filter(move |x| item.is_none_or(|i| i == x.0)).flat_map(|x| &x.1.leaves) }
/// (marcadas, todas); "só informa" não conta. `item` None: o grupo inteiro.
fn count(r: &GroupRes, item: Option<usize>) -> (usize, usize) { leaves(r, item).filter(|l| l.actionable()).fold((0, 0), |a, l| (a.0 + l.on as usize, a.1 + 1)) }
fn set(r: &mut GroupRes, item: Option<usize>, v: bool) { for (n, it) in r.items.iter_mut().enumerate() { if item.is_none_or(|i| i == n) { for l in &mut it.leaves { l.on = v && l.actionable(); } } } }
fn flip(r: &mut GroupRes, item: Option<usize>) { let (on, all) = count(r, item); set(r, item, on < all); }
/// Selo do grupo: Revisar se algo dele vai para a Lixeira; Só informa se nada pode ser limpo.
fn group_risk(r: &GroupRes) -> Risk { leaves(r, None).map(|l| l.target.risk).filter(|r| *r != Risk::Inform).max().unwrap_or(Risk::Inform) }
fn check_of(on: usize, all: usize) -> Check { if on == 0 { Check::Off } else if on == all { Check::On } else { Check::Partial } }

// ---------- trabalho em segundo plano ----------
/// Para e espera a thread. Fora do empréstimo: ela pode demorar entre um arquivo e outro.
fn join() { let (j, w) = with(|s| (s.job.clone(), s.worker.take())); j.stop.store(true, Relaxed); if let Some(w) = w { let _ = w.join(); } }
fn start(h: HWND, work: impl FnOnce(&Job, &dyn Fn(u32, usize)) + Send + 'static, done: u32) {
    let (job, no) = with(|s| { s.job_no += 1; s.job = Arc::default(); (s.job.clone(), s.job_no) });
    let to = Target::new(h);
    let worker = std::thread::spawn(move || {
        let _com = Com::sta(); // a Lixeira (IFileOperation) precisa de COM
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&job, &|m, wp| { to.post(m, wp as _, no); }))); // um erro não pode deixar a janela esperando para sempre
        to.post(done, 0, no);
    });
    with(|s| s.worker = Some(worker));
}
fn start_scan(h: HWND) {
    join();
    let disk = disks::system();
    with(|s| {
        (s.phase, s.overlay, s.scroll, s.map, s.res, s.disk, s.target, s.shown) = (Phase::Scan, Overlay::None, 0.0, false, Found::default(), disk, 0, 0.0);
        s.skipped_leaves.clear(); s.skipped.clear(); s.to_close.clear();
    });
    let (age, bin) = (age_days(), read_bool("CleanRecycle", true));
    start(h, move |j, post| {
        clean::scan(age, bin, &j.stop, &mut |g, r| {
            { let mut l = j.live(); l.found.groups[g] = r.clone(); l.found.total += r.bytes; }
            post(WM_SCAN, g + 1);
        });
    }, WM_SCANDONE);
}
fn pull_scan(s: &mut State) {
    let l = s.job.live();
    for (d, r) in s.res.groups.iter_mut().zip(&l.found.groups) { if r.done && !d.done { *d = r.clone(); } }
    s.res.total = l.found.total;
}
fn keys_of(f: &Found) -> impl Iterator<Item = (Key, &Item, &Leaf)> { f.groups.iter().enumerate().flat_map(|(g, r)| r.items.iter().enumerate().flat_map(move |(i, it)| it.leaves.iter().enumerate().map(move |(l, lf)| ((g, i, l), it, lf)))) }
fn uses(it: &Item, exe: &str) -> bool { it.procs.iter().any(|p| eq_ignore_case(p, exe)) }
/// Pastas marcadas de programas que a pessoa mandou pular, e a soma do resto.
fn plan_of(res: &Found, skipped: &[String]) -> (HashSet<Key>, u64) {
    let (mut skip, mut sum) = (HashSet::new(), 0);
    for (k, it, l) in keys_of(res).filter(|x| x.2.on) { if skipped.iter().any(|s| uses(it, s)) { skip.insert(k); } else { sum += l.bytes; } }
    (skip, sum)
}
fn start_clean(h: HWND) {
    join();
    let (plan, skip, close) = with(|s| {
        (s.phase, s.overlay, s.scroll, s.map, s.removed, s.kept, s.recycled) = (Phase::Cleaning, Overlay::None, 0.0, false, 0, 0, 0);
        (s.skipped_leaves, s.plan) = plan_of(&s.res, &s.skipped);
        (s.res.clone(), s.skipped_leaves.clone(), s.to_close.clone())
    });
    let (age, perm) = (age_days(), permanent());
    start(h, move |j, post| {
        let mut still = HashSet::new();
        for exe in &close {
            j.live().status = format!("{}{}…", t("Fechando ", "Closing ", "Cerrando "), program_name(exe));
            post(WM_TICK, 0);
            if !clean::close_program(exe, Duration::from_secs(10)).unwrap_or(false) { still.extend(keys_of(&plan).filter(|x| uses(x.1, exe)).map(|x| x.0)); } // continuou aberto (pode estar perguntando se quer salvar): pula
        }
        j.live().still_open = still.clone();
        for (k, it, l) in keys_of(&plan).filter(|x| x.2.on) {
            if j.stop.load(Relaxed) { break; }
            let o = if skip.contains(&k) || still.contains(&k) { Outcome { kept: l.bytes, ..Default::default() } } else {
                { let mut v = j.live(); (v.status, v.group) = (name_of(it.name).into(), Some(k.0)); }
                post(WM_TICK, 0);
                let mut last = 0.0;
                clean::clean_leaf(l, age, perm, &j.stop, &mut |b| {
                    j.bytes.fetch_add(b, Relaxed);
                    let now = now_ms();
                    if now - last > 60.0 { last = now; post(WM_TICK, 0); }
                })
            };
            j.live().out.insert(k, o);
        }
    }, WM_DONE);
}
/// Depois de confirmar: pergunta, um por um, sobre os programas abertos que usam pastas marcadas.
fn after_confirm(h: HWND) {
    let running = clean::running_exes();
    let none = with(|s| {
        s.running = running;
        s.to_close.clear(); s.skipped.clear();
        s.ask = open_programs(&s.res, &s.running);
        s.overlay = if s.ask.is_empty() { Overlay::None } else { Overlay::Program };
        s.ask.is_empty()
    });
    if none { start_clean(h); }
}
fn open_programs(res: &Found, running: &HashSet<String>) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for it in res.groups.iter().flat_map(|g| &g.items).filter(|i| i.leaves.iter().any(|l| l.on)) {
        for p in it.procs.iter().map(|p| p.to_lowercase()) { if running.contains(&p) && !v.contains(&p) { v.push(p); } }
    }
    v
}

// ---------- desenho ----------
const CHEV_R: &str = "M9 6l6 6-6 6";
const CHEV_D: &str = "M6 9l6 6 6-6";
const CHECK: &str = "M20 6L9 17l-5-5";
const ALERT: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20zM12 8v4M12 16h.01";
const SKIP: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20zM8 12h8";
const TRASH: &str = "M3 6h18M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6M10 11v6M14 11v6";
const REFRESH: &str = "M23 4v6h-6M1 20v-6h6M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15";
const GEAR: &str = "M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z";
const MINUS: &str = "M5 12h14";
const INFO: &str = "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20zM12 16v-4M12 8h.01";
const X: &str = "M6 6l12 12M18 6L6 18";
// Tamanhos de texto e raios (Tokens do Ui.h). Na faixa e no mapa, o C++ multiplica o texto pela escala duas vezes; igual aqui.
const TITLE: f32 = 20.0;
const SECTION: f32 = 11.0;
const BODY: f32 = 14.0;
const CAPTION: f32 = 12.0;
const R_CARD: f32 = Tokens::R_CARD;
const R_CONTROL: f32 = Tokens::R_CONTROL;
const R_CHIP: f32 = Tokens::R_CHIP;

fn text_in(p: &Painter, s: &str, r: Rect, size: f32, c: Color, w: Weight, a: Align, family: Option<&str>) {
    let (Ok(f), Some(b)) = (p.format(size, w, a, family, false), p.brush(c)) else { return };
    unsafe { p.rt.DrawText(&vizu_core::text::hs(s), &f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL); }
}
fn spinner(p: &Painter, c: &Palette, r: Rect) {
    let (s, cx, cy) = (p.s, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    let rad = (r.right - r.left) / 2.0 - 1.5 * s;
    let at = |a: f32| Vector2 { X: cx + rad * a.cos(), Y: cy + rad * a.sin() };
    let a0 = (now_ms() % 1000.0) as f32 / 1000.0 * std::f32::consts::TAU;
    let draw = || -> windows::core::Result<()> { unsafe {
        if let Some(b) = p.brush(c.track) { p.rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: rad, radiusY: rad }, &b, 2.5 * s, None); }
        let f = p.rt.GetFactory()?;
        let g = f.CreatePathGeometry()?;
        let k = g.Open()?;
        k.BeginFigure(at(a0), D2D1_FIGURE_BEGIN_HOLLOW);
        k.AddArc(&D2D1_ARC_SEGMENT { point: at(a0 + 1.6), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
        k.EndFigure(D2D1_FIGURE_END_OPEN); k.Close()?;
        let round = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, miterLimit: 10.0, ..Default::default() }, None)?;
        if let Some(b) = p.brush(c.accent) { p.rt.DrawGeometry(&g, &b, 2.5 * s, &round); }
        Ok(())
    } };
    let _ = draw();
}
/// Barra do disco: usado (sem o que vai sair) · a limpar · liberado agora · livre.
fn disk_bar(p: &Painter, c: &Palette, r: Rect, d: Disk, to_clean: u64, freed: u64) {
    let s = p.s;
    p.fill(r, R_CHIP, c.track);
    if d.total == 0 { return; }
    let mut x = r.left;
    let mut seg = |v: u64, col: Color, min: f32| {
        let mut w = (v as f64 / d.total as f64 * (r.right - r.left) as f64) as f32;
        if v > 0 { w = w.max(min); }
        if w <= 0.0 { return; }
        w = w.min(r.right - x);
        unsafe { p.rt.PushAxisAlignedClip(&rect(x, r.top, x + w, r.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
        p.fill(r, R_CHIP, col);
        unsafe { p.rt.PopAxisAlignedClip(); }
        x += w;
    };
    seg(d.total.saturating_sub(d.free).saturating_sub(to_clean), c.used, 0.0);
    seg(to_clean, c.accent, 4.0 * s);
    seg(freed, Color { a: 0.30, ..c.accent }, 4.0 * s);
}
fn legend(p: &Painter, c: &Palette, mut x: f32, y: f32, max_x: f32, items: &[(Color, String)]) {
    let s = p.s;
    for (col, text) in items {
        let w = p.measure(text, 12.0, NORMAL) + 16.0 * s;
        if x + w > max_x { break; }
        let d = rect(x, y + 5.0 * s, x + 8.0 * s, y + 13.0 * s);
        p.fill(d, R_CHIP, *col);
        if col.a < 0.5 || (col.r == c.track.r && col.g == c.track.g) { p.stroke(d, R_CHIP, c.box_, s); }
        p.text(text, rect(x + 13.0 * s, y, x + w + 20.0 * s, y + 18.0 * s), 12.0, p.th.text2, NORMAL, LEFT);
        x += w + 12.0 * s;
    }
}
/// Mapa simples: divide a área ao meio pela soma, alternando o sentido.
fn treemap(items: &[(u64, usize)], r: Rect, out: &mut Vec<(usize, Rect)>) {
    match items { [] => return, [one] => return out.push((one.1, r)), _ => {} }
    let total: u64 = items.iter().map(|i| i.0).sum();
    let (mut acc, mut mid) = (0, 0);
    while mid < items.len() - 1 && (mid == 0 || acc + items[mid].0 <= total / 2) { acc += items[mid].0; mid += 1; }
    let k = if total > 0 { (acc as f64 / total as f64) as f32 } else { 0.5 };
    let (mut a, mut b) = (r, r);
    if r.right - r.left >= r.bottom - r.top { a.right = r.left + (r.right - r.left) * k; b.left = a.right; } else { a.bottom = r.top + (r.bottom - r.top) * k; b.top = a.bottom; }
    treemap(&items[..mid], a, out); treemap(&items[mid..], b, out);
}

/// O que a faixa do topo mostra em cada fase.
#[derive(Default)]
struct Band { kicker: String, sub: String, primary: String, secondary: &'static str, legend: Vec<(Color, String)>, clean: u64, freed: u64 }
fn band_of(st: &State, c: &Palette, sel: u64, pct: i32) -> Band {
    let d = st.disk.unwrap_or(Disk { letter: 'C', total: 0, free: 0 });
    let (used, tint) = (d.total.saturating_sub(d.free), Color { a: 0.30, ..c.accent });
    let used_of = |v| (c.used, format!("{}{}", t("Usado ", "Used ", "Usado "), size_text(v)));
    let free = || (c.track, format!("{}{}", t("Livre ", "Free ", "Libre "), size_text(d.free)));
    let stop = t("Parar", "Stop", "Detener");
    match st.phase {
        Phase::Scan => Band {
            kicker: tf!(("Analisando · {} de {} grupos", "Scanning · {} of {} groups", "Analizando · {} de {} grupos"), st.res.groups.iter().filter(|g| g.done).count(), GROUPS.len()), clean: st.res.total,
            legend: vec![used_of(used), (c.accent, t("Encontrado até agora", "Found so far", "Encontrado hasta ahora").into())], secondary: stop, sub: t("Nada é apagado ainda", "Nothing is deleted yet", "Aún no se borra nada").into(), ..Default::default()
        },
        Phase::Result => Band {
            kicker: t("Pronto para liberar", "Ready to free up", "Listo para liberar").into(), clean: sel,
            legend: vec![used_of(used.saturating_sub(sel)), (c.accent, format!("{}{}", t("A limpar ", "To clean ", "A limpiar "), size_text(sel))), free()],
            primary: format!("{}{}", t("Limpar ", "Clean ", "Limpiar "), size_text(sel)),
            sub: if permanent() || !any_review(&st.res) { t("Exclui de vez", "Deletes permanently", "Elimina definitivamente") } else { t("Revisar vai para a Lixeira", "Review items go to the Recycle Bin", "Revisar va a la Papelera") }.into(), ..Default::default()
        },
        Phase::Cleaning => {
            let done = st.job.bytes.load(Relaxed);
            let left = st.plan.saturating_sub(done);
            Band {
                kicker: tf!(("Limpando · {}%", "Cleaning · {}%", "Limpiando · {}%"), pct), clean: left, freed: done,
                legend: vec![(c.accent, format!("{}{}", t("Falta ", "Left ", "Falta "), size_text(left))), (tint, format!("{}{}", t("Saiu ", "Removed ", "Salió "), size_text(done)))],
                secondary: stop, sub: t("O que já saiu continua limpo", "What's done stays clean", "Lo que ya salió queda limpio").into(), ..Default::default()
            }
        }
        Phase::Report => {
            let freed = st.removed.saturating_sub(st.recycled);
            Band {
                kicker: if st.removed == 0 { t("Nada saiu", "Nothing was removed", "No salió nada") } else if st.recycled > 0 && st.recycled == st.removed { t("Pronto · na Lixeira", "Done · in the Recycle Bin", "Listo · en la Papelera") } else { t("Pronto · liberado", "Done · freed", "Listo · liberado") }.into(), freed,
                legend: vec![used_of(used), (tint, format!("{}{}", t("Liberado agora ", "Freed now ", "Liberado ahora "), size_text(freed))), free()], primary: t("Concluir", "Done", "Listo").into(),
                secondary: if st.recycled > 0 { t("Esvaziar a Lixeira", "Empty Recycle Bin", "Vaciar la Papelera") } else { "" },
                sub: if st.recycled > 0 { tf!(("{} na Lixeira: esvazie para liberar", "{} in the Recycle Bin: empty it to free space", "{} en la Papelera: vacíala para liberar"), size_text(st.recycled)) }
                    else if st.kept > 0 { tf!(("{} em uso ficaram", "{} in use stayed", "{} en uso se quedaron"), size_text(st.kept)) } else { String::new() }, ..Default::default()
            }
        }
    }
}
fn any_review(f: &Found) -> bool { f.leaves().any(|l| l.on && l.target.risk == Risk::Review) }
/// As linhas visíveis da lista, conforme a fase e o que está aberto.
fn rows_of(st: &State) -> Vec<Row> {
    let mut v = vec![];
    let after = matches!(st.phase, Phase::Cleaning | Phase::Report);
    for (g, r) in st.res.groups.iter().enumerate() {
        if st.phase == Phase::Scan { v.push(Row::Group(g)); continue; }
        let on = count(r, None).0;
        if r.items.is_empty() || (st.phase == Phase::Cleaning && on == 0) { continue; }
        v.push(Row::Group(g));
        if !st.open_g.contains(&g) || leaf_only(g, r) { continue; }
        for (i, it) in r.items.iter().enumerate() {
            let io = count(r, Some(i)).0;
            if after && io == 0 && on > 0 { continue; }
            v.push(Row::Item(g, i));
            if it.leaves.len() > 1 && st.open_i.contains(&(g, i)) { v.extend(it.leaves.iter().enumerate().filter(|x| !after || x.1.on || io == 0).map(|x| Row::Leaf(g, i, x.0))); }
        }
    }
    v
}
fn expandable(st: &State, row: Row) -> bool {
    match row { Row::Group(g) => !st.res.groups[g].items.is_empty() && !leaf_only(g, &st.res.groups[g]), Row::Item(g, i) => st.res.groups[g].items[i].leaves.len() > 1, Row::Leaf(..) => false }
}

struct View<'a> { p: Painter<'a>, st: &'a mut State, c: Palette, s: f32, w: f32, h: f32, pad: f32, narrow: bool, sel: u64 }
impl View<'_> {
    fn hit(&mut self, id: i32, r: Rect) -> bool { self.st.hits.push((id, r)); self.st.hot == id && (self.st.overlay == Overlay::None || id >= DLG_CANCEL) }
    fn button(&mut self, r: Rect, label: &str, primary: bool, hot: bool, disabled: bool) { button(&mut self.p, &self.c, r, label, Button { primary, hot, disabled, icon: None }); }

    fn title_bar(&mut self) {
        let (s, th) = (self.s, self.p.th);
        text_in(&self.p, t("Limpeza", "Cleanup", "Limpieza"), rect(self.pad, 0.0, self.w / 2.0, 78.0 * s), TITLE * s, th.text, BOLD, LEFT, HEAD);
        let mut x = self.w - 12.0 * s - 21.6 * s;
        for (id, icon) in [(CLOSE, X), (MIN, MINUS), (SETTINGS, GEAR), (RESCAN, REFRESH)] {
            if id == RESCAN && !matches!(self.st.phase, Phase::Result | Phase::Report) { continue; }
            let r = rect(x, 8.0 * s, x + 21.6 * s, 26.4 * s);
            if self.hit(id, r) { self.p.fill(r, R_CONTROL, self.c.hover); }
            self.p.feather(icon, r, R_CONTROL * s, th.text2, 2.0);
            x -= 24.0 * s;
        }
    }
    /// Faixa do topo. Devolve onde ela acaba.
    fn band(&mut self, k: Band, an: (f32, f32)) -> f32 {
        let (s, th, c, narrow) = (self.s, self.p.th, self.c, self.narrow);
        let b = rect(self.pad, 56.0 * s, self.w - self.pad, (56.0 + if narrow { 172.0 } else { 108.0 }) * s);
        if th.neon { self.p.card(b, R_CARD, 0x2001); } else { self.p.fill(b, R_CARD, c.panel); }
        let (bx, by, right) = (b.left + 24.0 * s, b.top + if narrow { 18.0 } else { 30.0 } * s, b.right - 24.0 * s);
        self.p.text(&k.kicker, rect(bx, by, right, by + 18.0 * s), CAPTION * s, th.text2, NORMAL, LEFT);
        text_in(&self.p, &size_text(self.st.shown.max(0.0) as u64), rect(bx, by + 33.0 * s, bx + 260.0 * s, by + 70.0 * s), TITLE * s, th.text, BOLD, LEFT, HEAD);
        // ação
        let ah = 26.4 * s;
        let wide = |p: &Painter, l: &str, extra: f32| if l.is_empty() { 0.0 } else { p.measure(l, BODY * s, SEMI_BOLD) + extra * s };
        let (pw, sw) = (wide(&self.p, &k.primary, 26.4), wide(&self.p, k.secondary, 21.6));
        let aw = pw + sw + if pw > 0.0 && sw > 0.0 { 8.0 * s } else { 0.0 };
        let col = aw.max(self.p.measure(&k.sub, CAPTION, NORMAL));
        let (mut ax, ay) = (right - col + (col - aw) / 2.0, if narrow { by + 10.5 * s } else { b.top + 18.0 * s });
        if sw > 0.0 { let r = rect(ax, ay, ax + sw, ay + ah); let hot = self.hit(SECONDARY, r); self.button(r, k.secondary, false, hot, false); ax += sw + 8.0 * s; }
        if pw > 0.0 {
            let (r, off) = (rect(ax, ay, ax + pw, ay + ah), self.st.phase == Phase::Result && self.sel == 0);
            let hot = !off && self.hit(PRIMARY, r);
            self.button(r, &k.primary, true, hot, off);
        }
        self.p.text(&k.sub, rect(right - col, ay + ah + 4.0 * s, right, ay + ah + 33.0 * s), CAPTION * s, th.text2, NORMAL, CENTER);
        // disco
        let (x0, x1, y) = if narrow { (bx, right, by + 138.0 * s) } else { (bx + 190.0 * s, right - col - 28.0 * s, b.top + 33.0 * s) };
        let d = self.st.disk.unwrap_or(Disk { letter: 'C', total: 0, free: 0 });
        self.p.text(&tf!(("Disco {}: · {} livres de {}", "Disk {}: · {} free of {}", "Disco {}: · {} libres de {}"), d.letter, size_text(d.free), size_text(d.total)), rect(x0, y, x1, y + 18.0 * s), CAPTION * s, th.text, MEDIUM, LEFT);
        disk_bar(&self.p, &c, rect(x0, y + 39.0 * s, x1, y + 54.0 * s), d, an.0 as u64, an.1 as u64);
        legend(&self.p, &c, x0, y + 66.0 * s, x1, &k.legend);
        b.bottom
    }
    fn heading(&mut self, y: f32) {
        let (s, th, found) = (self.s, self.p.th, self.st.res.groups.iter().filter(|g| !g.items.is_empty()).count());
        let head = match self.st.phase {
            Phase::Scan => format!("{}{}…", t("PROCURANDO · ", "SEARCHING · ", "BUSCANDO · "), self.st.res.groups.iter().position(|g| !g.done).map_or("", |g| group_name(GROUPS[g]))),
            Phase::Result if self.narrow => tf!(("ENCONTRADO · {}", "FOUND · {}", "ENCONTRADO · {}"), size_text(self.st.res.total)),
            Phase::Result => tf!(("ENCONTRADO · {} EM {} GRUPOS", "FOUND · {} IN {} GROUPS", "ENCONTRADO · {} EN {} GRUPOS"), size_text(self.st.res.total), found),
            Phase::Cleaning => { let l = self.st.job.live(); if l.status.is_empty() { t("LIMPANDO", "CLEANING", "LIMPIANDO").into() } else { format!("{}{}", t("LIMPANDO · ", "CLEANING · ", "LIMPIANDO · "), l.status) } }
            Phase::Report => tf!(("RELATÓRIO · {} ARQUIVOS SAÍRAM", "REPORT · {} FILES REMOVED", "INFORME · {} ARCHIVOS ELIMINADOS"), count_text(self.st.job.live().out.values().map(|o| o.files_removed).sum())),
        }.to_uppercase();
        let (size, bottom) = (SECTION * s, y + SECTION * s * 2.9);
        // letras espaçadas, alinhado à esquerda (text_spaced centraliza: o retângulo tem a largura exata do texto)
        let w = (self.p.measure(&head, size, SEMI_BOLD) + head.encode_utf16().count() as f32 * size * 0.1 + 4.0 * s).min(self.w - 2.0 * self.pad - if self.st.phase == Phase::Result { 159.84 * s } else { 0.0 });
        self.p.text_spaced(&head, rect(self.pad, y, self.pad + w, bottom), size, th.text2, SEMI_BOLD, 0.1);
        if self.st.phase == Phase::Result && found > 0 {
            let hot = [LIST, MAP].iter().position(|x| *x == self.st.hot);
            let parts = self.p.segmented(rect(self.w - self.pad - 147.84 * s, y, self.w - self.pad, bottom), &[t("Lista", "List", "Lista"), t("Mapa", "Map", "Mapa")], Some(self.st.map as usize), hot, 0);
            for (id, r) in [LIST, MAP].into_iter().zip(parts) { self.hit(id, r); }
        }
    }
    fn map(&mut self, v: Rect) {
        let (s, th, c) = (self.s, self.p.th, self.c);
        let (mut items, mut rects) = (vec![], vec![]);
        self.st.cells.clear();
        for (g, r) in self.st.res.groups.iter().enumerate() { for (i, it) in r.items.iter().enumerate() {
            if count(r, Some(i)).1 == 0 { continue; } // só informa: fica na lista, fora do mapa
            items.push((it.bytes.max(1), self.st.cells.len())); self.st.cells.push((g, i));
        } }
        items.sort_by_key(|x| std::cmp::Reverse(x.0));
        treemap(&items, rect(v.left, v.top, v.right, v.bottom - 26.0 * s), &mut rects);
        for (n, r) in rects {
            let r = rect(r.left + 4.0 * s, r.top + 4.0 * s, r.right - 4.0 * s, r.bottom - 4.0 * s);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            if w < 4.0 * s || h < 4.0 * s { continue; }
            let (g, i) = self.st.cells[n];
            let hot = self.hit(CELL0 + n as i32, r);
            let (group, p) = (&self.st.res.groups[g], &self.p);
            let (it, (on, all)) = (&group.items[i], count(group, Some(i)));
            let mut fill = if on > 0 { c.accent } else { c.panel };
            if on > 0 && on < all { fill.a = 0.55; }
            if on > 0 && th.neon { p.neon(r, 8.0 * s, 1.0); }
            p.fill(r, R_CHIP, fill);
            if on == 0 { p.stroke(r, R_CHIP, c.line, s); }
            if hot { p.fill(r, R_CHIP, rgba(if th.dark || on > 0 { 0xFFFFFF } else { 0 }, 0.12)); }
            let (tc, t2) = if on > 0 { (c.on_accent, c.on_accent) } else { (th.text, th.text2) };
            if h <= 40.0 * s || w <= 60.0 * s { continue; }
            p.text(name_of(it.name), rect(r.left + 12.0 * s, r.top + 8.0 * s, r.right - 8.0 * s, r.top + 26.0 * s), BODY * s, tc, SEMI_BOLD, LEFT);
            let size = size_text(it.bytes) + if it.risk == Risk::Review { t(" · Revisar", " · Review", " · Revisar") } else { "" };
            p.text(&size, rect(r.left + 12.0 * s, r.top + 26.0 * s, r.right - 8.0 * s, r.top + 42.0 * s), CAPTION * s, t2, NORMAL, LEFT);
            if is_running(it, &self.st.running) && h > 70.0 * s {
                p.feather(ALERT, rect(r.left + 12.0 * s, r.bottom - 26.0 * s, r.left + 26.0 * s, r.bottom - 3.3 * s), 6.5 * s, tc, 2.0);
                p.text(t("Aberto", "Open", "Abierto"), rect(r.left + 30.0 * s, r.bottom - 27.0 * s, r.right - 8.0 * s, r.bottom - 3.0 * s), CAPTION * s, tc, NORMAL, LEFT);
            }
        }
        self.p.text(t("Clique num bloco para marcar ou desmarcar.", "Click a block to select or clear it.", "Haz clic en un bloque para marcarlo o desmarcarlo."), rect(v.left, v.bottom - 13.3 * s, v.right, v.bottom), CAPTION * s, th.text2, NORMAL, LEFT);
    }
    fn list(&mut self, v: Rect, footer: bool) {
        let (s, th) = (self.s, self.p.th);
        self.st.rows = rows_of(self.st);
        if self.st.phase == Phase::Result && self.st.res.total == 0 {
            text_in(&self.p, t("Nada para limpar agora.", "Nothing to clean right now.", "Nada que limpiar ahora."), rect(v.left, v.top + 30.0 * s, v.right, v.top + 56.0 * s), TITLE * s, th.text, SEMI_BOLD, CENTER, HEAD);
            self.p.text(t("O que é recente ou está em uso fica até poder sair.", "Recent files and files in use stay until they can go.", "Lo reciente o en uso se queda hasta poder salir."), rect(v.left, v.top + 60.0 * s, v.right, v.top + 80.0 * s), BODY * s, th.text2, NORMAL, CENTER);
        }
        let tall = |r: Row| if r.depth() == 0 { 28.8 * s } else { 25.2 * s };
        let rows = self.st.rows.clone();
        let (total, vh) = (rows.iter().map(|r| tall(*r)).sum::<f32>(), v.bottom - v.top);
        let max = (total - vh).max(0.0);
        self.st.scroll = self.st.scroll.clamp(0.0, max);
        unsafe { self.p.rt.PushAxisAlignedClip(&v, D2D1_ANTIALIAS_MODE_ALIASED); }
        let mut y = v.top - self.st.scroll;
        for (n, &row) in rows.iter().enumerate() {
            let r = rect(v.left, y, v.right, y + tall(row));
            y = r.bottom;
            if r.bottom >= v.top && r.top <= v.bottom { self.row(n, row, r, v, n + 1 < rows.len()); }
        }
        unsafe { self.p.rt.PopAxisAlignedClip(); }
        if max > 0.0 { // barra de rolagem fina
            let (len, at) = ((vh * vh / total).max(18.0 * s), self.st.scroll / max);
            let top = v.top + (vh - len) * at;
            if th.neon { self.p.scroll_bar(rect(v.right + 6.0 * s, v.top, v.right + 10.0 * s, v.bottom), at, vh / total); } else { self.p.fill(rect(v.right + 6.0 * s, top, v.right + 10.0 * s, top + len), 2.0 * s, self.c.line); }
        }
        if footer { self.p.paragraph(&self.hint(), v.left + 4.0 * s, v.bottom + 12.0 * s, v.right - v.left - 8.0 * s, CAPTION * 1.04, th.text2, Para { draw: true, line: 1.35, ..Default::default() }); }
    }
    /// O que acontece ao limpar o item sob o mouse.
    fn hint(&self) -> String {
        let mut tip = String::new();
        let over = (ROW0..CELL0).contains(&self.st.hot).then(|| (self.st.hot - ROW0) as usize / 4).and_then(|n| self.st.rows.get(n));
        if let Some((g, i, l)) = over.and_then(|r| match *r { Row::Group(_) => None, Row::Item(g, i) => Some((g, i, 0)), Row::Leaf(g, i, l) => Some((g, i, l)) }) {
            let lf = &self.st.res.groups[g].items[i].leaves[l];
            if current() == Lang::Pt { tip += lf.target.note; } // as consequências só existem em português
            if lf.protected_files > 0 { tip += &tf!((" {} em arquivos de trabalho ficam.", " {} of work files stay.", " {} de archivos de trabajo se quedan."), size_text(lf.protected_bytes)); }
        }
        if tip.is_empty() { t("Passe o mouse num item para ver o que muda ao limpar.", "Hover an item to see what changes when it's cleaned.", "Pasa el ratón sobre un elemento para ver qué cambia al limpiarlo.").into() } else { tip }
    }
    fn row(&mut self, n: usize, row: Row, r: Rect, view: Rect, line: bool) {
        let (s, th, c, phase, depth, g) = (self.s, self.p.th, self.c, self.st.phase, row.depth(), row.group());
        let id0 = ROW0 + n as i32 * 4;
        let running = row.item().is_some_and(|i| is_running(&self.st.res.groups[g].items[i], &self.st.running));
        let hot = matches!(phase, Phase::Result | Phase::Report) && self.hit(id0 + 2, rect(r.left, r.top.max(view.top), r.right, r.bottom.min(view.bottom)));
        if depth == 1 && running && phase == Phase::Result { self.p.fill(r, R_CHIP, c.panel); } else if hot { self.p.fill(r, R_CHIP, c.hover); }
        if line { self.p.fill(rect(r.left, r.bottom - s, r.right, r.bottom), 0.0, c.line); }
        let (mut x, cy) = (r.left + 16.0 * s + depth as f32 * 28.0 * s, (r.top + r.bottom) / 2.0);
        if phase != Phase::Scan && expandable(self.st, row) {
            self.hit(id0, rect(x - 6.0 * s, cy - 14.0 * s, x + 22.0 * s, cy + 14.0 * s));
            let open = match row { Row::Item(g, i) => self.st.open_i.contains(&(g, i)), _ => self.st.open_g.contains(&g) };
            self.p.feather(if open { CHEV_D } else { CHEV_R }, rect(x, cy - 8.0 * s, x + 16.0 * s, cy + 8.0 * s), 16.0 * s, th.text2, 2.0);
        }
        x += 28.0 * s;
        // marcador: caixa, girando, feito, pulado
        let bx = rect(x, cy - 9.0 * s, x + 18.0 * s, cy + 9.0 * s);
        let gr = &self.st.res.groups[g];
        let (on, all) = match row { Row::Leaf(_, i, l) => (gr.items[i].leaves[l].on as usize, 1), _ => count(gr, row.item()) };
        let (name, bytes) = match row { Row::Group(_) => (group_name(GROUPS[g]), gr.bytes), Row::Item(_, i) => (name_of(gr.items[i].name), gr.items[i].bytes), Row::Leaf(_, i, l) => (name_of(gr.items[i].leaves[l].name), gr.items[i].leaves[l].bytes) };
        let (mut size, mut note, mut note_color, mut note_icon, mut dim) = (size_text(bytes), String::new(), th.text2, None, false);
        // resultado por linha (limpando e relatório)
        let (mut removed, mut kept, mut any, mut done, mut skip, mut bin, mut group_now) = (0, 0, false, true, false, false, None);
        if matches!(phase, Phase::Cleaning | Phase::Report) {
            let live = self.st.job.live();
            group_now = live.group;
            for (i, it) in gr.items.iter().enumerate().filter(|x| row.item().is_none_or(|i| i == x.0)) {
                for (l, _) in it.leaves.iter().enumerate().filter(|x| x.1.on && (depth < 2 || row == Row::Leaf(g, i, x.0))) {
                    let k = (g, i, l);
                    let Some(o) = live.out.get(&k) else { done = false; continue };
                    any = true; removed += o.removed; kept += o.kept; bin |= o.recycled && o.removed > 0;
                    skip |= self.st.skipped_leaves.contains(&k) || live.still_open.contains(&k);
                }
            }
        }
        let skipped_note = t("Pulado · programa aberto", "Skipped · app open", "Omitido · programa abierto");
        let badge = depth == 0 && (phase == Phase::Result || (phase == Phase::Scan && gr.done && !gr.items.is_empty()));
        let risk = group_risk(gr);
        let review_leaf = matches!(row, Row::Leaf(_, i, l) if gr.items[i].leaves[l].target.risk == Risk::Review);
        let end_mark = |p: &Painter| p.feather(if skip { SKIP } else { CHECK }, bx, 16.0 * s, if skip { c.warn } else { th.text }, if skip { 2.0 } else { 2.5 });
        match phase {
            Phase::Scan => {
                let now = !gr.done && (g == 0 || self.st.res.groups[g - 1].done);
                size = if !gr.done { "—".into() } else if gr.items.is_empty() { t("nada", "nothing", "nada").into() } else { size };
                dim = !gr.done;
                if now { note = t("Procurando…", "Searching…", "Buscando…").into(); }
                if gr.done { checkbox(&mut self.p, &c, bx, check_of(on, all)); } else if now { spinner(&self.p, &c, bx); } else { self.p.fill(bx, R_CHIP, c.track); }
            }
            Phase::Cleaning if done && any => { end_mark(&self.p); size = size_text(removed); note = if skip { skipped_note } else { t("Limpo", "Clean", "Limpio") }.into(); }
            Phase::Cleaning => if group_now == Some(g) { spinner(&self.p, &c, bx); } else { self.p.stroke(bx, R_CONTROL * s * 0.9, c.line, 1.5 * s); },
            Phase::Report if on == 0 => { self.p.feather(SKIP, bx, 16.0 * s, th.text2, 2.0); dim = true; note = t("Não marcado", "Not selected", "No marcado").into(); }
            Phase::Report => {
                end_mark(&self.p);
                size = size_text(removed);
                if skip && removed == 0 { (note, note_color) = (skipped_note.into(), c.warn); } else if bin { note = t("Na Lixeira", "In the Recycle Bin", "En la Papelera").into(); }
                else if kept >= 1 << 20 { note = size_text(kept) + t(" em uso ficaram", " in use stayed", " en uso se quedaron"); }
            }
            Phase::Result => {
                let grow = |by: f32| rect(bx.left - by * s, bx.top - by * s, bx.right + by * s, bx.bottom + by * s);
                if self.hit(id0 + 1, grow(12.0)) { self.p.fill(grow(5.0), R_CHIP, c.hover); }
                if all > 0 { checkbox(&mut self.p, &c, bx, check_of(on, all)); } else { self.p.feather(INFO, bx, 16.0 * s, th.text2, 2.0); if depth > 0 { note = t("Só informa", "Info only", "Solo informa").into(); } }
                if running && depth == 1 { (note, note_color, note_icon) = (t("Aberto · feche para limpar tudo", "Open · close it to clean everything", "Abierto · ciérralo para limpiar todo").into(), c.warn, Some(ALERT)); }
                if review_leaf && !permanent() { note = t("Vai para a Lixeira", "Goes to the Recycle Bin", "Va a la Papelera").into(); }
            }
        }
        x += 18.0 * s;
        let (p, main, mut right) = (&self.p, if depth == 0 { SECTION } else { BODY }, r.right - 16.0 * s);
        p.text(&size, rect(right - 84.0 * s, r.top, right, r.bottom), main, if depth == 0 && !dim { th.text } else { th.text2 }, NORMAL, RIGHT);
        right -= 96.0 * s;
        if badge { // selo Seguro / Revisar
            let rev = risk == Risk::Review;
            let label = match risk { Risk::Review => t("Revisar", "Review", "Revisar"), Risk::Inform => t("Só informa", "Info only", "Solo informa"), Risk::Safe => t("Seguro", "Safe", "Seguro") };
            let b = rect(right - p.measure(label, CAPTION, NORMAL) - 18.0 * s, cy - 10.92 * s, right, cy + 10.92 * s);
            p.stroke(b, R_CHIP * s * 0.68, if rev { c.accent } else { c.line }, s);
            let mut tx = b.left + 9.0 * s;
            if rev { p.fill(rect(tx, cy - 3.0 * s, tx + 6.0 * s, cy + 3.0 * s), 3.0 * s, c.accent); tx += 12.0 * s; }
            p.text(label, rect(tx, b.top, b.right, b.bottom), CAPTION, if rev { th.text } else { th.text2 }, NORMAL, LEFT);
            right = b.left - 12.0 * s;
        }
        if !note.is_empty() {
            let icon = if note_icon.is_some() { 12.0 * s } else { 0.0 };
            let w = (p.measure(&note, CAPTION * 1.04, NORMAL) + icon).min((right - x - 120.0 * s).max(0.0));
            if w > 24.0 * s {
                let left = right - w;
                if let Some(d) = note_icon { p.feather(d, rect(left, cy - 7.0 * s, left + 13.92 * s, cy + 7.0 * s), 13.92 * s, note_color, 2.0); }
                p.text(&note, rect(left + icon, r.top, right, r.bottom), CAPTION * 1.04, note_color, NORMAL, LEFT);
                right = left - 12.0 * s;
            }
        }
        p.text(name, rect(x, r.top, right, r.bottom), main, if dim { th.text2 } else { th.text }, if depth == 0 { MEDIUM } else { NORMAL }, LEFT);
    }
    fn dialog(&mut self) {
        let (s, th, c) = (self.s, self.p.th, self.c);
        self.st.hits.retain(|h| h.0 == CLOSE || h.0 == MIN);
        self.p.fill(rect(0.0, 0.0, self.w, self.h), 0.0, rgba(0, 0.48));
        let res = &self.st.res;
        let (icon, title, text, list, cancel, ok);
        if self.st.overlay == Overlay::Confirm {
            icon = TRASH;
            title = format!("{}{}?", t("Limpar ", "Clean ", "¿Limpiar "), size_text(self.sel));
            list = res.groups.iter().enumerate().filter(|(_, r)| count(r, None).0 > 0).map(|(g, r)| (group_name(GROUPS[g]).to_string(), size_text(leaves(r, None).filter(|l| l.on).map(|l| l.bytes).sum()))).collect::<Vec<_>>();
            let mut b = if permanent() { t("Tudo é excluído de vez, sem passar pela Lixeira. Arquivos de trabalho (PSD, AI, INDD, PDF…) e o que estiver em uso ficam.",
                    "Everything is deleted permanently, skipping the Recycle Bin. Work files (PSD, AI, INDD, PDF…) and files in use stay.",
                    "Todo se elimina definitivamente, sin pasar por la Papelera. Los archivos de trabajo (PSD, AI, INDD, PDF…) y lo que esté en uso se quedan.") }
                else if any_review(res) { t("Os itens seguros são excluídos de vez; os de Revisar vão para a Lixeira. Arquivos de trabalho e o que estiver em uso ficam.",
                    "Safe items are deleted permanently; Review items go to the Recycle Bin. Work files and files in use stay.",
                    "Lo seguro se elimina definitivamente; lo de Revisar va a la Papelera. Los archivos de trabajo y lo que esté en uso se quedan.") }
                else { t("São caches e temporários que os programas recriam sozinhos. Arquivos de trabalho e o que estiver em uso ficam.",
                    "These are caches and temporary files that apps recreate on their own. Work files and files in use stay.",
                    "Son cachés y temporales que los programas vuelven a crear solos. Los archivos de trabajo y lo que esté en uso se quedan.") }.to_string();
            if res.leaves().any(|l| l.on && l.target.kind == Kind::RecycleBin) { b += t(" A Lixeira será esvaziada.", " The Recycle Bin will be emptied.", " La Papelera se vaciará."); }
            (text, cancel, ok) = (b, t("Cancelar", "Cancel", "Cancelar").to_string(), t("Limpar", "Clean", "Limpiar"));
        } else {
            icon = ALERT;
            let exe = self.st.ask.first().cloned().unwrap_or_default();
            let name = program_name(&exe);
            title = tf!(("{} está aberto", "{} is open", "{} está abierto"), name);
            let mut bytes = 0;
            for (_, it, l) in keys_of(res).filter(|x| x.2.on) { bytes += it.procs.iter().filter(|p| p.to_lowercase() == exe).count() as u64 * l.bytes; }
            let browser = res.groups[Group::Browsers as usize].items.iter().any(|i| uses(i, &exe));
            text = if browser { t("Parte do cache está em uso. Feche para limpar tudo; as abas voltam quando você abrir de novo.",
                    "Part of the cache is in use. Close it to clean everything; your tabs come back when you reopen it.",
                    "Parte de la caché está en uso. Ciérralo para limpiar todo; las pestañas vuelven al abrirlo de nuevo.") }
                else { t("Parte dos arquivos está em uso. Salve seu trabalho: o programa vai perguntar antes de fechar se houver algo aberto.",
                    "Some files are in use. Save your work: the app will ask before closing if anything is unsaved.",
                    "Parte de los archivos está en uso. Guarda tu trabajo: el programa preguntará antes de cerrar si hay algo sin guardar.") }.to_string();
            list = vec![(name.clone() + t(" · em uso", " · in use", " · en uso"), size_text(bytes))];
            (cancel, ok) = (tf!(("Pular o {}", "Skip {}", "Omitir {}"), name), t("Fechar e limpar", "Close and clean", "Cerrar y limpiar"));
        }
        let (dw, ix, body) = ((480.0 * s).min(self.w - 32.0 * s), 24.0 * s, SECTION * 1.125);
        let para = |p: &Painter, x, y, w, draw| p.paragraph(&text, x, y, w, body, th.text2, Para { draw, ..Default::default() });
        let texts = (18.0 * s + para(&self.p, 0.0, 0.0, dw - 2.0 * ix - 32.4 * s, false)).max(24.0 * s);
        let dh = 24.0 * s + texts + 16.0 * s + list.len() as f32 * 21.6 * s + 12.0 * s + 24.0 * s + 24.0 * s;
        let d = rect((self.w - dw) / 2.0, (self.h - dh) / 2.0, (self.w + dw) / 2.0, (self.h + dh) / 2.0);
        let dark = cfg().theme_mode == ThemeMode::Dark as u32;
        self.p.shadow(d, R_CARD * s);
        self.p.fill(d, R_CARD * s, rgb(if th.classic { 0x353A42 } else if th.neon { 0x1A1A1E } else if th.dark { 0x1F1F22 } else { 0xFFFFFF }));
        self.p.stroke(d, R_CARD * s, c.line, s);
        let mut y = d.top + 24.0 * s;
        let ib = rect(d.left + ix, y, d.left + ix + 24.0 * s, y + 24.0 * s);
        self.p.fill(ib, R_CONTROL * s * 0.625, Color { a: if dark { 0.14 } else { 0.18 }, ..c.accent });
        self.p.feather(icon, ib, 12.0 * s, if dark { th.text } else { c.accent }, 2.0);
        let tx = ib.right + 13.992 * s;
        text_in(&self.p, &title, rect(tx, y, d.right - ix, y + 39.0 * s), TITLE * 0.95, th.text, BOLD, LEFT, HEAD);
        para(&self.p, tx, y + 45.0 * s, d.right - ix - tx, true);
        y += texts + 16.0 * s;
        for (a, b) in &list {
            let (mid, bottom) = (d.right - ix - 54.0 * s, y + 21.6 * s);
            self.p.text(a, rect(d.left + ix, y, mid, bottom), BODY, th.text, NORMAL, LEFT);
            self.p.text(b, rect(mid, y, d.right - ix, bottom), BODY, th.text2, NORMAL, RIGHT);
            self.p.fill(rect(d.left + ix, bottom - s, d.right - ix, bottom), 0.0, c.line);
            y = bottom;
        }
        y += 12.0 * s;
        let okr = rect(d.right - ix - self.p.measure(ok, BODY, SEMI_BOLD) - 24.0 * s, y, d.right - ix, y + 24.0 * s);
        let car = rect(okr.left - 10.0 * s - self.p.measure(&cancel, BODY, SEMI_BOLD) - 21.6 * s, y, okr.left - 10.0 * s, okr.bottom);
        let (a, b) = (self.hit(DLG_CANCEL, car), self.hit(DLG_OK, okr));
        self.button(car, &cancel, false, a, false);
        self.button(okr, ok, true, b, false);
    }
}

/// false: acabou a animação de fechar.
fn paint(h: HWND, ui: &mut Ui, th: &Theme) -> bool {
    let Ui { st, an, surf } = ui;
    let Some(rt) = surf.begin(h) else { return true };
    let (s, sz) = (win::scale(h), unsafe { rt.GetSize() });
    an.frame();
    let k = an.get(OPEN_KEY, if st.closing { 0.0 } else { 1.0 }, if st.closing { 150.0 } else { 220.0 }, st.closing, false); // fechar: o inverso, mais rápido
    if st.closing && k <= 0.001 { let _ = surf.end(); return false; }
    unsafe { rt.Clear(Some(&th.tint)); }
    backdrop(&rt, th, sz.width, sz.height);
    let c = Palette::of(th);
    let sel = st.res.selected();
    let done = st.job.bytes.load(Relaxed);
    let pct = if st.phase == Phase::Cleaning { (an.get(4, if st.plan > 0 { (done * 100 / st.plan).min(100) as f32 } else { 0.0 }, if an.reduced { 0.0 } else { 300.0 }, false, false) + 0.5) as i32 } else { 0 }; // contagem rápida
    let band = band_of(st, &c, sel, pct);
    st.target = match st.phase { Phase::Scan => st.res.total, Phase::Result => sel, Phase::Cleaning => done, Phase::Report => st.removed };
    let bar = (an.get(1, band.clean as f32, 300.0, true, true), an.get(2, band.freed as f32, 300.0, true, true)); // a largura das barras anima quando o valor muda
    let scale = if an.reduced { 1.0 } else { 0.98 + 0.02 * k };
    let fading = k < 0.999;
    unsafe {
        rt.SetTransform(&Matrix3x2::scale_around(scale, scale, Vector2 { X: sz.width / 2.0, Y: sz.height / 2.0 }));
        if fading { rt.PushLayer(&D2D1_LAYER_PARAMETERS { contentBounds: rect(-1e7, -1e7, 1e7, 1e7), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: k, ..Default::default() }, None); }
    }
    st.hits.clear();
    let (m, down, narrow) = (st.mouse.unwrap_or(POINT { x: -100_000, y: -100_000 }), st.down, sz.width < 700.0 * s);
    if let Ok(p) = Painter::new(&rt, th, s) {
        let mut v = View { p: p.with_anim(an).with_mouse(m.x as f32, m.y as f32, down), st, c, s, w: sz.width, h: sz.height, pad: if narrow { 16.0 } else { 24.0 } * s, narrow, sel };
        v.title_bar();
        let ly = v.band(band, bar) + 18.0 * s;
        v.heading(ly);
        let footer = v.st.phase == Phase::Result && !v.st.map && v.st.res.total > 0;
        let view = rect(v.pad, ly + 39.84 * s, v.w - v.pad, v.h - if footer { 32.4 } else { 8.0 } * s);
        if v.st.phase == Phase::Result && v.st.map { v.map(view); } else { v.list(view, footer); }
        if v.st.overlay != Overlay::None { v.dialog(); }
        if th.neon { v.p.window_frame(rect(0.0, 0.0, v.w, v.h), if th.glass { 8.0 } else { 20.0 } * s); }
    }
    unsafe { if fading { rt.PopLayer(); } rt.SetTransform(&Matrix3x2::identity()); }
    if !surf.end() { win::invalidate(h); }
    an.pump(h);
    // o timer só existe enquanto há o que mover
    if matches!(st.phase, Phase::Scan | Phase::Cleaning) || (st.target as f32 - st.shown).abs() > 1.0 { win::timer(h, T_NUMBER, 16); } else { win::kill_timer(h, T_NUMBER); }
    true
}

// ---------- ações ----------
/// Fecha com fade + escala (~150 ms); a janela some de verdade no fim (WM_CLOSE com wp = 1).
fn close(h: HWND) {
    if with(|s| s.closing) { return; }
    if !win::visible(h) || unsafe { IsIconic(h) }.as_bool() { unsafe { let _ = DestroyWindow(h); } return; }
    with(|s| s.closing = true);
    win::invalidate(h);
}
fn next_program(h: HWND, close_it: bool) {
    if with(|s| {
        if s.ask.is_empty() { return false; }
        let exe = s.ask.remove(0);
        if close_it { s.to_close.push(exe); } else { s.skipped.push(exe); }
        s.ask.is_empty()
    }) { start_clean(h); }
}
fn action(h: HWND, id: i32) {
    let (phase, overlay) = with(|s| (s.phase, s.overlay));
    match id {
        CLOSE => return close(h),
        MIN => { unsafe { let _ = ShowWindow(h, SW_MINIMIZE); } return; }
        SETTINGS => return app::show(settings::open()),
        _ => {}
    }
    match (overlay, id) {
        (Overlay::Confirm, DLG_CANCEL) => return with(|s| s.overlay = Overlay::None),
        (Overlay::Confirm, DLG_OK) => { with(|s| s.overlay = Overlay::None); return after_confirm(h); }
        (Overlay::Program, DLG_CANCEL) => return next_program(h, false),
        (Overlay::Program, DLG_OK) => return next_program(h, true),
        (Overlay::None, _) => {}
        _ => return,
    }
    match id {
        RESCAN => start_scan(h),
        LIST | MAP => with(|s| s.map = id == MAP),
        SECONDARY if matches!(phase, Phase::Scan | Phase::Cleaning) => with(|s| s.job.stop.store(true, Relaxed)), // Parar: a thread avisa quando terminar
        SECONDARY if phase == Phase::Report => { // esvaziar a Lixeira
            let old = unsafe { SetCursor(LoadCursorW(None, IDC_WAIT).ok()) };
            clean::empty_recycle_bin(Some(h));
            unsafe { SetCursor(Some(old)); }
            let d = disks::system();
            with(|s| (s.recycled, s.disk) = (0, d));
        }
        PRIMARY if phase == Phase::Result => with(|s| if s.res.selected() > 0 { s.overlay = Overlay::Confirm; }),
        PRIMARY if phase == Phase::Report => close(h),
        _ if id >= CELL0 => with(|s| if let Some(&(g, i)) = s.cells.get((id - CELL0) as usize) { flip(&mut s.res.groups[g], Some(i)); }),
        _ if id >= ROW0 => with(|s| row_click(s, (id - ROW0) as usize / 4, (id - ROW0) % 4)),
        _ => {}
    }
}
fn row_click(s: &mut State, n: usize, part: i32) {
    let Some(&row) = s.rows.get(n) else { return };
    if part != 1 && expandable(s, row) {
        match row { Row::Item(g, i) => if !s.open_i.remove(&(g, i)) { s.open_i.insert((g, i)); }, _ => { let g = row.group(); if !s.open_g.remove(&g) { s.open_g.insert(g); } } }
        return;
    }
    if s.phase != Phase::Result { return; }
    match row { Row::Leaf(g, i, l) => { let f = &mut s.res.groups[g].items[i].leaves[l]; f.on = !f.on && f.actionable(); } _ => flip(&mut s.res.groups[row.group()], row.item()) }
}
/// Em MB, para o widget de disco.
fn last_found(bytes: u64) { write_dword("CleanLastFound", (bytes >> 20).min(u32::MAX as u64) as u32); widgets::render_all(); }

struct Clean;
impl Window for Clean {
    const CLASS: PCWSTR = w!("VizuClean");
    const ARROW: bool = true;
    const ICON: bool = true;
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let mine = || with(|s| s.job_no == lp.0);
        match m {
            WM_NCHITTEST => return Some(hit_test(h, wp, lp)),
            WM_GETMINMAXINFO => { let s = win::scale(h); unsafe { (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (560.0 * s) as i32, y: (520.0 * s) as i32 }; } }
            WM_MOUSEMOVE => {
                let p = win::point(lp);
                let changed = with(|s| { s.mouse = Some(p); let hot = at(s, p); std::mem::replace(&mut s.hot, hot) != hot });
                if changed || app::theme().neon { win::invalidate(h); } // Crispy: a luz segue o cursor
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_SETCURSOR if win::lo(lp.0) == HTCLIENT => { win::set_cursor(if with(|s| s.hot) != 0 { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_MOUSELEAVE => { with(|s| (s.hot, s.mouse, s.down) = (0, None, false)); win::invalidate(h); }
            WM_LBUTTONUP => if with(|s| std::mem::take(&mut s.down)) { win::invalidate(h); },
            WM_LBUTTONDOWN => {
                let p = win::point(lp);
                let id = with(|s| { s.down = true; at(s, p) });
                if id != 0 { action(h, id); }
                if WND.get().is_some() { win::invalidate(h); }
            }
            WM_MOUSEWHEEL => { let d = win::hi(wp.0 as isize) as i16 as f32 / 120.0 * 84.0 * win::scale(h); with(|s| s.scroll -= d); win::invalidate(h); }
            WM_KEYDOWN => { key(h, VIRTUAL_KEY(wp.0 as u16)); if WND.get().is_some() { win::invalidate(h); } }
            WM_SCAN => if mine() { with(pull_scan); win::invalidate(h); },
            WM_TICK => if mine() { win::invalidate(h); },
            WM_SCANDONE => if mine() {
                join();
                let running = clean::running_exes();
                let sel = with(|s| { pull_scan(s); (s.running, s.phase) = (running, Phase::Result); s.res.selected() });
                last_found(sel);
                win::invalidate(h);
            },
            WM_DONE => if mine() {
                join();
                let d = disks::system();
                let left = with(|s| {
                    (s.removed, s.kept, s.recycled) = s.job.live().out.values().fold((0, 0, 0), |a, o| (a.0 + o.removed, a.1 + o.kept, a.2 + if o.recycled { o.removed } else { 0 }));
                    (s.phase, s.disk) = (Phase::Report, d);
                    s.res.selected().saturating_sub(s.removed)
                });
                last_found(left);
                match with(|s| (s.close_after, s.closing)) { (true, true) => unsafe { let _ = DestroyWindow(h); }, (true, _) => close(h), _ => win::invalidate(h) }
            },
            WM_TIMER if wp.0 == ANIM_TICK => { win::kill_timer(h, ANIM_TICK); win::invalidate(h); }
            WM_TIMER => { // número animado e girando
                let still = reduced_motion();
                if with(|s| {
                    let d = s.target as f32 - s.shown;
                    if d.abs() > 1.0 && !still { s.shown += d * 0.22; } else { s.shown = s.target as f32; } // ~300 ms; sem contagem ao reduzir movimento
                    matches!(s.phase, Phase::Scan | Phase::Cleaning) || d.abs() > 1.0
                }) { win::invalidate(h); } else { win::kill_timer(h, T_NUMBER); }
            }
            WM_ACTIVATE => {
                if win::lo(wp.0 as isize) != WA_INACTIVE && with(|s| s.phase == Phase::Result) { let r = clean::running_exes(); with(|s| s.running = r); win::invalidate(h); } // fechou o Chrome? some o aviso
                return None;
            }
            WM_SETTINGCHANGE => { win::invalidate(h); return None; }
            WM_SIZE => { UI.with_borrow_mut(|u| u.surf.resize(win::lo(lp.0), win::hi(lp.0))); win::invalidate(h); }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => return win::paint(h, || {
                let th = app::theme();
                if !UI.with_borrow_mut(|u| paint(h, u, &th)) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(1), LPARAM(0)); } }
            }),
            WM_CLOSE => { // limpando: para entre um arquivo e outro e fecha
                if with(|s| { let busy = s.phase == Phase::Cleaning; if busy { s.job.stop.store(true, Relaxed); s.close_after = true; } busy }) { return HANDLED; }
                if wp.0 == 1 { unsafe { let _ = DestroyWindow(h); } } else { close(h); }
            }
            WM_DESTROY => {
                WND.set(None);
                win::kill_timer(h, ANIM_TICK);
                join();
                UI.with_borrow_mut(|u| { u.surf.release(); u.an = Anim::new(); u.st.hits.clear(); (u.st.closing, u.st.down) = (false, false); });
            }
            _ => return None,
        }
        HANDLED
    }
}
fn at(s: &State, p: POINT) -> i32 { s.hits.iter().rev().find(|x| hit(&x.1, p)).map_or(0, |x| x.0) }
fn key(h: HWND, k: VIRTUAL_KEY) {
    let (phase, over) = with(|s| (s.phase, s.overlay != Overlay::None));
    let idle = matches!(phase, Phase::Result | Phase::Report);
    let scroll = |by: f32| { let d = by * win::scale(h); with(|s| s.scroll += d); };
    match k {
        VK_ESCAPE => if over { action(h, DLG_CANCEL); } else if phase != Phase::Cleaning { close(h); },
        VK_RETURN => if over { action(h, DLG_OK); } else if idle { action(h, PRIMARY); },
        VK_F5 if idle && !over => start_scan(h),
        VK_NEXT => scroll(400.0), VK_DOWN => scroll(42.0), VK_PRIOR => scroll(-400.0), VK_UP => scroll(-42.0),
        _ => {}
    }
}
fn hit_test(h: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let d = unsafe { DefWindowProcW(h, WM_NCHITTEST, wp, lp) };
    if d.0 as u32 != HTCLIENT { return d; }
    let (mut p, mut rc) = (win::point(lp), RECT::default());
    unsafe { let _ = ScreenToClient(h, &mut p); let _ = GetClientRect(h, &mut rc); }
    let e = (6.0 * win::scale(h)) as i32;
    if !unsafe { IsZoomed(h) }.as_bool() { // bordas para redimensionar (janela sem moldura)
        let side = match (p.y < e, p.y >= rc.bottom - e, p.x < e, p.x >= rc.right - e) {
            (true, _, true, _) => HTTOPLEFT, (true, _, _, true) => HTTOPRIGHT, (_, true, true, _) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
            (_, _, true, _) => HTLEFT, (_, _, _, true) => HTRIGHT, (true, ..) => HTTOP, (_, true, ..) => HTBOTTOM, _ => 0,
        };
        if side != 0 { return LRESULT(side as isize); }
    }
    LRESULT(if with(|s| at(s, p)) == 0 && (p.y as f32) < 52.0 * win::scale(h) { HTCAPTION } else { HTCLIENT } as isize)
}

pub fn open() -> Res<()> {
    if lite() { return Ok(()); } // Lite: sem Limpeza
    if let Some(h) = WND.get() { unsafe { let _ = ShowWindow(h, SW_RESTORE); let _ = SetForegroundWindow(h); } return Ok(()); }
    let c = win::cursor();
    let r = win::monitor_info(unsafe { MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST) }).rcWork;
    with(|s| { (s.hot, s.close_after, s.closing, s.mouse) = (0, false, false, None); s.open_g = HashSet::from([Group::Browsers as usize]); });
    let style = WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_THICKFRAME;
    let h = win::create::<Clean>(WS_EX_APPWINDOW, t("Limpeza — Vizu", "Cleanup — Vizu", "Limpieza — Vizu"), style, Place::new(c.x.clamp(r.left, r.right - 1), c.y.clamp(r.top, r.bottom - 1), 1, 1), None)?;
    WND.set(Some(h));
    let s = win::scale(h); // escala do monitor em que ela vai abrir
    let (ww, wh) = (r.right - r.left, r.bottom - r.top);
    let (w, hh) = (((960.0 * s) as i32).min(ww - 40), ((680.0 * s) as i32).min(wh - 40));
    unsafe { let _ = SetWindowPos(h, None, r.left + (ww - w) / 2, r.top + (wh - hh) / 2, w, hh, SWP_NOZORDER | SWP_NOACTIVATE); }
    enable_glass(h, app::theme().dark);
    UI.with_borrow_mut(|u| { u.an = Anim::new(); u.an.start(OPEN_KEY, 0.0, 1.0, 220.0, false); }); // janela nova: fade + escala 0,98 -> 1
    start_scan(h);
    unsafe { let _ = ShowWindow(h, SW_SHOW); let _ = SetForegroundWindow(h); }
    win::timer(h, T_NUMBER, 16);
    Ok(())
}
/// Refaz o vidro com o tema novo. Sem janela aberta, não há o que fazer.
pub fn on_theme() { if let Some(h) = WND.get() { enable_glass(h, app::theme().dark); win::invalidate(h); } }
/// Encerrando o Vizu: a limpeza em andamento para entre um arquivo e outro.
pub fn close_before_quit() { if let Some(h) = WND.get() { with(|s| s.job.stop.store(true, Relaxed)); unsafe { let _ = DestroyWindow(h); } } }

#[cfg(test)]
mod tests {
    use super::*;
    fn leaf(risk: Risk, bytes: u64, on: bool) -> Leaf { let mut l = Leaf::new(TARGETS.iter().find(|x| x.risk == risk).unwrap()); (l.bytes, l.on) = (bytes, on); l }
    fn item(name: &'static str, procs: &[&str], leaves: Vec<Leaf>) -> Item { Item { name, procs: procs.iter().map(|p| p.to_string()).collect(), bytes: leaves.iter().map(|l| l.bytes).sum(), leaves, ..Default::default() } }
    fn found() -> Found {
        let mut f = Found::default();
        f.groups[1].items = vec![item("A", &["A.exe"], vec![leaf(Risk::Safe, 10, true), leaf(Risk::Review, 20, true)]), item("B", &["b.exe", "A.exe"], vec![leaf(Risk::Safe, 40, false)])];
        f.groups[6].items = vec![item("C", &["c.exe"], vec![leaf(Risk::Safe, 80, true)]), item("D", &[], vec![leaf(Risk::Inform, 160, false)])];
        f
    }
    #[test]
    fn nomes_de_programa() {
        assert_eq!(["chrome.exe", "AfterFX.exe", "programa.exe", "x", ""].map(program_name), ["Chrome", "After Effects", "Programa", "X", ""]);
        for x in &TARGETS { assert!(!name_of(x.item).is_empty()); }
    }
    #[test]
    fn pular_programa_tira_so_as_pastas_dele() {
        let f = found();
        assert_eq!(plan_of(&f, &[]), (HashSet::new(), 110));
        assert_eq!(plan_of(&f, &["a.exe".into()]), (HashSet::from([(1, 0, 0), (1, 0, 1)]), 80));
        // só pergunta de programa aberto com pasta marcada, uma vez cada
        assert_eq!(open_programs(&f, &HashSet::from(["a.exe".into(), "b.exe".into()])), ["a.exe"]);
    }
    #[test]
    fn marcar_nunca_pega_o_que_so_informa() {
        let mut s = State { res: found(), phase: Phase::Result, open_g: HashSet::from([1, 6]), ..Default::default() };
        s.rows = rows_of(&s);
        assert_eq!(s.rows, [Row::Group(1), Row::Item(1, 0), Row::Item(1, 1), Row::Group(6), Row::Item(6, 0), Row::Item(6, 1)]);
        assert_eq!((group_risk(&s.res.groups[1]), group_risk(&s.res.groups[6]), group_risk(&s.res.groups[0])), (Risk::Review, Risk::Safe, Risk::Inform));
        row_click(&mut s, 5, 1); // "só informa"
        row_click(&mut s, 0, 1); // parcial: marca tudo
        assert_eq!((s.res.selected(), count(&s.res.groups[1], None), count(&s.res.groups[6], None)), (150, (3, 3), (1, 1)));
        row_click(&mut s, 0, 1);
        row_click(&mut s, 3, 1);
        assert_eq!(s.res.selected(), 0);
        row_click(&mut s, 0, 2); // a linha recolhe
        assert_eq!(rows_of(&s).len(), 4);
        s.phase = Phase::Report;
        row_click(&mut s, 3, 1);
        assert_eq!(s.res.selected(), 0); // no relatório nada muda
    }
    #[test]
    fn mapa_cobre_a_area_sem_sobrepor() {
        let mut out = vec![];
        treemap(&[(60, 0), (30, 1), (10, 2)], rect(0.0, 0.0, 100.0, 50.0), &mut out);
        let area = |r: &Rect| (r.right - r.left) * (r.bottom - r.top);
        assert_eq!(out.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 1, 2]);
        for (x, want) in out.iter().zip([3000.0, 1500.0, 500.0]) { assert!((area(&x.1) - want).abs() < 1.0, "{out:?}"); }
    }
}
