// diag.rs - registro de erros, vigia de travamento e envio anônimo (Diag.h).
//
// Tudo fica em %LOCALAPPDATA%\DesignThumbs\erros.log (no máximo ~64 KB; as linhas antigas saem). SendReports = 0
// desliga o envio; cada tipo de erro vai no máximo uma vez por dia para o receptor (server/report-worker).
// O relatório NUNCA leva nomes de arquivo, caminhos, nome de usuário ou do PC.
use crate::{reg, text::{data_dir, hs}, win, VERSION};
use std::{ffi::c_void, fs::OpenOptions, io::Write, sync::{Mutex, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}}, time::Duration};
use windows::{core::{s, w, HRESULT}, Win32::{Foundation::*, System::{Diagnostics::Debug::*, LibraryLoader::*, SystemInformation::*, Threading::*}, UI::WindowsAndMessaging::*}};

const REPORT_HOST: &str = "vizu-reports.thiago-h-crispim.workers.dev";
const REPORT_PATH: &str = "/report";

static CONTEXT: OnceLock<fn() -> String> = OnceLock::new();
/// Tema, escala e recursos ligados (g_context); chamada uma vez pelo programa.
pub fn set_context(f: fn() -> String) { let _ = CONTEXT.set(f); }

pub fn consent() -> bool { reg::read_bool("SendReports", true) } // aceito nos Termos ao instalar; desligável em Configurações › Sistema
pub fn set_consent(on: bool) { reg::write_bool("SendReports", on); }

/// Número aleatório da instalação (não identifica a pessoa; só agrupa erros do mesmo PC).
pub fn install_id() -> String {
    if let Some(v) = reg::str_at(reg::HKEY_CURRENT_USER, reg::KEY, "ReportId", 20).filter(|v| !v.is_empty()) { return v; }
    let mut x = win::qpc() as u64 ^ unsafe { GetTickCount64() } << 21 ^ (std::process::id() as u64) << 40;
    x ^= x >> 33; x = x.wrapping_mul(0xff51afd7ed558ccd); x ^= x >> 33;
    let v = format!("{x:016x}");
    reg::write_str("ReportId", &v);
    v
}

pub fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => { o.push('\\'); o.push(c); }
            '\n' => o += "\\n", '\r' => {} '\t' => o += "\\t",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o + "\""
}

pub fn windows_version() -> String {
    type F = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    if let Some(f) = win::proc::<F>("ntdll.dll", s!("RtlGetVersion")) { unsafe { f(&mut v); } }
    format!("{}.{}.{}", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber)
}

/// Endereço dentro do executável (+0x...), traduzível com o build/rust/Vizu.map.
pub fn place(addr: usize) -> String {
    let base = unsafe { GetModuleHandleW(None) }.map_or(0, |m| m.0 as usize);
    if addr >= base && addr - base < 0x400_0000 { format!("+0x{:X}", addr - base) } else { "?".into() }
}

/// Envia um relatório (em segundo plano; falha em silêncio). Só com aceite.
pub fn send(body: String) {
    if !consent() { return; }
    std::thread::spawn(move || post(REPORT_HOST, REPORT_PATH, body.as_bytes()));
}
// winhttp.dll carregada só aqui: a DLL das miniaturas roda dentro do Explorer e não deve ligar a biblioteca de rede.
fn post(host: &str, path: &str, body: &[u8]) -> Option<()> {
    type H = *mut c_void;
    type P = *const u16;
    unsafe {
        let m = LoadLibraryExW(w!("winhttp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        macro_rules! f { ($n:literal, $t:ty) => { std::mem::transmute::<_, $t>(GetProcAddress(m, s!($n))?) } }
        let open = f!("WinHttpOpen", unsafe extern "system" fn(P, u32, P, P, u32) -> H);
        let timeouts = f!("WinHttpSetTimeouts", unsafe extern "system" fn(H, i32, i32, i32, i32) -> i32);
        let connect = f!("WinHttpConnect", unsafe extern "system" fn(H, P, u16, u32) -> H);
        let request = f!("WinHttpOpenRequest", unsafe extern "system" fn(H, P, P, P, P, *const P, u32) -> H);
        let send = f!("WinHttpSendRequest", unsafe extern "system" fn(H, P, u32, *const c_void, u32, u32, usize) -> i32);
        let receive = f!("WinHttpReceiveResponse", unsafe extern "system" fn(H, H) -> i32);
        let close = f!("WinHttpCloseHandle", unsafe extern "system" fn(H) -> i32);
        let nil = std::ptr::null();
        let s = open(w!("Vizu-Report").0, 4 /* AUTOMATIC_PROXY */, nil, nil, 0);
        if s.is_null() { return None; }
        timeouts(s, 5000, 5000, 8000, 8000);
        let c = connect(s, hs(host).as_ptr(), 443, 0);
        if !c.is_null() {
            let r = request(c, w!("POST").0, hs(path).as_ptr(), nil, nil, std::ptr::null(), 0x0080_0000 /* SECURE */);
            if !r.is_null() {
                let n = body.len() as u32;
                if send(r, w!("Content-Type: application/json\r\n").0, u32::MAX, body.as_ptr() as _, n, n, 0) != 0 { receive(r, std::ptr::null_mut()); }
                close(r);
            }
            close(c);
        }
        close(s);
    }
    Some(())
}

pub fn report(kind: &str, at: &str, detail: &str, selftest: &str) -> String {
    let cut = |s: &str| json(&s.chars().take(1500).collect::<String>());
    format!("{{\"app\":\"vizu\",\"version\":{},\"windows\":{},\"id\":{},\"kind\":{},\"where\":{},\"signature\":{},\"detail\":{},\"context\":{},\"selftest\":{}}}",
        json(VERSION), json(&windows_version()), json(&install_id()), json(kind), json(at), json(&format!("{kind}|{at}")), cut(detail),
        json(&CONTEXT.get().map(|f| f()).unwrap_or_default()), cut(selftest))
}

/// Uma vez por dia por tipo de erro (assinatura).
pub fn first_today(sig: &str) -> bool {
    let h = sig.bytes().fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
    let name = format!("ReportDay_{h:08x}");
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let today = (((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) / 864_000_000_000) as u32;
    if reg::read_dword(&name, 0) == today { return false; }
    reg::write_dword(&name, today);
    true
}

/// Acrescenta uma linha ao erros.log (mantém só o final do arquivo quando passa de 64 KB).
pub fn log(line: &str) {
    static ONE: Mutex<()> = Mutex::new(());
    let Some(path) = data_dir().map(|d| d.join("erros.log")) else { return };
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    if path.metadata().is_ok_and(|m| m.len() > 64 * 1024) {
        if let Ok(all) = std::fs::read(&path) {
            let half = all.len() / 2;
            if let Some(cut) = all[half..].iter().position(|&c| c == b'\n') { let _ = std::fs::write(&path, &all[half + cut + 1..]); }
        }
    }
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(&path) {
        let _ = f.write_all(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {VERSION}  {line}\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond).as_bytes());
    }
}

/// Registra um erro: no erros.log sempre; enviado uma vez por dia por tipo (com aceite). `at` não pode ter dado da pessoa.
pub fn note(kind: &str, at: &str, hr: HRESULT, detail: &str) {
    let at = if hr == S_OK { at.to_string() } else { format!("{at} hr=0x{:08X}", hr.0 as u32) };
    log(&format!("{kind} em {at}{}{detail}", if detail.is_empty() { "" } else { "  " }));
    if consent() && first_today(&format!("{kind}|{at}")) { send(report(kind, &at, detail, "")); }
}
/// `diag_hr!("desenho falhou", erro)`: o módulo e a linha entram como "onde".
#[macro_export]
macro_rules! diag_hr { ($kind:expr, $err:expr) => { $crate::diag::note($kind, concat!(module_path!(), ":", line!()), $err.code(), "") }; }

// ---------- vigia de travamento ----------
pub static WATCH_STOP: AtomicBool = AtomicBool::new(false);
/// Pergunta à janela principal a cada 2 s se ela responde. Sem resposta por 5 s: registra "travou" com o endereço.
pub fn start_watchdog(main: win::Target, main_thread: u32) {
    std::thread::spawn(move || {
        let mut reported = false;
        while !WATCH_STOP.load(Relaxed) {
            std::thread::sleep(Duration::from_secs(2));
            if !unsafe { IsWindow(Some(main.hwnd())) }.as_bool() { return; }
            let mut res = 0usize;
            if unsafe { SendMessageTimeoutW(main.hwnd(), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 5000, Some(&mut res)) }.0 != 0 { reported = false; continue; }
            if reported || WATCH_STOP.load(Relaxed) { continue; }
            reported = true;
            // Com a thread parada nada pode alocar (ela pode ter o cadeado do heap): só se lê o endereço.
            let at = unsafe {
                OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, false, main_thread).ok().and_then(|t| {
                    #[repr(align(16))] struct Aligned(CONTEXT);
                    let mut cx = Aligned(CONTEXT { ContextFlags: CONTEXT_CONTROL_AMD64, ..Default::default() });
                    let mut rip = None;
                    if SuspendThread(t) != u32::MAX { if GetThreadContext(t, &mut cx.0).is_ok() { rip = Some(cx.0.Rip as usize); } ResumeThread(t); }
                    let _ = CloseHandle(t);
                    rip
                })
            };
            note("travou", &at.map_or("?".into(), place), S_OK, "a janela principal ficou mais de 5 s sem responder");
        }
    });
}

/// Na abertura: se o Vizu fechou sozinho da última vez (crash.log), envia uma vez (com aceite).
pub fn send_pending_crash() {
    let Some(d) = data_dir() else { return };
    let (path, sent) = (d.join("crash.log"), d.join("crash-enviado.log"));
    let Ok(mut all) = std::fs::read(&path) else { return };
    all.truncate(4096);
    let text = String::from_utf8_lossy(&all);
    log("fechou sozinho na última vez (crash.log)");
    if consent() { send(report("fechou", &crash_signature(&text), &text, "")); }
    let _ = std::fs::remove_file(&sent);
    let _ = std::fs::rename(&path, &sent);
}
// "code=0x... at=+0x..." do crash.log: os primeiros 16 bytes são o código; termina no espaço seguinte.
fn crash_signature(text: &str) -> String {
    text.find("code=").map_or("crash".into(), |i| {
        let t = &text[i..];
        let end = t.char_indices().find(|&(j, c)| j >= 16 && matches!(c, '\r' | '\n' | ' ')).map_or(t.len(), |x| x.0);
        t[..end].into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::IsolatedRegistry;
    #[test]
    fn json_escapa() { assert_eq!(json("a\"b\\c\nd\te\r\u{1}ç"), r#""a\"b\\c\nd\te\u0001ç""#); }
    #[test]
    fn um_por_dia_e_numero_da_instalacao() {
        let _r = IsolatedRegistry::new();
        assert!(!consent());
        assert!(first_today("x|y") && !first_today("x|y") && first_today("x|z"));
        let id = install_id();
        assert_eq!((id.len(), install_id()), (16, id));
        let r = report("kind", "onde", &"é".repeat(2000), "");
        assert!(r.starts_with("{\"app\":\"vizu\",\"version\":\"") && r.contains("\"signature\":\"kind|onde\"") && r.matches('é').count() == 1500);
    }
    #[test]
    fn assinatura_do_crash() {
        assert_eq!(crash_signature("Vizu 20.3.1\r\nexception code=0xC0000005 at=+0x1234 thread=1"), "code=0xC0000005 at=+0x1234");
        assert_eq!(crash_signature("nada"), "crash");
    }
    #[test]
    fn log_corta_em_64k() {
        let p = data_dir().unwrap().join("erros.log");
        std::fs::write(&p, "linha antiga\r\n".repeat(6000)).unwrap();
        log("linha nova");
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.len() < 50_000 && t.starts_with("linha antiga") && t.trim_end().ends_with("linha nova") && t.contains(VERSION));
    }
}
