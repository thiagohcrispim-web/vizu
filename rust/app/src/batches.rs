// batches.rs - executa conversões em segundo plano, com progresso no aviso e na ilha (Batch, BaseJob, StartBatches do Vizu.cpp).
use crate::{app, island, msg, toast::{self, Action, State}};
use std::{cell::RefCell, panic::{catch_unwind, AssertUnwindSafe}, path::PathBuf};
use vizu_core::{config::cfg, i18n::t, jobs::{self, Job, Outcome}, text::{name_of, temp_dir}, tf, win::{take_box, Com}};
use windows::Win32::Foundation::LPARAM;

pub struct Batch { pub files: Vec<PathBuf>, pub job: Job }
/// Para a ilha: arquivos prontos, total e o nome da ação.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress { pub done: u32, pub total: u32, pub label: String }

thread_local! {
    static NOW: RefCell<Option<Progress>> = const { RefCell::new(None) };
    static FILES: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
}
/// Arquivos do menu circular e das ferramentas (g_convFiles).
pub fn files() -> Vec<PathBuf> { FILES.with_borrow(Clone::clone) }
pub fn set_files(f: Vec<PathBuf>) { FILES.set(f); }
pub fn progress() -> Option<Progress> { NOW.with_borrow(Clone::clone) }
pub fn busy() -> bool { NOW.with_borrow(Option::is_some) }

/// Job com a qualidade, o DPI e o modo de PDF das Configurações.
pub fn base_job() -> Job {
    let c = cfg();
    Job { quality: c.quality as f32 / 100.0, webp_quality: c.webp_quality as f32 / 100.0, dpi: if c.dpi300 { 300 } else { 72 }, pdf_raw: c.pdf_raw, text_to_paths: c.vector_text_paths, ..Default::default() }
}
pub fn start_one(files: Vec<PathBuf>, job: Job, label: &str) { start(vec![Batch { files, job }], label); }
/// Marca o trabalho em andamento e mostra "Preparando…"; quem começa posta msg::CONV_DONE no fim. false = já há um, ou nada a fazer.
pub fn begin(label: &str, total: usize) -> bool {
    if busy() { toast::show(t("Aguarde", "Please wait", "Espera"), t("Já há uma conversão em andamento.", "A conversion is already running.", "Ya hay una conversión en curso."), 3000, State::Busy); return false; }
    if total == 0 { return false; }
    NOW.set(Some(Progress { done: 0, total: total as u32, label: label.into() }));
    toast::set_action(Action::Nothing);
    toast::set_progress(0, total as u32, "");
    island::render_all();
    toast::show(label, t("Preparando…", "Preparing…", "Preparando…"), 0, State::Busy);
    true
}
pub fn start(batches: Vec<Batch>, label: &str) {
    let total: usize = batches.iter().map(|b| b.files.len()).sum();
    if !begin(label, total) { return; }
    let wnd = app::main_target();
    std::thread::spawn(move || {
        let _com = Com::sta();
        let (mut all, mut base) = (Outcome::default(), 0);
        for b in &batches { // erro inesperado num lote não pode parar os outros
            match catch_unwind(AssertUnwindSafe(|| jobs::run(&b.files, &b.job, &mut |d, _| { wnd.post(msg::CONV_PROGRESS, base + d, total as isize); }))) {
                Ok(r) => { all.outputs.extend(r.outputs); all.failed += r.failed; all.errors.extend(r.errors); }
                Err(_) => { all.failed += b.files.len(); all.errors.push("Erro inesperado durante a conversão.".into()); }
            }
            base += b.files.len();
        }
        wnd.post_box(msg::CONV_DONE, 0, all);
    });
}

pub fn on_progress(done: u32, total: u32) {
    NOW.with_borrow_mut(|n| if let Some(n) = n { n.done = done; });
    toast::set_progress(done, total, &tf!(("{} de {} arquivo(s)", "{} of {} file(s)", "{} de {} archivo(s)"), done, total));
    island::render_all();
}
pub fn on_done(lp: LPARAM) {
    let Some(r) = (unsafe { take_box::<Outcome>(lp) }) else { return };
    let label = NOW.take().map(|n| n.label).unwrap_or_default();
    island::render_all();
    // detalhes técnicos vão para um arquivo; o aviso fica curto
    let log = (!r.errors.is_empty()).then(|| {
        let p = temp_dir().join("Vizu-conversao.txt");
        let _ = std::fs::write(&p, r.errors.iter().fold(String::from("\u{FEFF}"), |s, e| s + e + "\r\n\r\n"));
        p
    });
    if !r.outputs.is_empty() {
        let mut text = if let [one] = &r.outputs[..] { name_of(one) } else { format!("{}{}", r.outputs.len(), t(" arquivos gerados", " files created", " archivos generados")) };
        if r.failed > 0 { text += &format!(" · {}{}", r.failed, t(" com erro", " failed", " con error")); }
        toast::set_action(Action::Reveal(r.outputs));
        return toast::show(t("Pronto · clique para ver na pasta", "Done · click to show in folder", "Listo · clic para ver en la carpeta"), &text, 7000, State::Done);
    }
    let Some(log) = log else { return toast::show(t("Não foi possível concluir", "Couldn't finish", "No se pudo completar"), &label, 6000, State::Error) };
    let mut first: String = r.errors[0].lines().next().unwrap_or_default().chars().take(141).collect();
    if first.chars().count() > 140 { first.pop(); first.push('…'); }
    toast::set_action(Action::Open(log));
    toast::show(t("Não foi possível converter · clique para detalhes", "Couldn't convert · click for details", "No se pudo convertir · clic para detalles"), &first, 9000, State::Error);
}

// ---------- tipos de arquivo da seleção (SelectionKinds): bits, uma seleção pode ter vários ----------
pub const IMAGE: u32 = 1;
pub const PDF: u32 = 2;
pub const PSD: u32 = 4;
pub const PALETTE: u32 = 8;
pub const FONT: u32 = 16;
pub fn kinds(files: &[PathBuf]) -> u32 {
    use vizu_core::{cdr::is_cdr, formats::{handles, is_font_ext, is_palette_ext}, text::ext_of};
    files.iter().map(|f| {
        let e = ext_of(f);
        match e.as_str() {
            ".pdf" | ".ai" => PDF | IMAGE,
            ".psd" | ".psb" => PSD | IMAGE,
            _ if is_palette_ext(&e) => PALETTE,
            _ if is_font_ext(&e) => FONT,
            ".jpg" | ".jpeg" | ".jfif" | ".png" | ".bmp" | ".gif" | ".tif" | ".tiff" | ".webp" | ".heic" | ".heif" | ".avif" | ".jxl" | ".ico" | ".jxr" | ".wdp" | ".dds" => IMAGE,
            _ if handles(&e) || is_cdr(f) => IMAGE,
            _ => 0,
        }
    }).fold(0, |a, b| a | b)
}
