//! Motor de música: lê e controla o que toca em qualquer player que avisa o Windows (Spotify, navegador, Deezer...),
//! pelo GlobalSystemMediaTransportControls (Windows 10 1809+). Fonte: Media.inc.h. Dono: B.
//! Consulta a cada 1 s numa thread própria (MTA), para nunca travar a janela. Sem player, ou com a API falhando, o retrato fica vazio.
use crate::{canvas::{wic, PBGRA32}, error::{Error, Res}, win::{now_ms, Com}};
use std::{collections::{HashMap, VecDeque}, sync::{Arc, Condvar, Mutex, MutexGuard}, thread::JoinHandle, time::Duration};
use windows::{core::{Interface, IUnknown, Result, HSTRING}, Foundation::TimeSpan, Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status},
    Win32::{Foundation::{E_ABORT, FILETIME}, Graphics::Imaging::*, System::{Com::IStream, SystemInformation::GetSystemTimeAsFileTime, WinRT::CreateStreamOverRandomAccessStream}}};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Commands { pub play: bool, pub pause: bool, pub toggle: bool, pub next: bool, pub prev: bool, pub seek: bool }
/// BGRA pré-multiplicado, lado maior até 256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover { pub w: u32, pub h: u32, pub bgra: Vec<u8> }
pub const COVER_SIDE: u32 = 256;
#[derive(Debug, Clone, Default)]
pub struct Player {
    /// AppUserModelId (Spotify.exe, MSEdge).
    pub app: String, pub title: String, pub artist: String, pub album: String, pub playing: bool,
    /// Em 100 ns; duração 0 = desconhecida.
    pub position: i64, pub duration: i64,
    pub can: Commands, pub cover: Option<Arc<Cover>>,
}
impl Player {
    pub fn can_play(&self) -> bool { self.can.toggle || self.can.play || self.can.pause }
    /// O que o botão do meio manda para este player.
    pub fn toggle_cmd(&self) -> Cmd { if self.can.toggle { Cmd::Toggle } else if self.playing { Cmd::Pause } else { Cmd::Play } }
    /// De 0 a 1; ao vivo = 1.
    pub fn progress(&self) -> f32 { if self.duration > 0 { (self.position as f64 / self.duration as f64).min(1.0) as f32 } else { 1.0 } }
}
#[derive(Debug, Clone, Default)]
pub struct Snapshot { pub players: Vec<Player>, pub current: Option<usize> }
impl Snapshot { pub fn now(&self) -> Option<&Player> { self.current.and_then(|i| self.players.get(i)) } }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd { Toggle, Play, Pause, Next, Prev, /** 100 ns, contados do início da faixa (igual a Player::position). */ Seek(i64) }

const TIMEOUT: f64 = 2000.0; // nenhuma chamada ao player espera mais que isso
/// Espera uma operação do WinRT. A thread é MTA: a resposta chega em outra e não depende das mensagens desta.
macro_rules! wait { ($op:expr) => {{
    let (op, start) = ($op, now_ms());
    while op.Status()?.0 == 0 {
        if now_ms() - start > TIMEOUT { let _ = op.Cancel(); return Err(E_ABORT.into()); }
        std::thread::sleep(Duration::from_millis(4));
    }
    op.GetResults()
}}; }

fn request_manager() -> Result<Manager> { wait!(Manager::RequestAsync()?) }
fn app_id(s: &Session) -> String { s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default() }
fn now_ticks() -> i64 { ticks(unsafe { GetSystemTimeAsFileTime() }) }
fn ticks(f: FILETIME) -> i64 { ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 }

fn read(s: &Session) -> Player {
    let mut p = Player { app: app_id(s), ..Default::default() };
    let text = |h: Result<HSTRING>| h.map(|h| h.to_string_lossy()).unwrap_or_default();
    if let Ok(m) = (|| -> Result<_> { wait!(s.TryGetMediaPropertiesAsync()?) })() {
        (p.title, p.artist, p.album) = (text(m.Title()), text(m.Artist()), text(m.AlbumTitle()));
    }
    if let Ok(i) = s.GetPlaybackInfo() {
        p.playing = i.PlaybackStatus() == Ok(Status::Playing);
        if let Ok(c) = i.Controls() {
            let b = |r: Result<bool>| r.unwrap_or(false);
            p.can = Commands { play: b(c.IsPlayEnabled()), pause: b(c.IsPauseEnabled()), toggle: b(c.IsPlayPauseToggleEnabled()), next: b(c.IsNextEnabled()), prev: b(c.IsPreviousEnabled()), seek: b(c.IsPlaybackPositionEnabled()) };
        }
    }
    if let Ok(t) = s.GetTimelineProperties() {
        let n = |r: Result<TimeSpan>| r.map_or(0, |t| t.Duration);
        (p.position, p.duration) = timeline(n(t.StartTime()), n(t.EndTime()), n(t.Position()), t.LastUpdatedTime().map_or(0, |d| d.UniversalTime), p.playing.then(now_ticks));
    }
    p
}
/// (posição, duração). O player só avisa a posição de vez em quando; tocando (`now`), soma o tempo que passou desde o aviso.
fn timeline(start: i64, end: i64, pos: i64, updated: i64, now: Option<i64>) -> (i64, i64) {
    let duration = end.saturating_sub(start).max(0);
    let run = now.filter(|_| updated > 0).map_or(0, |n| n.saturating_sub(updated).max(0));
    let pos = pos.saturating_add(run).saturating_sub(start).max(0);
    (if duration > 0 { pos.min(duration) } else { pos }, duration)
}

/// Decodifica PNG, JPEG, BMP... com o WIC e reduz para lado maior <= `max`. Falha = None.
pub fn decode_cover(src: &IStream, max: u32) -> Option<Cover> {
    unsafe {
        let f = wic().ok()?;
        let frame = f.CreateDecoderFromStream(src, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || max == 0 { return None; }
        let mut bmp: IWICBitmapSource = frame.cast().ok()?;
        if w.max(h) > max {
            let (tw, th) = if w >= h { (max, (h * max / w).max(1)) } else { ((w * max / h).max(1), max) }; // 16384 * 256 cabe
            let scaled = || -> Result<IWICBitmapSource> { let s = f.CreateBitmapScaler()?; s.Initialize(&bmp, tw, th, WICBitmapInterpolationModeFant)?; s.cast() };
            if let Ok(s) = scaled() { (bmp, w, h) = (s, tw, th); }
        }
        let cv = f.CreateFormatConverter().ok()?;
        cv.Initialize(&bmp, &PBGRA32, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut bgra = vec![0; (w * h * 4) as usize];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut bgra).ok()?;
        Some(Cover { w, h, bgra })
    }
}
fn read_cover(s: &Session) -> Result<Option<Cover>> {
    let m = wait!(s.TryGetMediaPropertiesAsync()?)?;
    let ras = wait!(m.Thumbnail()?.OpenReadAsync()?)?;
    let st: IStream = unsafe { CreateStreamOverRandomAccessStream(&ras.cast::<IUnknown>()?)? };
    Ok(decode_cover(&st, COVER_SIDE))
}

/// Guarda a capa de cada player por faixa: só pede de novo quando a faixa muda. Alguns players mandam a capa um pouco
/// depois do título, então sem capa tenta mais algumas vezes (uma por leitura).
#[derive(Default)]
struct Covers(HashMap<String, Entry>);
#[derive(Default)]
struct Entry { track: String, cover: Option<Arc<Cover>>, tries: u32 }
const MAX_TRIES: u32 = 5;
impl Covers {
    fn get(&mut self, p: &Player, load: impl FnOnce() -> Option<Cover>) -> Option<Arc<Cover>> {
        let e = self.0.entry(p.app.clone()).or_default();
        let track = format!("{}\x1f{}\x1f{}", p.title, p.artist, p.album);
        if e.track != track { *e = Entry { track, ..Default::default() }; }
        if e.cover.is_none() && e.tries < MAX_TRIES && !p.title.is_empty() { e.tries += 1; e.cover = load().map(Arc::new); }
        e.cover.clone()
    }
}

fn poll(mgr: Option<&Manager>, covers: &mut Covers) -> Snapshot {
    let mut snap = Snapshot::default();
    let Some(mgr) = mgr else { return snap };
    let cur = mgr.GetCurrentSession().map(|s| app_id(&s)).unwrap_or_default();
    if let Ok(v) = mgr.GetSessions() {
        for s in (0..v.Size().unwrap_or(0).min(32)).filter_map(|i| v.GetAt(i).ok()) {
            let mut p = read(&s);
            p.cover = covers.get(&p, || read_cover(&s).ok().flatten());
            if snap.current.is_none() && !cur.is_empty() && p.app == cur { snap.current = Some(snap.players.len()); }
            snap.players.push(p);
        }
    }
    if snap.current.is_none() && !snap.players.is_empty() { snap.current = Some(0); }
    covers.0.retain(|app, _| snap.players.iter().any(|p| p.app == *app)); // player fechado: solta a capa
    snap
}

/// `app` vazio = o player atual do Windows. Ok(false) = não há esse player, ou ele recusou.
fn send(mgr: &Manager, app: &str, cmd: Cmd) -> Result<bool> {
    let target = if app.is_empty() { mgr.GetCurrentSession().ok() } else {
        let v = mgr.GetSessions()?;
        (0..v.Size()?).filter_map(|i| v.GetAt(i).ok()).find(|s| app_id(s) == app)
    };
    let Some(s) = target else { return Ok(false) };
    let op = match cmd {
        Cmd::Toggle => s.TryTogglePlayPauseAsync()?,
        Cmd::Play => s.TryPlayAsync()?,
        Cmd::Pause => s.TryPauseAsync()?,
        Cmd::Next => s.TrySkipNextAsync()?,
        Cmd::Prev => s.TrySkipPreviousAsync()?,
        Cmd::Seek(pos) => { // o player conta a posição a partir de StartTime; Player::position conta do início da faixa
            let start = s.GetTimelineProperties().and_then(|t| t.StartTime()).map_or(0, |t| t.Duration);
            s.TryChangePlaybackPositionAsync(start.saturating_add(pos.max(0)))?
        }
    };
    wait!(op)
}
/// Uma leitura só, sem o motor ligado (atalho Tocar/pausar). `app` vazio = o player atual do Windows.
/// Espera até alguns segundos e usa uma thread própria: chame fora da thread da janela.
pub fn send_once(app: &str, cmd: Cmd) -> Res<()> {
    let app = app.to_string();
    let r = std::thread::spawn(move || -> Res<bool> { let _com = Com::mta(); Ok(send(&request_manager()?, &app, cmd)?) }).join();
    match r {
        Ok(Ok(true)) => Ok(()),
        Ok(Err(e)) => Err(e),
        _ => Err(Error::msg(crate::i18n::t("Nenhum player respondeu", "No player answered", "Ningún reproductor respondió"))),
    }
}

// ---------- motor: thread própria, uma leitura a cada 1 s ----------
#[derive(Default)]
struct State { stop: bool, snap: Snapshot, queue: VecDeque<(String, Cmd)> }
#[derive(Default)]
struct Shared { state: Mutex<State>, wake: Condvar }
impl Shared { fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|p| p.into_inner()) } }
#[derive(Default)]
pub struct Engine { shared: Arc<Shared>, thread: Option<JoinHandle<()>> }
impl Engine {
    pub fn running(&self) -> bool { self.thread.is_some() }
    pub fn start(&mut self) {
        if self.running() { return; }
        self.shared = Arc::default();
        let sh = self.shared.clone();
        self.thread = std::thread::Builder::new().name("musica".into()).spawn(move || run(&sh)).ok(); // sem thread: continua vazio
    }
    pub fn stop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.take() { let _ = t.join(); }
        self.shared = Arc::default();
    }
    pub fn get(&self) -> Snapshot { self.shared.lock().snap.clone() }
    /// `app` vazio = o player atual do Windows. Comando que o player não aceita é ignorado por ele.
    pub fn send(&self, app: &str, cmd: Cmd) {
        let mut s = self.shared.lock();
        if s.queue.len() < 16 { s.queue.push_back((app.into(), cmd)); }
        drop(s);
        self.shared.wake.notify_all();
    }
}
impl Drop for Engine { fn drop(&mut self) { self.stop(); } }

fn run(sh: &Shared) {
    let _com = Com::mta();
    let (mut mgr, mut covers, mut last) = (None, Covers::default(), None);
    loop {
        if mgr.is_none() && last.is_none_or(|t| now_ms() - t > 10000.0) { mgr = request_manager().ok(); last = Some(now_ms()); }
        while let Some((app, cmd)) = { let mut s = sh.lock(); s.queue.pop_front() } { if let Some(m) = &mgr { let _ = send(m, &app, cmd); } }
        let snap = poll(mgr.as_ref(), &mut covers);
        let mut s = sh.lock();
        s.snap = snap;
        let (s, _) = sh.wake.wait_timeout_while(s, Duration::from_secs(1), |s| !s.stop && s.queue.is_empty()).unwrap_or_else(|p| p.into_inner());
        if s.stop { return; }
    }
}

#[cfg(test)]
mod tests { // tests/media_tests.cpp. Comandos só para um player que não existe: nunca mexe na música de ninguém.
    use super::*;
    use windows::Win32::{System::Com::{StructuredStorage::CreateStreamOnHGlobal, STREAM_SEEK_SET}, Foundation::HGLOBAL};
    const NONE: &str = "nao.existe";

    /// PNG feito com o próprio WIC: vermelho opaco.
    fn png(w: u32, h: u32) -> Result<IStream> {
        unsafe {
            let st = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let enc = wic()?.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&st, WICBitmapEncoderNoCache)?;
            let mut fr = None;
            enc.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
            let (fr, mut fmt) = (fr.unwrap(), GUID_WICPixelFormat32bppBGRA);
            fr.Initialize(None)?;
            fr.SetSize(w, h)?;
            fr.SetPixelFormat(&mut fmt)?;
            fr.WritePixels(h, w * 4, &[0u8, 0, 255, 255].repeat((w * h) as usize))?;
            fr.Commit()?;
            enc.Commit()?;
            st.Seek(0, STREAM_SEEK_SET, None)?;
            Ok(st)
        }
    }
    #[test]
    fn capa() {
        let _com = Com::mta();
        let c = decode_cover(&png(600, 300).unwrap(), COVER_SIDE).expect("PNG");
        assert_eq!((c.w, c.h, c.bgra.len()), (256, 128, 256 * 128 * 4));
        assert!(c.bgra[2] > 240 && c.bgra[1] < 15 && c.bgra[0] < 15 && c.bgra[3] == 255);
        let c = decode_cover(&png(40, 80).unwrap(), COVER_SIDE).expect("PNG");
        assert_eq!((c.w, c.h), (40, 80), "capa pequena não é ampliada");
        assert_eq!(decode_cover(&png(2000, 1).unwrap(), COVER_SIDE).map(|c| (c.w, c.h)), Some((256, 1)));
        unsafe {
            let junk = CreateStreamOnHGlobal(HGLOBAL::default(), true).unwrap();
            assert!(decode_cover(&junk, COVER_SIDE).is_none(), "vazio");
            let text = b"isto nao e uma imagem";
            junk.Write(text.as_ptr() as _, text.len() as u32, None).unwrap();
            junk.Seek(0, STREAM_SEEK_SET, None).unwrap();
            assert!(decode_cover(&junk, COVER_SIDE).is_none(), "corrompido");
        }
    }
    #[test]
    fn capa_por_faixa() {
        let (mut c, mut calls) = (Covers::default(), 0);
        let cover = || Some(Cover { w: 1, h: 1, bgra: vec![0; 4] });
        let mut p = Player { app: "a".into(), title: "um".into(), ..Default::default() };
        for _ in 0..9 { assert!(c.get(&p, || { calls += 1; None }).is_none()); }
        assert_eq!(calls, MAX_TRIES);
        p.title = "dois".into(); // faixa nova: tenta de novo e guarda
        assert!(c.get(&p, cover).is_some() && c.get(&p, || panic!("já tem")).is_some());
        p.title.clear();
        assert!(c.get(&p, || panic!("sem título não pede")).is_none());
        assert!(poll(None, &mut c).players.is_empty() && poll(None, &mut c).now().is_none());
    }
    #[test]
    fn posicao() {
        assert_eq!(timeline(0, 100, 30, 1000, None), (30, 100));
        assert_eq!(timeline(0, 100, 30, 1000, Some(1020)), (50, 100));
        assert_eq!(timeline(0, 100, 30, 1000, Some(9000)), (100, 100));
        assert_eq!(timeline(10, 110, 30, 1000, Some(900)), (20, 100)); // relógio andou para trás
        assert_eq!(timeline(50, 40, 10, 0, Some(9)), (0, 0));
        assert_eq!(timeline(i64::MIN, i64::MAX, i64::MAX, 1, Some(i64::MAX)), (i64::MAX, i64::MAX));
        let p = Player { position: 30, duration: 60, can: Commands { play: true, ..Default::default() }, playing: true, ..Default::default() };
        assert_eq!((p.progress(), p.toggle_cmd(), p.can_play(), Player::default().progress()), (0.5, Cmd::Pause, true, 1.0));
    }
    #[test]
    fn motor_liga_e_desliga() { // no wine não há gerenciador; num PC sem player a lista vem vazia
        let t = now_ms();
        assert!(send_once(NONE, Cmd::Toggle).is_err());
        assert!(now_ms() - t < 4.0 * TIMEOUT);
        let mut e = Engine::default();
        assert!(!e.running() && e.get().players.is_empty());
        e.start();
        for c in [Cmd::Toggle, Cmd::Next, Cmd::Prev, Cmd::Seek(0), Cmd::Play, Cmd::Pause] { e.send(NONE, c); }
        std::thread::sleep(Duration::from_millis(1500));
        for p in e.get().players { assert!(p.duration >= 0 && p.position >= 0 && (p.duration == 0 || p.position <= p.duration)); }
        let t = now_ms();
        e.stop();
        assert!(now_ms() - t < 4.0 * TIMEOUT && e.get().players.is_empty() && !e.running());
        e.start();
        e.stop();
    }
}
