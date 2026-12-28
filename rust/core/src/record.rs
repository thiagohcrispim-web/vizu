//! Gravação da tela em MP4: Desktop Duplication (DXGI) + Media Foundation (H.264 e AAC) + WASAPI (som do computador e microfone).
//! Fonte: Record.h. Dono: D. As janelas com WDA_EXCLUDEFROMCAPTURE não aparecem: o Windows as tira da imagem antes de entregá-la.
use crate::{dib::Dib, text::hp, win::{qpc, Com, Target}};
use std::{panic::{catch_unwind, AssertUnwindSafe}, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicI64, Ordering::SeqCst}, mpsc, Arc}, thread::{sleep, JoinHandle}, time::{Duration, Instant}};
use windows::{core::{Interface, Result, GUID}, Win32::{Foundation::*, Graphics::{Direct3D::D3D_DRIVER_TYPE_UNKNOWN, Direct3D11::*, Dxgi::{Common::*, *}, Gdi::*}, Media::{Audio::*, MediaFoundation::*},
    System::{Com::*, Performance::QueryPerformanceFrequency, SystemInformation::GetLocalTime, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}};

const RATE: u32 = 48000; // áudio: 48 kHz estéreo
const CH: usize = 2;
const FPS: u32 = 30;
const FRAME: i64 = 10_000_000 / FPS as i64; // duração de um quadro em 100 ns
const AUDIO_LAG: i64 = 1_500_000; // o áudio sai 150 ms atrás do relógio: dá tempo de os pacotes chegarem
const GAP: i64 = RATE as i64 / 50; // buraco maior que 20 ms no loopback (silêncio) vira zeros
const CHUNK: usize = RATE as usize / 100; // 10 ms

// ---------- partes puras ----------

/// H.264 exige largura e altura pares.
fn even(mut r: RECT) -> RECT { r.right -= (r.right - r.left) & 1; r.bottom -= (r.bottom - r.top) & 1; r }
/// "Vizu Gravação 2026-11-28 14-32-05.mp4"
fn file_name(t: &SYSTEMTIME) -> String { format!("Vizu Gravação {:04}-{:02}-{:02} {:02}-{:02}-{:02}.mp4", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond) }

/// Tempo do vídeo (100 ns) a partir de um relógio de parede (100 ns): o tempo pausado não conta.
#[derive(Default)]
struct Clock { start: i64, paused_at: Option<i64>, paused_total: i64 }
impl Clock {
    fn pause(&mut self, now: i64) { self.paused_at.get_or_insert(now); }
    fn resume(&mut self, now: i64) { if let Some(p) = self.paused_at.take() { self.paused_total += now - p; } }
    fn at(&self, wall: i64) -> i64 { (self.paused_at.map_or(wall, |p| wall.min(p)) - self.start - self.paused_total).max(0) }
}

/// Uma fonte de áudio (estéreo float) presa à linha do tempo: buf[0] é a amostra `base` do vídeo.
#[derive(Default)]
struct Track { buf: Vec<f32>, base: i64, any: bool }
impl Track {
    fn len(&self) -> i64 { (self.buf.len() / CH) as i64 }
    fn end(&self) -> i64 { self.base + self.len() }
    /// Pacote de `frames` amostras capturado na amostra `at` (None: silêncio).
    fn push(&mut self, at: i64, p: Option<&[f32]>, frames: usize) {
        if !self.any { *self = Self { buf: vec![], base: at, any: true }; }
        else if at > self.end() + GAP { self.buf.resize(self.buf.len() + (at - self.end()) as usize * CH, 0.0); } // silêncio sem pacotes
        match p { Some(p) => self.buf.extend_from_slice(&p[..frames * CH]), None => self.buf.resize(self.buf.len() + frames * CH, 0.0) }
    }
    /// Soma em `acc` as amostras a partir de `from` e descarta o que ficou para trás.
    fn take(&mut self, from: i64, acc: &mut [f32]) {
        if !self.any { return; }
        for (i, out) in acc.chunks_exact_mut(CH).enumerate() {
            let at = from + i as i64 - self.base;
            if at >= 0 && at < self.len() { for (c, o) in out.iter_mut().enumerate() { *o += self.buf[at as usize * CH + c]; } }
        }
        let keep = from + (acc.len() / CH) as i64;
        if keep <= self.base { return; }
        self.buf.drain(..((keep - self.base) as usize * CH).min(self.buf.len()));
        self.base = keep;
    }
}
/// Soma as fontes e converte para PCM de 16 bits (com limite, sem estourar).
fn mix(tracks: &mut [Track], from: i64, frames: usize) -> Vec<i16> {
    let mut acc = vec![0.0f32; frames * CH];
    for t in tracks { t.take(from, &mut acc); }
    acc.into_iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
}
fn to_samples(t: i64) -> i64 { t * RATE as i64 / 10_000_000 }
fn from_samples(s: i64) -> i64 { s * 10_000_000 / RATE as i64 }

/// Relógio de parede em 100 ns, na mesma base do qpcPosition do WASAPI.
fn now() -> i64 {
    static F: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let f = *F.get_or_init(|| { let mut f = 0; unsafe { let _ = QueryPerformanceFrequency(&mut f); } f.max(1) });
    (qpc() as f64 * 1e7 / f as f64) as i64
}
/// Copia o recorte (coordenadas do desktop) da imagem do monitor `desk` para `dst` (BGRA de cima para baixo). Fora dela fica preto.
fn copy_crop(src: &[u8], pitch: usize, w: i32, h: i32, desk: &RECT, crop: &RECT, dst: &mut [u8]) {
    let (cw, ox, oy) = (crop.right - crop.left, crop.left - desk.left, crop.top - desk.top);
    let (x0, x1) = ((-ox).clamp(0, cw), (w - ox).clamp(0, cw));
    for (y, line) in dst.chunks_exact_mut(cw as usize * 4).enumerate() {
        let sy = oy + y as i32;
        if sy < 0 || sy >= h || x1 <= x0 { line.fill(0); continue; }
        let (a, b, from) = (x0 as usize * 4, x1 as usize * 4, sy as usize * pitch + (ox + x0) as usize * 4);
        line[..a].fill(0);
        line[a..b].copy_from_slice(&src[from..from + b - a]);
        line[b..].fill(0);
    }
}

// ---------- áudio: WASAPI ----------

struct Sound { client: IAudioClient, cap: IAudioCaptureClient }
impl Sound {
    fn open(loopback: bool) -> Result<Self> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = all.GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let block = CH as u16 * 4;
            let wf = WAVEFORMATEX { wFormatTag: 3 /* WAVE_FORMAT_IEEE_FLOAT */, nChannels: CH as u16, nSamplesPerSec: RATE, wBitsPerSample: 32, nBlockAlign: block, nAvgBytesPerSec: RATE * block as u32, cbSize: 0 };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &wf, None)?;
            let s = Self { cap: client.GetService()?, client };
            s.client.Start()?;
            Ok(s)
        }
    }
    /// Lê tudo o que chegou. `keep` false (pausado): descarta.
    fn drain(&self, t: &mut Track, clk: &Clock, keep: bool) {
        unsafe {
            while self.cap.GetNextPacketSize().is_ok_and(|n| n > 0) {
                let (mut data, mut frames, mut fl, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                if self.cap.GetBuffer(&mut data, &mut frames, &mut fl, None, Some(&mut at)).is_err() { return; }
                if keep && frames > 0 {
                    let wall = if fl & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || at == 0 { now() - from_samples(frames as i64) } else { at as i64 };
                    let sound = (fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null()).then(|| std::slice::from_raw_parts(data as *const f32, frames as usize * CH));
                    t.push(to_samples(clk.at(wall)), sound, frames as usize);
                }
                let _ = self.cap.ReleaseBuffer(frames);
            }
        }
    }
}
impl Drop for Sound { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); } } }

// ---------- vídeo: Desktop Duplication ----------

struct Screen { ctx: ID3D11DeviceContext, dup: IDXGIOutputDuplication, staging: ID3D11Texture2D, /** Área do monitor no desktop. */ desk: RECT, w: u32, h: u32, /** staging já tem uma imagem. */ have: bool }
impl Screen {
    fn open(m: HMONITOR) -> Result<Self> {
        unsafe {
            let fac: IDXGIFactory1 = CreateDXGIFactory1()?;
            let (ad, out, desk) = (0..).map_while(|a| fac.EnumAdapters1(a).ok())
                .find_map(|ad| (0..).map_while(|i| ad.EnumOutputs(i).ok()).find_map(|o| o.GetDesc().ok().filter(|d| d.Monitor == m).map(|d| (o, d.DesktopCoordinates))).map(|(o, r)| (ad, o, r)))
                .ok_or(DXGI_ERROR_NOT_FOUND)?;
            let (mut dev, mut ctx, mut staging) = (None, None, None);
            D3D11CreateDevice(&ad, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx): (ID3D11Device, _) = (dev.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
            let dup = out.cast::<IDXGIOutput1>()?.DuplicateOutput(&dev)?;
            let mode = dup.GetDesc().ModeDesc;
            let td = D3D11_TEXTURE2D_DESC { Width: mode.Width, Height: mode.Height, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
            dev.CreateTexture2D(&td, None, Some(&mut staging))?;
            Ok(Self { ctx, dup, staging: staging.ok_or(E_FAIL)?, desk, w: mode.Width, h: mode.Height, have: false })
        }
    }
    /// Espera até `ms` por uma imagem nova e a copia na GPU. Erro = perdeu o acesso.
    fn grab(&mut self, ms: u32) -> Result<()> {
        unsafe {
            let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match self.dup.AcquireNextFrame(ms, &mut info, &mut res) { Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(()), r => r? }
            if let (true, Some(tex)) = (info.LastPresentTime != 0, res.and_then(|r: IDXGIResource| r.cast::<ID3D11Texture2D>().ok())) { self.ctx.CopyResource(&self.staging, &tex); self.have = true; }
            let _ = self.dup.ReleaseFrame();
            Ok(())
        }
    }
    fn read(&self, crop: &RECT, dst: &mut [u8]) -> bool {
        if !self.have { return false; }
        unsafe {
            let mut mp = D3D11_MAPPED_SUBRESOURCE::default();
            if self.ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mp)).is_err() { return false; }
            let pitch = mp.RowPitch as usize;
            copy_crop(std::slice::from_raw_parts(mp.pData as *const u8, pitch * (self.h as usize - 1) + self.w as usize * 4), pitch, self.w as i32, self.h as i32, &self.desk, crop, dst);
            self.ctx.Unmap(&self.staging, 0);
        }
        true
    }
}
/// Imagem do quadro, com um DC para desenhar o cursor por cima.
struct Picture { dc: HDC, dib: Dib }
impl Picture {
    fn new(w: u32, h: u32) -> Option<Self> { let dib = Dib::new(w, h)?; let dc = unsafe { CreateCompatibleDC(None) }; if dc.is_invalid() { return None; } unsafe { SelectObject(dc, dib.handle().into()); } Some(Self { dc, dib }) }
    fn cursor(&self, crop: &RECT) {
        unsafe {
            let (mut ci, mut ii) = (CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() }, ICONINFO::default());
            if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 || ci.hCursor.is_invalid() || GetIconInfo(ci.hCursor.into(), &mut ii).is_err() { return; }
            let _ = DrawIconEx(self.dc, ci.ptScreenPos.x - ii.xHotspot as i32 - crop.left, ci.ptScreenPos.y - ii.yHotspot as i32 - crop.top, ci.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
            for b in [ii.hbmMask, ii.hbmColor] { if !b.is_invalid() { let _ = DeleteObject(b.into()); } }
        }
    }
}
impl Drop for Picture { fn drop(&mut self) { unsafe { let _ = DeleteDC(self.dc); } } }

// ---------- arquivo: Media Foundation ----------

struct Mf;
impl Mf { fn start() -> Result<Self> { unsafe { MFStartup(MF_VERSION, 0) }.map(|_| Self) } }
impl Drop for Mf { fn drop(&mut self) { unsafe { let _ = MFShutdown(); } } }

fn media_type(major: &GUID, sub: &GUID, numbers: &[(&GUID, u32)], pairs: &[(&GUID, u32, u32)]) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        for (k, v) in numbers { t.SetUINT32(*k, *v)?; }
        for (k, a, b) in pairs { t.SetUINT64(*k, (*a as u64) << 32 | *b as u64)?; } // MFSetAttributeSize e MFSetAttributeRatio
        Ok(t)
    }
}
fn bit_rate(w: u32, h: u32) -> u32 { ((w as f64 * h as f64 * FPS as f64 * 0.1) as u32).clamp(4_000_000, 24_000_000) }
fn add_video(w: &IMFSinkWriter, cw: u32, ch: u32) -> Result<u32> {
    let progressive = (&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32);
    let pairs = [(&MF_MT_FRAME_SIZE, cw, ch), (&MF_MT_FRAME_RATE, FPS, 1), (&MF_MT_PIXEL_ASPECT_RATIO, 1, 1)];
    unsafe {
        let s = w.AddStream(&media_type(&MFMediaType_Video, &MFVideoFormat_H264, &[(&MF_MT_AVG_BITRATE, bit_rate(cw, ch)), progressive], &pairs)?)?;
        w.SetInputMediaType(s, &media_type(&MFMediaType_Video, &MFVideoFormat_RGB32, &[progressive, (&MF_MT_DEFAULT_STRIDE, cw * 4)], &pairs)?, None)?; // passo positivo: linhas de cima para baixo
        Ok(s)
    }
}
fn add_audio(w: &IMFSinkWriter) -> Result<u32> {
    let (bits, rate, ch) = ((&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE), (&MF_MT_AUDIO_NUM_CHANNELS, CH as u32));
    unsafe {
        let s = w.AddStream(&media_type(&MFMediaType_Audio, &MFAudioFormat_AAC, &[bits, rate, ch, (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24000)], &[])?)?; // 192 kbps
        w.SetInputMediaType(s, &media_type(&MFMediaType_Audio, &MFAudioFormat_PCM, &[bits, rate, ch, (&MF_MT_AUDIO_BLOCK_ALIGNMENT, CH as u32 * 2), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * CH as u32 * 2)], &[])?, None)?;
        Ok(s)
    }
}
fn write(w: &IMFSinkWriter, stream: u32, data: &[u8], t: i64, dur: i64) -> Result<()> {
    unsafe {
        let (buf, mut p) = (MFCreateMemoryBuffer(data.len() as u32)?, std::ptr::null_mut());
        buf.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        buf.Unlock()?;
        buf.SetCurrentLength(data.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buf)?;
        s.SetSampleTime(t)?;
        s.SetSampleDuration(dur)?;
        w.WriteSample(stream, &s)
    }
}
fn videos_dir() -> PathBuf {
    let known = unsafe { SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_CREATE, None).ok().and_then(|p| { let s = p.to_string().ok(); CoTaskMemFree(Some(p.0 as _)); s }) };
    let d = known.map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Videos"))).unwrap_or_default();
    let _ = std::fs::create_dir(&d);
    d
}

// ---------- gravação ----------

#[derive(Clone, Copy)]
pub struct Options {
    pub monitor: Target, // HMONITOR, guardado como número para poder ir para a thread
    pub computer_sound: bool, pub microphone: bool,
    /// Sem cursor e sem a barra de tarefas (recorta na área útil).
    pub hide: bool,
    /// Recebe `msg` com um `Finished` (take_box) quando o arquivo fechar.
    pub notify: Target, pub msg: u32,
}
/// `warning`: gravou, mas faltou algo (microfone, por exemplo).
#[derive(Debug, Clone, Default)]
pub struct Finished { pub saved: bool, pub path: PathBuf, pub error: String, pub warning: String }

#[derive(Default)]
struct Shared { stop: AtomicBool, paused: AtomicBool, quiet: AtomicBool, elapsed: AtomicI64 }
pub struct Recorder { th: Option<JoinHandle<()>>, sh: Arc<Shared> }
impl Recorder {
    /// Abre a captura e o arquivo. O erro é o texto para a pessoa.
    pub fn start(o: Options) -> std::result::Result<Self, String> {
        let (sh, (tx, rx)) = (Arc::new(Shared::default()), mpsc::channel());
        let sh2 = sh.clone();
        let th = std::thread::spawn(move || {
            let mut fim = Finished::default();
            let began = std::cell::Cell::new(false);
            let ok = catch_unwind(AssertUnwindSafe(|| run(&o, &sh2, &mut fim, |r| { began.set(r.is_ok()); let _ = tx.send(r); }))).is_ok(); // com panic antes do começo, tx some e o start devolve erro
            if !ok && fim.error.is_empty() { fim.error = "A gravação foi interrompida".into(); }
            if began.get() && !sh2.quiet.load(SeqCst) { o.notify.post_box(o.msg, 0, fim); }
        });
        let mut me = Self { th: Some(th), sh };
        match rx.recv() { Ok(Ok(())) => Ok(me), r => { me.join(); Err(r.ok().and_then(|r| r.err()).unwrap_or_else(|| "A gravação não começou".into())) } }
    }
    pub fn pause(&self, on: bool) { self.sh.paused.store(on, SeqCst); }
    pub fn paused(&self) -> bool { self.sh.paused.load(SeqCst) }
    /// Segundos gravados, sem as pausas.
    pub fn seconds(&self) -> u64 { (self.sh.elapsed.load(SeqCst) / 10_000_000) as u64 }
    /// Pede para parar; o motor fecha o arquivo e avisa.
    pub fn stop(&self) { self.sh.stop.store(true, SeqCst); }
    fn join(&mut self) { if let Some(t) = self.th.take() { let _ = t.join(); } }
}
/// Fecha o arquivo direito antes de voltar (MP4 sem Finalize não abre), sem avisar ninguém.
impl Drop for Recorder { fn drop(&mut self) { self.sh.quiet.store(true, SeqCst); self.stop(); self.join(); } }

struct Session { screen: Option<Screen>, sounds: [Option<Sound>; 2], writer: IMFSinkWriter, video: u32, audio: Option<u32>, pic: Picture, crop: RECT }
fn open(o: &Options, fim: &mut Finished) -> std::result::Result<Session, &'static str> {
    let mon = HMONITOR(o.monitor.hwnd().0);
    let screen = Screen::open(mon).map_err(|_| "Não foi possível capturar a tela (Desktop Duplication)")?;
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(mon, &mut mi); }
    let crop = even(if o.hide { mi.rcWork } else { screen.desk });
    let (cw, ch) = (crop.right - crop.left, crop.bottom - crop.top);
    if cw < 16 || ch < 16 { return Err("Monitor pequeno demais"); }
    let (cw, ch) = (cw as u32, ch as u32);
    fim.path = videos_dir().join(file_name(&unsafe { GetLocalTime() }));
    let writer = create_writer(&fim.path).map_err(|_| "Não foi possível criar o arquivo na pasta Vídeos")?;
    let video = add_video(&writer, cw, ch).map_err(|_| "O codificador de vídeo (H.264) recusou este tamanho de tela")?;
    let mut sound = |on: bool, loopback: bool, warn: &str| if on { let s = Sound::open(loopback).ok(); if s.is_none() { fim.warning += warn; } s } else { None };
    let sounds = [sound(o.computer_sound, true, "Som do computador indisponível. "), sound(o.microphone, false, "Microfone indisponível. ")];
    let any = sounds.iter().any(Option::is_some);
    let audio = any.then(|| add_audio(&writer).ok()).flatten();
    if any && audio.is_none() { fim.warning += "Codificador de áudio indisponível. "; }
    unsafe { writer.BeginWriting() }.map_err(|_| "O Media Foundation não começou a gravar")?;
    let pic = Picture::new(cw, ch).ok_or("Sem memória para a imagem")?;
    Ok(Session { screen: Some(screen), sounds, writer, video, audio, pic, crop })
}
fn create_writer(p: &Path) -> Result<IMFSinkWriter> {
    unsafe {
        let mut at = None;
        MFCreateAttributes(&mut at, 1)?;
        if let Some(a) = &at { a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?; }
        MFCreateSinkWriterFromURL(&hp(p), None, at.as_ref())
    }
}

fn run(o: &Options, sh: &Shared, fim: &mut Finished, ready: impl FnOnce(std::result::Result<(), String>)) {
    let _com = Com::mta();
    let Ok(_mf) = Mf::start() else { return ready(Err("Media Foundation indisponível neste Windows".into())) };
    let s = match open(o, fim) {
        Ok(s) => s,
        Err(e) => { if !fim.path.as_os_str().is_empty() { let _ = std::fs::remove_file(&fim.path); } return ready(Err(e.into())); }
    };
    ready(Ok(()));
    unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL); }
    record(s, o, sh, fim);
}
fn record(mut s: Session, o: &Options, sh: &Shared, fim: &mut Finished) {
    let mut clk = Clock { start: now(), ..Default::default() };
    let mut tracks = [Track::default(), Track::default()];
    let (mut next_frame, mut audio_out, mut lost, mut was_paused) = (0i64, 0i64, Instant::now(), false);
    let drain = |sounds: &[Option<Sound>; 2], tracks: &mut [Track; 2], clk: &Clock, keep| for (s, t) in sounds.iter().zip(tracks) { if let Some(s) = s { s.drain(t, clk, keep); } };
    // Grava o áudio até a amostra `target`, em blocos de 10 ms; `all`: inclusive o último pedaço.
    let sound = |w: &IMFSinkWriter, stream: u32, tracks: &mut [Track; 2], out: &mut i64, target: i64, all: bool| -> Result<()> {
        while *out + if all { 1 } else { CHUNK as i64 } <= target {
            let n = (target - *out).min(CHUNK as i64);
            let bytes: Vec<u8> = mix(tracks, *out, n as usize).into_iter().flat_map(i16::to_le_bytes).collect();
            write(w, stream, &bytes, from_samples(*out), from_samples(n))?;
            *out += n;
        }
        Ok(())
    };
    while !sh.stop.load(SeqCst) {
        let (wall, p) = (now(), sh.paused.load(SeqCst));
        if p != was_paused {
            if p { clk.pause(wall); } else { clk.resume(wall); tracks = Default::default(); } // o que chegou na pausa não entra
            was_paused = p;
        }
        let t = clk.at(wall);
        sh.elapsed.store(t, SeqCst);
        // imagem nova (espera no máximo até o próximo quadro)
        let wait = if p { 20 } else { ((next_frame - t) / 10000).clamp(0, 10) as u32 };
        match &mut s.screen {
            Some(d) => if d.grab(wait).is_err() { s.screen = None; lost = Instant::now(); },
            None => {
                sleep(Duration::from_millis(wait.max(1) as u64));
                if lost.elapsed() > Duration::from_millis(500) { s.screen = Screen::open(HMONITOR(o.monitor.hwnd().0)).ok(); lost = Instant::now(); } // tela segura do UAC, troca de resolução
            }
        }
        drain(&s.sounds, &mut tracks, &clk, !p);
        if p { continue; }
        let t = clk.at(now());
        if t >= next_frame {
            let slot = t / FRAME * FRAME;
            if s.screen.as_ref().is_some_and(|d| d.read(&s.crop, s.pic.dib.pixels_mut())) {
                if !o.hide { s.pic.cursor(&s.crop); }
                if write(&s.writer, s.video, s.pic.dib.pixels(), slot, FRAME).is_err() { fim.error = "Falha ao gravar o vídeo (disco cheio?)".into(); break; }
                next_frame = slot + FRAME;
            } else if s.screen.as_ref().is_none_or(|d| !d.have) { next_frame = slot + FRAME; } // ainda sem imagem
        }
        if let Some(a) = s.audio { if sound(&s.writer, a, &mut tracks, &mut audio_out, to_samples(t - AUDIO_LAG), false).is_err() { fim.error = "Falha ao gravar o áudio (disco cheio?)".into(); break; } }
    }
    if let (Some(a), true) = (s.audio, fim.error.is_empty()) { // o áudio que falta até o último quadro
        drain(&s.sounds, &mut tracks, &clk, true);
        let _ = sound(&s.writer, a, &mut tracks, &mut audio_out, to_samples(next_frame), true);
    }
    drop((s.sounds, s.screen));
    fim.saved = next_frame > 0 && unsafe { s.writer.Finalize() }.is_ok();
    drop(s.writer);
    if next_frame == 0 { let _ = std::fs::remove_file(&fim.path); if fim.error.is_empty() { fim.error = "Nada foi gravado".into(); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Os casos de tests/record_tests.cpp.
    #[test]
    fn relogio_com_pausa() {
        let mut c = Clock { start: 1000, ..Default::default() };
        assert_eq!(c.at(1500), 500);
        c.pause(2000);
        assert_eq!(c.at(9000), 1000);
        c.resume(5000);
        assert_eq!((c.at(6000), c.at(0)), (2000, 0));
    }
    #[test]
    fn trilha_na_linha_do_tempo() {
        let (one, rate) = ([0.5f32; 8], RATE as i64);
        let mut t = Track::default();
        t.push(100, Some(&one), 4);
        t.push(100 + rate, Some(&one), 4); // 1 s de silêncio vira zeros e o som volta no lugar certo
        let mut acc = [0.0; 4];
        t.take(100 + rate, &mut acc);
        assert_eq!((acc[0], acc[3]), (0.5, 0.5));
        let mut early = [0.0; 4];
        t.take(100 + rate / 2, &mut early);
        assert_eq!(early[0], 0.0); // o que já passou foi descartado
        let mut m = Track::default();
        m.push(0, Some(&one), 4);
        m.push(10, Some(&one), 4); // menos de 20 ms: encosta no anterior
        assert_eq!(m.end(), 8);
        m.push(8, None, 2);
        assert_eq!((m.end(), m.buf[17]), (10, 0.0));
    }
    #[test]
    fn mixagem() {
        let mut two = [Track::default(), Track::default()];
        for t in &mut two { t.push(0, Some(&[0.8, -0.8]), 1); }
        assert_eq!(mix(&mut two, 0, 2), [32767, -32767, 0, 0]);
        let mut solo = [Track::default(), Track::default()];
        solo[0].push(0, Some(&[0.25, 0.25]), 1);
        assert_eq!(mix(&mut solo, 0, 1)[0], (0.25f32 * 32767.0) as i16);
        assert_eq!((to_samples(10_000_000), from_samples(RATE as i64)), (RATE as i64, 10_000_000));
    }
    #[test]
    fn tamanhos_e_nome() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert_eq!(even(r(0, 0, 1366, 767)), r(0, 0, 1366, 766));
        let e = even(r(-1921, 0, 0, 1080)); // monitor à esquerda
        assert_eq!((e.right - e.left) & 1, 0);
        let t = SYSTEMTIME { wYear: 2026, wMonth: 11, wDay: 28, wHour: 14, wMinute: 32, wSecond: 5, ..Default::default() };
        assert_eq!(file_name(&t), "Vizu Gravação 2026-11-28 14-32-05.mp4");
        assert_eq!((bit_rate(640, 480), bit_rate(1920, 1080), bit_rate(3840, 2160)), (4_000_000, 6_220_800, 24_000_000));
    }
    #[test]
    fn recorte() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let src: Vec<u8> = (0..3 * 16).map(|i| i as u8 + 1).collect(); // 3x3 pixels, 4 bytes de sobra por linha
        let mut d = vec![9u8; 2 * 2 * 4];
        copy_crop(&src, 16, 3, 3, &r(10, 10, 13, 13), &r(11, 11, 13, 13), &mut d);
        assert_eq!((&d[..8], &d[8..]), (&src[20..28], &src[36..44]));
        copy_crop(&src, 16, 3, 3, &r(10, 10, 13, 13), &r(9, 12, 11, 14), &mut d); // metade fora
        assert_eq!((&d[..4], &d[4..8], &d[8..]), (&[0; 4][..], &src[32..36], &[0; 8][..]));
        copy_crop(&src, 16, 3, 3, &r(10, 10, 13, 13), &r(50, 10, 52, 12), &mut d);
        assert_eq!(d, [0; 16]);
    }
    /// Grava 2 s do monitor principal na pasta Vídeos, com uma pausa no meio, e apaga o arquivo.
    #[test]
    #[ignore = "precisa do Windows de verdade: o wine não tem Desktop Duplication nem o codificador H.264"]
    fn grava_de_verdade() {
        let monitor = Target::new(HWND(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0));
        let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("Static"), None, WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None) }.unwrap();
        let r = Recorder::start(Options { monitor, computer_sound: true, microphone: false, hide: false, notify: Target::new(h), msg: WM_APP }).unwrap();
        for paused in [true, false] { sleep(Duration::from_millis(1000)); r.pause(paused); }
        sleep(Duration::from_millis(1000));
        r.stop();
        let mut m = MSG::default();
        unsafe { while m.message != WM_APP { assert!(GetMessageW(&mut m, Some(h), 0, 0).0 > 0); } }
        let f = *unsafe { crate::win::take_box::<Finished>(m.lParam) }.unwrap();
        assert!(f.saved && f.error.is_empty() && f.path.metadata().unwrap().len() > 10_000, "{f:?}");
        assert_eq!(r.seconds(), 2);
        std::fs::remove_file(f.path).unwrap();
    }
}
