// disks.rs - discos do PC e tamanhos por extenso (Clean.h: DiskRoots, FixedDisks, AllDisks, SystemDisk; CleanUi: CleanSize, CleanCount).
use crate::{i18n::{current, Lang}, text::hs};
use windows::Win32::{Storage::FileSystem::*, System::{Diagnostics::Debug::*, SystemInformation::GetWindowsDirectoryW, WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE}}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk { pub letter: char, pub total: u64, pub free: u64 }

fn drives(kinds: &[u32]) -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    (2..26).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char).filter(|c| kinds.contains(&unsafe { GetDriveTypeW(&hs(&format!(r"{c}:\"))) })).collect()
}
fn space(letter: char) -> Option<Disk> {
    let (mut free, mut total) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(&hs(&format!(r"{letter}:\")), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some(Disk { letter, total, free })
}
fn windows_letter() -> char { let mut w = [0u16; 260]; unsafe { GetWindowsDirectoryW(Some(&mut w)); } (w[0] as u8 as char).to_ascii_uppercase() }

/// "C:\" de cada disco fixo.
pub fn roots() -> Vec<String> { drives(&[DRIVE_FIXED]).into_iter().map(|c| format!(r"{c}:\")).collect() }
pub fn fixed() -> Vec<Disk> { drives(&[DRIVE_FIXED]).into_iter().filter_map(space).collect() }
/// Para o widget: o do Windows primeiro, depois os outros internos e os externos com mídia. Rede e CD ficam de fora.
pub fn all() -> Vec<Disk> {
    let old = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX) }; // leitor de cartão vazio não abre aviso
    let mut v: Vec<Disk> = drives(&[DRIVE_FIXED, DRIVE_REMOVABLE]).into_iter().filter_map(space).filter(|d| d.total > 0).collect();
    unsafe { SetErrorMode(old); }
    let w = windows_letter();
    v.sort_by_key(|d| d.letter != w);
    v
}
pub fn system() -> Option<Disk> { let w = windows_letter(); fixed().into_iter().find(|d| d.letter == w) }

/// 1,5 GB / 1.5 GB conforme o idioma.
pub fn size_text(b: u64) -> String {
    let f = b as f64;
    let s = if b >= 1000 << 20 { format!("{:.1} GB", f / 1073741824.0) } else if b >= 1 << 20 { format!("{:.0} MB", f / 1048576.0) } else if b >= 1 << 10 { format!("{:.0} KB", f / 1024.0) } else { format!("{b} B") };
    if current() == Lang::En { s } else { s.replace('.', ",") }
}
/// 4.210 / 4,210
pub fn count_text(n: usize) -> String {
    let (d, sep) = (n.to_string(), if current() == Lang::En { ',' } else { '.' });
    d.char_indices().flat_map(|(i, c)| (i > 0 && (d.len() - i) % 3 == 0).then_some(sep).into_iter().chain([c])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn textos_e_discos() {
        let _r = crate::testutil::IsolatedRegistry::new();
        crate::i18n::set_override(Some(Lang::Pt));
        assert_eq!([512, 2048, 5 << 20, 1610612736].map(size_text), ["512 B", "2 KB", "5 MB", "1,5 GB"]);
        assert_eq!([7, 4210, 1234567].map(count_text), ["7", "4.210", "1.234.567"]);
        crate::i18n::set_override(Some(Lang::En));
        assert_eq!((size_text(1610612736), count_text(4210)), ("1.5 GB".into(), "4,210".into()));
        crate::i18n::set_override(None);
        let c = system().expect("disco do Windows");
        assert!(c.total >= c.free && c.total > 0 && all().first().map(|d| d.letter) == Some(c.letter));
    }
}
