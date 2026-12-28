// inspect.rs - Configurações › Sistema › Avançado › "Inspeção do Vizu".
// Testa de verdade o Espaço (prévia), o Alt com arquivo selecionado (converter), o Alt sem seleção (atalhos) e as miniaturas
// de uma pasta escolhida. Gera um relatório em Markdown com um bloco JSON e abre um e-mail pronto para o suporte.
// O relatório sai sempre em português: quem lê é o suporte.
use crate::{ai_battery, app, autostart, clock, diagnose, explorer, hotkeys, msg, ocr_ui::{cut, url_encode}, presets, preview, radial, rain, self_test, settings::{self, ring_app, RING_APPS}, toast, win};
use std::{cell::RefCell, fmt::Write, fs, path::{Path, PathBuf}, time::Instant};
use vizu_core::{convert, diag, dib::Dib, error::{Error, Res}, formats, i18n::{current, t, Lang}, config::{cfg, lite}, jobs::{self, Job}, ocr, ops::Format, reg::{edition, read_str, str_at, Edition}, text::{data_path, ext_of, hp, hs, name_of, path_from_wide, temp_dir}, win::{now_ms, open_stream}, VERSION};
use windows::{core::{s, w, PWSTR}, Win32::{Foundation::*, Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS}, System::{Com::*, LibraryLoader::*, Registry::HKEY_CLASSES_ROOT, SystemInformation::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}}};

const SUPPORT: &str = "thiago.art@live.com";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Verdict { Ok, Fail, Skipped }
use Verdict::*;
struct Check { id: &'static str, result: Verdict, detail: String }
/// `white`: % de pixels brancos; -1 = não deu para ler.
struct Thumb { file: String, handler: String, ours: bool, preview_only: bool, hr: u32, white: i32, shell_white: i32, ms: u128, note: String }
#[derive(Default)]
struct State {
    running: bool, step: u32, at: f64, explorer: Option<HWND>, dir: PathBuf, file: PathBuf,
    checks: Vec<Check>, env: Vec<(&'static str, String)>, keylog: String,
}
thread_local! { static ME: RefCell<State> = RefCell::default(); }
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R { ME.with_borrow_mut(f) }
fn add(id: &'static str, result: Verdict, detail: impl Into<String>) { let detail = detail.into(); with(|s| s.checks.push(Check { id, result, detail })); }
fn verdict(ok: bool) -> Verdict { if ok { Ok } else { Fail } }
fn yes(b: bool) -> &'static str { if b { "sim" } else { "NÃO" } }
fn next(step: u32) { with(|s| (s.step, s.at) = (step, now_ms())); }
fn title() -> &'static str { t("Inspeção do Vizu", "Vizu inspection", "Inspección de Vizu") }

fn key(vk: VIRTUAL_KEY, up: bool) {
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32); }
}
/// Solta o Alt sem ativar o menu do Explorer: uma tecla neutra (F24) no meio cancela a ativação.
fn alt_up() { key(VK_F24, false); key(VK_F24, true); key(VK_MENU, true); }

fn white(d: &Dib) -> i32 {
    let p = d.pixels();
    let n = p.chunks_exact(4).filter(|p| p[0] > 250 && p[1] > 250 && p[2] > 250).count();
    (n * 100 / (p.len() / 4).max(1)) as i32
}
fn hresult(e: &Error) -> u32 { match e { Error::Win(e) => e.code().0 as u32, _ => E_FAIL.0 as u32 } }
/// Miniatura pelo código do Vizu, sem depender do Explorer: (resultado, % branco).
fn vizu_thumb(p: &Path) -> (u32, i32) {
    match open_stream(p).map_err(Error::from).and_then(|s| formats::render(&s, &ext_of(p), 256, 0, false)) { Result::Ok(r) => (0, white(&r.dib)), Err(e) => (hresult(&e), -1) }
}
/// Quem faz a miniatura desta extensão no Windows, e se é o Vizu.
fn handler(ext: &str) -> (String, bool) {
    let Some(id) = diagnose::thumbnailer(ext) else { return ("(nenhum)".into(), false) };
    let ours = id.eq_ignore_ascii_case(diagnose::VIZU);
    (match str_at(HKEY_CLASSES_ROOT, &format!(r"CLSID\{id}"), "", 256).filter(|n| !n.is_empty()) { Some(n) => format!("{id} ({n})"), None => id }, ours)
}
/// PSD pequeno (64x64, laranja, imagem pronta real) para os testes do Espaço e do Alt.
fn test_psd() -> Vec<u8> {
    let mut b = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x40\0\0\0\x40\0\x08\0\x03".to_vec();
    b.extend([0; 14]); // três blocos vazios e "sem compressão"
    for c in [0xFF, 0x66, 0x33] { b.extend([c; 64 * 64]); }
    b
}
fn tail(s: &str, lines: usize) -> &str { s.rmatch_indices('\n').nth(lines - 1).map_or(s, |(i, _)| &s[i + 1..]) }
fn read_tail(p: Option<PathBuf>, lines: usize) -> String { p.and_then(|p| fs::read(p).ok()).map_or(String::new(), |b| tail(&String::from_utf8_lossy(&b), lines).into()) }
fn error_log() -> String { read_tail(data_path("erros.log"), 30) }

/// Versão, Windows, opções e o que pode atrapalhar o teclado.
fn environment() -> Vec<(&'static str, String)> {
    let c = cfg();
    let on = |b| if b { "ligado" } else { "desligado" }.to_string();
    let sim = |b| if b { "sim" } else { "não" }.to_string();
    // Espaço livre? Se o Vizu não o tem agora, tenta reservar e soltar na hora.
    let space = if hotkeys::space_held() { "reservado pelo Vizu agora".into() } else {
        match unsafe { RegisterHotKey(Some(app::main_wnd()), 0x7A21, MOD_NOREPEAT, VK_SPACE.0 as u32) } {
            Result::Ok(()) => { unsafe { let _ = UnregisterHotKey(Some(app::main_wnd()), 0x7A21); } "livre".into() }
            Err(e) => format!("OCUPADO por outro programa (erro {})", e.code().0 & 0xFFFF),
        }
    };
    const RIVALS: [&str; 12] = ["QuickLook.exe", "Seer.exe", "PowerToys.Peek.UI.exe", "WinQuickLook.exe", "Icaros_Host.exe", "Explorer++.exe", "Files.exe", "dopus.exe", "XYplorer.exe", "TotalCMD64.exe", "AutoHotkey.exe", "AutoHotkey64.exe"];
    let running = vizu_core::clean::running_exes();
    let rivals: Vec<&str> = RIVALS.into_iter().filter(|r| running.contains(&r.to_lowercase())).collect();
    vec![
        ("vizu", VERSION.into()), ("edicao", if edition() == Edition::Lite { "Lite" } else { "Vizu/Ultra" }.into()), ("windows", diag::windows_version().rsplit_once('.').map_or(String::new(), |(v, b)| format!("{v} build {b}"))),
        ("idioma", match current() { Lang::Pt => "pt", Lang::En => "en", Lang::Es => "es" }.into()), ("tema", c.theme_mode.to_string()),
        ("opcao_espaco", on(c.space)), ("opcao_alt", on(c.alt)), ("atraso_alt_ms", c.alt_delay.to_string()),
        ("preset", match presets::current() { presets::Preset::Minimal => "Minimal", presets::Preset::Design => "Design", presets::Preset::Custom => "Custom" }.into()),
        ("iniciar_com_windows", sim(autostart::enabled())), ("eventos_de_foco", if hotkeys::focus_events() { "ok" } else { "falharam" }.into()), ("vizu_como_admin", sim(diagnose::elevated())),
        ("tecla_espaco", space), ("programas_que_podem_interferir", if rivals.is_empty() { "nenhum encontrado".into() } else { rivals.join(", ") }),
        ("atalhos_menu_radial_definidos", format!("{} de {RING_APPS}", (0..RING_APPS).filter(|i| !read_str(&ring_app(*i), "").is_empty()).count())),
    ]
}

// ---------- teste ao vivo ----------
/// Um passo da inspeção, chamado pelo temporizador (100 ms, na janela principal).
pub fn tick() {
    let (running, step, at) = with(|s| (s.running, s.step, s.at));
    if !running { return win::kill_timer(app::main_wnd(), msg::T_INSPECT); }
    let (ms, c) = (now_ms() - at, cfg());
    let list_ok = || yes(explorer::focused_list().is_some());
    let limit = c.alt_delay as f64 + 2500.0;
    match step {
        1 => { // esperando a janela do Explorer com o arquivo de teste em foco
            let fg = Some(unsafe { GetForegroundWindow() }).filter(|h| !h.is_invalid());
            match (explorer::focused_list(), fg.filter(|h| win::class_of(*h) != "VizuSettings")) {
                (Some(list), Some(fg)) => {
                    with(|s| s.explorer = Some(fg));
                    add("explorer_lista_em_foco", Ok, format!("janela {}, lista de arquivos reconhecida", win::class_of(fg)));
                    // o Vizu consegue ler a seleção? (Espaço e Alt dependem disso)
                    let (sel, file) = (explorer::selected(list).unwrap_or_default(), with(|s| s.file.clone()));
                    let has = sel.contains(&file);
                    add("explorer_selecao", verdict(has), format!("{} arquivo(s) selecionado(s) lido(s){} · {}", sel.len(), if has { ", inclui o de teste" } else { ", o de teste NÃO" }, explorer::probe()));
                    hotkeys::update();
                    next(2);
                }
                _ if ms > 9000.0 => {
                    add("explorer_lista_em_foco", Fail, format!("a lista de arquivos do Explorer não ficou em foco em 9 s (janela em foco: {})", fg.map_or("nenhuma".into(), win::class_of)));
                    for id in ["espaco_previa", "alt_menu_converter", "alt_menu_atalhos"] { add(id, Skipped, "não testado: o Explorer não ficou em foco"); }
                    finish();
                }
                _ => {}
            }
        }
        2 if ms >= 600.0 => { // Espaço, depois que a seleção assentou
            if !c.space { add("espaco_previa", Skipped, "não testado: \"Ver com a barra de espaço\" está desligado nas Configurações"); return next(4); }
            key(VK_SPACE, false); key(VK_SPACE, true);
            next(3);
        }
        3 if preview::is_open() => {
            add("espaco_previa", Ok, format!("a prévia abriu {} ms depois do Espaço", ms as i32));
            preview::close();
            next(4);
        }
        3 if ms > 3000.0 => {
            add("espaco_previa", Fail, format!("a prévia não abriu em 3 s; Espaço reservado pelo Vizu no momento: {}; lista em foco: {}", yes(hotkeys::space_held()), list_ok()));
            next(4);
        }
        4 if ms >= 500.0 => { // Alt com o arquivo selecionado: menu de converter
            if !c.alt {
                add("alt_menu_converter", Skipped, "não testado: o menu do Alt está desligado nas Configurações (ou edição Lite)");
                add("alt_menu_atalhos", Skipped, "não testado: menu do Alt desligado");
                return finish();
            }
            key(VK_MENU, false);
            next(5);
        }
        5 => if let Some(launch) = radial::open_kind() {
            add("alt_menu_converter", verdict(!launch), if launch { "abriu o menu de ATALHOS em vez do de converter: o Vizu não viu o arquivo selecionado".into() } else { format!("o menu de converter abriu {} ms depois de segurar Alt", ms as i32) });
            alt_up();
            radial::hide();
            next(6);
        } else if ms > limit {
            alt_up();
            add("alt_menu_converter", Fail, format!("o menu não abriu em {limit} ms segurando Alt; lista em foco: {}", list_ok()));
            next(6);
        },
        6 if ms >= 700.0 => { // Alt sem nada selecionado: menu de atalhos
            if let Some(l) = explorer::focused_list() { let _ = explorer::deselect(l); }
            next(7);
        }
        7 if ms >= 500.0 => { key(VK_MENU, false); next(8); }
        8 => if let Some(launch) = radial::open_kind() {
            add("alt_menu_atalhos", verdict(launch), if launch { format!("o menu de atalhos abriu {} ms depois de segurar Alt", ms as i32) } else { "abriu o menu de CONVERTER, mas nada estava selecionado".into() });
            alt_up();
            radial::hide();
            finish();
        } else if ms > limit {
            alt_up();
            add("alt_menu_atalhos", Fail, format!("o menu de atalhos não abriu segurando Alt sem seleção; lista em foco: {}", list_ok()));
            finish();
        },
        _ => {}
    }
}
/// Fim do teste ao vivo: fecha o Explorer de teste e passa às miniaturas.
fn finish() {
    win::kill_timer(app::main_wnd(), msg::T_INSPECT);
    let log = read_tail(Some(hotkeys::log_path()), 25);
    let e = with(|s| { (s.keylog, s.step) = (log, 0); s.explorer.take() });
    if let Some(e) = e.filter(|e| unsafe { IsWindow(Some(*e)) }.as_bool() && win::class_of(*e) == "CabinetWClass") { unsafe { let _ = PostMessageW(Some(e), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
    functional();
    report();
}
fn select_in_explorer(p: &Path) { win::open("explorer.exe", &format!("/select,\"{}\"", p.display())); }

pub fn start() -> Res<()> {
    if with(|s| s.running) { return Result::Ok(()); }
    let ask = t("A inspeção vai:\n\n1. Abrir uma pasta de teste no Explorer e simular o Espaço e o Alt (uns 10 segundos). Não mexa no mouse nem no teclado nesse tempo.\n2. Pedir uma pasta para conferir as miniaturas (escolha a pasta onde elas aparecem em branco).\n3. Gerar um relatório e abrir um e-mail pronto para o suporte. Você confere e decide se envia.\n\nO relatório leva os nomes dos arquivos da pasta escolhida.",
        "The inspection will:\n\n1. Open a test folder in Explorer and simulate Space and Alt (about 10 seconds). Don't touch the mouse or keyboard meanwhile.\n2. Ask for a folder to check thumbnails (pick the one where they show up blank).\n3. Create a report and open an e-mail ready for support. You review it and decide whether to send.\n\nThe report includes the file names of the chosen folder.",
        "La inspección va a:\n\n1. Abrir una carpeta de prueba en el Explorador y simular Espacio y Alt (unos 10 segundos). No toques el mouse ni el teclado mientras tanto.\n2. Pedir una carpeta para revisar las miniaturas (elige la carpeta donde salen en blanco).\n3. Crear un informe y abrir un correo listo para soporte. Tú lo revisas y decides si lo envías.\n\nEl informe incluye los nombres de los archivos de la carpeta elegida.");
    if unsafe { MessageBoxW(settings::window(), &hs(ask), &hs(title()), MB_OKCANCEL | MB_ICONINFORMATION) } != IDOK { return Result::Ok(()); }
    let (env, dir) = (environment(), temp_dir().join("VizuInspecao"));
    let file = dir.join("teste-vizu.psd");
    with(|s| *s = State { running: true, env, dir: dir.clone(), file: file.clone(), ..Default::default() });
    if let Some(w) = settings::window() { unsafe { let _ = DestroyWindow(w); } } // não pode ficar na frente do Explorer
    let _ = fs::create_dir(&dir);
    if let Err(e) = fs::write(&file, test_psd()) {
        add("arquivo_de_teste", Fail, format!("não deu para criar {}: {e}", file.display()));
        finish();
        return Result::Ok(());
    }
    let (hr, wp) = vizu_thumb(&file);
    add("leitor_psd_do_vizu", verdict(hr == 0 && wp < 50), format!("PSD de teste: resultado 0x{hr:08X}, pixels brancos {wp}%"));
    select_in_explorer(&file);
    next(1);
    win::timer(app::main_wnd(), msg::T_INSPECT, 100);
    Result::Ok(())
}

// ---------- miniaturas ----------
/// Compara a miniatura do Vizu com a que o Explorer entrega (inclui o cache do Windows).
fn scan_folder(dir: &Path) -> Vec<Thumb> {
    use std::os::windows::fs::MetadataExt;
    let files = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Some((e.path(), e.metadata().ok()?))).filter(|(p, m)| !m.is_dir() && formats::handles(&ext_of(p)));
    files.take(300).map(|(p, m)| {
        let ext = ext_of(&p);
        let ((handler, ours), preview_only) = (handler(&ext), formats::in_list(&ext, formats::PREVIEW_ONLY));
        let mut note = String::new();
        if preview_only { note = "o Vizu só faz o painel e a prévia deste tipo; a miniatura é do Windows ou de outro programa".into(); } else if !ours && handler.contains("CDR Thumbnail") { note = "miniatura do próprio CorelDRAW instalado".into(); }
        if m.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS).0 != 0 { note = "arquivo só na nuvem (não baixado)".into(); }
        let t0 = Instant::now();
        let (hr, w) = vizu_thumb(&p);
        if let Result::Ok(s) = open_stream(&p) {
            if let Result::Ok(h) = formats::read_psd_header(&s) {
                note = format!("{} {}x{}, {} bits, modo {}, {} canais, imagem pronta real: {}", if h.psb { "PSB" } else { "PSD" }, h.w, h.h, h.depth, h.mode, h.channels, yes(formats::psd_has_real_composite(&s).unwrap_or(false)));
            }
        }
        let ms = t0.elapsed().as_millis();
        Thumb { file: name_of(&p), handler, ours, preview_only, hr, white: w, shell_white: convert::shell_thumb(&p).map_or(-1, |d| white(&d)), ms, note }
    }).collect()
}
fn pick_folder() -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetOptions(d.GetOptions().unwrap_or_default() | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        let _ = d.SetTitle(&hs(t("Pasta para conferir as miniaturas (ou Cancelar para pular)", "Folder to check thumbnails (or Cancel to skip)", "Carpeta para revisar miniaturas (o Cancelar para omitir)")));
        let _ = SetForegroundWindow(app::main_wnd());
        d.Show(None).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = path_from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Some(r)
    }
}

// ---------- relatório ----------
/// Testes de função que não precisam de clique (no fim da inspeção). Nada é apagado fora da pasta de teste.
fn functional() {
    let st = self_test::run(); // desenho, registro, versão e fonte (o mesmo da abertura)
    add("autoteste", verdict(!st.contains("FALHOU")), st);
    let (dir, file) = with(|s| (s.dir.clone(), s.file.clone()));
    // conversões a partir do PSD de teste; as saídas são apagadas em seguida
    if edition() == Edition::Lite { add("conversoes", Skipped, "não testado: edição Lite não converte"); } else if !file.exists() { add("conversoes", Skipped, "não testado: arquivo de teste ausente"); } else {
        let (mut ok, mut bad) = (String::new(), String::new());
        for f in [Format::Png, Format::Jpg, Format::Pdf, Format::Webp] {
            let r = jobs::run(std::slice::from_ref(&file), &Job { format: f, suffix: "(inspecao)".into(), ..Default::default() }, &mut |_, _| {});
            let good = r.failed == 0 && !r.outputs.is_empty() && r.outputs.iter().all(|o| o.metadata().is_ok_and(|m| m.len() > 0));
            for o in r.outputs.iter().filter(|o| o.starts_with(&dir)) { let _ = fs::remove_file(o); } // só dentro da pasta de teste
            let out = if good { &mut ok } else { &mut bad };
            *out += f.name();
            if let Some(e) = r.errors.first().filter(|_| !good) { let _ = write!(out, " ({e})"); }
            out.push(' ');
        }
        add("conversoes", verdict(bad.is_empty()), if bad.is_empty() { format!("funcionaram: {ok}") } else { format!("falharam: {bad}· funcionaram: {}", if ok.is_empty() { "nenhuma" } else { &ok }) });
    }
    add("motor_vetorial", Skipped, if edition() == Edition::Ultra { "edição Ultra: CDR → SVG/EPS pelo motor instalado" } else { "edição sem SVG/EPS vetorial (CDR → PDF/PNG pelo leitor próprio)" });
    let k = clock::opts();
    if !k.ocr { add("ocr", Skipped, "não testado: OCR desligado nas Configurações"); } else {
        let langs = ocr::languages().unwrap_or_default();
        add("ocr", verdict(!langs.is_empty()), if langs.is_empty() { "o Windows não tem nenhum idioma de OCR instalado (Configurações do Windows › Idioma › recursos de idioma)".into() } else { format!("idiomas: {}", langs.join(", ")) });
    }
    // caixa do relógio e botões
    let buttons = [(k.theft_on, "roubo "), (k.pomo_on, "pomodoro "), (k.chat, "app "), (k.clean, "limpeza "), (k.ocr && k.ocr_btn, "ocr ")];
    let (want, has) = (k.time || buttons.iter().any(|b| b.0), clock::window().is_some_and(win::visible));
    if lite() { add("caixa_relogio", Skipped, "edição Lite: sem relógio"); } else {
        let names: String = buttons.iter().filter(|b| b.0).map(|b| b.1).collect();
        let why = if want == has { "" } else if has { "; a caixa aparece mas devia estar fechada" } else { "; a caixa devia aparecer e NÃO está na tela" };
        add("caixa_relogio", verdict(want == has), format!("hora {}; botões: {names}{why}; tamanho {}%", if k.time { "ligada" } else { "desligada" }, k.scale_pct));
    }
    // chuva no fundo
    if !cfg().rain_enabled { add("chuva", Skipped, "desligada nas Configurações"); } else if !rain::should_run() { add("chuva", Skipped, "ligada, mas o tema atual não tem chuva (só Classic e Crispy)"); } else {
        let s = rain::status();
        add("chuva", verdict(s.is_some()), s.map_or("devia estar rodando e NÃO está (veja o erros.log)".into(), |s| format!("rodando na camada {}; {} quadros desenhados; {}", if s.progman { "Progman (Windows 11 24H2+)" } else { "WorkerW" }, s.frames,
            if s.paused.is_empty() { "andando".into() } else { format!("PAUSADA agora: {}", s.paused) })));
    }
    add("relatorios", Skipped, if diag::consent() { "envio ligado" } else { "envio desligado pelo usuário" });
}
fn mark(v: Verdict) -> &'static str { match v { Ok => "OK", Fail => "FALHOU", Skipped => "NÃO TESTADO" } }
struct Extra { stamp: String, folder: String, foreign: String, periph: String, errors: String }
fn markdown(s: &State, thumbs: &[Thumb], x: &Extra) -> String {
    let mut o = format!("# Relatório de inspeção do Vizu\n\nGerado em {} pelo botão Configurações › Sistema › Avançado › Inspeção do Vizu.\n\n\
        Para quem for ler (pessoa, Claude ou Codex): o Vizu é um programa Win32/Direct2D (repositório thiagohcrispim-web/vizu). \
        O Espaço abre a prévia quando a lista de arquivos do Explorer está em foco (RegisterHotKey só nesse momento); \
        o Alt segurado abre o menu radial: com arquivo selecionado, converter; sem seleção, atalhos de programas. \
        As miniaturas vêm do DesignThumbs.dll (CLSID {}) registrado em HKCU\\Software\\Classes\\<ext>\\ShellEx. \
        Os dados completos estão no bloco JSON no fim.\n\n## Resultado\n\n| Teste | Resultado | Detalhe |\n|---|---|---|\n", x.stamp, diagnose::VIZU);
    for c in &s.checks { let _ = writeln!(o, "| {} | {} | {} |", c.id, mark(c.result), c.detail); }
    o += "\n## Ambiente\n\n";
    for (k, v) in &s.env { let _ = writeln!(o, "- **{k}**: {v}"); }
    let _ = writeln!(o, "\n## Geradores de miniatura que não são do Vizu\n\n{}", if x.foreign.is_empty() { "Nenhum: todas as extensões usam o Vizu." } else { &x.foreign });
    if !thumbs.is_empty() {
        let _ = write!(o, "\n## Miniaturas da pasta escolhida\n\nPasta: `{}`\n\n| Arquivo | Gerador é do Vizu | Vizu (resultado, % branco, ms) | Explorer (% branco) | Observação |\n|---|---|---|---|---|\n", x.folder);
        for t in thumbs {
            let (by, shell) = (if t.ours { "sim".into() } else { format!("NÃO: {}", t.handler) }, if t.shell_white < 0 { "sem miniatura".into() } else { format!("{}%", t.shell_white) });
            let _ = writeln!(o, "| {} | {by} | 0x{:08X}, {}%, {} | {shell} | {} |", t.file, t.hr, t.white, t.ms, t.note);
        }
        o += "\nLeitura: Vizu bom e Explorer em branco = miniatura antiga no cache do Windows (rodar a Limpeza com \"Miniaturas do Windows\") ou outro gerador de miniaturas; Vizu em branco também = o próprio arquivo não traz imagem utilizável ou falta suporte no leitor.\n";
    }
    let _ = write!(o, "\n## Periféricos (bateria)\n\nAparelhos HID presentes, para ampliar a leitura de bateria do widget. Página FF00 ou maior = protocolo próprio da marca.\n\n{}\
        \n## Registro do teclado (últimas linhas de %TEMP%\\Vizu-teclado.log)\n\n```\n{}\n```\n\
        \n## Registro de erros (últimas linhas de %LOCALAPPDATA%\\DesignThumbs\\erros.log)\n\n```\n{}\n```\n\n## Dados (JSON)\n\n```json\n{}```\n", x.periph, s.keylog, x.errors, json(s, thumbs, x));
    o
}
fn json(s: &State, thumbs: &[Thumb], x: &Extra) -> String {
    let j = diag::json;
    let list = |v: Vec<String>| v.iter().enumerate().map(|(i, l)| format!("{}\n    {l}", if i > 0 { "," } else { "" })).collect::<String>();
    format!("{{\n  \"report\": \"vizu-inspection\",\n  \"version\": 1,\n  \"generated\": {},\n  \"environment\": {{{}}},\n  \"checks\": [{}\n  ],\n  \"foreign_thumbnail_handlers\": {},\n  \"thumbnail_folder\": {},\n  \"thumbnails\": [{}\n  ],\n  \"peripherals\": {},\n  \"key_log\": {},\n  \"error_log\": {}\n}}\n",
        j(&x.stamp), s.env.iter().map(|(k, v)| format!("{}: {}", j(k), j(v))).collect::<Vec<_>>().join(", "),
        list(s.checks.iter().map(|c| format!("{{\"id\": \"{}\", \"result\": \"{}\", \"detail\": {}}}", c.id, match c.result { Ok => "ok", Fail => "fail", Skipped => "skipped" }, j(&c.detail))).collect()), j(&x.foreign), j(&x.folder),
        list(thumbs.iter().map(|t| format!("{{\"file\": {}, \"handler_is_vizu\": {}, \"handler\": {}, \"vizu_hresult\": \"0x{:08X}\", \"vizu_white_percent\": {}, \"vizu_ms\": {}, \"explorer_white_percent\": {}, \"note\": {}}}",
            j(&t.file), t.ours, j(&t.handler), t.hr, t.white, t.ms, t.shell_white, j(&t.note))).collect()), j(&x.periph), j(&s.keylog), j(&x.errors))
}
/// Miniaturas da pasta escolhida, relatório (Markdown com bloco JSON) e e-mail.
fn report() {
    let folder = pick_folder();
    let mut thumbs = vec![];
    if let Some(f) = &folder {
        toast::show(title(), t("Conferindo as miniaturas…", "Checking thumbnails…", "Revisando miniaturas…"), 0, toast::State::Busy);
        thumbs = scan_folder(f);
        if let Some(w) = toast::wnd() { win::timer(w, msg::T_TOAST, 1); } // some já
        let n = |f: fn(&Thumb) -> bool| thumbs.iter().filter(|t| f(t)).count();
        let (failed, blank, shell, not_ours) = (n(|t| t.hr != 0), n(|t| t.hr == 0 && t.white >= 97), n(|t| !t.preview_only && (t.shell_white >= 97 || t.shell_white < 0)), n(|t| !t.ours && !t.preview_only));
        add("miniaturas", verdict(failed + blank + shell + not_ours == 0), format!("{} arquivos; Vizu falhou em {failed}, Vizu em branco em {blank}, Explorer em branco ou sem miniatura em {shell}, gerador de miniaturas não é o do Vizu em {not_ours}", thumbs.len()));
    } else { add("miniaturas", Skipped, "não testado: nenhuma pasta escolhida"); }
    let n = unsafe { GetLocalTime() };
    let x = Extra {
        stamp: format!("{:04}-{:02}-{:02}_{:02}{:02}{:02}", n.wYear, n.wMonth, n.wDay, n.wHour, n.wMinute, n.wSecond), folder: folder.map_or(String::new(), |f| f.display().to_string()),
        foreign: formats::EXTENSIONS.iter().map(|e| (e, handler(e))).filter(|h| !h.1.1).map(|(e, h)| format!("{e} → {}", h.0)).collect::<Vec<_>>().join(", "),
        periph: ai_battery::diag_markdown().unwrap_or_else(|e| format!("(não deu para ler: {e})\n")), errors: error_log(),
    };
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Vizu\Inspecao");
    let path = dir.join(format!("vizu-inspecao-{}.md", x.stamp));
    let text = with(|s| format!("\u{FEFF}{}", markdown(s, &thumbs, &x)));
    let saved = fs::create_dir_all(&dir).and_then(|_| fs::write(&path, text));
    // limpa a pasta de teste
    let s = with(std::mem::take);
    let _ = fs::remove_file(&s.file);
    let _ = fs::remove_dir(&s.dir);
    if let Err(e) = saved { return app::show(Err(e.into())); }
    let summary: String = s.checks.iter().map(|c| format!("{}: {} - {}\r\n", c.id, mark(c.result), c.detail)).collect();
    let fails = s.checks.iter().any(|c| c.result == Fail);
    let msg = format!("{}{summary}{}{}{}", if fails { t("A inspeção encontrou problemas:\n\n", "The inspection found problems:\n\n", "La inspección encontró problemas:\n\n") } else { t("Tudo certo na inspeção:\n\n", "Everything passed:\n\n", "Todo bien en la inspección:\n\n") },
        t("\nRelatório salvo em:\n", "\nReport saved at:\n", "\nInforme guardado en:\n"), path.display(),
        t("\n\nAbrir um e-mail para o suporte com o relatório?", "\n\nOpen an e-mail to support with the report?", "\n\n¿Abrir un correo a soporte con el informe?"));
    if unsafe { MessageBoxW(None, &hs(&msg), &hs(title()), MB_YESNO | if fails { MB_ICONWARNING } else { MB_ICONINFORMATION } | MB_SETFOREGROUND) } == IDYES { mail(&path, &summary); }
}

// ---------- e-mail ----------
#[repr(C)] struct Recipient { reserved: u32, class: u32, name: PWSTR, address: PWSTR, eid_size: u32, eid: *mut core::ffi::c_void }
#[repr(C)] struct Attachment { reserved: u32, flags: u32, position: u32, path: PWSTR, name: PWSTR, kind: *mut core::ffi::c_void }
#[repr(C)] struct Message { reserved: u32, subject: PWSTR, text: PWSTR, kind: PWSTR, date: PWSTR, conversation: PWSTR, flags: u32, from: *mut Recipient, to_count: u32, to: *mut Recipient, file_count: u32, files: *mut Attachment }
/// MAPI (Outlook clássico, Thunderbird...) com o relatório anexado. A janela do e-mail abre para a pessoa conferir. false = sem programa de e-mail.
fn mapi(report: &Path, subject: &str, body: &str) -> bool {
    type Send = unsafe extern "system" fn(usize, usize, *mut Message, u32, u32) -> u32;
    let z = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (mut name, mut to, mut subject, mut body, mut path, mut file) = (z(SUPPORT), z(&format!("SMTP:{SUPPORT}")), z(subject), z(body), hp(report).to_vec(), z(&name_of(report)));
    path.push(0);
    let p = |v: &mut Vec<u16>| PWSTR(v.as_mut_ptr());
    let mut r = Recipient { reserved: 0, class: 1, name: p(&mut name), address: p(&mut to), eid_size: 0, eid: std::ptr::null_mut() };
    let mut f = Attachment { reserved: 0, flags: 0, position: u32::MAX, path: p(&mut path), name: p(&mut file), kind: std::ptr::null_mut() };
    let mut m = Message { reserved: 0, subject: p(&mut subject), text: p(&mut body), kind: PWSTR::null(), date: PWSTR::null(), conversation: PWSTR::null(), flags: 0, from: std::ptr::null_mut(), to_count: 1, to: &mut r, file_count: 1, files: &mut f };
    unsafe {
        let Result::Ok(lib) = LoadLibraryW(w!("mapi32.dll")) else { return false };
        let Some(send) = GetProcAddress(lib, s!("MAPISendMailW")) else { return false };
        let send: Send = std::mem::transmute(send);
        matches!(send(0, app::main_wnd().0 as usize, &mut m, 8 | 1, 0), 0 | 1) // MAPI_DIALOG | MAPI_LOGON_UI; enviado ou a pessoa desistiu
    }
}
fn mailto(report: &Path, subject: &str, body: &str) -> String {
    let mut b = cut(body, 1500).to_string();
    if b.len() < body.len() { b.push('…'); }
    let _ = write!(b, "{}{}", t("\r\n\r\nAnexe o arquivo: ", "\r\n\r\nAttach the file: ", "\r\n\r\nAdjunta el archivo: "), report.display());
    format!("mailto:{SUPPORT}?subject={}&body={}", url_encode(subject), url_encode(&b))
}
fn mail(report: &Path, summary: &str) {
    let subject = format!("Vizu {VERSION} - {}", t("relatório de inspeção", "inspection report", "informe de inspección"));
    let body = format!("{}{summary}", t("Relatório da inspeção do Vizu em anexo.\r\n\r\n", "Vizu inspection report attached.\r\n\r\n", "Informe de inspección de Vizu adjunto.\r\n\r\n"));
    if mapi(report, &subject, &body) { return; }
    // sem cliente MAPI: e-mail com o resumo no corpo e a pasta aberta com o relatório selecionado para anexar
    win::open(&mailto(report, &subject, &body), "");
    select_in_explorer(report);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn psd_de_teste_abre_laranja() {
        let _com = vizu_core::win::Com::sta();
        let dir = temp_dir().join(format!("vizu-insp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.psd");
        fs::write(&p, test_psd()).unwrap();
        assert_eq!(vizu_thumb(&p), (0, 0));
        let r = formats::render(&open_stream(&p).unwrap(), ".psd", 256, 0, false).unwrap();
        assert_eq!(&r.dib.pixels()[..3], [0x33, 0x66, 0xFF]);
        fs::write(&p, b"nada").unwrap();
        assert!(vizu_thumb(&p).0 != 0);
        fs::write(&p, test_psd()).unwrap();
        let t = scan_folder(&dir);
        assert!(t.len() == 1 && t[0].hr == 0 && t[0].note.contains("PSD 64x64, 8 bits, modo 3, 3 canais, imagem pronta real: sim"), "{}", t[0].note);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn fim_do_registro() { assert_eq!((tail("a\nb\nc\n", 2), tail("a\nb", 9), tail("", 3)), ("c\n", "a\nb", "")); }
    #[test]
    fn relatorio_completo() {
        let s = State { checks: vec![Check { id: "um", result: Ok, detail: "a \"b\"".into() }, Check { id: "dois", result: Fail, detail: "x".into() }], env: vec![("vizu", "1".into())], keylog: "k".into(), ..Default::default() };
        let t = [Thumb { file: "a.psd".into(), handler: "(nenhum)".into(), ours: false, preview_only: false, hr: 0x80004005, white: -1, shell_white: -1, ms: 3, note: "n".into() }];
        let m = markdown(&s, &t, &Extra { stamp: "2026".into(), folder: r"C:\x".into(), foreign: String::new(), periph: "p\n".into(), errors: "e".into() });
        for want in ["| um | OK | a \"b\" |\n| dois | FALHOU | x |", "- **vizu**: 1", "| a.psd | NÃO: (nenhum) | 0x80004005, -1%, 3 | sem miniatura | n |", "\"checks\": [\n    {\"id\": \"um\", \"result\": \"ok\", \"detail\": \"a \\\"b\\\"\"},\n    {", "\"thumbnail_folder\": \"C:\\\\x\"", "Nenhum: todas"] {
            assert!(m.contains(want), "faltou {want}\n{m}");
        }
    }
    #[test]
    fn email_curto_com_o_caminho() {
        let u = mailto(Path::new(r"C:\r.md"), "a b", &"x".repeat(5000));
        assert!(u.starts_with("mailto:") && u.contains("subject=a%20b") && u.ends_with("C%3A%5Cr.md") && u.len() < 1800);
    }
}
