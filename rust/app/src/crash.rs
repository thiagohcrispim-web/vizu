// crash.rs - crash.log quando o programa cai (WriteCrashLog, CrashFilter) e registro dos panics.
// O filtro roda com o processo já quebrado: não aloca nem trava. O caminho e o endereço base são calculados antes.
use std::{fmt::{self, Write}, sync::OnceLock};
use vizu_core::{diag, text::{data_path, hp}, VERSION};
use windows::{core::PCSTR, Win32::{Foundation::*, Storage::FileSystem::*, System::{Diagnostics::Debug::*, LibraryLoader::*, SystemInformation::GetLocalTime, Threading::GetCurrentThreadId}}};

struct Info { path: windows::core::HSTRING, base: usize, main: u32 }
static INFO: OnceLock<Info> = OnceLock::new();

struct Line { b: [u8; 320], n: usize }
impl Line { const fn new() -> Self { Self { b: [0; 320], n: 0 } } }
impl Write for Line { fn write_str(&mut self, s: &str) -> fmt::Result { let k = s.len().min(320 - self.n); self.b[self.n..self.n + k].copy_from_slice(&s.as_bytes()[..k]); self.n += k; Ok(()) } }

unsafe fn write_log(kind: &str, code: u32, at: usize) {
    let Some(i) = INFO.get() else { return };
    let Ok(f) = CreateFileW(&i.path, GENERIC_WRITE.0, FILE_SHARE_READ, None, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, None) else { return };
    let put = |a: fmt::Arguments| { let mut l = Line::new(); let _ = l.write_fmt(a); let _ = WriteFile(f, Some(&l.b[..l.n]), None, None); };
    let t = GetLocalTime();
    put(format_args!("Vizu {VERSION}  {:02}/{:02}/{:04} {:02}:{:02}:{:02}\r\n{kind} code=0x{code:08X} at=+0x{:X} thread={} main={}\r\nstack:",
        t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute, t.wSecond, at.wrapping_sub(i.base), GetCurrentThreadId(), i.main));
    let mut frames = [std::ptr::null_mut(); 48];
    let n = RtlCaptureStackBackTrace(0, &mut frames, None) as usize;
    for a in frames[..n].iter().map(|p| *p as usize) {
        let mut m = HMODULE::default();
        if a >= i.base && a - i.base < 0x400_0000 { put(format_args!(" +0x{:X}", a - i.base)); }
        else if GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCSTR(a as _), &mut m).is_ok() {
            let mut name = [0u8; 260];
            let k = GetModuleFileNameA(Some(m), &mut name) as usize;
            let from = name[..k].iter().rposition(|c| *c == b'\\').map_or(0, |p| p + 1); // só o nome da DLL do Windows
            put(format_args!(" {}!0x{:X}", std::str::from_utf8(&name[from..k]).unwrap_or("?"), a.wrapping_sub(m.0 as usize)));
        } else { put(format_args!(" ?0x{a:X}")); }
    }
    put(format_args!("\r\n"));
    let _ = CloseHandle(f);
}
unsafe extern "system" fn filter(e: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(r) = e.as_ref().and_then(|e| e.ExceptionRecord.as_ref()) { write_log("exception", r.ExceptionCode.0 as u32, r.ExceptionAddress as usize); }
    EXCEPTION_EXECUTE_HANDLER
}

pub fn install() {
    if let Some(p) = data_path("crash.log") {
        let _ = INFO.set(Info { path: hp(&p), base: unsafe { GetModuleHandleW(None) }.map_or(0, |m| m.0 as usize), main: unsafe { GetCurrentThreadId() } });
    }
    unsafe { SetUnhandledExceptionFilter(Some(filter)); }
    // Panic não derruba a janela (win.rs segura). O texto dele pode citar arquivos da pessoa: fica só no erros.log deste PC.
    std::panic::set_hook(Box::new(|i| {
        let at = i.location().map_or("?".into(), |l| format!("{}:{}", l.file().rsplit(['/', '\\']).next().unwrap_or("?"), l.line()));
        diag::log(&format!("panic em {at}: {}", i.payload_as_str().unwrap_or("?")));
        diag::note("panic", &at, S_OK, "");
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grava_o_crash_log() {
        install();
        let _ = std::panic::take_hook(); // devolve a mensagem normal aos outros testes
        unsafe { SetUnhandledExceptionFilter(None); write_log("exception", 0xC000_0005, INFO.get().unwrap().base + 0x1234); }
        let p = data_path("crash.log").unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        std::fs::remove_file(p).unwrap();
        assert!(t.starts_with(&format!("Vizu {VERSION}  ")) && t.contains("exception code=0xC0000005 at=+0x1234 thread=") && t.contains("\r\nstack: +0x"), "{t}");
    }
}
