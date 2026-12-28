//! Componente vetorial do Ultra: baixar, conferir, trocar e remover. Fonte: VectorBundle.h. Dono: D (usado pelo instalador).
//! O instalador continua pequeno; só quem escolhe o Ultra baixa o Inkscape portátil oficial, com versão e SHA-256 fixos.
use crate::{error::{Error, Res}, i18n::t, text::{hs, lower, path_from_wide}, vector_convert, win::Handle};
use std::{ffi::{c_void, OsStr, OsString}, fs::{self, File, OpenOptions}, io::{Read, Seek, SeekFrom, Write}, os::windows::{fs::MetadataExt, io::AsRawHandle, process::CommandExt}, path::{Path, PathBuf},
    process::{Command, Stdio}, sync::atomic::{AtomicBool, Ordering::SeqCst}, thread::sleep, time::{Duration, Instant}};
use windows::{core::{w, GUID, PCWSTR, PWSTR}, Win32::{Foundation::*, Networking::WinHttp::*, Security::Cryptography::*, Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT},
    System::{JobObjects::*, SystemInformation::GetSystemDirectoryW, Threading::*}}};

const URL: &str = "https://media.inkscape.org/dl/resources/file/inkscape-1.4.2_2025-05-13_f4327f4-x64.7z";
const SHA256: &str = "757e0358512630e65505a4cca89885369087f2908469439bc41b5a346604cbd4";
const MARKER: &str = "Inkscape 1.4.2 (f4327f4) portable x64";
const FOLDER: &str = "vector-engine";
const STAGE: &str = "vector-engine-stage-";
const OLD: &str = "vector-engine-old-";

/// SHA-256 em minúsculas.
pub fn file_sha256(p: &Path) -> Res<String> {
    struct Hash(BCRYPT_HASH_HANDLE);
    impl Drop for Hash { fn drop(&mut self) { unsafe { let _ = BCryptDestroyHash(self.0); } } }
    let mut f = File::open(p)?;
    let mut h = Hash(Default::default());
    unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h.0, None, None, 0).ok()?; }
    let (mut buf, mut digest) = (vec![0u8; 1 << 20], [0u8; 32]);
    loop { match f.read(&mut buf)? { 0 => break, n => unsafe { BCryptHashData(h.0, &buf[..n], 0).ok()?; } } }
    unsafe { BCryptFinishHash(h.0, &mut digest, 0).ok()?; }
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}
/// Confere um arquivo contra o SHA-256 esperado, em maiúsculas ou minúsculas. Não deu para ler = não confere.
pub fn matches(p: &Path, want: &str) -> bool { want.len() == 64 && file_sha256(p).is_ok_and(|h| h.eq_ignore_ascii_case(want)) }

static CANCEL: AtomicBool = AtomicBool::new(false);
/// Cancela o download em andamento (ou limpa o pedido).
pub fn cancel(on: bool) { CANCEL.store(on, SeqCst); }
pub fn cancelled() -> bool { CANCEL.load(SeqCst) }

/// Andamento do download. `total` 0 = desconhecido; `speed` em bytes por segundo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress { pub got: u64, pub total: u64, pub speed: f64 }

struct Net(*mut c_void);
impl Net { fn new(p: *mut c_void) -> Option<Self> { (!p.is_null()).then_some(Self(p)) } }
impl Drop for Net { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }

fn header(r: &Net, what: u32) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { WinHttpQueryHeaders(r.0, what | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut v as *mut _ as _), &mut n, std::ptr::null_mut()) }.ok().map(|_| v)
}
/// Uma tentativa. Some(true): baixou tudo.
fn attempt(session: &Net, host: &str, port: u16, path: &str, secure: bool, file: &mut File, tell: &mut dyn FnMut(Progress)) -> Option<bool> {
    let mut offset = file.metadata().ok()?.len();
    let mut restart = |file: &mut File| { file.set_len(0).ok()?; offset = 0; Some(()) };
    unsafe {
        let conn = Net::new(WinHttpConnect(session.0, &hs(host), port, 0))?;
        let req = Net::new(WinHttpOpenRequest(conn.0, w!("GET"), &hs(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        let start = file.metadata().ok()?.len();
        let range: Vec<u16> = format!("Range: bytes={start}-\r\n").encode_utf16().collect();
        WinHttpSendRequest(req.0, (start > 0).then_some(&range[..]), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
        match header(&req, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0) {
            206 if start > 0 => {}
            200 | 206 => restart(file)?,
            416 if start > 0 => { restart(file)?; return Some(false); } // o arquivo parcial já está completo ou inválido: recomeça
            _ => return Some(false),
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let total = header(&req, WINHTTP_QUERY_CONTENT_LENGTH).map_or(0, |n| offset + n as u64);
        let (mut got, mut buf, mut last, mut last_got, mut finished) = (offset, vec![0u8; 64 << 10], Instant::now(), offset, false);
        while !cancelled() {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).is_err() { break; }
            if n == 0 { finished = true; break; }
            if file.write_all(&buf[..n as usize]).is_err() { break; }
            got += n as u64;
            let ms = last.elapsed().as_millis();
            if ms >= 400 { tell(Progress { got, total, speed: (got - last_got) as f64 * 1000.0 / (ms + 1) as f64 }); (last, last_got) = (Instant::now(), got); }
        }
        tell(Progress { got, total, speed: 0.0 });
        Some(finished && !cancelled() && (total == 0 || got == total))
    }
}
/// Baixa com progresso real. Retoma de onde parou (HTTP Range) e tenta de novo em falhas de rede.
fn fetch(url: &str, dest: &Path, tell: &mut dyn FnMut(Progress)) -> Res<()> {
    let (mut host, mut path) = ([0u16; 256], [0u16; 2048]);
    let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, lpszHostName: PWSTR(host.as_mut_ptr()), dwHostNameLength: 256, lpszUrlPath: PWSTR(path.as_mut_ptr()), dwUrlPathLength: 2048, ..Default::default() };
    if unsafe { WinHttpCrackUrl(&url.encode_utf16().collect::<Vec<_>>(), 0, &mut u) }.is_err() { return Err(Error::msg(t("Endereço do motor inválido.", "Invalid engine address.", "Dirección del motor no válida."))); }
    let (host, path) = (crate::text::from_wide(&host), crate::text::from_wide(&path));
    let session = Net::new(unsafe { WinHttpOpen(w!("Vizu-Installer"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0) })
        .ok_or_else(|| Error::msg(t("Não foi possível iniciar a conexão de rede.", "Couldn't start the network connection.", "No se pudo iniciar la conexión de red.")))?;
    unsafe { let _ = WinHttpSetTimeouts(session.0, 15000, 15000, 30000, 60000); }
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dest)
        .map_err(|_| Error::msg(t("Não foi possível gravar o motor vetorial.", "Couldn't save the vector engine.", "No se pudo guardar el motor vectorial.")))?;
    for i in 0..4 {
        if cancelled() { break; }
        sleep(Duration::from_millis(1500 * i));
        if attempt(&session, &host, u.nPort, &path, u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS, &mut file, tell) == Some(true) { return Ok(()); }
    }
    Err(Error::msg(if cancelled() { t("Instalação cancelada.", "Installation cancelled.", "Instalación cancelada.") } else {
        t("Não foi possível baixar o motor vetorial (inkscape.org). Verifique a internet e tente de novo, ou instale a edição Vizu.", "Couldn't download the vector engine (inkscape.org). Check your internet and try again, or install the Vizu edition.",
            "No se pudo descargar el motor vectorial (inkscape.org). Revisa tu internet e inténtalo de nuevo, o instala la edición Vizu.") }))
}

/// Roda um programa escondido, com a saída no `log`; ele e os filhos morrem no fim do prazo ou se o Vizu fechar.
fn run(exe: &Path, args: &[&OsStr], log: &Path, seconds: u64) -> Result<String, String> {
    let go = || -> std::io::Result<()> {
        let out = File::create(log)?;
        let mut child = Command::new(exe).args(args).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
        let isolated = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok().and_then(Handle::new).filter(|job| unsafe {
            let mut lim = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            lim.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job.raw(), JobObjectExtendedLimitInformation, &lim as *const _ as _, size_of_val(&lim) as u32).and_then(|_| AssignProcessToJobObject(job.raw(), HANDLE(child.as_raw_handle()))).is_ok()
        });
        let end = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(s) = child.try_wait()? { return if s.success() { Ok(()) } else { Err(std::io::Error::other(s.to_string())) }; }
            if Instant::now() > end { let _ = child.kill(); let _ = child.wait(); drop(isolated); return Err(std::io::Error::other(format!("{seconds} s"))); }
            sleep(Duration::from_millis(50));
        }
    };
    let r = go();
    let text = fs::read(log).map(|b| String::from_utf8_lossy(&b[..b.len().min(4 << 20)]).into_owned()).unwrap_or_default();
    r.map(|_| text.clone()).map_err(|e| format!("{e}\n{text}"))
}

/// Motor já instalado na versão certa? (atualizações não baixam nem extraem de novo)
pub fn current(root: &Path) -> bool {
    matches!(vector_convert::bundled_engine(root), Ok(Some(_))) && fs::read(root.join(FOLDER).join("VIZU-BUNDLE.txt")).is_ok_and(|b| String::from_utf8_lossy(&b).contains(MARKER))
}
fn full(p: &Path) -> PathBuf { std::path::absolute(p).unwrap_or_default() }
/// Só pastas do motor, filhas diretas de `parent`, podem ser apagadas ou trocadas.
fn owned(parent: &Path, child: &Path) -> bool {
    let (root, target) = (lower(&full(parent).to_string_lossy()), lower(&full(child).to_string_lossy()));
    if root.is_empty() || target.is_empty() { return false; }
    let root = if root.ends_with('\\') { root } else { root + "\\" };
    target.strip_prefix(&root).is_some_and(|leaf| !leaf.contains(['\\', '/']) && (leaf == FOLDER || leaf.starts_with(STAGE) || leaf.starts_with(OLD)))
}
/// Junções e links são apagados, nunca seguidos.
fn erase_tree(p: &Path) -> bool {
    let m = match fs::symlink_metadata(p) { Ok(m) => m, Err(e) => return e.kind() == std::io::ErrorKind::NotFound };
    let attr = m.file_attributes();
    if attr & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
        if attr & FILE_ATTRIBUTE_READONLY.0 != 0 { let mut q = m.permissions(); q.set_readonly(false); let _ = fs::set_permissions(p, q); }
        return fs::remove_file(p).is_ok();
    }
    if attr & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 { return fs::remove_dir(p).is_ok(); }
    let inside = fs::read_dir(p).is_ok_and(|d| d.fold(true, |ok, e| e.is_ok_and(|e| erase_tree(&e.path())) && ok));
    fs::remove_dir(p).is_ok() && inside
}
fn remove(parent: &Path, child: &Path) -> bool {
    if !owned(parent, child) { return false; }
    let p = full(child).into_os_string().into_string().unwrap_or_default();
    // O pacote tem caminhos do Python acima de MAX_PATH, ainda mais depois de renomeado.
    let p = if p.starts_with(r"\\?\") { p } else if let Some(unc) = p.strip_prefix(r"\\") { format!(r"\\?\UNC\{unc}") } else { format!(r"\\?\{p}") };
    erase_tree(Path::new(&p))
}
fn unique(root: &Path, prefix: &str) -> Res<PathBuf> { Ok(full(root).join(format!("{prefix}{{{:?}}}", GUID::new()?))) }

/// Baixa, confere, extrai e testa numa pasta provisória, que é devolvida.
fn prepare(root: &Path, url: &str, sha: &str, tell: &mut dyn FnMut(Progress)) -> Res<PathBuf> {
    let stage = unique(root, STAGE)?;
    if !owned(root, &stage) || fs::create_dir(&stage).is_err() { return Err(Error::msg(t("Não foi possível preparar a pasta do motor vetorial.", "Couldn't prepare the vector engine folder.", "No se pudo preparar la carpeta del motor vectorial."))); }
    fill(&stage, url, sha, tell).inspect_err(|_| { remove(root, &stage); })?;
    Ok(stage)
}
fn fill(stage: &Path, url: &str, sha: &str, tell: &mut dyn FnMut(Progress)) -> Res<()> {
    let (archive, log) = (stage.join("engine.7z"), stage.join("install.log"));
    // Cópia local (o teste do CI usa o cache do GitHub em VIZU_ENGINE_ARCHIVE): só vale se o SHA-256 conferir.
    let local = std::env::var_os("VIZU_ENGINE_ARCHIVE").map(PathBuf::from).filter(|p| matches(p, sha)).is_some_and(|p| fs::copy(p, &archive).is_ok());
    if !local {
        fetch(url, &archive, tell)?;
        if !matches(&archive, sha) { // download corrompido: descarta e baixa de novo uma vez
            fs::remove_file(&archive)?;
            fetch(url, &archive, tell)?;
        }
    }
    if !matches(&archive, sha) {
        return Err(Error::msg(t("O motor vetorial baixado não confere com a assinatura esperada (SHA-256). Instalação recusada.", "The downloaded vector engine doesn't match the expected signature (SHA-256). Installation refused.",
            "El motor vectorial descargado no coincide con la firma esperada (SHA-256). Instalación rechazada.")));
    }
    let mut sys = [0u16; 1024];
    unsafe { GetSystemDirectoryW(Some(&mut sys)); }
    run(&path_from_wide(&sys).join("tar.exe"), &["-xf".as_ref(), archive.as_os_str(), "-C".as_ref(), stage.as_os_str()], &log, 300)
        .map_err(|e| Error::msg(format!("{}\n{e}", t("Falha ao extrair o motor vetorial.", "Failed to extract the vector engine.", "Error al extraer el motor vectorial."))))?;
    let _ = fs::remove_file(&archive);
    let base = stage.join("inkscape");
    let engine = base.join(r"bin\inkscape.exe");
    if ![&engine, &base.join(r"bin\libcdr-0.1.dll"), &base.join(r"share\inkscape\doc\COPYING")].iter().all(|p| p.is_file()) { return Err(Error::msg(t("Pacote do motor incompleto.", "The engine package is incomplete.", "El paquete del motor está incompleto."))); }
    run(&engine, &["--version".as_ref()], &log, 300).and_then(|v| if v.contains("Inkscape 1.4.2") { Ok(()) } else { Err(v) })
        .map_err(|e| Error::msg(format!("{}\n{e}", t("O motor instalado não passou na verificação de inicialização.", "The installed engine failed its start-up check.", "El motor instalado no pasó la verificación de inicio."))))?;
    let _ = fs::remove_file(&log);
    fs::write(stage.join("VIZU-BUNDLE.txt"), format!("{MARKER}\r\nArchive SHA256: {sha}\r\nOriginal licenses: inkscape/share/inkscape/doc\r\nSources: https://inkscape.org/release/inkscape-1.4.2/source/\r\n"))?;
    Ok(())
}
/// Troca o motor pelo de `stage`; se não der, o anterior volta.
fn commit(root: &Path, stage: &Path) -> Res<()> {
    let err = |pt, en, es| Err(Error::msg(t(pt, en, es)));
    if !owned(root, stage) { return err("Pasta temporária do motor inválida.", "Invalid temporary engine folder.", "Carpeta temporal del motor no válida."); }
    let (target, backup) = (full(root).join(FOLDER), unique(root, OLD)?);
    let old = fs::symlink_metadata(&target).ok();
    if old.as_ref().is_some_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0) {
        return err("A pasta do motor contém um redirecionamento não permitido.", "The engine folder contains a redirection that isn't allowed.", "La carpeta del motor contiene una redirección no permitida.");
    }
    if old.is_some() && fs::rename(&target, &backup).is_err() {
        return err("O motor vetorial está em uso. Feche a conversão em andamento e tente novamente.", "The vector engine is in use. Close the running conversion and try again.", "El motor vectorial está en uso. Cierra la conversión en curso e inténtalo de nuevo.");
    }
    // O antivírus ou o próprio motor recém-testado podem segurar a pasta por instantes: tenta por até 5 s.
    if !(0..10).any(|_| fs::rename(stage, &target).is_ok() || { sleep(Duration::from_millis(500)); false }) {
        if old.is_some() { let _ = fs::rename(&backup, &target); }
        return err("Não foi possível concluir a instalação do motor vetorial.", "Couldn't finish installing the vector engine.", "No se pudo completar la instalación del motor vectorial.");
    }
    if old.is_some() { remove(root, &backup); } // o que estiver preso sai no próximo cleanup
    Ok(())
}
/// Restos de trocas anteriores e, ao desinstalar, o motor.
pub fn cleanup(root: &Path, uninstall: bool) -> bool {
    let mut ok = !uninstall || remove(root, &full(root).join(FOLDER));
    for e in fs::read_dir(root).into_iter().flatten().flatten() {
        let n = lower(&OsString::from(e.file_name()).to_string_lossy());
        if n.starts_with(STAGE) || n.starts_with(OLD) { ok = remove(root, &full(root).join(e.file_name())) && ok; }
    }
    ok
}
/// Deixa a pasta do Vizu com ou sem o motor, conforme a edição escolhida.
pub fn configure(root: &Path, enabled: bool, tell: &mut dyn FnMut(Progress)) -> Res<()> {
    if !enabled {
        if cleanup(root, true) { return Ok(()); }
        return Err(Error::msg(t("Não foi possível remover o conversor anterior. Feche os processos de conversão e tente novamente.", "Couldn't remove the previous converter. Close the conversion processes and try again.", "No se pudo quitar el conversor anterior. Cierra los procesos de conversión e inténtalo de nuevo.")));
    }
    if !current(root) {
        let stage = prepare(root, URL, SHA256, tell)?;
        commit(root, &stage).inspect_err(|_| { remove(root, &stage); })?;
    }
    cleanup(root, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, sync::{Arc, Mutex}};
    struct Dir(PathBuf);
    impl Dir { fn new(n: &str) -> Self { let d = std::env::temp_dir().join(format!("vizu-{n}-{:?}", GUID::new().unwrap())); fs::create_dir(&d).unwrap(); Self(d) } }
    impl Drop for Dir { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    /// Servidor de uma resposta por conexão; devolve o endereço e os pedidos recebidos.
    fn server(answers: Vec<Vec<u8>>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (url, asked) = (format!("http://{}/motor.7z", l.local_addr().unwrap()), Arc::new(Mutex::new(vec![])));
        let seen = asked.clone();
        std::thread::spawn(move || for a in answers {
            let (mut c, _) = l.accept().unwrap();
            let (mut req, mut b) = (vec![], [0u8; 1024]);
            while !req.ends_with(b"\r\n\r\n") { let n = c.read(&mut b).unwrap(); if n == 0 { break; } req.extend_from_slice(&b[..n]); }
            seen.lock().unwrap().push(String::from_utf8_lossy(&req).into_owned());
            c.write_all(&a).unwrap();
        });
        (url, asked)
    }
    fn answer(status: &str, length: usize, body: &[u8]) -> Vec<u8> { [format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").as_bytes(), body].concat() }

    #[test]
    fn hash() {
        let d = Dir::new("hash");
        let f = d.0.join("abc");
        fs::write(&f, "abc").unwrap();
        const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(file_sha256(&f).unwrap(), ABC);
        assert!(matches(&f, &ABC.to_uppercase()) && !matches(&f, &ABC[1..]) && !matches(&f, SHA256) && !matches(&d.0.join("x"), ABC));
    }
    #[test]
    fn retoma_o_download_e_recusa_hash_errado() {
        let d = Dir::new("rede");
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        // cai no meio, continua do byte onde parou
        let (url, asked) = server(vec![answer("200 OK", body.len(), &body[..120_000]), answer("206 Partial Content", 80_000, &body[120_000..])]);
        let (f, mut last) = (d.0.join("a"), Progress::default());
        fetch(&url, &f, &mut |p| last = p).unwrap();
        assert!(fs::read(&f).unwrap() == body && (last.got, last.total) == (200_000, 200_000));
        assert!(asked.lock().unwrap()[1].contains("Range: bytes=120000-"));
        // 416: o pedaço que havia não serve
        let (url, _) = server(vec![answer("416 Range Not Satisfiable", 0, b""), answer("200 OK", 4, b"novo")]);
        fetch(&url, &f, &mut |_| ()).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"novo");
        // SHA-256 errado duas vezes: recusa e não deixa nada
        let root = d.0.join("root");
        fs::create_dir(&root).unwrap();
        let (url, asked) = server(vec![answer("200 OK", 4, b"ruim"), answer("200 OK", 4, b"ruim")]);
        let e = prepare(&root, &url, SHA256, &mut |_| ()).unwrap_err().to_string();
        assert!(e.contains("SHA-256") && asked.lock().unwrap().len() == 2 && fs::read_dir(&root).unwrap().count() == 0, "{e}");
        // hash certo, mas não é um pacote: a extração falha e a pasta provisória some
        let (url, _) = server(vec![answer("200 OK", 3, b"abc")]);
        let e = prepare(&root, &url, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", &mut |_| ()).unwrap_err().to_string();
        assert!(!e.contains("SHA-256") && fs::read_dir(&root).unwrap().count() == 0, "{e}");
    }
    /// Os casos de tests/vector_bundle_tests.cpp que não precisam do Inkscape.
    #[test]
    fn pastas_do_motor() {
        let d = Dir::new("motor");
        let root = &d.0;
        configure(root, false, &mut |_| ()).unwrap(); // sem motor: nada a tirar
        assert!(!owned(root, &root.join(r"..\vector-engine")) && !remove(root, &root.join("outra")) && !owned(root, &root.join(r"vector-engine\bin")));
        fs::write(root.join("source.svg"), "x").unwrap();
        let engine = |dir: &Path, tag: &str| { fs::create_dir_all(dir.join("inkscape").join("bin")).unwrap(); let f = dir.join("tag"); fs::write(&f, tag).unwrap(); let mut p = f.metadata().unwrap().permissions(); p.set_readonly(true); fs::set_permissions(f, p).unwrap(); };
        let tag = || fs::read_to_string(root.join(r"vector-engine\tag")).unwrap_or_default();
        let one = unique(root, STAGE).unwrap();
        engine(&one, "1");
        commit(root, &one).unwrap();
        assert_eq!(tag(), "1");
        assert!(commit(root, &root.join("vector-engine-stage-missing")).is_err() && commit(root, &root.join("outra")).is_err());
        assert_eq!(tag(), "1"); // troca que falhou preserva o motor
        let two = unique(root, STAGE).unwrap();
        engine(&two, "2");
        commit(root, &two).unwrap();
        fs::create_dir(root.join("vector-engine-old-resto")).unwrap();
        assert!(cleanup(root, false) && tag() == "2" && fs::read_dir(root).unwrap().count() == 2);
        configure(root, false, &mut |_| ()).unwrap();
        assert!(tag().is_empty() && fs::read_dir(root).unwrap().count() == 1 && root.join("source.svg").exists());
    }
    /// O caminho inteiro com o pacote de verdade: VIZU_ENGINE_ARCHIVE=caminho do .7z, no Windows (o wine não tem tar.exe).
    #[test]
    #[ignore = "precisa do pacote do Inkscape e do Windows"]
    fn motor_de_verdade() {
        let d = Dir::new("inkscape");
        let _r = crate::testutil::IsolatedRegistry::new();
        configure(&d.0, true, &mut |_| ()).unwrap();
        assert!(current(&d.0));
        std::env::set_var("VIZU_INKSCAPE", vector_convert::bundled_engine(&d.0).unwrap().unwrap());
        let (svg, out, eps) = (d.0.join("source.svg"), d.0.join("document.svg"), d.0.join("output.eps"));
        fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><path d="M1 1C5 30 50 40 90 1Z"/></svg>"#).unwrap();
        crate::reg::write_dword("Edition", 1);
        assert!(!vector_convert::available() && vector_convert::convert(&svg, &out, false, false).is_err());
        crate::reg::write_dword("Edition", 2);
        vector_convert::convert(&svg, &out, false, false).unwrap();
        vector_convert::convert(&svg, &eps, true, false).unwrap();
        configure(&d.0, false, &mut |_| ()).unwrap();
        assert!(!current(&d.0) && svg.exists());
    }
}
