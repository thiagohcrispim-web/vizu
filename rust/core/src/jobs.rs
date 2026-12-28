// jobs.rs - executa as ações do menu circular sobre uma lista de arquivos (Jobs.h): converter para um formato (com edições),
// editar mantendo o formato, ferramentas de PDF e extras (camadas, paletas, fontes). Só orquestra: o trabalho é dos módulos do dono A.
// No C++ alguns motivos de falha se perdiam (só contavam em `failed`); aqui o texto do erro vai sempre para `errors`.
use crate::{
    cdr, convert::{self, PdfWriter}, dib::Dib, error::{Error, Res}, extras, formats::{self, Info}, office, ops::{self, Edit, Format},
    palette_font, pdf_edit::{self, parse_range}, pdf_pptx, text::{base_of, dir_of, ext_of, unique_path}, vector_convert, win::open_stream,
};
use std::{ffi::{OsStr, OsString}, fs, io::Read, path::{Path, PathBuf}};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Action {
    /// Converter para `format` (com `edit`).
    #[default] ToFormat,
    /// Aplicar `edit` mantendo o formato (girar, cinza, sem metadados...).
    EditSame,
    /// Uma página por arquivo.
    PdfSplit,
    /// Páginas `pages` num PDF novo.
    PdfExtract,
    /// Páginas viram JPG.
    PdfCompress,
    /// Camadas do PSD em PNG.
    PsdLayers,
    /// Folha de cores PNG + PDF.
    PaletteSheet,
    /// HEX / RGB / CSS em .txt.
    PaletteText,
    /// ASE <-> ACO.
    PaletteSwap,
    /// Folha de amostra PNG + PDF.
    FontSheet,
    PdfPptx,
    /// Word/Excel/PowerPoint -> PDF.
    OfficePdf,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub action: Action, pub format: Format, pub edit: Edit,
    pub quality: f32, pub webp_quality: f32, pub dpi: u32, pub pdf_raw: bool,
    /// SVG/EPS: por padrão o texto continua texto.
    pub text_to_paths: bool,
    /// Intervalo ("1-3, 5"); vazio = todas.
    pub pages: String,
    /// Acrescentado ao nome ("(girado)").
    pub suffix: String,
}
impl Default for Job {
    fn default() -> Self {
        Self { action: Action::ToFormat, format: Format::Png, edit: Edit::default(), quality: 0.92, webp_quality: 0.75, dpi: 72, pdf_raw: false, text_to_paths: false, pages: String::new(), suffix: String::new() }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Outcome { pub outputs: Vec<PathBuf>, pub failed: usize, pub errors: Vec<String> }
impl Outcome {
    fn fail(&mut self, base: &OsStr, e: impl std::fmt::Display) { self.failed += 1; self.errors.push(format!("{}: {e}", base.to_string_lossy())); }
}

pub fn is_pdf_file(f: &Path) -> bool {
    let mut m = [0u8; 4];
    matches!(ext_of(f).as_str(), ".pdf" | ".ai") && fs::File::open(f).and_then(|mut h| h.read_exact(&mut m)).is_ok() && &m == b"%PDF"
}
fn named(base: &OsStr, suffix: &str) -> OsString { let mut s = base.to_owned(); if !suffix.is_empty() { s.push(" "); s.push(suffix); } s }
fn joined(base: &OsStr, more: impl AsRef<OsStr>) -> OsString { let mut s = base.to_owned(); s.push(more); s }

/// Formato de saída para "editar mantendo o formato".
pub fn same_format(f: &Path) -> Format {
    match ext_of(f).as_str() {
        ".jpg" | ".jpeg" | ".jfif" => Format::Jpg, ".webp" => Format::Webp, ".tif" | ".tiff" => Format::Tiff, ".bmp" => Format::Bmp, ".gif" => Format::Gif, _ => Format::Png,
    }
}

/// Páginas de um arquivo como imagens editadas, no intervalo pedido. Erro só quando nenhuma saiu.
fn frames(f: &Path, j: &Job, out: Format) -> Res<(Vec<Dib>, Info)> {
    let mut info = convert::file_info(f).unwrap_or_default();
    let opaque = !out.has_alpha();
    let edited = |d: Dib| if j.edit.any() || opaque { ops::apply(&d, &j.edit, opaque) } else { Ok(d) };
    let (mut v, mut err) = (vec![], None);
    let mut keep = |r: Res<Dib>, v: &mut Vec<Dib>| match r { Ok(d) => v.push(d), Err(e) => { err.get_or_insert(e); } };
    if cdr::is_cdr(f) { // CorelDRAW: os vetores desenhados na resolução pedida (não a miniatura guardada no arquivo)
        if let Ok(d) = cdr::read(f) {
            if let Some(p) = d.pages.first() { (info.page_wmm, info.page_hmm) = (p.w / 72.0 * 25.4, p.h / 72.0 * 25.4); }
            match cdr::raster(&d, &parse_range(&j.pages, d.pages.len()), j.dpi.max(150) as f64) {
                Ok(l) => l.into_iter().for_each(|b| keep(edited(b), &mut v)),
                Err(e) => keep(Err(e), &mut v),
            }
            if !v.is_empty() { return Ok((v, info)); }
        }
    }
    let cx = convert::target_size(&info, j.dpi);
    let first = convert::render_file(f, cx, 0)?;
    let wanted = parse_range(&j.pages, first.pages as usize);
    let mut first = Some(first.dib);
    for p in wanted {
        let d = match (p, first.take_if(|_| p == 0)) { (0, Some(d)) => Ok(d), _ => convert::render_file(f, cx, p as u32).map(|r| r.dib) };
        keep(d.and_then(edited), &mut v);
    }
    match err { Some(e) if v.is_empty() => Err(e), _ => Ok((v, info)) }
}

/// Página do tamanho físico do documento ou da imagem, em pontos.
fn add_pdf_page(pdf: &mut PdfWriter, d: &Dib, i: &Info, j: &Job) -> Res<()> {
    let data = if j.pdf_raw { convert::rgb_bytes(d) } else { convert::jpeg_bytes(d, j.quality)? };
    let (w, h) = (d.w as f64, d.ht as f64);
    let (pw, ph) = if i.page_wmm > 0.0 && i.page_hmm > 0.0 { let pw = i.page_wmm / 25.4 * 72.0; (pw, pw * h / w) } else { (w * 72.0 / j.dpi as f64, h * 72.0 / j.dpi as f64) };
    pdf.add_image_page(&data, d.w, d.ht, pw, ph, !j.pdf_raw);
    Ok(())
}

/// Nunca sobrescreve: cada saída ganha um nome livre na pasta do original. `progress(prontos, total)`.
pub fn run(files: &[PathBuf], j: &Job, progress: &mut dyn FnMut(usize, usize)) -> Outcome {
    let mut r = Outcome::default();
    if files.is_empty() { return r; }
    let n = files.len();
    match (j.action, j.format) {
        // Vetor vem ANTES de frames(): a imagem desenhada já perdeu os vetores.
        (Action::ToFormat, Format::Svg | Format::Eps) => for (i, f) in files.iter().enumerate() {
            if let Err(e) = to_vector(f, j, &mut r) { r.fail(&base_of(f), e); }
            progress(i + 1, n);
        },
        (Action::ToFormat, Format::Pdf) => to_pdf(files, j, &mut r, progress),
        _ => for (i, f) in files.iter().enumerate() {
            if let Err(e) = one(f, j, &mut r.outputs) { r.fail(&base_of(f), e); }
            progress(i + 1, n);
        },
    }
    r
}

fn to_vector(f: &Path, j: &Job, r: &mut Outcome) -> Res<()> {
    if j.edit.any() || !j.pages.is_empty() { return Err(Error::msg("edições de pixels e intervalos de páginas não são aplicáveis à conversão vetorial.")); }
    let (dir, name) = (dir_of(f), named(&base_of(f), &j.suffix));
    let out = unique_path(&dir, &name, j.format.ext());
    if j.format == Format::Svg && cdr::is_cdr(f) { // SVG direto da libcdr, sem o Inkscape
        let d = cdr::read(f)?;
        for (p, page) in d.pages.iter().enumerate() {
            let o = if d.pages.len() == 1 { out.clone() } else { unique_path(&dir, joined(&name, format!(" - p{}", p + 1)), ".svg") };
            match cdr::svg(page).and_then(|s| ops::write_new(&o, s.as_bytes()).map_err(|_| Error::msg("não foi possível gravar o SVG"))) { Ok(()) => r.outputs.push(o), Err(e) => r.fail(&base_of(f), e) }
        }
        return Ok(());
    }
    vector_convert::convert(f, &out, j.format == Format::Eps, j.text_to_paths)?;
    r.outputs.push(out);
    Ok(())
}

fn to_pdf(files: &[PathBuf], j: &Job, r: &mut Outcome, progress: &mut dyn FnMut(usize, usize)) {
    let n = files.len();
    let dir = dir_of(&files[0]);
    let base = if n > 1 { joined(&base_of(&files[0]), format!(" (+{})", n - 1)) } else { base_of(&files[0]) };
    if !j.edit.any() && files.iter().all(|f| cdr::is_cdr(f)) { // CorelDRAW: PDF vetorial (vários são juntados em um só)
        let out = unique_path(&dir, named(&base, &j.suffix), ".pdf");
        match cdr_pdf(files, j, &dir, &out, progress) {
            Ok(()) => r.outputs.push(out),
            Err((i, e)) => { r.fail(&base_of(&files[i]), e); r.failed = n; }
        }
        return;
    }
    if !j.edit.any() && files.iter().all(|f| is_pdf_file(f)) { // junta mantendo o original (texto e vetores)
        if n == 1 && j.pages.is_empty() && ext_of(&files[0]) == ".ai" { // .ai já é PDF
            let out = unique_path(&dir, &base, ".pdf");
            match fs::copy(&files[0], &out) { Ok(_) => r.outputs.push(out), Err(e) => r.fail(&base, e) }
            return progress(1, n);
        }
        let out = unique_path(&dir, &base, ".pdf");
        if join_pdfs(files, &j.pages, &out, progress).is_ok() { return r.outputs.push(out); }
        // PDF que o copiador não entende (com senha, danificado): cai no modo imagem abaixo
    }
    let mut pdf = PdfWriter::new();
    for (i, f) in files.iter().enumerate() {
        let res = frames(f, j, Format::Jpg).and_then(|(v, info)| {
            let all: Vec<Res<()>> = v.iter().map(|d| add_pdf_page(&mut pdf, d, &info, j)).collect();
            if all.iter().any(Result::is_ok) { return Ok(()); }
            Err(all.into_iter().find_map(Result::err).unwrap_or_else(|| Error::msg("nenhuma página para converter")))
        });
        if let Err(e) = res { r.fail(&base_of(f), e); }
        progress(i + 1, n);
    }
    if pdf.page_count() == 0 { return; }
    let out = unique_path(&dir, &base, ".pdf");
    match pdf.save(&out) { Ok(()) => r.outputs.push(out), Err(e) => { r.fail(&base, e); r.failed = n; } }
}

fn join_pdfs(files: &[PathBuf], pages: &str, out: &Path, progress: &mut dyn FnMut(usize, usize)) -> Res<()> {
    let mut pf = vec![];
    for (i, f) in files.iter().enumerate() { pf.push(pdf_edit::File::load(f)?); progress(i + 1, files.len()); }
    let parts: Vec<_> = pf.iter().map(|f| pdf_edit::Part { file: f, pages: parse_range(pages, f.page_count()) }).collect();
    pdf_edit::assemble(&parts, out)
}

/// No erro, o índice do arquivo culpado. Os temporários são sempre apagados.
fn cdr_pdf(files: &[PathBuf], j: &Job, dir: &Path, out: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<(), (usize, Error)> {
    struct Temps(Vec<PathBuf>);
    impl Drop for Temps { fn drop(&mut self) { for t in &self.0 { let _ = fs::remove_file(t); } } }
    let mut made = Temps(vec![]);
    for (i, f) in files.iter().enumerate() {
        let one = || {
            let mut d = cdr::read(f)?;
            let sel: Vec<_> = parse_range(&j.pages, d.pages.len()).into_iter().filter_map(|p| d.pages.get(p).cloned()).collect();
            if !sel.is_empty() { d.pages = sel; }
            let target = if files.len() == 1 { out.to_owned() } else { unique_path(dir, format!("~vizu-{}-{i}", std::process::id()), ".pdf") };
            ops::write_new(&target, &cdr::pdf(&d)?)?;
            Ok(target)
        };
        let target = one().map_err(|e| (i, e))?;
        if files.len() > 1 { made.0.push(target); }
        progress(i + 1, files.len());
    }
    if files.len() > 1 { join_pdfs(&made.0, "", out, &mut |_, _| {}).map_err(|e| (0, e))?; }
    Ok(())
}

/// Uma ação sobre um arquivo. Ok = saiu pelo menos uma coisa.
fn one(f: &Path, j: &Job, outs: &mut Vec<PathBuf>) -> Res<()> {
    let (dir, base) = (dir_of(f), base_of(f));
    let name = named(&base, &j.suffix);
    let free = |ext: &str| unique_path(&dir, &name, ext);
    let before = outs.len();
    let mut err = None;
    match j.action {
        Action::ToFormat | Action::EditSame => {
            let of = if j.action == Action::EditSame { same_format(f) } else { j.format };
            let (fr, _) = frames(f, j, of)?;
            if of == Format::Tiff && fr.len() > 1 { // TIFF de várias páginas
                let out = free(of.ext());
                ops::save(&fr.iter().collect::<Vec<_>>(), &out, of, j.quality, j.dpi as f64)?;
                outs.push(out);
            } else {
                let q = if of == Format::Webp { j.webp_quality } else { j.quality };
                for (k, d) in fr.iter().enumerate() {
                    let out = unique_path(&dir, if fr.len() > 1 { joined(&name, format!(" - p{}", k + 1)) } else { name.clone() }, of.ext());
                    match ops::save(&[d], &out, of, q, j.dpi as f64) { Ok(()) => outs.push(out), Err(e) => err = Some(e) }
                }
            }
        }
        Action::PdfSplit | Action::PdfExtract => {
            not_a_pdf(f)?;
            let pf = pdf_edit::File::load(f)?;
            if j.action == Action::PdfExtract {
                let out = free(".pdf");
                pdf_edit::assemble(&[pdf_edit::Part { file: &pf, pages: parse_range(&j.pages, pf.page_count()) }], &out)?;
                outs.push(out);
            } else {
                for p in 0..pf.page_count() {
                    let out = unique_path(&dir, joined(&base, format!(" - p{}", p + 1)), ".pdf");
                    match pdf_edit::assemble(&[pdf_edit::Part { file: &pf, pages: vec![p] }], &out) { Ok(()) => outs.push(out), Err(e) => err = Some(e) }
                }
            }
        }
        Action::PdfCompress => {
            let jj = Job { dpi: 150, pdf_raw: false, ..j.clone() };
            let (fr, info) = frames(f, &jj, Format::Jpg)?;
            let mut pdf = PdfWriter::new();
            for d in &fr { if let Err(e) = add_pdf_page(&mut pdf, d, &info, &jj) { err = Some(e); } }
            if pdf.page_count() > 0 { let out = free(".pdf"); pdf.save(&out)?; outs.push(out); }
        }
        Action::PsdLayers => {
            let layers = extras::psd_layers(&open_stream(f)?)?;
            if layers.is_empty() { return Err(nothing()); }
            let folder = free("");
            fs::create_dir(&folder)?;
            let mut any = false;
            for (k, l) in layers.iter().enumerate() {
                let out = unique_path(&folder, format!("{:02} - {}", k + 1, extras::safe_name(&l.name)), ".png");
                match ops::save(&[&l.dib], &out, Format::Png, 1.0, 0.0) { Ok(()) => any = true, Err(e) => err = Some(e) }
            }
            if any { outs.push(folder); }
        }
        Action::PaletteSheet | Action::PaletteText | Action::PaletteSwap => {
            let ext = ext_of(f);
            let sw = formats::read_palette(&open_stream(f)?, &ext)?;
            if sw.is_empty() { return Err(nothing()); }
            match j.action {
                Action::PaletteSheet => sheet(&palette_font::render_palette(&sw, 1600)?, &Info::default(), &Job { dpi: 200, ..j.clone() }, free, outs)?,
                Action::PaletteText => { let out = free(".txt"); ops::write_new(&out, extras::palette_text(&sw, &base.to_string_lossy())?.as_bytes())?; outs.push(out); }
                _ => {
                    let (data, to) = if ext == ".ase" { (extras::write_aco(&sw)?, ".aco") } else { (extras::write_ase(&sw)?, ".ase") };
                    let out = unique_path(&dir, &base, to);
                    ops::write_new(&out, &data)?;
                    outs.push(out);
                }
            }
        }
        Action::FontSheet => {
            let mut data = vec![];
            fs::File::open(f)?.take(64 << 20).read_to_end(&mut data)?;
            sheet(&palette_font::render_font(&data, 1600)?, &Info { page_wmm: 210.0, page_hmm: 273.0, ..Default::default() }, j, free, outs)?;
        }
        Action::PdfPptx => {
            not_a_pdf(f)?;
            let out = free(".pptx");
            pdf_pptx::convert(f, &out, None)?;
            outs.push(out);
        }
        Action::OfficePdf => { let out = free(".pdf"); office::to_pdf(f, &out)?; outs.push(out); }
    }
    if outs.len() > before { Ok(()) } else { Err(err.unwrap_or_else(nothing)) }
}
fn nothing() -> Error { Error::msg("nada para gravar") }
fn not_a_pdf(f: &Path) -> Res<()> { if is_pdf_file(f) { Ok(()) } else { Err(Error::msg("não é um PDF.")) } }

/// Folha de amostra: o PNG é obrigatório; o PDF, se der.
fn sheet(d: &Dib, i: &Info, j: &Job, free: impl Fn(&str) -> PathBuf, outs: &mut Vec<PathBuf>) -> Res<()> {
    let (png, pdf_path) = (free(".png"), free(".pdf"));
    ops::save(&[d], &png, Format::Png, 1.0, 0.0)?;
    outs.push(png);
    let mut pdf = PdfWriter::new();
    if add_pdf_page(&mut pdf, d, i, j).and_then(|_| pdf.save(&pdf_path)).is_ok() { outs.push(pdf_path); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::IsolatedRegistry;

    struct Dir(PathBuf);
    impl Dir {
        fn new(n: &str) -> Self { let d = crate::text::temp_dir().join(format!("vizu-jobs-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); Self(d) }
        fn file(&self, n: &str, b: &[u8]) -> PathBuf { let p = self.0.join(n); fs::write(&p, b).unwrap(); p }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn go(f: &[PathBuf], j: Job) -> (Outcome, Vec<(usize, usize)>) { let mut p = vec![]; let r = run(f, &j, &mut |a, b| p.push((a, b))); (r, p) }

    #[test]
    fn nomes_e_formatos() {
        assert_eq!(named(OsStr::new("a"), "(girado)"), "a (girado)");
        assert_eq!(["x.JPEG", "x.tif", "x.heic"].map(|f| same_format(Path::new(f))), [Format::Jpg, Format::Tiff, Format::Png]);
        let d = Dir::new("pdf");
        assert!(is_pdf_file(&d.file("a.ai", b"%PDF-1.5")) && !is_pdf_file(&d.file("b.pdf", b"%!")) && !is_pdf_file(&d.file("c.txt", b"%PDF-1.5")));
    }
    #[test]
    fn ai_vira_pdf_sem_sobrescrever() {
        let d = Dir::new("ai");
        let ai = d.file("logo.ai", b"%PDF-1.5 corpo");
        d.file("logo.pdf", b"do usuario");
        let (r, p) = go(&[ai], Job { format: Format::Pdf, ..Default::default() });
        assert_eq!((r.failed, r.outputs.len(), p), (0, 1, vec![(1, 1)]));
        assert_eq!(fs::read(&r.outputs[0]).unwrap(), b"%PDF-1.5 corpo");
        assert_eq!(fs::read(d.0.join("logo.pdf")).unwrap(), b"do usuario");
    }
    /// Falha aparece com o nome do arquivo e o motivo, e nada fica na pasta.
    #[test]
    fn falha_visivel() {
        let _r = IsolatedRegistry::new();
        let d = Dir::new("falha");
        let f = [d.file("a.svg", b"<svg/>"), d.file("b.svg", b"<svg/>")];
        let (r, p) = go(&f, Job { format: Format::Svg, pages: "1".into(), ..Default::default() });
        assert_eq!((r.failed, r.errors.len(), p), (2, 2, vec![(1, 2), (2, 2)]));
        assert!(r.errors[0].starts_with("a: edições de pixels"));
        let (r, _) = go(&f[..1], Job { action: Action::PdfPptx, ..Default::default() });
        assert_eq!(r.errors, ["a: não é um PDF."]);
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
        assert!(run(&[], &Job::default(), &mut |_, _| panic!()).outputs.is_empty());
    }
}
