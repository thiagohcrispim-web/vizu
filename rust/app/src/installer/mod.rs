//! Fonte: Vizu.cpp 5588-5839 e InstallerUi.h (instalar, atualizar, desinstalar). Dono: D. A janela fica em `ui.rs`.
//! O próprio Vizu.exe é o instalador; a DLL vai embutida. Sem derrubar o Explorer: DLL/EXE em uso são renomeados para *.old e apagados depois.
mod ui;
use crate::{autostart, claude_ui, new_menu, win};
use std::{fs, io::Write, path::{Path, PathBuf}, process::Command, thread::sleep, time::{Duration, Instant}};
use vizu_core::{cmdline::Preview, config, error::{Error, Res}, i18n::t, reg::{self, dword_at, set_dword_at, set_str_at, str_at, Edition}, text::{data_path, dir_of, eq_ignore_case, hp, hs, path_from_wide, temp_dir}, vector_bundle::{self, Progress}, win::{resource, Handle}, VERSION};
use windows::{core::{w, HRESULT, PWSTR}, Win32::{Foundation::*, Storage::FileSystem::*, System::{Diagnostics::ToolHelp::*, LibraryLoader::*, Registry::*, SystemInformation::GetTickCount, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*}}};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DesignThumbs";
/// %LOCALAPPDATA%\Programs\DesignThumbs
pub fn install_dir() -> Option<PathBuf> { std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|d| PathBuf::from(d).join(r"Programs\DesignThumbs")) }
fn dir() -> Res<PathBuf> { install_dir().ok_or_else(|| Error::msg("LOCALAPPDATA?")) }
pub fn running_installed() -> bool {
    let (Ok(exe), Some(dir)) = (std::env::current_exe(), install_dir()) else { return false };
    eq_ignore_case(&dir_of(&exe).to_string_lossy(), &dir.to_string_lossy())
}
/// Apaga os *.old que a última atualização não conseguiu apagar.
pub fn cleanup_old() { if let Some(d) = install_dir() { cleanup_old_in(&d); } }
fn cleanup_old_in(dir: &Path) {
    for f in fs::read_dir(dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("old")) { let _ = fs::remove_file(f.path()); }
    }
}
fn installed() -> bool { let mut k = HKEY::default(); unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &hs(UNINSTALL), None, KEY_READ, &mut k).is_ok() && RegCloseKey(k).is_ok() } }
fn info(text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(None, &hs(text), w!("Vizu"), flags) } }

// ---------- arquivos ----------

enum Source<'a> { Bytes(&'a [u8]), File(&'a Path) }
fn with_suffix(p: &Path, s: &str) -> PathBuf { let mut o = p.to_path_buf().into_os_string(); o.push(s); o.into() }
fn move_file(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> bool { unsafe { MoveFileExW(&hp(from), &hp(to), flags) }.is_ok() }
/// Escreve numa cópia ao lado e só depois troca: uma falha no meio nunca deixa o arquivo bom truncado.
fn replace_file(path: &Path, src: Source) -> std::io::Result<()> {
    let fresh = with_suffix(path, ".new");
    let _ = fs::remove_file(&fresh);
    let write = || match src {
        Source::File(p) => fs::copy(p, &fresh).map(drop),
        Source::Bytes(b) => { let mut f = fs::File::create(&fresh)?; f.write_all(b)?; f.sync_all() }
    };
    write().inspect_err(|_| { let _ = fs::remove_file(&fresh); })?;
    if move_file(&fresh, path, MOVEFILE_REPLACE_EXISTING) { return Ok(()); } // arquivo livre: troca direta
    // em uso (DLL no Explorer): aposenta o antigo e coloca o novo no lugar
    let old = with_suffix(path, &format!(".{}.old", unsafe { GetTickCount() }));
    if move_file(path, &old, MOVEFILE_REPLACE_EXISTING) {
        if move_file(&fresh, path, MOVE_FILE_FLAGS(0)) { return Ok(()); }
        move_file(&old, path, MOVE_FILE_FLAGS(0)); // restaura o antigo se não deu para colocar o novo
    }
    let e = std::io::Error::last_os_error();
    let _ = fs::remove_file(&fresh);
    Err(e)
}
fn call_dll(dll: &Path, name: windows::core::PCSTR) -> Res<()> {
    unsafe {
        let m = LoadLibraryW(&hp(dll))?;
        let f = GetProcAddress(m, name);
        let r = f.map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> HRESULT>(f)());
        let _ = FreeLibrary(m);
        Ok(r.ok_or_else(|| Error::msg("função não encontrada na DLL"))?.ok()?)
    }
}

/// Fecha o Vizu instalado que está aberto. Até a 20.3.0, com a ilha ou o widget de música, ele parava no meio da saída e
/// continuava na memória: a versão nova não abria. Sem a janela principal, tudo já foi salvo, e o que sobrou pode ser encerrado.
fn quit_running(dir: &Path) {
    unsafe {
        if let Some(h) = win::find(w!("VizuWnd")) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let p = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok().and_then(Handle::new);
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            if let Some(p) = p {
                for _ in 0..300 { if !IsWindow(Some(h)).as_bool() || WaitForSingleObject(p.raw(), 100) != WAIT_TIMEOUT { break; } } // até 30 s: pode estar salvando uma gravação
                WaitForSingleObject(p.raw(), 1500);
            }
        }
        let exe = dir.join("Vizu.exe");
        let Some(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok().and_then(Handle::new) else { return };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap.raw(), &mut e).is_ok();
        while more {
            if e.th32ProcessID != GetCurrentProcessId() && eq_ignore_case(&vizu_core::text::from_wide(&e.szExeFile), "Vizu.exe") {
                if let Some(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, e.th32ProcessID).ok().and_then(Handle::new) {
                    let (mut b, mut n) = ([0u16; 1024], 1024);
                    if QueryFullProcessImageNameW(p.raw(), PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() && eq_ignore_case(&path_from_wide(&b).to_string_lossy(), &exe.to_string_lossy()) {
                        let _ = TerminateProcess(p.raw(), 0);
                        WaitForSingleObject(p.raw(), 2000);
                    }
                }
            }
            more = Process32NextW(snap.raw(), &mut e).is_ok();
        }
    }
}

/// Um instalador por vez.
struct Lock(Handle);
impl Lock {
    fn take() -> Option<Self> {
        let h = unsafe { CreateMutexW(None, false, w!(r"Local\Vizu.Installer")) }.ok().and_then(Handle::new)?;
        let r = unsafe { WaitForSingleObject(h.raw(), 0) };
        (r == WAIT_OBJECT_0 || r == WAIT_ABANDONED).then_some(Self(h))
    }
}
impl Drop for Lock { fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0.raw()); } } }

// ---------- instalar ----------

type Tell<'a> = &'a mut dyn FnMut(u32, &str, Progress);
/// Copia, registra e configura. Roda na thread do instalador. `tell`: porcentagem, etapa e download do motor.
fn install_files(edition: Edition, tell: Tell) -> Res<()> {
    let (dir, vectors) = (dir()?, edition == Edition::Ultra);
    if fs::create_dir_all(&dir).is_err() && !dir.exists() { return Err(Error::msg(t("Não foi possível criar a pasta do Vizu.", "Could not create the Vizu folder.", "No se pudo crear la carpeta de Vizu."))); }
    quit_running(&dir);
    let none = Progress::default();
    tell(5, if vectors { t("Preparando o motor vetorial…", "Preparing the vector engine…", "Preparando el motor vectorial…") } else { t("Preparando os arquivos do Vizu…", "Preparing Vizu files…", "Preparando los archivos de Vizu…") }, none);
    vector_bundle::configure(&dir, vectors, &mut |p| {
        let pct = (50 * p.got).checked_div(p.total).map_or(10, |v| 10 + v as u32); // 10 a 60: a conferência ocupa 60 e a instalação começa em 65
        tell(pct, t("Baixando o motor vetorial…", "Downloading the vector engine…", "Descargando el motor vectorial…"), p);
    })?;
    if vectors { tell(60, t("Conferindo a integridade…", "Checking integrity…", "Verificando la integridad…"), none); }
    // Instalação nova (sem Vizu registrado): começa no preset Design, aplicado na primeira vez que o Vizu abrir.
    let fresh = str_at(HKEY_CURRENT_USER, UNINSTALL, "DisplayVersion", 256).is_none();
    if fresh && dword_at(HKEY_CURRENT_USER, reg::KEY, "SettingsPreset").is_none_or(|v| v == u32::MAX) { reg::write_dword("SettingsPreset", 100); }
    reg::write_dword("Edition", edition as u32); // antes do /autostart (menu Novo depende da edição)
    reg::write_bool("VectorConverterInstalled", vectors);
    tell(65, t("Instalando arquivos e miniaturas…", "Installing files and thumbnails…", "Instalando archivos y miniaturas…"), none);
    let (exe, dll) = (dir.join("Vizu.exe"), dir.join("DesignThumbs.dll"));
    let copy = || -> Res<()> {
        replace_file(&dll, Source::Bytes(resource(2).ok_or_else(|| Error::msg("este Vizu.exe foi compilado sem a DLL (recurso 2)"))?))?;
        replace_file(&exe, Source::File(&std::env::current_exe()?))?;
        let _ = fs::remove_file(dir.join("Uninstall.exe")); // sobra do instalador antigo
        call_dll(&dll, windows::core::s!("DllRegisterServer"))
    };
    copy().map_err(|e| Error::msg(format!("{}\n{e}", t("Não foi possível instalar os arquivos do Vizu.", "Could not install Vizu files.", "No se pudieron instalar los archivos de Vizu."))))?;
    tell(85, t("Configurando atalhos e miniaturas…", "Setting up shortcuts and thumbnails…", "Configurando accesos y miniaturas…"), none);
    // Atalhos (Inicializar, menu Iniciar) e menu Novo, apontando para o EXE instalado.
    if let Ok(mut c) = Command::new(&exe).arg("/autostart").spawn() {
        let t0 = Instant::now();
        while matches!(c.try_wait(), Ok(None)) && t0.elapsed() < Duration::from_secs(10) { sleep(Duration::from_millis(50)); }
    }
    register(&exe, &dir, vectors);
    tell(100, t("Instalação concluída.", "Installation complete.", "Instalación completada."), none);
    Ok(())
}
/// Aplicativos instalados do Windows.
fn register(exe: &Path, dir: &Path, vectors: bool) {
    let (exe, dir) = (exe.to_string_lossy(), dir.to_string_lossy());
    let un = format!("\"{exe}\" /uninstall");
    let texts = [("DisplayName", "Vizu"), ("DisplayVersion", VERSION), ("Publisher", "Thiago Crispim"), ("DisplayIcon", &exe), ("InstallLocation", &dir), ("UninstallString", &un), ("QuietUninstallString", &format!("{un} /S"))];
    let numbers = [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", if vectors { 450_000 } else { 4000 })]; // KB; o Ultra inclui o motor vetorial extraído
    let ok = texts.iter().all(|(n, v)| set_str_at(HKEY_CURRENT_USER, UNINSTALL, n, v)) && numbers.iter().all(|(n, v)| set_dword_at(HKEY_CURRENT_USER, UNINSTALL, n, *v));
    if !ok { vizu_core::diag::log("instalar: a entrada em Aplicativos instalados não foi gravada"); }
}
fn start_installed(settings: bool) {
    let Some(exe) = install_dir().map(|d| d.join("Vizu.exe")) else { return };
    let mut c = Command::new(exe);
    if settings { c.arg("/settings"); }
    if let Err(e) = c.spawn() { vizu_core::diag::log(&format!("o Vizu instalado não abriu: {e}")); }
}

/// Devolvem o código de saída.
pub fn install(silent: bool) -> Res<i32> {
    let Some(_lock) = Lock::take() else {
        if !silent { info(t("Já há uma instalação em andamento.", "An installation is already running.", "Ya hay una instalación en curso."), MB_ICONINFORMATION); }
        return Ok(1);
    };
    config::load();
    if silent { install_files(reg::edition(), &mut |_, _, _| ())?; start_installed(false); return Ok(0); }
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    Ok(match ui::show(ui::State { edition: reg::edition(), installed: installed(), ..Default::default() })? {
        ui::Outcome::Uninstall => remove(false, false),
        ui::Outcome::Installed => { start_installed(true); 0 }
        ui::Outcome::Failed => 1,
        ui::Outcome::Closed => 0,
    })
}
/// Telas do instalador sem instalar nada.
pub fn preview(p: Preview) -> Res<()> {
    let s = ui::State { preview: true, ..Default::default() };
    ui::show(match p {
        Preview::Choose => s,
        Preview::Progress => ui::State { page: ui::Page::Working, percent: 65, phase: t("Instalando arquivos e miniaturas…", "Installing files and thumbnails…", "Instalando archivos y miniaturas…").into(), ..s },
        Preview::Download => ui::State { page: ui::Page::Working, edition: Edition::Ultra, percent: 42, dl: Progress { got: 42 << 20, total: 99 << 20, speed: 3.1 * 1048576.0 }, ..s },
        Preview::Done => ui::State { page: ui::Page::Done, success: true, ..s },
    }).map(drop)
}

// ---------- desinstalar ----------

pub fn uninstall(silent: bool) -> Res<i32> { Ok(remove(silent, true)) }
fn remove(silent: bool, ask: bool) -> i32 {
    let Some(_lock) = Lock::take() else {
        if !silent { info(t("Aguarde a instalação do Vizu terminar antes de remover o aplicativo.", "Wait for the Vizu installation to finish before uninstalling.", "Espera a que termine la instalación de Vizu antes de desinstalar."), MB_ICONINFORMATION); }
        return 1;
    };
    if !silent && ask && info(t("Desinstalar o Vizu?", "Uninstall Vizu?", "¿Desinstalar Vizu?"), MB_YESNO | MB_ICONQUESTION) != IDYES { return 0; }
    let Some(dir) = install_dir() else { return 1 };
    let log = |what: &str, r: Res<()>| if let Err(e) = r { vizu_core::diag::log(&format!("desinstalar, {what}: {e}")); };
    quit_running(&dir);
    autostart::set(false);
    autostart::set_start_menu(false);
    log("menu Novo", new_menu::set(false));
    log("miniaturas", call_dll(&dir.join("DesignThumbs.dll"), windows::core::s!("DllUnregisterServer")));
    vector_bundle::cleanup(&dir, true);
    delete_tree(UNINSTALL);
    log("Claude Code", claude_ui::undo()); // sem isto o Claude Code chamaria um programa que não existe mais
    // Arquivos em uso (a DLL no Explorer e este EXE) vão para a pasta temporária; a pasta do programa some.
    for f in ["DesignThumbs.dll", "Vizu.exe"] {
        let src = dir.join(f);
        if fs::remove_file(&src).is_err() { move_file(&src, &temp_dir().join(format!("DesignThumbs-{}-{f}.old", unsafe { GetTickCount() })), MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED); }
    }
    cleanup_old_in(&dir);
    for f in ["Vizu.ico", "diagnostico.bat", "README.md", "Uninstall.exe"] { let _ = fs::remove_file(dir.join(f)); }
    let _ = fs::remove_dir(&dir);
    if let Some(d) = std::env::var_os("LOCALAPPDATA") { remove_pdfium(&Path::new(&d).join("Vizu")); }
    // Configurações (tema, fontes, relógio, agenda, widgets): só saem se a pessoa pedir; na remoção silenciosa ficam.
    if !silent && info(t("Apagar também as suas configurações do Vizu (tema, fontes, relógio, agenda e widgets), o histórico da área de transferência e o link do Google Agenda?\n\nSe for instalar o Vizu de novo e quiser manter tudo como está, escolha Não.",
        "Also delete your Vizu settings (theme, fonts, clock, agenda and widgets), the clipboard history and the Google Calendar link?\n\nIf you plan to reinstall Vizu and keep everything as it is, choose No.",
        "¿Borrar también tu configuración de Vizu (tema, fuentes, reloj, agenda y widgets), el historial del portapapeles y el enlace de Google Calendar?\n\nSi vas a instalar Vizu de nuevo y quieres conservar todo, elige No."), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        delete_tree(reg::KEY);
        if let Some(d) = data_path("area-de-transferencia") { remove_clips(&d); }
        if let Some(d) = data_path("google-agenda") { for f in ["link.dat", "copia.dat"] { let _ = fs::remove_file(d.join(f)); } let _ = fs::remove_dir(d); }
    }
    if !silent { info(t("Vizu removido.", "Vizu removed.", "Vizu eliminado."), MB_ICONINFORMATION); }
    0
}
fn delete_tree(key: &str) { unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &hs(key)); } }
/// Motor de PDF extraído no primeiro uso do PDF -> PPT (%LOCALAPPDATA%\Vizu\pdfium-*): sempre sai.
fn remove_pdfium(data: &Path) {
    for d in fs::read_dir(data).into_iter().flatten().flatten().filter(|d| d.file_name().to_string_lossy().to_lowercase().starts_with("pdfium-")) {
        for f in ["pdfium.dll", "pdfium.dll.tmp"] { let _ = fs::remove_file(d.path().join(f)); }
        let _ = fs::remove_dir(d.path());
    }
    let _ = fs::remove_dir(data); // só some se estiver vazia
}
/// Histórico da área de transferência: a lista e as imagens cifradas.
fn remove_clips(dir: &Path) {
    for f in fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().to_lowercase();
        let image = n.strip_suffix(".tmp").unwrap_or(&n).strip_suffix(".img").is_some_and(|n| n.bytes().all(|c| c.is_ascii_digit()));
        if image || n == "lista.dat" || n == "lista.dat.tmp" { let _ = fs::remove_file(f.path()); }
    }
    let _ = fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn folder(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("vizu-{n}-{:?}", windows::core::GUID::new().unwrap())); fs::create_dir(&d).unwrap(); d }
    #[test]
    fn troca_de_arquivos() {
        let d = folder("troca");
        let f = d.join("Vizu.exe");
        replace_file(&f, Source::Bytes(b"um")).unwrap();
        fs::write(d.join("novo"), "dois").unwrap();
        replace_file(&f, Source::File(&d.join("novo"))).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"dois");
        assert!(replace_file(&f, Source::File(&d.join("não existe"))).is_err()); // falhou: o arquivo bom fica
        assert_eq!((fs::read(&f).unwrap().as_slice(), fs::read_dir(&d).unwrap().count()), (&b"dois"[..], 2));
        // em uso, mas pode ser renomeado (como uma DLL carregada): o antigo vira .old
        use std::os::windows::fs::OpenOptionsExt;
        let busy = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(&f).unwrap();
        replace_file(&f, Source::Bytes(b"tres")).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"tres");
        drop(busy);
        cleanup_old_in(&d);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        // travado de verdade: erro, e o antigo continua no lugar
        let busy = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&f).unwrap();
        assert!(replace_file(&f, Source::Bytes(b"quatro")).is_err());
        drop(busy);
        assert_eq!((fs::read(&f).unwrap().as_slice(), fs::read_dir(&d).unwrap().count()), (&b"tres"[..], 2));
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn so_apaga_o_que_e_do_vizu() {
        let d = folder("dados");
        let p = d.join("pdfium-1234");
        fs::create_dir(&p).unwrap();
        for f in ["pdfium.dll", "pdfium.dll.tmp"] { fs::write(p.join(f), "x").unwrap(); }
        fs::write(d.join("da pessoa.txt"), "x").unwrap();
        remove_pdfium(&d);
        assert!(!p.exists() && d.join("da pessoa.txt").exists());
        for f in ["lista.dat", "lista.dat.tmp", "12.img", "7.img.tmp", "foto.img"] { fs::write(d.join(f), "x").unwrap(); }
        remove_clips(&d);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        fs::remove_dir_all(&d).unwrap();
    }
}
