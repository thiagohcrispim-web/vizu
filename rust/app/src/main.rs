// main.rs - Vizu.exe: linha de comando, instância única, ordem de abertura e laço de mensagens (wWinMain do Vizu.cpp).
// Mapa dos módulos, donos e convenções: rust/PORTING.md.
#![windows_subsystem = "windows"]
// Enquanto os módulos são portados, há função pública ainda sem quem a chame. O coordenador tira esta linha no fim.
#![allow(dead_code)]

/// Função sem retorno que ainda não existe: registra uma vez no erros.log. Com retorno, use `Err(not_ported!(...))`.
macro_rules! pending { ($name:literal) => { { let _ = vizu_core::not_ported!($name); } }; }

// base: só a base e o coordenador editam
mod app;
mod autostart;
mod batches;
mod crash;
mod global_keys;
mod mainwnd;
mod msg;
mod presets;
mod reset;
mod theme;
mod toast;
mod tray;
mod updater;
mod win;

// B: ilha e widgets
mod agenda;
mod ai_battery;
mod ai_notch;
mod clock;
mod gcal;
mod island;
mod island_files;
mod island_open;
mod music_ui;
mod wallcal;
mod widgets;

// C: painel
mod clean_ui;
mod clipboard;
mod crop;
mod dialogs;
mod inspect;
mod ocr_ui;
mod settings;
mod tutorial;

// D: Explorer
mod claude_ui;
mod diagnose;
mod explorer;
mod game;
mod hearts;
mod hotkeys;
mod installer;
mod new_menu;
mod preview;
mod radial;
mod rain;
mod record_ui;
mod self_test;
mod zip;

use vizu_core::{cmdline::{self, Command, Launch, Tool}, config::{self, cfg, lite}, diag, error::Res, i18n, text::{from_wide, hs}, ui, win::{Com, Handle}, VERSION};
use windows::{core::w, Win32::{Foundation::*, System::{Environment::GetCommandLineW, Threading::*}, UI::{HiDpi::*, Shell::PathGetArgsW, WindowsAndMessaging::*}}};

/// A linha de comando crua, sem o nome do programa (como o WinMain recebe).
fn raw_args() -> String { unsafe { from_wide(PathGetArgsW(GetCommandLineW()).as_wide()) }.trim_start().into() }
fn dpi_aware() { unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); } }
/// Avisa o Vizu que já está aberto e deixa ele vir para a frente.
fn tell_running(m: u32) -> bool {
    let Some(h) = win::find(w!("VizuWnd")) else { return false };
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); PostMessageW(Some(h), m, WPARAM(0), LPARAM(0)).is_ok() }
}
/// Código de saída de um comando que roda e termina. Erro aparece numa caixa, a não ser no modo silencioso.
fn finish(r: Res<i32>, silent: bool) -> i32 {
    r.unwrap_or_else(|e| {
        diag::log(&format!("comando falhou: {e}"));
        if !silent { unsafe { MessageBoxW(None, &hs(&e.to_string()), w!("Vizu"), MB_OK | MB_ICONWARNING); } }
        1
    })
}

fn main() {
    crash::install();
    i18n::load();
    let code = match cmdline::parse(&raw_args(), installer::running_installed()) {
        Command::ClaudeNotice => { claude_ui::hook_run(); 0 } // hook do Claude Code: nunca devolve erro
        Command::Autostart(on) => {
            let _com = Com::sta();
            autostart::set(on);
            autostart::set_start_menu(on);
            finish(new_menu::set(on && vizu_core::reg::edition() != vizu_core::reg::Edition::Lite).map(|_| 0), true) // Lite: sem Pastas Padrão no menu Novo
        }
        Command::InstallerPreview(p) => { let _com = Com::sta(); dpi_aware(); finish(installer::preview(p).map(|_| 0), false) }
        Command::Uninstall { silent } => { let _com = Com::sta(); finish(installer::uninstall(silent), silent) }
        Command::Install { silent } => { let _com = Com::sta(); finish(installer::install(silent), silent) }
        other => {
            if installer::running_installed() { installer::cleanup_old(); }
            match other {
                Command::Diagnose(f) => { let _com = Com::sta(); finish(f.map_or_else(diagnose::keys, |f| diagnose::file(&f)).map(|_| 0), false) }
                Command::NewFolders(p) => { let _com = Com::sta(); finish(new_menu::create_folders(&p).map(|_| 0), false) }
                Command::Quit => { if let Some(h) = win::find(w!("VizuWnd")) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } } 0 }
                Command::Run(l) => finish(run(l), false),
                _ => unreachable!("comandos de cima"),
            }
        }
    };
    std::process::exit(code);
}

fn run(l: Launch) -> Res<i32> {
    if l.clean && tell_running(msg::OPEN_CLEAN) { return Ok(0); }
    if let Some(old) = l.wait_pid.and_then(|p| unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, p) }.ok()).and_then(Handle::new) { // reinício: espera a instância anterior fechar
        unsafe { WaitForSingleObject(old.raw(), 8000); }
    }
    let _one = unsafe { CreateMutexW(None, true, w!("Vizu.SingleInstance")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS { tell_running(msg::OPEN_SETTINGS); return Ok(0); } // abrir de novo = abrir as configurações
    dpi_aware();
    let _com = Com::sta();
    if l.reset { reset::run(); } // antes de ler qualquer ajuste
    config::load();
    i18n::load();
    ui::d2d()?; // sem Direct2D não há o que mostrar

    mainwnd::create()?;
    radial::create()?;
    toast::create()?;
    theme::load_font();
    theme::apply(); // vidro, tema e WallEngine
    clock::load();
    wallcal::enable(cfg().cal_on && !lite());
    tutorial::at_startup(); // só volta quando houver função nova
    presets::load();
    global_keys::register(); // o OCR funciona mesmo com o relógio desligado
    tray::update();
    diag::set_context(diag_context);
    diag::send_pending_crash();
    self_test::run();
    diag::start_watchdog(app::main_target(), unsafe { GetCurrentThreadId() });

    preview::start();
    let hooks = hotkeys::start();
    hotkeys::log(&format!("Vizu {VERSION} iniciado · eventos de foco: {}", if hooks { "OK" } else { "FALHOU" }));
    if l.settings { app::show(settings::open()); }
    if l.reset { settings::saved(i18n::t("Ajustes redefinidos", "Settings reset", "Ajustes restablecidos")); }
    widgets::start();
    clipboard::sync(); // histórico da área de transferência, se estiver ligado
    gcal::start(); // Google Agenda, se houver link
    if l.clean { app::show(clean_ui::open()); }
    win::timer(app::main_wnd(), msg::T_UPDATE, 60_000); // primeira verificação um minuto depois de iniciar
    if let Some(tool) = l.tool {
        let files = cmdline::files(std::env::args_os().skip(1));
        if !files.is_empty() {
            batches::set_files(files);
            app::show(match tool { Tool::Ring => radial::show_files(), Tool::Resize => dialogs::open_resize(), Tool::Pages => dialogs::open_pages(), Tool::Crop => crop::open() });
        }
    }
    if let Some(p) = l.peek { app::show(preview::open(&p, vec![])); } // abre um arquivo direto (útil em "Abrir com")
    if l.theft_history { app::show(clock::open_theft_history()); }
    if l.agenda { app::show(agenda::open()); }

    let mut m = MSG::default();
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        if dialogs::take_key(&m) { continue; } // Enter e Esc na caixa de texto das ferramentas
        unsafe { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    }
    hotkeys::stop();
    // Tudo já foi salvo no WM_DESTROY. ExitProcess mataria as outras threads e depois rodaria os destrutores: um deles
    // esperando uma thread que já não existe deixa o Vizu travado na tela para sempre.
    unsafe { let _ = TerminateProcess(GetCurrentProcess(), 0); }
    Ok(0)
}

/// Tema, escala e recursos ligados, para os relatórios de erro (DiagContext). Sem dado da pessoa.
fn diag_context() -> String {
    let c = cfg();
    let mut s = format!("tema={} escala={}% edicao={} idioma={} recursos=", ["Windows", "Claro", "Escuro", "Crispy", "Classic"][c.theme_mode.min(4) as usize], unsafe { GetDpiForSystem() } * 100 / 96,
        match vizu_core::reg::edition() { vizu_core::reg::Edition::Lite => "Lite", vizu_core::reg::Edition::Ultra => "Ultra", _ => "Vizu" }, i18n::t("pt", "en", "es"));
    for (on, name) in [(clock::opts().time, "relogio"), (clock::window().is_some(), "caixa"), (c.space, "espaco"), (c.alt, "alt")].into_iter()
        .chain(widgets::Kind::ALL.map(|k| (widgets::on(k), k.key()))).chain([(c.rain_enabled, "chuva")]) { if on { s += name; s.push(','); } }
    s
}
