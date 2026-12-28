//! Fonte: Vizu.cpp 1831-2393 (menu circular do Alt, VizuAlt). Dono: D. O desenho fica em draw.rs.
mod draw;

use crate::{app, batches, crop, dialogs, explorer, hotkeys, toast, win::{self, Place, Window, HANDLED}, zip};
use draw::{Look, INNER, OUTER, SIZE};
use std::{cell::RefCell, f32::consts::PI, path::{Path, PathBuf}};
use vizu_core::{cdr, dib::Dib, error::Res, i18n::t, jobs::{Action, Job}, office, ops::Format, reg, text::{dir_of, ext_of, hp, wide_z, path_from_wide}, ui::*, vector_convert as vec_conv};
use windows::{core::{w, PCWSTR, PWSTR}, Win32::{Foundation::*, Graphics::Gdi::*, UI::{Controls::{Dialogs::*, WM_MOUSELEAVE}, HiDpi::*, Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*}}};

/// 8 espaços de atalho; cada um guarda o caminho de um .exe em RingApp0 a RingApp7.
const APPS: usize = 8;
const T_OPEN: usize = 1;
const T_HOT: usize = 2;
const T_CLOSE: usize = 3;

enum Item { Icon(char), Free, Program(PathBuf) }
#[derive(Clone)]
enum Act { Run(Box<Job>, &'static str), RunFormat(Box<Job>), Zip, Resize, Crop, Pages, Define(usize), Launch(PathBuf) }
struct Slice { label: String, kind: Item, act: Act }
/// `formats`: fatias só com o nome, sem ícone.
struct Side { name: String, items: Vec<Slice>, formats: bool }

/// `alpha` de 0 a 255. Os tempos são de anim_ms().
#[derive(Default)]
struct Ring { wnd: HWND, sides: Vec<Side>, side: usize, hot: i32, launch: bool, alpha: u8, scale: f32, shown: f64, hot_at: f64, close_at: f64, closing: bool }
thread_local! { static ME: RefCell<Ring> = RefCell::new(Ring { hot: -2, scale: 1.0, ..Default::default() }); }
fn with<R>(f: impl FnOnce(&mut Ring) -> R) -> R { ME.with_borrow_mut(f) }

/// Na abertura: cria a janela escondida, com WS_EX_LAYERED.
pub fn create() -> Res<()> {
    let h = win::create::<Alt>(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, "Vizu", WS_POPUP, Place::new(0, 0, 100, 100), None)?;
    with(|r| r.wnd = h);
    Ok(())
}
pub fn window() -> Option<HWND> { with(|r| (!r.wnd.is_invalid()).then_some(r.wnd)) }

// ---------- atalhos de programas (Alt sem nada selecionado) ----------
fn app_key(i: usize) -> String { format!("RingApp{i}") }
fn define(slot: usize) {
    let mut file = [0u16; 260];
    let filter: Vec<u16> = format!("{}\0*.exe\0\0", t("Programas (*.exe)", "Programs (*.exe)", "Programas (*.exe)")).encode_utf16().collect();
    let title = wide_z(t("Escolha o programa do atalho", "Choose the program for the shortcut", "Elige el programa del acceso"));
    let dir = std::env::var("ProgramFiles").ok().map(|d| wide_z(&d));
    let mut of = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: app::main_wnd(), lpstrFilter: PCWSTR(filter.as_ptr()), lpstrFile: PWSTR(file.as_mut_ptr()), nMaxFile: file.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()), Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_DONTADDTORECENT,
        lpstrInitialDir: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())), ..Default::default()
    };
    unsafe { let _ = SetForegroundWindow(app::main_wnd()); if GetOpenFileNameW(&mut of).as_bool() { reg::write_str(&app_key(slot), &path_from_wide(&file).to_string_lossy()); } }
}
fn launch(exe: &Path) {
    let ok = unsafe { ShellExecuteW(None, w!("open"), &hp(exe), None, &hp(&dir_of(exe)), SW_SHOWNORMAL) }.0 as isize > 32;
    if !ok { toast::show(t("Não deu para abrir o programa", "Couldn't open the program", "No se pudo abrir el programa"), &exe.to_string_lossy(), 6000, toast::State::Error); }
}
fn launcher() -> Vec<Side> {
    let items = (0..APPS).map(|i| {
        let exe = PathBuf::from(reg::read_str(&app_key(i), ""));
        if exe.as_os_str().is_empty() || !exe.exists() { // programa removido: volta a ficar livre
            return Slice { label: t("Clique para definir o atalho", "Click to set the shortcut", "Haz clic para definir el acceso").into(), kind: Item::Free, act: Act::Define(i) };
        }
        Slice { label: exe.file_stem().unwrap_or_default().to_string_lossy().into(), kind: Item::Program(exe.clone()), act: Act::Launch(exe) }
    }).collect();
    vec![Side { name: t("Atalhos", "Shortcuts", "Accesos").into(), items, formats: false }]
}

// ---------- ações para os arquivos escolhidos ----------
fn build(files: &[PathBuf]) -> Vec<Side> {
    use batches::{base_job, FONT, IMAGE, PALETTE, PDF, PSD};
    let (k, many, any) = (batches::kinds(files), files.len() > 1, !files.is_empty());
    let all = |f: &dyn Fn(&Path) -> bool| any && files.iter().all(|p| f(p));
    let slice = |label: &str, icon: char, act: Act| Slice { label: label.into(), kind: Item::Icon(icon), act };
    let job = |a: Action, suffix: &str| Job { action: a, suffix: suffix.into(), ..base_job() };
    let run = |j: Job, label: &'static str| Act::Run(Box::new(j), label);
    let side = |name: &str, items| Side { name: name.into(), items, formats: false };
    let times = |n: &str| if many { format!("{n} \u{D7}{}", files.len()) } else { n.into() };

    // Converter: formatos (só para imagens, paletas e fontes) e ZIP (qualquer arquivo)
    let mut s = vec![];
    if k & (IMAGE | PALETTE | FONT) != 0 {
        let (vector, all_cdr) = (all(&vec_conv::is_input) && vec_conv::available(), all(&cdr::is_cdr));
        for f in [Format::Png, Format::Jpg, Format::Pdf, Format::Webp, Format::Tiff, Format::Svg, Format::Eps] {
            if f == Format::Eps && !vector || f == Format::Svg && !vector && !all_cdr { continue; } // EPS: motor Inkscape (Vizu Ultra); SVG: CorelDRAW já sai sem ele
            let (icon, label) = if f == Format::Pdf { ('\u{E8A5}', times("PDF")) } else { ('\u{E91B}', f.name().into()) };
            s.push(slice(&label, icon, Act::RunFormat(Box::new(Job { format: f, ..base_job() }))));
        }
    }
    if all(&office::is_office_doc) { s.push(slice(&times("PDF"), '\u{E8A5}', run(job(Action::OfficePdf, ""), t("Convertendo para PDF", "Converting to PDF", "Convirtiendo a PDF")))); }
    if all(&|p| ext_of(p) == ".pdf") { s.push(slice("PPT", '\u{E786}', run(job(Action::PdfPptx, ""), t("Convertendo para PowerPoint", "Converting to PowerPoint", "Convirtiendo a PowerPoint")))); }
    s.push(slice("ZIP", '\u{E7B8}', Act::Zip));
    let mut sides = vec![Side { name: t("Converter", "Convert", "Convertir").into(), items: s, formats: true }];

    if k & IMAGE != 0 {
        let edit = |suffix: &str, set: &dyn Fn(&mut Job)| { let mut j = job(Action::EditSame, suffix); set(&mut j); j };
        let mut s = vec![slice(t("Redimensionar", "Resize", "Redimensionar"), '\u{E740}', Act::Resize), slice(t("Recortar", "Crop", "Recortar"), '\u{E7A8}', Act::Crop)];
        s.push(slice(t("Girar 90°", "Rotate 90°", "Girar 90°"), '\u{E7AD}', run(edit(t("(girado)", "(rotated)", "(girado)"), &|j| j.edit.rotate = 90), t("Girando", "Rotating", "Girando"))));
        s.push(slice(t("Espelhar", "Mirror", "Espejar"), '\u{E8AB}', run(edit(t("(espelhado)", "(mirrored)", "(espejado)"), &|j| j.edit.flip_h = true), t("Espelhando", "Mirroring", "Espejando"))));
        s.push(slice(t("Tons de cinza", "Grayscale", "Escala de grises"), '\u{E790}', run(edit(t("(cinza)", "(grayscale)", "(gris)"), &|j| j.edit.gray = true), t("Convertendo para cinza", "Converting to grayscale", "Convirtiendo a grises"))));
        s.push(slice(t("Sem metadados", "Strip metadata", "Sin metadatos"), '\u{E72E}', run(edit(t("(sem metadados)", "(no metadata)", "(sin metadatos)"), &|_| ()), t("Removendo metadados", "Removing metadata", "Quitando metadatos"))));
        sides.push(side(t("Ferramentas", "Tools", "Herramientas"), s));
    }
    if k & PDF != 0 {
        let mut s = vec![];
        if many { s.push(slice(t("Juntar", "Merge", "Unir"), '\u{E8F1}', run(Job { format: Format::Pdf, ..base_job() }, t("Juntando PDFs", "Merging PDFs", "Uniendo PDFs")))); }
        s.push(slice(t("Dividir", "Split", "Dividir"), '\u{E8C6}', run(job(Action::PdfSplit, ""), t("Dividindo PDF", "Splitting PDF", "Dividiendo PDF"))));
        s.push(slice(t("Páginas…", "Pages…", "Páginas…"), '\u{E7C3}', Act::Pages));
        s.push(slice(t("Comprimir", "Compress", "Comprimir"), '\u{E7B8}', run(job(Action::PdfCompress, t("(comprimido)", "(compressed)", "(comprimido)")), t("Comprimindo PDF", "Compressing PDF", "Comprimiendo PDF"))));
        sides.push(side("PDF", s));
    }
    if k & (PSD | PALETTE | FONT) != 0 {
        let mut s = vec![];
        if k & PSD != 0 { s.push(slice(t("Camadas", "Layers", "Capas"), '\u{E81E}', run(job(Action::PsdLayers, t("- camadas", "- layers", "- capas")), t("Exportando camadas", "Exporting layers", "Exportando capas")))); }
        if k & PALETTE != 0 {
            s.push(slice(t("Folha de cores", "Color sheet", "Hoja de colores"), '\u{E790}', run(job(Action::PaletteSheet, t("(folha)", "(sheet)", "(hoja)")), t("Gerando folha de cores", "Building color sheet", "Generando hoja de colores"))));
            s.push(slice("HEX / CSS", '\u{E943}', run(job(Action::PaletteText, ""), t("Gerando lista de cores", "Building color list", "Generando lista de colores"))));
            s.push(slice("ASE ⇄ ACO", '\u{E8AB}', run(job(Action::PaletteSwap, ""), t("Convertendo paleta", "Converting palette", "Convirtiendo paleta"))));
        }
        if k & FONT != 0 { s.push(slice(t("Folha da fonte", "Font specimen", "Muestra de fuente"), '\u{E8D2}', run(job(Action::FontSheet, t("(amostra)", "(specimen)", "(muestra)")), t("Gerando amostra", "Building specimen", "Generando muestra")))); }
        sides.push(side("Extras", s));
    }
    sides
}
fn act(a: Act) {
    match a {
        Act::Run(j, label) => batches::start_one(batches::files(), *j, label),
        Act::RunFormat(j) => { let label = format!("{}{}", t("Convertendo para ", "Converting to ", "Convirtiendo a "), j.format.name()); batches::start_one(batches::files(), *j, &label) }
        Act::Zip => app::show(zip::start(batches::files())),
        Act::Resize => app::show(dialogs::open_resize()),
        Act::Crop => app::show(crop::open()),
        Act::Pages => app::show(dialogs::open_pages()),
        Act::Define(i) => define(i),
        Act::Launch(p) => launch(&p),
    }
}

// ---------- abrir, desenhar e fechar ----------
/// Alt segurado: usa a seleção de app::file_list(); sem seleção, os atalhos de programas (ShowAltPopup).
pub fn show() -> Res<()> {
    let list = app::file_list();
    let files = list.map_or(vec![], |l| explorer::selected_in_order(l).unwrap_or_default());
    batches::set_files(files.clone());
    let launch = files.is_empty(); // nada selecionado: atalhos de programas
    let sides = if launch { launcher() } else { build(&files) };
    hotkeys::log(&format!("alt: {} arquivo(s) selecionado(s), menu de {} com {} lado(s)", files.len(), if launch { "atalhos" } else { "converter" }, sides.len()));
    let dpi = match list.map_or(0, |l| unsafe { GetDpiForWindow(l) }) { 0 => 96, d => d };
    let (h, size) = with(|r| {
        if launch || r.side >= sides.len() { r.side = 0; }
        (r.sides, r.launch, r.scale) = (sides, launch, dpi as f32 / 96.0);
        (r.hot, r.alpha, r.shown, r.hot_at, r.closing) = (-2, 0, anim_ms(), 0.0, false);
        (r.wnd, (SIZE * r.scale) as i32)
    });
    let at = win::cursor();
    let wa = win::monitor_info(unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) }).rcWork;
    win::kill_timer(h, T_CLOSE);
    place(h, (at.x - size / 2).min(wa.right - size).max(wa.left), (at.y - size / 2).min(wa.bottom - size).max(wa.top), size);
    win::timer(h, T_OPEN, 15); // aparece suavemente
    Ok(())
}
/// "/ring": o menu no cursor para batches::files().
pub fn show_files() -> Res<()> {
    let sides = build(&batches::files());
    let (h, size) = with(|r| {
        if r.side >= sides.len() { r.side = 0; }
        (r.sides, r.launch, r.scale, r.alpha) = (sides, false, unsafe { GetDpiForSystem() } as f32 / 96.0, 255);
        (r.wnd, (SIZE * r.scale) as i32)
    });
    let at = win::cursor();
    place(h, at.x - size / 2, at.y - size / 2, size);
    Ok(())
}
fn place(h: HWND, x: i32, y: i32, size: i32) {
    unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, size, size, SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    render();
}
pub fn hide() {
    let h = with(|r| { r.hot = -2; r.wnd });
    if h.is_invalid() || !win::visible(h) || with(|r| std::mem::replace(&mut r.closing, true)) { return; }
    with(|r| r.close_at = anim_ms()); // some com fade e leve escala; a janela é escondida no fim
    win::kill_timer(h, T_OPEN);
    win::kill_timer(h, T_HOT);
    win::timer(h, T_CLOSE, 16);
}
/// Aberto (e não fechando)? Some(true) = menu de atalhos, Some(false) = converter (inspeção).
pub fn open_kind() -> Option<bool> { let (h, closing, launch) = with(|r| (r.wnd, r.closing, r.launch)); (!h.is_invalid() && !closing && win::visible(h)).then_some(launch) }
fn since(at: f64, ms: f64) -> f32 { ((anim_ms() - at) / ms).min(1.0) as f32 }
impl Ring {
    fn picture(&self, th: &Theme) -> Res<Dib> {
        let zoom = if reduced_motion() { 1.0 } else if self.closing { 1.0 - 0.04 * ease_in_out(since(self.close_at, 120.0)) } else { 0.92 + 0.08 * ease_out(since(self.shown, 180.0)) };
        draw::picture(&Look { sides: &self.sides, side: self.side, hot: self.hot, launch: self.launch, files: batches::files().len(), s: self.scale, zoom, hot_k: ease_out(since(self.hot_at, 150.0)) }, th)
    }
    /// Fatia no ponto; -1 = centro (troca de lado), -2 = fora.
    fn hit(&self, p: POINT) -> i32 {
        let (s, c) = (self.scale, (SIZE * self.scale).floor() / 2.0);
        let (dx, dy) = (p.x as f32 - c, p.y as f32 - c);
        let r = (dx * dx + dy * dy).sqrt();
        if r < (INNER - 4.0) * s { return -1; }
        let n = self.sides.get(self.side).map_or(0, |x| x.items.len());
        if r > (OUTER + 6.0) * s || n == 0 { return -2; }
        let step = 2.0 * PI / n as f32;
        ((dy.atan2(dx) + PI / 2.0 + step / 2.0).rem_euclid(2.0 * PI) / step) as i32 % n as i32 // 0 = item no topo
    }
}
fn render() {
    let th = app::theme();
    let Some((h, alpha, pic)) = with(|r| (!r.wnd.is_invalid() && !r.sides.is_empty()).then(|| (r.wnd, r.alpha, r.picture(&th)))) else { return };
    match pic {
        Ok(d) => { let w = win::window_rect(h); win::present(h, &d, w.left, w.top, alpha); }
        Err(e) => vizu_core::diag::log(&format!("menu do Alt: {e}")),
    }
}
/// O anel de verdade para o tutorial: tema Classic, com um PSD escolhido e a primeira fatia acesa. Não mexe no menu aberto.
pub fn sample(scale: f32) -> Res<Dib> {
    let sides = build(&[PathBuf::from(r"C:\campanha_verao.psd")]);
    draw::picture(&Look { sides: &sides, side: 0, hot: 0, launch: false, files: 1, s: scale.max(1.0), zoom: 1.0, hot_k: 1.0 }, &make_theme(ThemeMode::Classic, false))
}

struct Alt;
impl Window for Alt {
    const CLASS: PCWSTR = w!("VizuAlt");
    fn message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_NCHITTEST => { // fora do disco, os cliques passam para o que está atrás
                let mut p = win::point(lp);
                unsafe { let _ = ScreenToClient(h, &mut p); }
                return Some(LRESULT(if with(|r| r.hit(p)) == -2 { HTTRANSPARENT as isize } else { HTCLIENT as isize }));
            }
            WM_TIMER => {
                let done = with(|r| match wp.0 {
                    T_HOT => anim_ms() - r.hot_at > 160.0,
                    T_CLOSE => { let u = since(r.close_at, 120.0); r.alpha = (255.0 * (1.0 - u)) as u8; r.closing = u < 1.0; !r.closing }
                    _ => { r.alpha = (255.0 * ease_out(since(r.shown, if reduced_motion() { 150.0 } else { 180.0 }))) as u8; r.alpha == 255 }
                });
                if done { win::kill_timer(h, wp.0); }
                if done && wp.0 == T_CLOSE { unsafe { let _ = ShowWindow(h, SW_HIDE); } } else { render(); }
            }
            WM_MOUSEMOVE => {
                let changed = with(|r| { let hot = r.hit(win::point(lp)); let new = hot != r.hot && !r.closing; if new { (r.hot, r.hot_at) = (hot, anim_ms()); } new });
                if changed { render(); win::timer(h, T_HOT, 16); } // a fatia nova acende em ~150 ms
                unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }); }
            }
            WM_SETCURSOR => { win::set_cursor(if with(|r| r.hot) >= -1 { IDC_HAND } else { IDC_ARROW }); return Some(LRESULT(1)); }
            WM_MOUSEWHEEL => turn((wp.0 >> 16) as i16 >= 0), // roda do mouse: troca de lado
            WM_MOUSELEAVE => {
                with(|r| r.hot = -2);
                if unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } >= 0 { hide(); } else { render(); } // soltou o Alt e saiu de cima: some
            }
            WM_LBUTTONUP => {
                let (hit, chosen) = with(|r| { let hit = r.hit(win::point(lp)); (hit, r.sides.get(r.side).and_then(|s| s.items.get(hit.max(0) as usize)).filter(|_| hit >= 0).map(|i| i.act.clone())) });
                if hit == -1 { with(|r| if r.sides.len() > 1 { r.side = (r.side + 1) % r.sides.len(); }); render(); }
                if let Some(a) = chosen { hide(); act(a); }
            }
            WM_RBUTTONUP => { // atalhos: botão direito num espaço já definido troca o programa
                let slot = with(|r| { let hit = r.hit(win::point(lp)); (r.launch && hit >= 0).then_some(hit as usize) });
                hide();
                if let Some(i) = slot { define(i); }
            }
            _ => return None,
        }
        HANDLED
    }
}
fn turn(back: bool) {
    if !with(|r| { let n = r.sides.len(); if n > 1 { r.side = (r.side + if back { n - 1 } else { 1 }) % n; r.hot = -2; } n > 1 }) { return; }
    render();
}

#[cfg(test)]
mod tests {
    use super::*;
    use vizu_core::{i18n, testutil::IsolatedRegistry};
    fn labels(files: &[&str]) -> Vec<String> {
        build(&files.iter().map(PathBuf::from).collect::<Vec<_>>()).iter().map(|s| format!("{}: {}", s.name, s.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>().join(" "))).collect()
    }
    #[test]
    fn lados_conforme_a_selecao() {
        let _r = IsolatedRegistry::new();
        i18n::set_override(Some(i18n::Lang::Pt));
        const TOOLS: &str = "Ferramentas: Redimensionar Recortar Girar 90° Espelhar Tons de cinza Sem metadados";
        assert_eq!(labels(&["a.jpg"]), ["Converter: PNG JPG PDF WEBP TIFF ZIP", TOOLS]);
        assert_eq!(labels(&["a.pdf", "b.pdf"]), ["Converter: PNG JPG PDF ×2 WEBP TIFF PPT ZIP", TOOLS, "PDF: Juntar Dividir Páginas… Comprimir"]);
        assert_eq!(labels(&["a.psd"])[2], "Extras: Camadas");
        assert_eq!(labels(&["a.ase"]), ["Converter: PNG JPG PDF WEBP TIFF ZIP", "Extras: Folha de cores HEX / CSS ASE ⇄ ACO"]);
        assert_eq!(labels(&["a.docx"]), ["Converter: PDF ZIP"]);
        assert_eq!(labels(&["a.txt"]), ["Converter: ZIP"]);
        assert_eq!(labels(&["a.cdr"])[0], "Converter: PNG JPG PDF WEBP TIFF SVG ZIP"); // SVG sem o Inkscape; EPS só com ele
        reg::write_str("RingApp1", r"C:\nao\existe.exe");
        reg::write_str("RingApp2", &std::env::current_exe().unwrap().to_string_lossy());
        let s = &launcher()[0].items;
        assert!(s.len() == 8 && matches!(s[1].act, Act::Define(1)) && matches!(s[2].act, Act::Launch(_)));
    }
    #[test]
    fn fatias_e_desenho() {
        let _com = vizu_core::win::Com::sta();
        let r = Ring { sides: build(&["a.jpg".into()]), scale: 1.0, ..Default::default() }; // 6 fatias
        let at = |x, y| r.hit(POINT { x, y });
        assert_eq!([at(200, 200), at(200, 80), at(300, 140), at(200, 320), at(100, 140), at(5, 5), at(200, 10)], [-1, 0, 1, 3, 5, -2, -2]);
        let d = sample(1.0).unwrap();
        let px = |x: usize, y: usize| { let p = &d.pixels()[(y * 400 + x) * 4..][..4]; [p[2], p[1], p[0], p[3]] };
        assert_eq!((d.w, px(0, 0)[3]), (400, 0));
        let ([r, g, b, a], [r2, g2, b2, _]) = (px(200, 45), px(200, 355));
        assert!(a == 255 && r > 245 && g.abs_diff(102) < 8 && b.abs_diff(51) < 8, "fatia ativa: {r} {g} {b} {a}");
        assert!(r2.abs_diff(74) < 8 && g2.abs_diff(79) < 8 && b2.abs_diff(87) < 8, "disco: {r2} {g2} {b2}");
    }
    /// Cada fatia que converte, com arquivos de verdade: sai arquivo novo e o original fica igual.
    #[test]
    fn fatias_convertem() {
        let _r = IsolatedRegistry::new();
        i18n::set_override(Some(i18n::Lang::Pt));
        let _com = vizu_core::win::Com::sta();
        let dir = std::env::temp_dir().join("vizu-roda");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, data, slices) in [
            ("ação.png", &include_bytes!("../../../../jogo/tobias.png")[..], 9), ("b.cdr", include_bytes!("../../../../tests/fixtures/fdo65220-2.cdr"), 10), ("c.otf", include_bytes!("../../../../fonts/Inter-400.otf"), 6),
        ] {
            let f = dir.join(name);
            std::fs::write(&f, data).unwrap();
            let mut ran = 0;
            for i in build(&[f.clone()]).into_iter().flat_map(|s| s.items) {
                let (Act::Run(j, _) | Act::RunFormat(j)) = i.act else { continue };
                let o = vizu_core::jobs::run(&[f.clone()], &j, &mut |_, _| ());
                assert!(o.failed == 0 && !o.outputs.is_empty() && o.outputs.iter().all(|p| p != &f && p.metadata().is_ok_and(|m| m.len() > 0)), "{name} {}: {o:?}", i.label);
                ran += 1;
            }
            assert_eq!(ran, slices, "{name}");
            assert_eq!(std::fs::read(&f).unwrap(), data);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
