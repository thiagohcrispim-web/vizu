//! Word, Excel, PowerPoint e OpenDocument para PDF, com o que estiver instalado: o Microsoft Office (automação, sem janela)
//! ou o LibreOffice (sem interface). O documento é aberto só para leitura; com senha, falha em vez de perguntar. Uma instância
//! do Office que a pessoa já tinha aberta nunca é fechada; a que o Vizu abriu e travou é encerrada depois do tempo-limite.
use crate::{error::{Error, Res}, reg, text::{eq_ignore_case, ext_of, from_wide, hp, hs, is_file, temp_dir}, vector_convert::run, win::{Com, Handle}};
use std::{collections::HashSet, env, ffi::OsString, fs, path::{Path, PathBuf}, sync::mpsc, time::Duration};
use windows::{core::{Result, HRESULT, PCWSTR, PWSTR}, Win32::{Foundation::*, Storage::FileSystem::{MoveFileExW, MOVEFILE_COPY_ALLOWED},
    System::{Com::*, Diagnostics::ToolHelp::*, Ole::DISPID_PROPERTYPUT, Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}, Threading::*, Variant::*}, UI::Shell::UrlCreateFromPathW}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum App { Word, Excel, PowerPoint }
pub fn app_for(p: &Path) -> Option<App> {
    const WORD: &[&str] = &[".doc", ".docx", ".docm", ".dot", ".dotx", ".dotm", ".rtf", ".odt"];
    const EXCEL: &[&str] = &[".xls", ".xlsx", ".xlsm", ".xlsb", ".xlt", ".xltx", ".ods"];
    const PPT: &[&str] = &[".ppt", ".pptx", ".pptm", ".pps", ".ppsx", ".pot", ".potx", ".odp"];
    let e = ext_of(p);
    [(WORD, App::Word), (EXCEL, App::Excel), (PPT, App::PowerPoint)].into_iter().find(|(l, _)| l.contains(&e.as_str())).map(|x| x.1)
}
pub fn is_office_doc(p: &Path) -> bool { app_for(p).is_some() }

// ---------- automação (IDispatch, sem bibliotecas de tipos) ----------
/// Chama um método ou lê/grava uma propriedade pelo nome. Argumentos na ordem normal (são invertidos aqui).
fn call(obj: &IDispatch, name: &str, kind: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT> {
    const LOCALE_USER_DEFAULT: u32 = 0x400;
    let mut args: Vec<VARIANT> = args.iter().rev().cloned().collect();
    let (n, mut id, mut put, mut out) = (hs(name), 0, DISPID_PROPERTYPUT, VARIANT::default());
    let mut dp = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
    if kind == DISPATCH_PROPERTYPUT { (dp.rgdispidNamedArgs, dp.cNamedArgs) = (&mut put, 1); }
    unsafe {
        obj.GetIDsOfNames(&Default::default(), &PCWSTR(n.as_ptr()), 1, LOCALE_USER_DEFAULT, &mut id)?;
        obj.Invoke(id, &Default::default(), LOCALE_USER_DEFAULT, kind, &dp, Some(&mut out), None, None)?;
    }
    Ok(out)
}
fn method(o: &IDispatch, name: &str, args: &[VARIANT]) -> Result<VARIANT> { call(o, name, DISPATCH_METHOD, args) }
fn prop(o: &IDispatch, name: &str) -> Result<VARIANT> { call(o, name, DISPATCH_PROPERTYGET, &[]) }
fn object(v: &VARIANT) -> Result<IDispatch> { if v.vt() == VT_DISPATCH { v.try_into() } else { Err(E_FAIL.into()) } }
/// Inteiro ou booleano (outros tipos: 0).
fn int(v: &VARIANT) -> i32 { unsafe { let a = &v.Anonymous.Anonymous; match a.vt { VT_I4 => a.Anonymous.lVal, VT_BOOL => a.Anonymous.boolVal.0 as i32, _ => 0 } } }
/// Argumento opcional pulado.
fn missing() -> VARIANT {
    let mut v = VARIANT::default();
    unsafe { (*v.Anonymous.Anonymous).vt = VT_ERROR; (*v.Anonymous.Anonymous).Anonymous.scode = DISP_E_PARAMNOTFOUND.0; }
    v
}

fn prog_id(a: App) -> &'static str { match a { App::Word => "Word.Application", App::Excel => "Excel.Application", App::PowerPoint => "PowerPoint.Application" } }
fn exe_name(a: App) -> &'static str { match a { App::Word => "winword.exe", App::Excel => "excel.exe", App::PowerPoint => "powerpnt.exe" } }
fn clsid(a: App) -> Result<windows::core::GUID> { unsafe { CLSIDFromProgID(&hs(prog_id(a))) } }

fn processes(exe: &str) -> HashSet<u32> {
    let mut ids = HashSet::new();
    unsafe {
        let Some(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok().and_then(Handle::new) else { return ids };
        let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap.raw(), &mut pe);
        while ok.is_ok() {
            if eq_ignore_case(&from_wide(&pe.szExeFile), exe) { ids.insert(pe.th32ProcessID); }
            ok = Process32NextW(snap.raw(), &mut pe);
        }
    }
    ids
}

/// Roda numa thread própria (STA).
fn office_export(app: App, src: &Path, pdf: &Path) -> Result<()> {
    let _c = Com::sta();
    let xl: IDispatch = unsafe { CoCreateInstance(&clsid(app)?, None, CLSCTX_LOCAL_SERVER)? };
    // Uma instância que a pessoa já tinha aberta continua aberta no fim.
    let users = prop(&xl, "Visible").is_ok_and(|v| int(&v) != 0);
    let path = |p: &Path| VARIANT::from(windows::core::BSTR::from(p.to_string_lossy().as_ref()));
    let (i, b) = (|v: i32| VARIANT::from(v), |v: bool| VARIANT::from(v));
    let fake = || VARIANT::from("vizu-sem-senha"); // senha falsa: falha em vez de perguntar
    let alerts = |v: VARIANT| { let _ = call(&xl, "DisplayAlerts", DISPATCH_PROPERTYPUT, &[v]); };
    let r = match app {
        App::Word => {
            alerts(i(0)); // wdAlertsNone
            // FileName, ConfirmConversions, ReadOnly, AddToRecentFiles, PasswordDocument
            prop(&xl, "Documents").and_then(|d| method(&object(&d)?, "Open", &[path(src), b(false), b(true), b(false), fake()])).and_then(|d| {
                let d = object(&d)?;
                let r = method(&d, "ExportAsFixedFormat", &[path(pdf), i(17)]); // wdExportFormatPDF
                let _ = method(&d, "Close", &[i(0)]); // sem salvar
                r
            })
        }
        App::Excel => {
            alerts(b(false));
            // Filename, UpdateLinks = 0, ReadOnly, Format, Password
            prop(&xl, "Workbooks").and_then(|d| method(&object(&d)?, "Open", &[path(src), i(0), b(true), missing(), fake()])).and_then(|d| {
                let d = object(&d)?;
                let r = method(&d, "ExportAsFixedFormat", &[i(0), path(pdf)]); // xlTypePDF
                let _ = method(&d, "Close", &[b(false)]);
                r
            })
        }
        App::PowerPoint => {
            alerts(i(1)); // ppAlertsNone
            // FileName, ReadOnly = msoTrue, Untitled = msoFalse, WithWindow = msoFalse
            prop(&xl, "Presentations").and_then(|d| method(&object(&d)?, "Open", &[path(src), i(-1), i(0), i(0)])).and_then(|d| {
                let d = object(&d)?;
                let r = method(&d, "SaveAs", &[path(pdf), i(32)]); // ppSaveAsPDF
                let _ = method(&d, "Close", &[]);
                r
            })
        }
    };
    if !users { let _ = method(&xl, "Quit", &[]); }
    r.map(|_| ())
}

// ---------- LibreOffice ----------
fn libreoffice_exe() -> Option<PathBuf> {
    let known = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().filter_map(|r| reg::str_at(r, r"SOFTWARE\LibreOffice\UNO\InstallPath", "", 260)).map(|d| PathBuf::from(d).join("soffice.exe"));
    let usual = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].into_iter().filter_map(env::var_os).map(|d| PathBuf::from(d).join(r"LibreOffice\program\soffice.exe"));
    known.chain(usual).find(|p| is_file(p))
}
fn file_url(p: &Path) -> String {
    let mut b = [0u16; 2048];
    let mut n = b.len() as u32;
    if unsafe { UrlCreateFromPathW(&hp(p), PWSTR(b.as_mut_ptr()), &mut n, 0) }.is_ok() { from_wide(&b) } else { String::new() }
}
fn libreoffice_export(exe: &Path, src: &Path, pdf: &Path) -> Res<()> {
    let work = temp_dir().join(format!("vizu-office-{}-{:?}", std::process::id(), windows::core::GUID::new()?));
    let out = work.join("saida");
    fs::create_dir_all(&out)?;
    // perfil próprio: funciona mesmo com o LibreOffice da pessoa aberto, sem mexer nas configurações dela
    let mut args: Vec<OsString> = vec![format!("-env:UserInstallation={}", file_url(&work.join("perfil"))).into()];
    args.extend(["--headless", "--norestore", "--nolockcheck", "--convert-to", "pdf", "--outdir"].map(Into::into));
    args.extend([out.clone().into(), src.into()]);
    let ran = run(exe, &args, &work.join("log.txt"), &mut String::new(), 180_000).is_ok();
    let made = out.join(src.file_name().unwrap_or_default()).with_extension("pdf");
    let ok = is_file(&made) && unsafe { MoveFileExW(&hp(&made), &hp(pdf), MOVEFILE_COPY_ALLOWED) }.is_ok();
    let _ = fs::remove_dir_all(&work);
    if ok { return Ok(()); }
    Err(Error::msg(if ran { "o LibreOffice não gerou o PDF (documento com senha ou danificado?)" } else { "o LibreOffice não abriu ou demorou demais" }))
}

/// Converte um documento em PDF. `pdf` não pode existir.
pub fn to_pdf(src: &Path, pdf: &Path) -> Res<()> {
    let app = app_for(src).ok_or_else(|| Error::msg("formato não suportado"))?;
    let mut why = "instale o Microsoft Office ou o LibreOffice (gratuito) para converter este arquivo";
    if clsid(app).is_ok() {
        let before = processes(exe_name(app));
        let (tx, rx) = mpsc::channel();
        let (s, d) = (src.to_owned(), pdf.to_owned());
        // Se o Office não responder nem depois de encerrado, a thread é abandonada.
        std::thread::Builder::new().spawn(move || { let _ = tx.send(office_export(app, &s, &d).map_err(|e| e.code())); })?;
        let mut r: std::result::Result<std::result::Result<(), HRESULT>, _> = rx.recv_timeout(Duration::from_secs(180));
        if matches!(r, Err(mpsc::RecvTimeoutError::Timeout)) {
            // travou (diálogo escondido?): encerra só a instância que o Vizu abriu; a de quem já usava o Office fica
            for id in processes(exe_name(app)).difference(&before) {
                unsafe { if let Some(p) = OpenProcess(PROCESS_TERMINATE, false, *id).ok().and_then(Handle::new) { let _ = TerminateProcess(p.raw(), 1); } }
            }
            r = rx.recv_timeout(Duration::from_secs(30));
        }
        if matches!(r, Ok(Ok(()))) && is_file(pdf) { return Ok(()); }
        if matches!(r, Err(mpsc::RecvTimeoutError::Timeout)) { return Err(Error::msg("o Office não respondeu (feche janelas abertas do Office e tente de novo)")); }
        let _ = fs::remove_file(pdf);
        if !ext_of(src).starts_with(".od") { why = "o Office não conseguiu abrir o documento (com senha ou danificado?)"; }
    }
    match libreoffice_exe() { Some(lo) => libreoffice_export(&lo, src, pdf), None => Err(Error::msg(why)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endereco() { assert!(file_url(Path::new(r"C:\Temp\perfil vizu")).starts_with("file:///C:/Temp/perfil")); }
    /// Métodos com vários argumentos (ordem), propriedades com argumento e leitura, no Scripting.Dictionary do Windows.
    #[test]
    fn idispatch() {
        let _c = Com::sta();
        let d: Result<IDispatch> = unsafe { CLSIDFromProgID(&hs("Scripting.Dictionary")).and_then(|c| CoCreateInstance(&c, None, CLSCTX_INPROC_SERVER)) };
        let Ok(d) = d else { eprintln!("Scripting.Dictionary indisponível: chamadas COM não testadas"); return };
        method(&d, "Add", &["chave".into(), 42.into()]).unwrap();
        method(&d, "Add", &["outra".into(), "valor".into()]).unwrap();
        assert_eq!(int(&prop(&d, "Count").unwrap()), 2);
        assert_eq!(int(&call(&d, "Item", DISPATCH_PROPERTYGET, &["chave".into()]).unwrap()), 42);
        assert!(method(&d, "NaoExiste", &[]).is_err() && object(&42.into()).is_err());
        assert_eq!(missing().vt(), VT_ERROR);
    }
    #[test]
    fn sem_office() {
        let pdf = temp_dir().join("vizu-office-test.pdf");
        let _ = fs::remove_file(&pdf);
        assert_eq!(to_pdf(Path::new("x.png"), &pdf).unwrap_err().to_string(), "formato não suportado");
        if App::Word == app_for(Path::new("a.rtf")).unwrap() && clsid(App::Word).is_err() && libreoffice_exe().is_none() {
            assert!(to_pdf(&temp_dir().join("nada.docx"), &pdf).unwrap_err().to_string().contains("LibreOffice"));
        }
        assert!(!pdf.exists());
        assert!(processes("NADA.exe").is_empty());
    }
    /// LibreOffice de mentira: um .bat que copia o documento para a pasta de saída.
    #[test]
    fn libreoffice() {
        let dir = temp_dir().join(format!("vizu-lo-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n);
        fs::write(at("a b.v1.docx"), "conteúdo").unwrap();
        fs::write(at("lo.bat"), "@copy \"%~9\" \"%~8\\a b.v1.pdf\" >nul\r\n").unwrap();
        libreoffice_export(&at("lo.bat"), &at("a b.v1.docx"), &at("s.pdf")).unwrap();
        assert_eq!(fs::read_to_string(at("s.pdf")).unwrap(), "conteúdo");
        assert!(libreoffice_export(&at("lo.bat"), &at("a b.v1.docx"), &at("s.pdf")).unwrap_err().to_string().contains("não gerou")); // não sobrescreve
        assert!(libreoffice_export(&at("nada.exe"), &at("a b.v1.docx"), &at("t.pdf")).unwrap_err().to_string().contains("não abriu"));
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn extensoes() {
        for (f, a) in [("a.DOCX", Some(App::Word)), ("b.ods", Some(App::Excel)), ("c.pps", Some(App::PowerPoint)), ("d.pdf", None)] { assert_eq!(app_for(Path::new(f)), a); }
    }
}
