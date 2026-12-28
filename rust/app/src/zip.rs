//! Fonte: Vizu.cpp 1717-1810 (StartZip, WriteStoredZip). Dono: D.
use crate::{app, batches, msg};
use std::{ffi::OsString, fs::{self, File}, io::{BufWriter, Read, Seek, SeekFrom, Write}, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command};
use vizu_core::{error::{Error, Res}, i18n::t, jobs::Outcome, text::{base_of, dir_of, unique_path}};
use windows::Win32::System::{SystemInformation::GetSystemDirectoryW, Threading::CREATE_NO_WINDOW};

struct Entry { name: String, crc: u32, size: u32, offset: u32 }
struct Zip { out: BufWriter<File>, at: u64, entries: Vec<Entry> }
impl Zip {
    fn put(&mut self, b: &[u8]) -> Res<()> { self.out.write_all(b)?; self.at += b.len() as u64; Ok(()) }
    /// Campos do ZIP: (valor, bytes).
    fn head(&mut self, f: &[(u32, usize)]) -> Res<()> { self.put(&f.iter().flat_map(|(v, n)| v.to_le_bytes().into_iter().take(*n)).collect::<Vec<_>>()) }
    fn offset(&self) -> Res<u32> { u32::try_from(self.at).map_err(|_| Error::msg("ZIP com mais de 4 GB")) } // sem ZIP64
    fn add(&mut self, p: &Path, name: String) -> Res<()> {
        let m = p.metadata()?;
        if m.is_dir() {
            for e in fs::read_dir(p)? { let e = e?; self.add(&e.path(), format!("{name}/{}", e.file_name().to_string_lossy()))?; }
            return Ok(());
        }
        if m.len() > 0xFFFF_FFF0 { return Err(Error::msg("arquivo com mais de 4 GB")); }
        let (mut f, offset, mut crc, mut size, mut buf) = (File::open(p)?, self.offset()?, !0u32, 0u32, vec![0u8; 1 << 16]);
        self.head(&[(0x0403_4b50, 4), (20, 2), (0x0800, 2), (0, 2), (0, 2), (0x21, 2), (0, 4), (0, 4), (0, 4), (name.len() as u32, 2), (0, 2)])?;
        self.put(name.as_bytes())?;
        loop { // lê em blocos: o arquivo nunca vai inteiro para a memória (o tamanho e o CRC são gravados depois)
            let n = f.read(&mut buf)?;
            if n == 0 { break; }
            crc = buf[..n].iter().fold(crc, |c, b| TABLE[((c ^ *b as u32) & 255) as usize] ^ c >> 8);
            self.put(&buf[..n])?;
            size = size.checked_add(n as u32).ok_or_else(|| Error::msg("arquivo com mais de 4 GB"))?;
        }
        let end = self.at;
        self.out.seek(SeekFrom::Start(offset as u64 + 14))?;
        self.head(&[(!crc, 4), (size, 4), (size, 4)])?; // completa o cabeçalho
        self.out.seek(SeekFrom::Start(end))?;
        self.at = end;
        self.entries.push(Entry { name, crc: !crc, size, offset });
        Ok(())
    }
}
const TABLE: [u32; 256] = {
    let (mut t, mut i) = ([0u32; 256], 0);
    while i < 256 { let (mut c, mut k) = (i as u32, 0); while k < 8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 }; k += 1; } t[i] = c; i += 1; }
    t
};
/// ZIP simples (sem compressão) para quando o tar.exe não existir; inclui subpastas.
fn write_stored(out: &Path, files: &[PathBuf]) -> Res<()> {
    let mut z = Zip { out: BufWriter::new(File::create(out)?), at: 0, entries: vec![] };
    for f in files { z.add(f, f.file_name().unwrap_or_default().to_string_lossy().into())?; }
    let n = u16::try_from(z.entries.len()).map_err(|_| Error::msg("arquivos demais para um ZIP"))? as u32;
    if n == 0 { return Err(Error::msg("nada para compactar")); }
    let start = z.offset()?;
    for e in std::mem::take(&mut z.entries) {
        z.head(&[(0x0201_4b50, 4), (20, 2), (20, 2), (0x0800, 2), (0, 2), (0, 2), (0x21, 2), (e.crc, 4), (e.size, 4), (e.size, 4), (e.name.len() as u32, 2), (0, 2), (0, 2), (0, 2), (0, 2), (0, 4), (e.offset, 4)])?;
        z.put(e.name.as_bytes())?;
    }
    let size = z.offset()? - start;
    z.head(&[(0x0605_4b50, 4), (0, 2), (0, 2), (n, 2), (n, 2), (size, 4), (start, 4), (0, 2)])?;
    z.out.flush()?;
    Ok(())
}

/// Nome do .zip: o do arquivo ou, com vários, o da pasta.
fn target(files: &[PathBuf]) -> PathBuf {
    let dir = dir_of(&files[0]);
    let base: OsString = match files {
        [one] if one.is_dir() => one.file_name().unwrap_or_default().into(),
        [one] => base_of(one),
        _ => dir.file_name().map_or_else(|| "Arquivos".into(), Into::into), // raiz do disco não tem nome
    };
    unique_path(&dir, base, ".zip")
}
/// Usa o tar.exe que vem no Windows 10 e 11.
fn tar(out: &Path, files: &[PathBuf]) -> bool {
    let mut sys = [0u16; 260];
    unsafe { GetSystemDirectoryW(Some(&mut sys)); }
    let dir = dir_of(&files[0]);
    let mut c = Command::new(vizu_core::text::path_from_wide(&sys).join("tar.exe"));
    c.args(["-a", "-c", "-f"]).arg(out).arg("--"); // "--": nomes começando com "-" não viram opção
    for f in files { c.arg(if dir_of(f) == dir { f.file_name().unwrap_or_default() } else { f.as_os_str() }); }
    c.current_dir(&dir).creation_flags(CREATE_NO_WINDOW.0).status().is_ok_and(|s| s.success()) && out.exists()
}
fn run(files: &[PathBuf]) -> Outcome {
    let out = target(files);
    if tar(&out, files) { return Outcome { outputs: vec![out], ..Default::default() }; }
    let _ = fs::remove_file(&out);
    match write_stored(&out, files) { // sem tar.exe: ZIP sem compressão
        Ok(()) => Outcome { outputs: vec![out], ..Default::default() },
        Err(e) => { let _ = fs::remove_file(&out); Outcome { failed: files.len(), errors: vec![format!("ZIP: {e}")], ..Default::default() } }
    }
}

/// Compacta em segundo plano os itens escolhidos, num .zip na mesma pasta, e avisa pelo toast.
pub fn start(files: Vec<PathBuf>) -> Res<()> {
    if !batches::begin(t("Compactando em ZIP", "Compressing to ZIP", "Comprimiendo en ZIP"), files.len()) { return Ok(()); }
    let wnd = app::main_target();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| run(&files)).unwrap_or_else(|_| Outcome { failed: files.len(), errors: vec!["Erro inesperado ao compactar.".into()], ..Default::default() });
        wnd.post_box(msg::CONV_DONE, 0, r);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_sem_tar() {
        let d = std::env::temp_dir().join(format!("vizu-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("pasta/sub")).unwrap();
        fs::write(d.join("ação.txt"), "123456789").unwrap();
        fs::write(d.join("pasta/sub/b.bin"), vec![7u8; 70_000]).unwrap();
        let files = [d.join("ação.txt"), d.join("pasta")];
        assert_eq!(target(&files[..1]), d.join("ação.zip"));
        assert_eq!(target(&files[1..]), d.join("pasta.zip"));
        assert_eq!(target(&files).file_name(), Some(&*(d.file_name().unwrap().to_string_lossy().into_owned() + ".zip").as_ref()));
        let out = d.join("t.zip");
        write_stored(&out, &files).unwrap();
        let b = fs::read(&out).unwrap();
        assert_eq!(b[14..18], 0xCBF4_3926u32.to_le_bytes()); // CRC-32 de "123456789"
        assert_eq!(b[b.len() - 12..b.len() - 10], [2, 0]);
        if let Ok(p) = std::env::var("VIZU_TESTE_ZIP") { fs::copy(&out, p).unwrap(); }
        assert!(write_stored(&d.join("u.zip"), &[d.join("não-existe")]).is_err());
        fs::remove_dir_all(&d).unwrap();
    }
}
