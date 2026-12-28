// http.rs - GET por https (upd::HttpsGet): até 4 MB, só resposta 200. Bloqueia: chame fora da thread da janela.
use crate::text::hs;
use std::ffi::c_void;
use windows::{core::{w, PCWSTR}, Win32::Networking::WinHttp::*};

struct H(*mut c_void);
impl H { fn new(p: *mut c_void) -> Option<Self> { (!p.is_null()).then_some(Self(p)) } }
impl Drop for H { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }

pub fn get(host: &str, path: &str) -> Option<Vec<u8>> {
    unsafe {
        let s = H::new(WinHttpOpen(w!("Vizu-Updater"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 5000, 5000, 8000, 8000);
        let c = H::new(WinHttpConnect(s.0, &hs(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let r = H::new(WinHttpOpenRequest(c.0, w!("GET"), &hs(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let head: Vec<u16> = "Accept: application/vnd.github+json\r\n".encode_utf16().collect();
        WinHttpSendRequest(r.0, Some(&head), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut _ as _), &mut n, std::ptr::null_mut()).ok()?;
        if status != 200 { return None; }
        let (mut body, mut chunk) = (vec![], vec![0u8; 64 << 10]);
        while body.len() < 4 << 20 {
            let mut got = 0;
            if WinHttpReadData(r.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut got).is_err() || got == 0 { break; }
            body.extend_from_slice(&chunk[..got as usize]);
        }
        Some(body)
    }
}
