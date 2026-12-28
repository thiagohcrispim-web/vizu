//! Fonte: GoogleCal.inc.h. Google Agenda só leitura, pelo "endereço secreto no formato iCal". Dono: B.
//!
//! O link vale como uma senha: fica cifrado em google-agenda\link.dat (vizu_core::sealed) e nunca vai para o log, os relatórios
//! ou uma mensagem. Os compromissos entram só na leitura (agenda::all); a lista gravada continua sendo a do agenda.txt.
use crate::{agenda::{self, hm, Item, ALERT_10, ALERT_5}, app, clock, settings, wallcal, win};
use std::{cell::Cell, panic::catch_unwind, path::PathBuf, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex, MutexGuard}};
use vizu_core::{config::lite, error::{Error, Res}, i18n::t, ical::{self, Feed}, sealed, text::{data_path, hs}};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Networking::WinHttp::*, System::{SystemInformation::*, Time::*}, UI::WindowsAndMessaging::*}};

/// Resultado da última tentativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State { Wait, Ok, Offline, Refused, NotCalendar }
struct Shared {
    /// Em ordem de hora.
    items: Vec<Item>,
    /// O link, sem o servidor; vazio = não conectado.
    path: String,
    /// Hora da cópia (FILETIME utc); 0 = ainda sem cópia.
    when: u64,
    state: State,
    /// Muda ao trocar o link ou desconectar: resposta velha não vale.
    generation: u32,
}
static GC: Mutex<Shared> = Mutex::new(Shared { items: vec![], path: String::new(), when: 0, state: State::Wait, generation: 0 }); // protege também os dois arquivos
static BUSY: AtomicBool = AtomicBool::new(false);
static FRESH: AtomicBool = AtomicBool::new(false);
thread_local! {
    static RAN: Cell<u32> = const { Cell::new(0) }; // geração da última busca iniciada
    static NEXT: Cell<u64> = const { Cell::new(0) }; // GetTickCount64 da próxima busca
    static WAS: Cell<bool> = const { Cell::new(false) };
}
const TIMER: usize = 0x6C41; // temporizador da janela principal, com função própria
const EVERY: u64 = 15 * 60000;
const RETRY: u64 = 5 * 60000;

fn lock() -> MutexGuard<'static, Shared> { GC.lock().unwrap_or_else(|p| p.into_inner()) }
fn dir() -> Res<PathBuf> { data_path("google-agenda").ok_or_else(|| Error::msg("LOCALAPPDATA")) }
fn link_file() -> Res<PathBuf> { Ok(dir()?.join("link.dat")) }
fn copy_file() -> Res<PathBuf> { Ok(dir()?.join("copia.dat")) }

// ---------- horas ----------
const EPOCH: i64 = 11_644_473_600; // de 1601 a 1970, em segundos
fn file_time(u: u64) -> FILETIME { FILETIME { dwLowDateTime: u as u32, dwHighDateTime: (u >> 32) as u32 } }
fn wall(s: &SYSTEMTIME) -> i64 { ical::civil(s.wYear as i32, s.wMonth as i32, s.wDay as i32) * ical::DAY + s.wHour as i64 * 3600 + s.wMinute as i64 * 60 + s.wSecond as i64 }
/// UTC em segundos desde 1970 para a hora do relógio da parede, com o horário de verão daquele ano.
fn local(utc: i64) -> i64 {
    type Ex = unsafe extern "system" fn(*const DYNAMIC_TIME_ZONE_INFORMATION, *const SYSTEMTIME, *mut SYSTEMTIME) -> i32;
    thread_local! { static EX: Option<Ex> = vizu_core::win::proc("kernel32.dll", windows::core::s!("SystemTimeToTzSpecificLocalTimeEx")); } // o Wine não tem a versão Ex
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let Some(ticks) = utc.checked_add(EPOCH).filter(|v| *v >= 0).and_then(|v| (v as u64).checked_mul(10_000_000)) else { return utc };
    unsafe {
        if FileTimeToSystemTime(&file_time(ticks), &mut u).is_err() { return utc; }
        let ok = match EX.with(|e| *e) { Some(f) => f(std::ptr::null(), &u, &mut l) != 0, None => SystemTimeToTzSpecificLocalTime(None, &u, &mut l).is_ok() };
        if ok { wall(&l) } else { utc }
    }
}

// ---------- rede ----------
struct H(*mut std::ffi::c_void);
impl H { fn new(p: *mut std::ffi::c_void) -> Option<Self> { (!p.is_null()).then_some(Self(p)) } }
impl Drop for H { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }
/// Um GET por https, sem seguir redirecionamento: o link não vai para nenhum outro endereço. 0 = sem internet ou resposta cortada.
fn fetch(path: &str) -> (u32, Vec<u8>) {
    let (mut status, mut body) = (0u32, vec![]);
    let go = |status: &mut u32, body: &mut Vec<u8>| -> Option<()> { unsafe {
        let s = H::new(WinHttpOpen(w!("Vizu"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 8000, 8000, 15000, 20000);
        let c = H::new(WinHttpConnect(s.0, &hs(ical::HOST), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let r = H::new(WinHttpOpenRequest(c.0, w!("GET"), &hs(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE))?;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes())).ok()?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        let mut n = 4u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(status as *mut u32 as _), &mut n, std::ptr::null_mut()).ok()?;
        while *status == 200 && body.len() <= ical::MAX_FEED {
            let (mut avail, mut got, at) = (0, 0, body.len());
            let ok = WinHttpQueryDataAvailable(r.0, &mut avail).is_ok();
            if ok && avail == 0 { return Some(()); }
            body.resize(at + avail as usize, 0);
            let read = ok && WinHttpReadData(r.0, body[at..].as_mut_ptr() as _, avail, &mut got).is_ok();
            body.truncate(at + got as usize);
            if !read || got == 0 { *status = 0; }
        }
        Some(())
    } };
    let _ = go(&mut status, &mut body);
    (status, body)
}

/// Monta os compromissos de um ano atrás até dois anos à frente e entrega à tela.
fn publish(feed: &Feed, generation: u32) {
    let today = agenda::today() * ical::DAY;
    let mut v = items_of(feed, today - 366 * ical::DAY, today + 731 * ical::DAY);
    let mut g = lock();
    if generation == g.generation { std::mem::swap(&mut g.items, &mut v); FRESH.store(true, SeqCst); }
}
fn items_of(feed: &Feed, from: i64, to: i64) -> Vec<Item> {
    ical::expand(feed, from, to, local).into_iter().map(|p| Item {
        at: p.start.div_euclid(60), dur: p.mins, google: true, all_day: p.all_day, cont: p.cont,
        alerts: if p.all_day || p.cont { 0 } else { ALERT_10 | ALERT_5 },
        title: if p.title.is_empty() { agenda::untitled().into() } else { p.title },
    }).collect()
}
/// Fora da tela; uma de cada vez (BUSY).
fn work(path: &str, generation: u32) {
    static FEED: Mutex<Option<(u32, Feed)>> = Mutex::new(None);
    let mut slot = FEED.lock().unwrap_or_else(|p| p.into_inner());
    if slot.as_ref().is_none_or(|s| s.0 != generation) { // a última cópia aparece antes de a internet responder
        let copy = { let g = lock(); if generation == g.generation { copy_file().and_then(|p| sealed::read(&p)).ok() } else { None } };
        let old = copy.as_deref().and_then(split_copy).map(|(when, data)| (when, ical::parse(data))).filter(|(_, f)| f.ok);
        if let Some((when, feed)) = &old {
            { let mut g = lock(); if generation == g.generation { g.when = *when; } }
            publish(feed, generation);
        }
        *slot = Some((generation, old.map(|o| o.1).unwrap_or_default()));
    }
    let (status, body) = fetch(path);
    let mut state = match status { 200 => State::Ok, 0 | 429 | 500.. => State::Offline, _ => State::Refused };
    if state == State::Ok {
        let got = ical::parse(&body);
        if !got.ok { state = State::NotCalendar; } // a cópia boa fica
        else {
            *slot = Some((generation, got));
            let n = unsafe { GetSystemTimeAsFileTime() };
            let when = (n.dwHighDateTime as u64) << 32 | n.dwLowDateTime as u64;
            let data = [&when.to_le_bytes()[..], &body].concat();
            let mut g = lock();
            if generation == g.generation { g.when = when; let _ = copy_file().and_then(|p| sealed::write(&p, &data)); }
        }
    }
    if let Some((_, feed)) = &*slot { publish(feed, generation); } // mesmo sem novidade: o dia virou ou o fuso do PC mudou
    let mut g = lock();
    if generation == g.generation { g.state = state; }
}
fn split_copy(b: &[u8]) -> Option<(u64, &[u8])> { let (when, data) = b.split_first_chunk::<8>()?; (!data.is_empty()).then_some((u64::from_le_bytes(*when), data)) }

// ---------- tela ----------
unsafe extern "system" fn on_timer(_: HWND, _: u32, _: usize, _: u32) { let _ = catch_unwind(poll); }
fn poll() {
    if FRESH.swap(false, SeqCst) { // chegou algo: redesenha quem mostra compromissos
        clock::render();
        wallcal::render();
        agenda::repaint();
        if let Some(h) = settings::window() { win::invalidate(h); }
    }
    let (path, generation, state) = { let g = lock(); (g.path.clone(), g.generation, g.state) };
    let now = unsafe { GetTickCount64() };
    if !BUSY.load(SeqCst) {
        if WAS.take() { NEXT.set(now + if state == State::Ok { EVERY } else { RETRY }); }
        if !path.is_empty() && clock::opts().agenda_on && (RAN.get() != generation || now >= NEXT.get()) {
            BUSY.store(true, SeqCst);
            WAS.set(true);
            RAN.set(generation);
            let p = path.clone();
            std::thread::spawn(move || {
                let _ = catch_unwind(|| work(&p, generation));
                FRESH.store(true, SeqCst);
                BUSY.store(false, SeqCst);
            });
        }
    }
    let busy = BUSY.load(SeqCst);
    unsafe {
        if path.is_empty() && !busy { let _ = KillTimer(Some(app::main_wnd()), TIMER); return; }
        SetTimer(Some(app::main_wnd()), TIMER, if busy || FRESH.load(SeqCst) { 300 } else { 20000 }, Some(on_timer));
    }
}
/// Na abertura do Vizu, se houver link.
pub fn start() {
    if lite() { return; }
    let Ok(mut b) = link_file().and_then(|p| sealed::read(&p)) else { return };
    let path = ical::link_path(&String::from_utf8_lossy(&b)).ok().flatten();
    sealed::wipe(&mut b);
    let Some(path) = path else { return };
    { let mut g = lock(); g.path = path; g.generation += 1; }
    now();
}
/// Busca agora, sem mudar o estado na tela (GcalNow).
pub fn now() { NEXT.set(0); poll(); }
/// Botão Atualizar.
pub fn refresh() { lock().state = State::Wait; now(); }
fn reset(g: &mut Shared, path: &str) {
    sealed::wipe(unsafe { g.path.as_bytes_mut() }); // zeros são UTF-8 válido
    (g.path, g.items, g.when, g.state) = (path.into(), vec![], 0, State::Wait);
    g.generation += 1;
}
/// Desconecta: apaga o link e a cópia.
pub fn forget() -> Res<()> {
    let r = (|| {
        let mut g = lock();
        reset(&mut g, "");
        let mut r = Ok(());
        for f in ["link.dat", "copia.dat", "link.dat.tmp", "copia.dat.tmp"] {
            if let Err(e) = std::fs::remove_file(dir()?.join(f)) { if e.kind() != std::io::ErrorKind::NotFound { r = Err(e.into()); } } // o link continuaria no disco: a pessoa precisa saber
        }
        let _ = std::fs::remove_dir(dir()?);
        r
    })();
    FRESH.store(true, SeqCst);
    now();
    r
}
/// `path`: já conferido por vizu_core::ical::link_path.
pub fn connect(path: &str) -> Res<()> {
    std::fs::create_dir_all(dir()?)?;
    {
        let mut g = lock();
        sealed::write(&link_file()?, format!("https://{}{path}", ical::HOST).as_bytes())?;
        let _ = std::fs::remove_file(copy_file()?);
        reset(&mut g, path);
    }
    FRESH.store(true, SeqCst);
    now();
    Ok(())
}
/// Linha de estado nas Configurações: "Atualizado às 14:32", "Sem internet · cópia de 24/12 14:32"... Vazio = desconectado.
pub fn status() -> String {
    let (when, state) = { let g = lock(); if g.path.is_empty() { return String::new(); } (g.when, g.state) };
    status_text(if when == 0 { None } else { Some(local((when / 10_000_000) as i64 - EPOCH) / 60) }, state, agenda::today())
}
fn status_text(at: Option<i64>, state: State, today: i64) -> String {
    let at = at.map(|a| { let d = a.div_euclid(agenda::DAY); if d == today { hm(a) } else { format!("{} {}", agenda::dm(d), hm(a)) } });
    let why = match state {
        State::Ok => return t("Atualizado às ", "Updated at ", "Actualizado a las ").to_owned() + &at.unwrap_or_default(),
        State::Wait => return t("Atualizando…", "Updating…", "Actualizando…").into(),
        State::Offline => t("Sem internet", "No internet", "Sin internet"),
        State::Refused => t("O Google recusou o link", "Google refused the link", "Google rechazó el enlace"),
        State::NotCalendar => t("O link não trouxe um calendário", "The link didn't return a calendar", "El enlace no trajo un calendario"),
    };
    match at { Some(a) => format!("{why}{}{a}", t(" · cópia de ", " · copy from ", " · copia de ")), None => why.into() }
}
/// Os do Google que começam em [from, to), em minutos.
pub fn add_to(v: &mut Vec<Item>, from: i64, to: i64) {
    let g = lock();
    if g.path.is_empty() { return; }
    let first = g.items.partition_point(|i| i.at < from);
    v.extend(g.items[first..].iter().take_while(|i| i.at < to).cloned());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn itens_da_copia() {
        let feed = ical::parse(b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261106T160000\r\nDTEND:20261106T170000\r\nSUMMARY:Reuni\xC3\xA3o\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261107\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        let day = ical::civil(2026, 11, 6);
        let v = items_of(&feed, day * ical::DAY, (day + 7) * ical::DAY);
        assert_eq!(v.len(), 2);
        assert_eq!((hm(v[0].at), v[0].dur, v[0].alerts, v[0].title.as_str(), v[0].google), ("16:00".into(), 60, 3, "Reunião", true));
        assert_eq!((v[1].day(), v[1].all_day, v[1].alerts, v[1].title.as_str()), (day + 1, true, 0, agenda::untitled()));
        let mut g = lock();
        (g.items, g.path) = (v, "/x".into());
        drop(g);
        let count = |a: i64, b: i64| { let mut v = vec![]; add_to(&mut v, a * agenda::DAY, b * agenda::DAY); v.len() };
        assert_eq!((count(day, day + 2), count(day + 1, day + 2), count(day, day + 1), count(day + 2, day + 9)), (2, 1, 1, 0));
        reset(&mut lock(), "");
        assert_eq!(count(day, day + 2), 0);
        assert_eq!(split_copy(&[1, 0, 0, 0, 0, 0, 0, 0, b'B']), Some((1, &b"B"[..])));
        assert!(split_copy(&[0; 8]).is_none() && split_copy(b"").is_none());
    }
    #[test]
    fn frases() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        vizu_core::i18n::set_override(Some(vizu_core::i18n::Lang::Pt));
        let at = agenda::at(2026, 12, 24, 14, 32);
        assert_eq!(status_text(Some(at), State::Ok, at / agenda::DAY), "Atualizado às 14:32");
        assert_eq!(status_text(Some(at), State::Offline, 0), "Sem internet · cópia de 24/12 14:32");
        assert_eq!(status_text(None, State::Refused, 0), "O Google recusou o link");
        assert!(local(i64::MAX) == i64::MAX && local(i64::MIN) == i64::MIN && (local(1_790_000_000) - 1_790_000_000).abs() <= 14 * 3600);
        vizu_core::i18n::set_override(None);
    }
}
