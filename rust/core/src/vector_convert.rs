//! CDR/SVG para SVG/EPS pelo Inkscape embutido, com auditoria do resultado. Nunca parte de uma imagem de prévia.
use crate::{error::{Error, Res}, i18n::t, reg, text::{ext_of, hp, is_file, temp_dir}, tf, win::Handle};
use std::{collections::{BTreeMap, BTreeSet}, env, ffi::{OsStr, OsString}, fs, io::Write, os::windows::ffi::OsStrExt, path::{Path, PathBuf}};
use windows::{core::{w, Interface, PCWSTR, PWSTR}, Win32::{Data::Xml::XmlLite::*, Foundation::*, Security::SECURITY_ATTRIBUTES, Storage::FileSystem::*, System::{JobObjects::*, Threading::*}}};

pub fn is_input(p: &Path) -> bool { matches!(ext_of(p).as_str(), ".cdr" | ".svg") }
fn first_file(l: [PathBuf; 2]) -> Option<PathBuf> { l.into_iter().find(|p| is_file(p)) }
/// O executável do motor dentro de `dir`, se o componente estiver lá.
pub fn bundled_engine(dir: &Path) -> Res<Option<PathBuf>> { Ok(first_file(["com", "exe"].map(|e| dir.join(r"vector-engine\inkscape\bin").join(format!("inkscape.{e}"))))) }
/// O embutido; senão VIZU_INKSCAPE; senão o Inkscape instalado.
pub fn engine() -> Res<Option<PathBuf>> {
    if let Some(p) = env::current_exe()?.parent().map(bundled_engine).transpose()?.flatten() { return Ok(Some(p)); }
    let var = |k| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(p) = var("VIZU_INKSCAPE") { return Ok(Some(p).filter(|p| is_file(p))); }
    Ok(["ProgramW6432", "ProgramFiles"].into_iter().filter_map(var).find_map(|d| first_file(["com", "exe"].map(|e| d.join(r"Inkscape\bin").join(format!("inkscape.{e}"))))))
}
pub fn selected() -> bool { reg::edition() == reg::Edition::Ultra }
pub fn available() -> bool { selected() && matches!(engine(), Ok(Some(_))) }

/// Argumento entre aspas, pelas regras do CommandLineToArgvW.
fn quote(s: &OsStr) -> Vec<u16> {
    let (q, bar) = (b'"' as u16, b'\\' as u16);
    let mut o = vec![q];
    let mut bars = 0;
    for c in s.encode_wide() {
        if c == bar { bars += 1; continue; }
        o.extend(std::iter::repeat_n(bar, if c == q { bars * 2 + 1 } else { bars }));
        o.push(c);
        bars = 0;
    }
    o.extend(std::iter::repeat_n(bar, bars * 2));
    o.push(q);
    o
}

/// Roda um programa sem janela, preso a um job (morre com o Vizu), com a saída em `log_path` e acrescentada a `log`.
/// Só os dois identificadores de entrada e saída são herdados.
pub(crate) fn run(exe: &Path, args: &[OsString], log_path: &Path, log: &mut String, timeout_ms: u32) -> Result<(), String> {
    let mut cmd = quote(exe.as_os_str());
    for a in args { cmd.push(b' ' as u16); cmd.extend(quote(a)); }
    cmd.push(0);
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: true.into(), ..Default::default() };
    let r = unsafe {
        let open = |p: PCWSTR, access: u32, share, how| CreateFileW(p, access, share, Some(&sa), how, Default::default(), None).ok().and_then(Handle::new);
        let (Some(out), Some(inp)) = (open(PCWSTR(hp(log_path).as_ptr()), GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, CREATE_ALWAYS), open(w!("NUL"), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, OPEN_EXISTING)) else {
            return Err(t("Não foi possível criar o log do motor.", "Couldn't create the engine log.", "No se pudo crear el registro del motor.").into());
        };
        launch(exe, &mut cmd, &out, &inp, timeout_ms)
    };
    if fs::metadata(log_path).is_ok_and(|m| (1..=4 << 20).contains(&m.len())) { if let Ok(b) = fs::read(log_path) { *log += &String::from_utf8_lossy(&b); log.push('\n'); } }
    match r? { 0 => Ok(()), code => Err(tf!(("O Inkscape recusou o documento (código {}).", "Inkscape rejected the document (code {}).", "Inkscape rechazó el documento (código {})."), code)) }
}
unsafe fn launch(exe: &Path, cmd: &mut [u16], out: &Handle, inp: &Handle, timeout_ms: u32) -> Result<u32, String> {
    let failed = |e: windows::core::Error| tf!(("Não foi possível iniciar o Inkscape (Windows {}).", "Couldn't start Inkscape (Windows {}).", "No se pudo iniciar Inkscape (Windows {})."), e.code().0 as u32 & 0xFFFF);
    struct Attrs(Vec<usize>);
    impl Attrs { fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST { LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr() as _) } }
    impl Drop for Attrs { fn drop(&mut self) { unsafe { DeleteProcThreadAttributeList(self.list()) } } }
    let mut n = 0;
    let _ = InitializeProcThreadAttributeList(None, 1, None, &mut n);
    let mut buf = vec![0usize; n.div_ceil(size_of::<usize>()).max(1)];
    InitializeProcThreadAttributeList(Some(LPPROC_THREAD_ATTRIBUTE_LIST(buf.as_mut_ptr() as _)), 1, None, &mut n).map_err(failed)?;
    let mut attrs = Attrs(buf);
    let inherit = [out.raw(), inp.raw()];
    UpdateProcThreadAttribute(attrs.list(), 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, Some(inherit.as_ptr() as _), size_of_val(&inherit), None, None).map_err(failed)?;
    let mut si = STARTUPINFOEXW { lpAttributeList: attrs.list(), ..Default::default() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    (si.StartupInfo.hStdInput, si.StartupInfo.hStdOutput, si.StartupInfo.hStdError) = (inp.raw(), out.raw(), out.raw());
    let job = Handle::new(CreateJobObjectW(None, None).map_err(failed)?).ok_or("CreateJobObjectW")?;
    let mut lim = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    lim.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    SetInformationJobObject(job.raw(), JobObjectExtendedLimitInformation, &lim as *const _ as _, size_of_val(&lim) as u32).map_err(failed)?;
    let mut pi = PROCESS_INFORMATION::default();
    CreateProcessW(&hp(exe), Some(PWSTR(cmd.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT, None, None, &si.StartupInfo, &mut pi).map_err(failed)?;
    let (thread, process) = (Handle::new(pi.hThread), Handle::new(pi.hProcess));
    let mut code = 1;
    let r = if AssignProcessToJobObject(job.raw(), pi.hProcess).is_err() || ResumeThread(pi.hThread) == u32::MAX {
        let _ = TerminateProcess(pi.hProcess, 1);
        Err(t("Falha ao isolar o processo de conversão.", "Couldn't isolate the conversion process.", "No se pudo aislar el proceso de conversión.").to_string())
    } else if WaitForSingleObject(pi.hProcess, timeout_ms) != WAIT_OBJECT_0 {
        let _ = TerminateJobObject(job.raw(), 1);
        Err(tf!(("Tempo limite no processo ({} s).", "Conversion timed out ({} s).", "Tiempo límite en el proceso ({} s)."), timeout_ms / 1000))
    } else { let _ = GetExitCodeProcess(pi.hProcess, &mut code); Ok(code) };
    WaitForSingleObject(pi.hProcess, 5000);
    drop((thread, process));
    r
}

// ---------- auditoria ----------
#[derive(Debug, Default)]
struct Audit { images: u32, objects: u32, paths: u32, groups: u32, texts: u32, pages: u32, width: String, height: String, view_box: String, eps_blocks: BTreeSet<String> }

fn trim(s: &str) -> &str { s.trim_matches([' ', '\t', '\r', '\n', '"', '\'']) }
/// Opacidade diferente de 1, ou que não dá para entender.
fn alpha(s: &str) -> bool {
    let Some((mut v, n)) = crate::formats::float_prefix(s) else { return true };
    let mut rest = &s[n..];
    if let Some(r) = rest.strip_prefix('%') { v /= 100.0; rest = r; }
    !rest.trim_start().is_empty() || v != 1.0
}
fn audit_svg(path: &Path) -> Result<Audit, String> {
    const SVG: &str = "http://www.w3.org/2000/svg";
    let bad_xml = || t("XML inválido ou DTD proibido no SVG.", "Invalid XML or forbidden DTD in the SVG.", "XML no válido o DTD prohibido en el SVG.").to_string();
    let err = |pt, en, es| Err(t(pt, en, es).to_string());
    let s = |p: PCWSTR| if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() };
    let mut a = Audit::default();
    let (mut ids, mut refs) = (BTreeSet::new(), BTreeSet::new());
    let (mut root, mut definition, mut renderable) = (false, None, 0u32);
    let reader = || -> windows::core::Result<IXmlReader> {
        unsafe {
            let mut p = std::ptr::null_mut();
            CreateXmlReader(&IXmlReader::IID, &mut p, None)?;
            let r = IXmlReader::from_raw(p);
            r.SetProperty(XmlReaderProperty_DtdProcessing.0 as u32, Some(DtdProcessing_Prohibit.0 as isize))?;
            r.SetProperty(XmlReaderProperty_MaxElementDepth.0 as u32, Some(256))?;
            r.SetInput(&crate::win::open_stream(path)?)?;
            Ok(r)
        }
    };
    let r = reader().map_err(|_| bad_xml())?;
    unsafe {
        let mut kind = XmlNodeType::default();
        loop {
            match r.Read(Some(&mut kind)) { S_OK => {} S_FALSE => break, _ => return Err(bad_xml()) }
            let depth = r.GetDepth().unwrap_or(0);
            // O XmlLite conta o fechamento um nível abaixo da abertura.
            if kind == XmlNodeType_EndElement && definition.is_some_and(|d| depth == d + 1) { definition = None; }
            if kind != XmlNodeType_Element { continue; }
            let mut p = PCWSTR::null();
            let tag = r.GetLocalName(&mut p, None).map(|_| s(p)).unwrap_or_default();
            let svg = r.GetNamespaceUri(&mut p, None).is_ok_and(|_| s(p) == SVG);
            if !root {
                root = true;
                if tag != "svg" || !svg { return err("Documento SVG inválido.", "Invalid SVG document.", "Documento SVG no válido."); }
            }
            if svg {
                if definition.is_none() && !r.IsEmptyElement().as_bool() && matches!(tag.as_str(), "defs" | "symbol" | "clipPath" | "mask" | "pattern" | "marker") { definition = Some(depth); }
                match tag.as_str() {
                    "feImage" | "foreignObject" | "script" | "style" | "animate" | "animateTransform" | "set" => return Err(tf!((
                        "SVG recusado: elemento {} (bitmap, conteúdo ativo ou estilo não auditável).", "SVG rejected: element {} (bitmap, active content or style that can't be checked).",
                        "SVG rechazado: elemento {} (mapa de bits, contenido activo o estilo no verificable)."), tag)),
                    "image" => a.images += 1,
                    "path" => a.paths += 1,
                    "g" => a.groups += 1,
                    "text" => a.texts += 1,
                    "filter" | "mask" | "pattern" | "meshgradient" | "meshGradient" => { a.eps_blocks.insert(tag.clone()); }
                    _ => {}
                }
                if matches!(tag.as_str(), "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "text" | "use" | "image") { a.objects += 1; if definition.is_none() { renderable += 1; } }
            }
            if tag == "page" { a.pages += 1; }
            let mut attrs: BTreeMap<String, String> = BTreeMap::new();
            if r.MoveToFirstAttribute() == S_OK {
                loop {
                    let (mut k, mut v) = (PCWSTR::null(), PCWSTR::null());
                    let _ = r.GetLocalName(&mut k, None);
                    let k = s(k);
                    let _ = r.GetValue(&mut v, None);
                    attrs.insert(k, s(v));
                    if r.MoveToNextAttribute() != S_OK { break; }
                }
                let _ = r.MoveToElement();
            }
            let attr = |k: &str| attrs.get(k).cloned().unwrap_or_default();
            if tag == "svg" && a.width.is_empty() { (a.width, a.height, a.view_box) = (attr("width"), attr("height"), attr("viewBox")); }
            if let Some(id) = attrs.get("id") { if !ids.insert(id.clone()) { return err("IDs duplicados no SVG.", "Duplicate IDs in the SVG.", "IDs duplicados en el SVG."); } }
            for (k, v) in &attrs {
                let (k, v) = (k.to_lowercase(), trim(v));
                let low = v.to_ascii_lowercase(); // mesmas posições de `v`
                if k.len() > 2 && k.starts_with("on") { return err("Evento ativo no SVG.", "Active event in the SVG.", "Evento activo en el SVG."); }
                if k == "href" {
                    if tag == "image" && ["png;", "jpeg;", "jpg;"].iter().any(|f| low.strip_prefix("data:image/").is_some_and(|r| r.starts_with(f))) { continue; } // bitmap embutido (comum em CDR)
                    let Some(id) = v.strip_prefix('#') else { return err("Referência externa no SVG.", "External reference in the SVG.", "Referencia externa en el SVG.") };
                    refs.insert(id.to_string());
                }
                let mut pos = 0;
                while let Some(p) = low[pos..].find("url(").map(|p| p + pos + 4) {
                    let end = low[p..].find(')').map(|e| e + p);
                    let Some((e, id)) = end.and_then(|e| Some((e, trim(&v[p..e]).strip_prefix('#')?))) else { return err("Recurso externo no SVG.", "External resource in the SVG.", "Recurso externo en el SVG.") };
                    refs.insert(id.to_string());
                    pos = e + 1;
                }
            }
            for d in attr("style").split(';') { if let Some((k, v)) = d.split_once(':') { attrs.insert(trim(k).to_lowercase(), trim(v).to_string()); } }
            for (k, v) in &attrs {
                let (k, v) = (k.to_lowercase(), trim(v).to_lowercase());
                match k.as_str() {
                    "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" if alpha(&v) => { a.eps_blocks.insert("transparência".into()); }
                    "filter" | "mask" | "mix-blend-mode" | "isolation" if !matches!(v.as_str(), "none" | "normal" | "auto") => { a.eps_blocks.insert(k); }
                    "fill" | "stroke" | "stop-color" if v.contains("rgba(") || v.contains("hsla(") || v.contains('/') || v == "transparent" || v.starts_with('#') && matches!(v.len(), 5 | 9) => { a.eps_blocks.insert("cor com alfa".into()); }
                    _ => {}
                }
            }
        }
    }
    if !root { return Err(bad_xml()); }
    if renderable == 0 {
        return err("O importador não produziu objetos vetoriais desenháveis; saída vazia recusada.", "The importer produced no drawable vector objects; empty output refused.", "El importador no produjo objetos vectoriales dibujables; salida vacía rechazada.");
    }
    if !refs.is_subset(&ids) { return err("Referência interna quebrada no SVG.", "Broken internal reference in the SVG.", "Referencia interna rota en el SVG."); }
    if a.pages > 1 { a.eps_blocks.insert("múltiplas páginas".into()); }
    Ok(a)
}

const READ_MAX: u64 = 100 << 20;
fn read(p: &Path) -> Option<Vec<u8>> { (1..=READ_MAX).contains(&fs::metadata(p).ok()?.len()).then(|| fs::read(p).ok()).flatten() }
/// `allow_images`: bitmaps do original, em que o operador image é legítimo.
fn audit_eps(path: &Path, allow_images: bool) -> Result<(), String> {
    let has = |s: &[u8], k: &[u8]| crate::formats::find(s, k);
    let s = read(path).filter(|s| s.starts_with(b"%!PS-Adobe-") && has(&s[..s.len().min(100)], b"EPSF-").is_some() && has(s, b"%%BoundingBox:").is_some())
        .ok_or_else(|| t("Cabeçalho EPS inválido.", "Invalid EPS header.", "Cabecera EPS no válida.").to_string())?;
    if allow_images { return Ok(()); }
    // Só o corpo da página: o prólogo do Cairo define os operadores mesmo sem usar.
    let (head, tail) = match (has(&s, b"%%BeginProlog"), has(&s, b"%%EndProlog")) { (Some(a), Some(b)) if b > a => (&s[..a], &s[b + 11..]), _ => (&s[..], &[][..]) };
    let body = [head, tail].concat();
    for line in body.split(|c| matches!(c, b'\n' | b'\r')) {
        let code = line.split(|c| *c == b'%').next().unwrap_or_default();
        if code.split(|c| !(c.is_ascii_alphabetic() || *c == b'_')).any(|w| matches!(w, b"image" | b"colorimage" | b"imagemask" | b"cairo_image" | b"cairo_imagemask")) {
            return Err(t("EPS contém operador de imagem; exportação vetorial recusada.", "EPS contains an image operator; vector export refused.", "El EPS contiene un operador de imagen; exportación vectorial rechazada.").into());
        }
    }
    Ok(())
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Option<Self> {
        let d = temp_dir().join(format!("Vizu-vector-{{{:?}}}", windows::core::GUID::new().ok()?));
        fs::create_dir(&d).ok()?;
        Some(Self(d))
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

/// Cria `dst` (nunca sobrescreve) e um relatório em `dst`.vizu.txt. `eps` = EPS, senão SVG. `curves` = textos viram curvas.
pub fn convert(src: &Path, dst: &Path, eps: bool, curves: bool) -> Res<()> {
    let fail = |pt, en, es| Err(Error::msg(t(pt, en, es)));
    if !selected() { return fail("O conversor vetorial não foi selecionado na instalação do Vizu.", "The vector converter wasn't selected in the Vizu installation.", "El conversor vectorial no se seleccionó en la instalación de Vizu."); }
    if !is_input(src) { return fail("Conversão vetorial aceita CDR ou SVG. Uma thumbnail não contém os vetores originais.", "Vector conversion accepts CDR or SVG. A thumbnail doesn't contain the original vectors.", "La conversión vectorial acepta CDR o SVG. Una miniatura no contiene los vectores originales."); }
    let Some(tmp) = Temp::new() else { return fail("Não foi possível criar a pasta temporária.", "Couldn't create the temporary folder.", "No se pudo crear la carpeta temporal.") };
    let Some(engine) = engine()? else { return fail("O motor vetorial incluído não foi encontrado. Execute o instalador completo do Vizu para reparar a instalação.", "The bundled vector engine wasn't found. Run the full Vizu installer to repair the installation.", "No se encontró el motor vectorial incluido. Ejecuta el instalador completo de Vizu para reparar la instalación.") };
    let Some(input) = read(src) else { return fail("Arquivo ausente, vazio ou maior que 100 MiB.", "File missing, empty or larger than 100 MiB.", "Archivo ausente, vacío o mayor de 100 MiB.") };
    // Cópia dos bytes conferidos; tudo daqui em diante usa ela.
    let is_svg = ext_of(src) == ".svg";
    let snapshot = tmp.0.join(if is_svg { "source.svg" } else { "source.cdr" });
    if fs::File::create_new(&snapshot).and_then(|mut f| f.write_all(&input)).is_err() { return fail("Falha ao criar cópia de trabalho do documento.", "Couldn't create a working copy of the document.", "No se pudo crear una copia de trabajo del documento."); }
    drop(input);
    if is_svg { audit_svg(&snapshot).map_err(Error::msg)?; }

    let mut logs = String::new();
    let log_path = tmp.0.join("engine.log");
    let export = |p: &Path| { let mut a = OsString::from("--export-filename="); a.push(p); a };
    let mut go = |mut args: Vec<OsString>| {
        if curves { args.push("--export-text-to-path".into()); }
        run(&engine, &args, &log_path, &mut logs, 300_000).map_err(|e| Error::msg(format!("{e}\n{logs}"))).map(|_| logs.clone())
    };
    let svg = tmp.0.join("document.svg");
    let mut log = go(vec![snapshot.into(), "--export-type=svg".into(), "--export-plain-svg".into(), "--export-area-page".into(), export(&svg)])?;
    let audit = audit_svg(&svg).map_err(|e| Error::msg(format!("{e}\n{log}")))?;
    if curves && audit.texts > 0 { return fail("O motor não converteu todos os textos em curvas.", "The engine didn't convert all text to curves.", "El motor no convirtió todos los textos en curvas."); }
    let mut output = svg.clone();
    if eps {
        if !audit.eps_blocks.is_empty() {
            let why: String = audit.eps_blocks.iter().map(|b| format!("{b}; ")).collect();
            return Err(Error::msg(tf!(("EPS bloqueado para evitar rasterização ou perda de efeitos: {}use SVG para este documento.", "EPS blocked to avoid rasterization or loss of effects: {}use SVG for this document.",
                "EPS bloqueado para evitar la rasterización o la pérdida de efectos: {}usa SVG para este documento."), why)));
        }
        output = tmp.0.join("output.eps");
        log = go(vec![svg.into(), "--export-type=eps".into(), "--export-area-page".into(), "--export-ignore-filters".into(), export(&output)])?;
        audit_eps(&output, audit.images > 0).map_err(|e| Error::msg(format!("{e}\n{log}")))?;
    }
    // O destino já vem de unique_path, mas CREATE_NEW ainda evita corridas e nunca sobrescreve.
    if unsafe { CopyFileW(&hp(&output), &hp(dst), true) }.is_err() { return fail("Não foi possível salvar a saída; o destino pode já existir.", "Couldn't save the output; the destination may already exist.", "No se pudo guardar la salida; el destino puede existir ya."); }
    let report = format!("Vizu — conversão vetorial\r\nOrigem: {}\r\nMotor: {}\r\nObjetos: {}; caminhos: {}; grupos: {}; textos: {}\r\nDimensões SVG: {} x {}; viewBox: {}\r\nTextos em curvas: {}\r\n\
        Sem rasterização. A auditoria estrutural não certifica equivalência visual com o CDR.\r\nFontes, cores CMYK/spot/ICC e perdas silenciosas do importador precisam de revisão.\r\n\
        Bitmaps embutidos no original: {} (mantidos como imagem).\r\nEPS pode reorganizar grupos e textos. Transparências, filtros e máscaras são bloqueados no EPS.\r\n\r\nLog do motor:\r\n{log}",
        src.display(), engine.display(), audit.objects, audit.paths, audit.groups, audit.texts, audit.width, audit.height, audit.view_box, if curves { "sim" } else { "não" }, audit.images);
    let mut name = dst.as_os_str().to_owned();
    name.push(".vizu.txt");
    let _ = crate::ops::write_new(Path::new(&name), report.as_bytes()); // o relatório é um extra: sem ele, a conversão vale
    Ok(())
}

/// Porte do tests/vector_tests.cpp, com um motor de mentira no lugar do Inkscape.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testutil::IsolatedRegistry, win::Com};
    use std::os::windows::ffi::OsStringExt;
    #[test]
    fn auditoria_svg() {
        let _c = Com::sta();
        let tmp = Temp::new().unwrap();
        let f = tmp.0.join("source.svg");
        let go = |b: &str| { fs::write(&f, b).unwrap(); audit_svg(&f) };
        for (body, ok, blocked) in [
            (r#"<g transform="translate(2 3)"><path d="M0 0C1 2 3 4 5 6"/></g>"#, true, false),
            (r#"<image href="data:image/png;base64,AAAA"/>"#, true, false), // bitmap embutido do CDR: mantido
            (r#"<image href="https://example.com/a.png"/>"#, false, false),
            (r#"<path d="M0 0L1 1"/><style>path{fill:red}</style>"#, false, false),
            (r#"<use href="https://example.com/a.svg#a"/>"#, false, false),
            (r##"<use href="#missing"/>"##, false, false),
            (r##"<defs><path id="p" d="M0 0L10 10"/></defs><use href="#p"/>"##, true, false),
            (r#"<rect width="10" height="10" opacity=".5"/>"#, true, true),
            (r#"<rect width="10" height="10" opacity="100%"/>"#, true, false),
            (r#"<rect width="10" height="10" style="fill-opacity:50%"/>"#, true, true),
            (r#"<rect width="10" height="10" style="fill:#11223344"/>"#, true, true),
            (r##"<defs><linearGradient id="g"/></defs><path fill="url(#g)" d="M0 0L1 1"/>"##, true, false), // vira sombreamento PostScript
            (r#"<path fill="url(http://a/b)" d="M0 0L1 1"/>"#, false, false),
            (r#"<path fill="url(#g" d="M0 0L1 1"/>"#, false, false),
            (r#"<path onclick="x()" d="M0 0L1 1"/>"#, false, false),
            (r#"<path id="a" d="M0 0"/><path id="a" d="M0 0"/>"#, false, false),
            ("", false, false),
            (r#"<defs><path id="unused" d="M0 0L10 10"/></defs>"#, false, false),
            ("<path>", false, false),
        ] {
            let r = go(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50">{body}</svg>"#));
            assert_eq!(r.is_ok(), ok, "{body}: {r:?}");
            if let Ok(a) = r { assert_eq!((!a.eps_blocks.is_empty(), a.width.as_str(), a.height.as_str()), (blocked, "100", "50"), "{body}"); }
        }
        assert!(go("").is_err() && go("<html/>").is_err() && go(&"<g>".repeat(9999)).is_err());
        assert!(go(r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>"#).is_err());
    }
    #[test]
    fn auditoria_eps() {
        let tmp = Temp::new().unwrap();
        let f = tmp.0.join("a.eps");
        let go = |b: &str| { fs::write(&f, format!("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n{b}")).unwrap(); audit_eps(&f, false).is_ok() };
        assert!(go("%%BeginProlog\n/cairo_image { image } def\n%%EndProlog\n0 0 moveto 10 10 lineto stroke\n"));
        assert!(!go("1 1 cairo_image\n") && !go("x image") && go("% image\nimagem image2x_") == false && go("% image\nimagem"));
        assert!(audit_eps(&f, true).is_ok());
        fs::write(&f, "%!PS-Adobe-3.0\n").unwrap();
        assert!(audit_eps(&f, true).is_err());
    }
    #[test]
    fn argumentos() {
        let q = |s: &str| OsString::from_wide(&quote(OsStr::new(s))).into_string().unwrap();
        assert_eq!([q("C:\\nome com espaço\\"), q("a\"b\\\"c"), q("")], ["\"C:\\nome com espaço\\\\\"", "\"a\\\"b\\\\\\\"c\"", "\"\""]);
        assert!(!is_input(Path::new("preview.png")) && is_input(Path::new("desenho.CDR")));
        assert!(bundled_engine(&temp_dir()).unwrap().is_none());
    }
    #[test]
    fn processo() {
        let tmp = Temp::new().unwrap();
        let bat = tmp.0.join("a b.bat");
        let go = |exe: &Path, code: &str, ms| { fs::write(&bat, format!("@{code}\r\n")).unwrap(); let mut log = String::new(); (run(exe, &["um dois".into()], &tmp.0.join("log.txt"), &mut log, ms), log) };
        let (r, log) = go(&bat, "echo %~1", 20000);
        assert!(r.is_ok() && log.starts_with("um dois"), "{r:?} {log}");
        let e = go(&bat, "exit 3", 20000).0.unwrap_err();
        assert!(e.contains('3'), "{e}");
        assert!(go(Path::new(r"C:\nao-existe.exe"), "", 1000).0.unwrap_err().contains("Windows 2"));
        let start = std::time::Instant::now();
        assert!(go(&bat, "ping -n 30 127.0.0.1", 1500).0.unwrap_err().contains("1 s") && start.elapsed().as_secs() < 15);
    }
    #[test]
    fn com_motor_de_mentira() {
        let _c = Com::sta();
        let _r = IsolatedRegistry::new();
        let tmp = Temp::new().unwrap();
        let at = |n: &str| tmp.0.join(n);
        fs::write(at("a.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><path d="M0 0L1 1"/></svg>"#).unwrap();
        let err = |r: Res<()>| r.unwrap_err().to_string();
        assert!(!selected() && err(convert(&at("a.svg"), &at("b.svg"), false, false)).contains(t("selecionado", "selected", "seleccionó")));
        reg::write_dword("Edition", 2);
        // copia o SVG de entrada ou grava um EPS, conforme o segundo argumento
        fs::write(at("motor.bat"), "@echo off\r\nset A=%~5\r\necho motor %~2\r\nif \"%~2\"==\"--export-type=eps\" goto eps\r\ncopy \"%~1\" \"%A:~18%\" >nul\r\nexit 0\r\n:eps\r\n\
            echo %%!PS-Adobe-3.0 EPSF-3.0>\"%A:~18%\"\r\necho %%%%BoundingBox: 0 0 9 9>>\"%A:~18%\"\r\nexit 0\r\n").unwrap();
        env::set_var("VIZU_INKSCAPE", at("motor.bat"));
        assert!(available());
        for (e, n) in [(false, "saida.svg"), (true, "saida.eps")] {
            convert(&at("a.svg"), &at(n), e, false).unwrap();
            assert!(err(convert(&at("a.svg"), &at(n), e, false)).contains(t("destino", "destination", "destino")), "sobrescreveu");
            let r = fs::read_to_string(at(&format!("{n}.vizu.txt"))).unwrap();
            assert!(r.contains("Objetos: 1; caminhos: 1; grupos: 0; textos: 0\r\nDimensões SVG: 9 x 9") && r.contains("motor --export-type=svg"), "{r}");
        }
        fs::write(at("t.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg"><text opacity=".5">a</text></svg>"#).unwrap();
        assert!(err(convert(&at("t.svg"), &at("c.svg"), false, true)).contains(t("curvas", "curves", "curvas")));
        assert!(err(convert(&at("t.svg"), &at("c.eps"), true, false)).contains("transparência; us"));
        assert!(err(convert(&at("nada.cdr"), &at("c.svg"), false, false)).contains("100 MiB") && err(convert(&at("a.png"), &at("c.svg"), false, false)).contains("CDR o"));
        env::set_var("VIZU_INKSCAPE", at("nada.exe"));
        assert!(!available() && err(convert(&at("a.svg"), &at("c.svg"), false, false)).contains(t("instalador completo", "full Vizu installer", "instalador completo")));
        env::remove_var("VIZU_INKSCAPE");
        assert!(!at("c.svg").exists() && !at("c.eps").exists());
    }
}
