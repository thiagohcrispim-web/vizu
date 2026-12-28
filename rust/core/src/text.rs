// text.rs - textos e caminhos. Texto de tela é String (UTF-8); caminho de arquivo é Path/PathBuf, porque nomes do
// Windows podem ter UTF-16 inválido, que uma String perderia.
use std::{ffi::OsString, os::windows::ffi::{OsStrExt, OsStringExt}, path::{Path, PathBuf}};
use windows::Win32::{Storage::FileSystem::GetTempPathW, UI::WindowsAndMessaging::CharLowerBuffW};
pub use windows::core::HSTRING;

/// Para passar a uma API do Windows: `&hs("texto")` serve como PCWSTR.
pub fn hs(s: &str) -> HSTRING { HSTRING::from(s) }
pub fn hp(p: &Path) -> HSTRING { HSTRING::from(p) }
/// UTF-16 com o zero do fim (REG_SZ, buffers próprios).
pub fn wide_z(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
/// Até o primeiro zero (ou o buffer inteiro).
pub fn from_wide(b: &[u16]) -> String { String::from_utf16_lossy(until_nul(b)) }
pub fn path_from_wide(b: &[u16]) -> PathBuf { OsString::from_wide(until_nul(b)).into() }
fn until_nul(b: &[u16]) -> &[u16] { &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())] }

/// Minúsculas como o Windows compara nomes de arquivo (CharLowerBuffW), não como o Unicode.
pub fn lower(s: &str) -> String {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    if !w.is_empty() { unsafe { CharLowerBuffW(&mut w); } }
    String::from_utf16_lossy(&w)
}
pub fn eq_ignore_case(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) || lower(a) == lower(b) }

/// Extensão com o ponto, em minúsculas (".psd"); vazia se não houver.
pub fn ext_of(p: &Path) -> String {
    let n = name_of(p);
    n.rfind('.').map(|i| lower(&n[i..])).unwrap_or_default()
}
pub fn name_of(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
pub fn dir_of(p: &Path) -> PathBuf { p.parent().map(Path::to_path_buf).unwrap_or_default() }
/// Nome sem a última extensão.
pub fn base_of(p: &Path) -> OsString {
    let w: Vec<u16> = p.file_name().unwrap_or_default().encode_wide().collect();
    OsString::from_wide(&w[..w.iter().rposition(|&c| c == b'.' as u16).unwrap_or(w.len())])
}
/// "pasta\nome.png" sem sobrescrever: "nome (2).png", "nome (3).png"...
pub fn unique_path(dir: &Path, base: impl AsRef<std::ffi::OsStr>, ext: &str) -> PathBuf {
    let with = |mid: String| { let mut n = base.as_ref().to_os_string(); n.push(mid); n.push(ext); dir.join(n) };
    let mut p = with(String::new());
    let mut i = 2;
    while p.symlink_metadata().is_ok() { p = with(format!(" ({i})")); i += 1; }
    p
}
pub fn is_file(p: &Path) -> bool { p.metadata().is_ok_and(|m| !m.is_dir()) }

pub fn temp_dir() -> PathBuf {
    let mut b = [0u16; 32768];
    unsafe { GetTempPathW(Some(&mut b)); }
    path_from_wide(&b)
}
/// %LOCALAPPDATA%\DesignThumbs, criada se preciso. None sem a variável.
pub fn data_dir() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?).join("DesignThumbs");
    let _ = std::fs::create_dir(&d);
    Some(d)
}
pub fn data_path(file: &str) -> Option<PathBuf> { data_dir().map(|d| d.join(file)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partes_do_caminho() {
        let p = Path::new(r"C:\Fotos\Verão.2026\Capa.Final.PSD");
        assert_eq!(ext_of(p), ".psd");
        assert_eq!(base_of(p), "Capa.Final");
        assert_eq!(dir_of(p), Path::new(r"C:\Fotos\Verão.2026"));
        assert_eq!(ext_of(Path::new(r"C:\a.b\semponto")), "");
        assert_eq!(base_of(Path::new("semponto")), "semponto");
        assert_eq!(lower("ÇÃO"), "ção");
        assert_eq!(from_wide(&[65, 66, 0, 67]), "AB");
    }
    #[test]
    fn nunca_sobrescreve() {
        let d = temp_dir().join(format!("vizu-unico-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(unique_path(&d, "a", ".png"), d.join("a.png"));
        std::fs::write(d.join("a.png"), b"").unwrap();
        std::fs::write(d.join("a (2).png"), b"").unwrap();
        assert_eq!(unique_path(&d, "a", ".png"), d.join("a (3).png"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
