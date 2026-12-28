// sealed.rs - arquivo cifrado com a conta do Windows (DPAPI), do ClipStore.h. Usado pela área de transferência e pelo Google Agenda.
// O sal é o mesmo do C++: os arquivos de quem já usa o Vizu continuam abrindo.
use crate::{error::{Error, Res}, text::hp};
use std::{fs, path::Path};
use windows::Win32::{Foundation::{HLOCAL, LocalFree}, Security::Cryptography::*, Storage::FileSystem::*};

fn crypt(protect: bool, data: &[u8]) -> Res<Vec<u8>> {
    if data.is_empty() { return Err(Error::msg("vazio")); }
    let salt = b"Vizu.Clip.1";
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let (i, e, mut o) = (blob(data), blob(salt), CRYPT_INTEGER_BLOB::default());
    unsafe {
        if protect { CryptProtectData(&i, None, Some(&e), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o)?; } else { CryptUnprotectData(&i, None, Some(&e), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o)?; }
        let s = std::slice::from_raw_parts_mut(o.pbData, o.cbData as usize);
        let v = s.to_vec();
        wipe(s);
        LocalFree(Some(HLOCAL(o.pbData as _)));
        Ok(v)
    }
}
/// Zera de um jeito que o compilador não tira (SecureZeroMemory).
pub fn wipe(b: &mut [u8]) { for x in b { unsafe { std::ptr::write_volatile(x, 0); } } }

/// Grava num temporário e troca no fim. Sem cifra não grava: o conteúdo nunca vai em claro para o disco.
pub fn write(path: &Path, plain: &[u8]) -> Res<()> {
    let sealed = crypt(true, plain)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = Path::new(&tmp);
    let r = fs::write(tmp, sealed).map_err(Error::from).and_then(|_| Ok(unsafe { MoveFileExW(&hp(tmp), &hp(path), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }?));
    if r.is_err() { let _ = fs::remove_file(tmp); }
    r
}
pub fn read(path: &Path) -> Res<Vec<u8>> {
    if fs::metadata(path)?.len() >= 64 << 20 { return Err(Error::msg("grande demais")); }
    crypt(false, &fs::read(path)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ida_e_volta() {
        let p = crate::text::temp_dir().join(format!("vizu-sealed-{}.dat", std::process::id()));
        super::write(&p, b"segredo").unwrap();
        assert!(!std::fs::read(&p).unwrap().windows(7).any(|w| w == b"segredo"));
        assert_eq!(super::read(&p).unwrap(), b"segredo");
        super::write(&p, b"outro").unwrap();
        assert_eq!(super::read(&p).unwrap(), b"outro");
        std::fs::remove_file(&p).unwrap();
        assert!(super::write(&p, b"").is_err() && !p.exists());
    }
}
