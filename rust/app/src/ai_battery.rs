//! Fonte: AiBattery.inc.h (uso de IA e bateria dos aparelhos). Dono: B. A bateria está em ai_battery/bat.rs.
//! Tudo aqui só LÊ: nenhum token é renovado ou regravado pelo Vizu, nenhum aparelho é alterado.
//!
//! Uso de IA: a ideia (arquivos de credencial e endpoints) segue o Codenotch (github.com/vinzdg/codenotch, MIT,
//! Copyright (c) 2026 Vinz); o código foi escrito do zero para o Vizu. Os endpoints não são documentados: se mudarem,
//! o widget mostra "sem leitura" em vez de inventar número.
//!   Claude:  .claude\.credentials.json (claudeAiOauth.accessToken, expiresAt em ms) -> api.anthropic.com/api/oauth/usage
//!   ChatGPT: .codex\auth.json (tokens.access_token, tokens.account_id) -> chatgpt.com/backend-api/wham/usage
mod bat;
#[allow(unused_imports)] // diag_markdown: a Inspeção chama
pub use bat::{devices, diag_markdown, icon, refresh as refresh_batteries, scanning, Device};
use crate::ai_notch;
use std::{path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex, MutexGuard}};
use vizu_core::{i18n::t, ical, tf, text::hs, win::Target};
use windows::{core::{w, PCWSTR}, Win32::{Foundation::*, Networking::WinHttp::*, Storage::FileSystem::FileTimeToLocalFileTime, System::{SystemInformation::*, Time::FileTimeToSystemTime}, UI::WindowsAndMessaging::WM_APP}};

/// Pasta da pessoa (USERPROFILE), onde ficam .claude e .codex (AiHome).
pub fn home() -> Option<PathBuf> { std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()).map(Into::into) }
/// Leitura nova (uso de IA ou bateria): avisa a janela que pediu.
pub const FRESH: u32 = WM_APP + 71;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State { #[default] Reading, Ok, NoLogin, Expired, /** Rede ou endpoint. */ NoReading, /** Limite de consultas. */ Limited }
/// Janela de uso (5 h ou semana). `pct` None: sem leitura. `reset`: ms desde 1970, 0 = não informado.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usage { pub pct: Option<f64>, pub reset: u64 }
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Provider { pub h5: Usage, pub week: Usage, pub state: State, /** Última leitura boa. */ pub fetched: u64, pub backoff: u64 }
pub const NAMES: [&str; 2] = ["Claude", "ChatGPT"];
const NONE: Usage = Usage { pct: None, reset: 0 };
static AI: Mutex<[Provider; 2]> = Mutex::new([Provider { h5: NONE, week: NONE, state: State::Reading, fetched: 0, backoff: 0 }; 2]);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT: Mutex<u64> = Mutex::new(0); // GetTickCount64
fn lock() -> MutexGuard<'static, [Provider; 2]> { AI.lock().unwrap_or_else(|p| p.into_inner()) }
/// Claude e ChatGPT, como estão agora.
pub fn usage() -> [Provider; 2] { *lock() }

const UNIX: u64 = 116_444_736_000_000_000;
fn ticks(f: FILETIME) -> u64 { (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 }
/// Agora, em ms desde 1970 (UTC).
pub fn now_unix_ms() -> u64 { (ticks(unsafe { GetSystemTimeAsFileTime() }) - UNIX) / 10000 }

// ---------- JSON mínimo: acha "chave" num trecho e lê o valor ----------
fn read_file(p: &Path) -> Vec<u8> { std::fs::metadata(p).ok().filter(|m| m.len() < 1 << 20).and_then(|_| std::fs::read(p).ok()).unwrap_or_default() }
fn value<'a>(j: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let k = format!("\"{key}\"");
    let at = j.windows(k.len()).position(|w| w == k.as_bytes())? + k.len();
    let v = &j[at + j[at..].iter().position(|c| *c == b':')? + 1..];
    Some(v.trim_ascii_start())
}
pub fn json_str(j: &[u8], key: &str) -> String {
    let get = || { let v = value(j, key)?.strip_prefix(b"\"")?; Some(String::from_utf8_lossy(&v[..v.iter().position(|c| *c == b'"')?]).into_owned()) };
    get().unwrap_or_default()
}
pub fn json_num(j: &[u8], key: &str) -> Option<f64> {
    let v = value(j, key)?;
    let n = v.iter().take_while(|c| c.is_ascii_digit() || b"+-.eE".contains(c)).count();
    std::str::from_utf8(&v[..n]).ok()?.parse().ok().filter(|v: &f64| v.is_finite())
}
/// O objeto de "chave", inteiro: para não ler campos do vizinho. None: null ou cortado.
fn object<'a>(j: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let v = value(j, key).filter(|v| v.starts_with(b"{"))?;
    let (mut depth, mut text, mut skip) = (0, false, false);
    for (i, c) in v.iter().enumerate() {
        if skip { skip = false; continue; }
        match c {
            b'\\' if text => skip = true,
            b'"' => text = !text,
            _ if text => {}
            b'{' => depth += 1,
            b'}' => { depth -= 1; if depth == 0 { return Some(&v[..=i]); } }
            _ => {}
        }
    }
    None
}
/// "2026-11-21T20:00:00.123456+00:00" ou "...Z" -> ms desde 1970 (UTC); 0 = não entendeu.
fn iso_ms(s: &str) -> u64 {
    let get = || {
        let (date, time) = s.split_once('T')?;
        let d: Vec<i32> = date.split('-').map(|v| v.parse().ok()).collect::<Option<_>>()?;
        let &[y, m, day] = &d[..] else { return None };
        let (clock, zone) = time.split_at(time.find(['+', '-', 'Z']).unwrap_or(time.len()));
        let hms: Vec<f64> = clock.split(':').map(|v| v.parse().ok()).collect::<Option<_>>()?;
        if !(1601..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=ical::days_in(y, m)).contains(&day) || !(2..=3).contains(&hms.len()) || !(0.0..24.0).contains(&hms[0]) || !(0.0..60.0).contains(&hms[1]) { return None; }
        let sec = hms.get(2).copied().unwrap_or(0.0);
        if !(0.0..60.0).contains(&sec) { return None; }
        let off = zone.get(1..).filter(|z| !z.is_empty()).map_or(0, |z| { let (h, m) = z.split_once(':').unwrap_or((z, "0")); h.parse::<i64>().unwrap_or(0) * 60 + m.parse::<i64>().unwrap_or(0) });
        let utc = ical::civil(y, m, day) * 1440 + hms[0] as i64 * 60 + hms[1] as i64 - if zone.starts_with('-') { -off } else { off };
        u64::try_from(utc * 60000 + sec as i64 * 1000).ok()
    };
    get().unwrap_or(0)
}
fn claude_usage(j: &[u8], key: &str) -> Usage {
    let Some(o) = object(j, key) else { return NONE }; // null: janela sem uso
    Usage { pct: json_num(o, "utilization"), reset: iso_ms(&json_str(o, "resets_at")) }
}
fn codex_usage(j: &[u8], key: &str, now: u64) -> Usage {
    let Some(o) = object(j, key) else { return NONE };
    let reset = json_num(o, "reset_at").filter(|v| *v > 0.0).map(|v| (v as u64).saturating_mul(1000)).or_else(|| json_num(o, "reset_after_seconds").filter(|v| *v >= 0.0).map(|v| (v as u64).saturating_mul(1000).saturating_add(now)));
    Usage { pct: json_num(o, "used_percent"), reset: reset.unwrap_or(0) }
}

// ---------- rede ----------
struct H(*mut std::ffi::c_void);
impl H { fn new(p: *mut std::ffi::c_void) -> Option<Self> { (!p.is_null()).then_some(Self(p)) } }
impl Drop for H { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }
/// Status (0 = falha de rede), corpo (até 1 MB) e o Retry-After em segundos.
fn fetch(host: &str, path: &str, headers: &str) -> (u32, Vec<u8>, u32) {
    let (mut status, mut body, mut retry) = (0u32, vec![], 0u32);
    let go = |status: &mut u32, body: &mut Vec<u8>, retry: &mut u32| -> Option<()> { unsafe {
        let s = H::new(WinHttpOpen(w!("Vizu"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 8000, 8000, 15000, 15000);
        let c = H::new(WinHttpConnect(s.0, &hs(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let r = H::new(WinHttpOpenRequest(c.0, w!("GET"), &hs(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, Some(&headers.encode_utf16().collect::<Vec<_>>()), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        for (what, to) in [(WINHTTP_QUERY_STATUS_CODE, status), (WINHTTP_QUERY_RETRY_AFTER, retry)] {
            let mut n = 4u32;
            let _ = WinHttpQueryHeaders(r.0, what | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(to as *mut u32 as _), &mut n, std::ptr::null_mut());
        }
        let mut chunk = vec![0u8; 64 << 10];
        while body.len() < 1 << 20 {
            let mut got = 0;
            if WinHttpReadData(r.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut got).is_err() || got == 0 { break; }
            body.extend_from_slice(&chunk[..got as usize]);
        }
        Some(())
    } };
    let _ = go(&mut status, &mut body, &mut retry);
    (status, body, retry)
}
fn failed(state: State) -> Provider { Provider { state, ..Default::default() } }
/// O que a resposta quer dizer; `ok` lê o corpo de um 200.
fn answer((status, body, retry): (u32, Vec<u8>, u32), now: u64, expired: &[u32], ok: impl FnOnce(&[u8]) -> (Usage, Usage)) -> Provider {
    match status {
        200 => { let (h5, week) = ok(&body); Provider { h5, week, state: State::Ok, fetched: now, backoff: 0 } }
        429 => Provider { backoff: now + retry.max(300) as u64 * 1000, ..failed(State::Limited) },
        s if expired.contains(&s) => failed(State::Expired),
        _ => failed(State::NoReading),
    }
}
/// O token vai num cabeçalho: nada de quebra de linha vinda do arquivo.
fn safe(token: String) -> String { if token.bytes().all(|c| c.is_ascii_graphic()) { token } else { String::new() } }
fn claude(now: u64) -> Provider {
    ai_notch::renew_if_needed(); // perto de vencer: o próprio Claude Code renova antes da leitura
    let Some(cred) = home().map(|h| read_file(&h.join(r".claude\.credentials.json"))) else { return failed(State::NoLogin) };
    let token = safe(json_str(&cred, "accessToken"));
    if token.is_empty() { return failed(State::NoLogin); }
    if json_num(&cred, "expiresAt").is_some_and(|e| e > 0.0 && (e as u64) < now) { return failed(State::Expired); } // nunca manda token vencido
    let r = fetch("api.anthropic.com", "/api/oauth/usage", &format!("Authorization: Bearer {token}\r\nanthropic-beta: oauth-2025-04-20\r\nAccept: application/json\r\n"));
    answer(r, now, &[401], |b| (claude_usage(b, "five_hour"), claude_usage(b, "seven_day")))
}
fn codex(now: u64) -> Provider {
    let dir = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| Some(home()?.join(".codex")));
    let auth = dir.map(|d| read_file(&d.join("auth.json"))).unwrap_or_default();
    let tokens = object(&auth, "tokens").unwrap_or_default();
    let (token, account) = (safe(json_str(tokens, "access_token")), safe(json_str(tokens, "account_id")));
    if token.is_empty() || account.is_empty() { return failed(State::NoLogin); }
    let r = fetch("chatgpt.com", "/backend-api/wham/usage", &format!("Authorization: Bearer {token}\r\nChatGPT-Account-Id: {account}\r\nAccept: application/json\r\n"));
    answer(r, now, &[401, 403], |b| { let limit = object(b, "rate_limit").unwrap_or(b); (codex_usage(limit, "primary_window", now), codex_usage(limit, "secondary_window", now)) })
}
fn keep(old: &mut Provider, got: Provider) { // falha: mantém a última leitura
    *old = if got.state == State::Ok { got } else { Provider { state: got.state, backoff: got.backoff, ..*old } };
}
/// Uma consulta a cada 5 min (como o Codex e o Codenotch); `force` no botão Atualizar, mas nunca antes de 60 s.
/// Quem pediu recebe FRESH quando acabar.
pub fn refresh_usage(notify: Target, force: bool) {
    let now = unsafe { GetTickCount64() };
    let mut next = NEXT.lock().unwrap_or_else(|p| p.into_inner());
    if BUSY.load(SeqCst) || !due(now, *next, force) { return; }
    BUSY.store(true, SeqCst);
    *next = now + 300_000;
    drop(next);
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(|| for (i, f) in [claude, codex].into_iter().enumerate() {
            let now = now_unix_ms();
            if now < lock()[i].backoff { continue; }
            let got = f(now);
            keep(&mut lock()[i], got);
        });
        BUSY.store(false, SeqCst);
        notify.post(FRESH, 0, 0);
    });
}
fn due(now: u64, next: u64, force: bool) -> bool { if force { next == 0 || now + 240_000 >= next } else { now >= next } }
pub fn reading() -> bool { BUSY.load(SeqCst) }

/// "volta em 2 h 10", "volta seg 14:00"; vazio = não informado.
pub fn reset_text(reset: u64) -> String { reset_text_at(reset, now_unix_ms()) }
fn reset_text_at(reset: u64, now: u64) -> String {
    if reset == 0 { return String::new(); }
    if reset <= now { return t("reiniciando", "resetting", "reiniciando").into(); }
    let mins = (reset - now) / 60000;
    if mins < 60 { return tf!(("volta em {} min", "resets in {} min", "vuelve en {} min"), mins.max(1)); }
    if mins < 24 * 60 { let m = format!("{:02}", mins % 60); return tf!(("volta em {} h {}", "resets in {}h {}", "vuelve en {} h {}"), mins / 60, m); }
    let Some(ft) = reset.checked_mul(10000).and_then(|v| v.checked_add(UNIX)) else { return String::new() };
    let (f, mut l, mut s) = (FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 }, FILETIME::default(), SYSTEMTIME::default());
    if unsafe { FileTimeToLocalFileTime(&f, &mut l).and_then(|()| FileTimeToSystemTime(&l, &mut s)) }.is_err() { return String::new(); }
    let d = s.wDayOfWeek as usize % 7;
    let day = t(["dom", "seg", "ter", "qua", "qui", "sex", "sáb"][d], ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d], ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"][d]);
    let hm = format!("{:02}:{:02}", s.wHour, s.wMinute);
    tf!(("volta {} {}", "resets {} {}", "vuelve {} {}"), day, hm)
}
/// `i`: 0 Claude, 1 ChatGPT.
pub fn state_text(s: State, i: usize) -> &'static str {
    match (s, i) {
        (State::Reading, _) => t("Lendo…", "Reading…", "Leyendo…"),
        (State::NoLogin, 0) => t("O Claude Code ainda não está conectado.", "Claude Code isn't connected yet.", "Claude Code aún no está conectado."),
        (State::NoLogin, _) => t("Entre no Codex para ver o uso", "Sign in to Codex to see usage", "Inicia sesión en Codex para ver el uso"),
        (State::Expired, 0) => t("O login do Claude Code venceu.", "Your Claude Code sign-in expired.", "La sesión de Claude Code venció."),
        (State::Expired, _) => t("Login vencido: abra o Codex", "Sign-in expired: open Codex", "Sesión vencida: abre Codex"),
        (State::Limited, _) => t("Muitas consultas, tentando mais tarde", "Too many requests, retrying later", "Demasiadas consultas, reintentando"),
        _ => t("Sem leitura agora", "No reading right now", "Sin lectura ahora"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leitura_do_claude_e_do_chatgpt() {
        let j = br#"{"five_hour":{"utilization": 42.5,"resets_at":"2026-11-21T20:00:00.123456+00:00"},"x":"}\"{","seven_day":null,"seven_day_opus":{"utilization":7}}"#;
        assert_eq!(claude_usage(j, "five_hour"), Usage { pct: Some(42.5), reset: 1_795_291_200_000 });
        assert_eq!(claude_usage(j, "seven_day"), NONE);
        let j = br#"{"rate_limit":{"primary_window":{"used_percent":12,"reset_after_seconds":60},"secondary_window":{"used_percent":99.0,"reset_at":1795291200}}}"#;
        assert_eq!((codex_usage(j, "primary_window", 1000), codex_usage(j, "secondary_window", 1000)), (Usage { pct: Some(12.0), reset: 61000 }, Usage { pct: Some(99.0), reset: 1_795_291_200_000 }));
        assert_eq!((json_str(br#"{"a" : "b""#, "a"), json_str(br#"{"a":"#, "a"), json_num(br#"{"a":"#, "a"), json_num(br#"{"a":1e999}"#, "a")), ("b".into(), String::new(), None, None));
        for cut in 0..j.len() { let _ = (codex_usage(&j[..cut], "primary_window", 0), claude_usage(&j[..cut], "rate_limit")); }
        assert_eq!(safe("abc\r\nX: y".into()), "");
    }
    #[test]
    fn datas_iso() {
        assert_eq!((iso_ms("2026-11-21T20:00:00Z"), iso_ms("2026-11-21T17:00:00-03:00"), iso_ms("2026-11-21T20:00")), (1_795_291_200_000, 1_795_291_200_000, 1_795_291_200_000));
        for bad in ["", "T", "2026-02-30T00:00:00Z", "2026-11-21", "2026-11-21T25:00:00Z", "x-y-zTa:b", "1601-01-01T00:00:00Z"] { assert_eq!(iso_ms(bad), 0, "{bad}"); }
    }
    #[test]
    fn respostas_e_ritmo() {
        let mut p = answer((200, vec![], 0), 5, &[401], |_| (Usage { pct: Some(1.0), reset: 0 }, NONE));
        keep(&mut p, answer((429, vec![], 900), 1000, &[401], |_| (NONE, NONE)));
        assert_eq!((p.state, p.h5.pct, p.fetched, p.backoff), (State::Limited, Some(1.0), 5, 901_000));
        assert_eq!([0, 401, 403, 500].map(|s| answer((s, vec![], 0), 0, &[401], |_| (NONE, NONE)).state), [State::NoReading, State::Expired, State::NoReading, State::NoReading]);
        assert_eq!((due(0, 0, false), due(1000, 300_000, false), due(59_000, 300_000, true), due(60_000, 300_000, true)), (true, false, false, true));
        vizu_core::i18n::set_override(Some(vizu_core::i18n::Lang::Pt));
        assert_eq!([0, 5, 30_010, 130 * 60000 + 10].map(|r| reset_text_at(r, 10)), ["", "reiniciando", "volta em 1 min", "volta em 2 h 10"]);
        assert!(reset_text_at(u64::MAX, 0).is_empty() && reset_text_at(1_795_291_200_000, 0).starts_with("volta "));
        vizu_core::i18n::set_override(None);
    }
}
