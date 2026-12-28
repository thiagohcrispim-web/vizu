//! Fonte: ClaudeUi.inc.h (avisos do Claude Code; o texto do settings.json é de vizu_core::claude_hook). Dono: D.
//!
//! Só com a escolha da pessoa: a página Ilha mostra o trecho exato antes de gravar, e desligar tira só ele.
//! Sem chave no registro: ligado quer dizer que os hooks estão no settings.json, apontando para este Vizu.exe.
//! Caminho do aviso: Claude Code -> "Vizu.exe /claude-aviso" (JSON na entrada) -> WM_COPYDATA -> ilha.
//! Dali saem só o evento e o nome da pasta do projeto: a conversa não é lida, guardada nem enviada.
use crate::{island, win};
use std::{cell::{Cell, RefCell}, fs, io::{ErrorKind, Read, Write}, path::{Path, PathBuf}};
use vizu_core::{claude_hook::{self as hook, What}, error::{Error, Res}, i18n::t, text::from_wide, win::now_ms};
use windows::{core::w, Win32::{Foundation::*, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*}};

pub const COPY_ID: usize = 0x565A434C; // dwData do WM_COPYDATA
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice { /** Precisa da pessoa (senão, só terminou). */ pub needs: bool, pub place: String }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied { Ok, /** O arquivo mudou enquanto a pessoa lia. */ Changed }

thread_local! {
    /// O que plan() leu e o que apply() vai gravar.
    static PLAN: RefCell<Option<(Vec<u8>, Vec<u8>)>> = const { RefCell::new(None) };
    /// Se está ligado, conferido a cada 2 s.
    static ON: Cell<Option<(f64, bool)>> = const { Cell::new(None) };
    static SHOWN: RefCell<Option<(f64, Notice)>> = const { RefCell::new(None) };
}

/// settings.json do Claude Code. CLAUDE_CONFIG_DIR muda a pasta .claude de lugar.
pub fn settings_path() -> Option<PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| crate::ai_battery::home().map(|h| h.join(".claude")))?;
    Some(dir.join("settings.json"))
}
fn myself() -> String { std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() }
fn unreadable() -> Error { Error::msg(t("Não foi possível ler o settings.json do Claude Code. Nada foi alterado.", "Couldn't read Claude Code's settings.json. Nothing was changed.", "No se pudo leer el settings.json de Claude Code. No se cambió nada.")) }
fn unsafe_to_edit() -> Error { Error::msg(t("O settings.json do Claude Code tem algo que o Vizu não sabe alterar com segurança. Nada foi alterado.", "Claude Code's settings.json has something Vizu can't safely change. Nothing was changed.", "El settings.json de Claude Code tiene algo que Vizu no sabe cambiar con seguridad. No se cambió nada.")) }

/// Arquivo que não existe é vazio. Erro de leitura nunca vira vazio: gravaria por cima dos ajustes da pessoa.
fn load(p: &Path) -> Res<Vec<u8>> {
    match fs::File::open(p) {
        Ok(f) => {
            if f.metadata()?.len() > 4 << 20 { return Err(unreadable()); }
            let mut b = vec![];
            (&f).read_to_end(&mut b).map_err(|_| unreadable())?;
            Ok(b)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(vec![]),
        Err(_) => Err(unreadable()),
    }
}
/// Grava ao lado e troca no fim. O settings.json pode ser um atalho para outra pasta: troca o arquivo de verdade.
fn save(p: &Path, text: &[u8]) -> Res<()> {
    let real = match fs::canonicalize(p) { Ok(r) => r, Err(_) => { if let Some(d) = p.parent() { let _ = fs::create_dir(d); } p.to_path_buf() } };
    let mut tmp = real.clone().into_os_string();
    tmp.push(".vizu-tmp");
    let write = || -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &real)
    };
    write().map_err(|e| { let _ = fs::remove_file(&tmp); e.into() })
}

pub fn on() -> bool {
    if let Some((at, on)) = ON.get() { if now_ms() - at <= 2000.0 { return on; } }
    let on = settings_path().and_then(|p| load(&p).ok()).is_some_and(|b| hook::has(&b, &myself()));
    ON.set(Some((now_ms(), on)));
    on
}
/// O trecho que será acrescentado, para a pessoa ler antes. Não grava nada.
pub fn plan() -> Res<String> {
    PLAN.set(None);
    let before = load(&settings_path().ok_or_else(unreadable)?)?;
    let (after, shown) = hook::add(&before, &myself()).ok_or_else(unsafe_to_edit)?;
    PLAN.set(Some((before, after)));
    Ok(shown)
}
/// Grava exatamente o que plan() mostrou.
pub fn apply() -> Res<Applied> {
    ON.set(None);
    let p = settings_path().ok_or_else(unreadable)?;
    let Some((before, after)) = PLAN.with_borrow(Clone::clone) else { return Ok(Applied::Changed) };
    if load(&p)? != before { return Ok(Applied::Changed); }
    save(&p, &after)?;
    Ok(Applied::Ok)
}
/// Desligar, redefinir e desinstalar: tira só o trecho do Vizu. Sem o arquivo, não há o que tirar.
pub fn undo() -> Res<()> {
    ON.set(None);
    let Some(p) = settings_path() else { return Ok(()) };
    let was = load(&p)?;
    match hook::remove(&was) {
        Some(now) if now == was => Ok(()),
        Some(now) => save(&p, &now),
        None if !was.windows(hook::MARK.len()).any(|w| w == hook::MARK.as_bytes()) => Ok(()), // não dá para ler, mas não há nada nosso
        None => Err(unsafe_to_edit()),
    }
}

/// "Vizu.exe /claude-aviso": sem janela e sem escrever na saída (o Claude leria).
pub fn hook_run() {
    let mut json = vec![];
    let _ = std::io::stdin().lock().take(32 << 20).read_to_end(&mut json);
    let Some((what, place)) = hook::read(&json) else { return };
    let Some(wnd) = win::find(w!("VizuWnd")) else { return }; // com o Vizu fechado, não faz nada
    let msg: Vec<u16> = [if what == What::Finished { b'S' } else { b'N' } as u16].into_iter().chain(place.encode_utf16().take(64)).collect();
    let c = COPYDATASTRUCT { dwData: COPY_ID, cbData: (msg.len() * 2) as u32, lpData: msg.as_ptr() as _ };
    unsafe { SendMessageTimeoutW(wnd, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 2000, None); }
}

/// O texto do WM_COPYDATA, conferido. `data` vem de qualquer programa.
fn parse(id: usize, data: &[u8]) -> Option<Notice> {
    if id != COPY_ID || data.len() < 2 || data.len() > 65 * 2 { return None; }
    let w: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).map(|c| if c < 32 { 32 } else { c }).collect();
    let needs = match w[0] { 0x53 /* S */ => false, 0x4E /* N */ => true, _ => return None };
    Some(Notice { needs, place: from_wide(&w[1..]) })
}
/// WM_COPYDATA de outro processo: `data` não é confiável.
pub fn arrived(id: usize, data: &[u8]) {
    let Some(n) = parse(id, data) else { return };
    if !on() { return; }
    let ms = if n.needs { 60_000 } else { 12_000 };
    SHOWN.set(Some((now_ms() + ms as f64, n)));
    island::alert(ms);
}
/// O aviso que está na tela agora.
pub fn notice() -> Option<Notice> { SHOWN.with_borrow(|s| s.as_ref().filter(|(until, _)| *until > now_ms()).map(|(_, n)| n.clone())) }

#[cfg(test)]
mod tests {
    use super::*;
    fn wide(s: &str) -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() }

    #[test]
    fn mensagem_de_outro_programa() {
        assert_eq!(parse(COPY_ID, &wide("Ncafé")), Some(Notice { needs: true, place: "café".into() }));
        assert_eq!(parse(COPY_ID, &wide("Sa\nb")), Some(Notice { needs: false, place: "a b".into() }));
        assert_eq!(parse(COPY_ID, &wide("S")), Some(Notice { needs: false, place: String::new() }));
        for bad in [wide("X"), vec![], vec![b'S'], wide(&format!("S{}", "a".repeat(65)))] { assert_eq!(parse(COPY_ID, &bad), None); }
        assert_eq!(parse(1, &wide("S")), None);
    }
    /// Só numa pasta temporária: CLAUDE_CONFIG_DIR leva o arquivo para lá.
    #[test]
    fn liga_e_desliga_num_arquivo_temporario() {
        let d = vizu_core::text::temp_dir().join(format!("vizu-claude-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        std::env::set_var("CLAUDE_CONFIG_DIR", &d);
        let f = settings_path().unwrap();
        assert!(f.starts_with(&d));
        undo().unwrap(); // sem arquivo: não cria nada
        assert!(!d.exists() && !on());
        assert_eq!(apply().unwrap(), Applied::Changed); // sem plan() não grava
        // sem arquivo: cria a pasta e o arquivo
        assert!(plan().unwrap().contains("/claude-aviso"));
        assert!(!f.exists());
        assert_eq!(apply().unwrap(), Applied::Ok);
        assert!(on());
        // o arquivo da pessoa volta igual, e uma mudança no meio não é apagada
        let mine = b"{\n  \"model\": \"opus\"\n}\n";
        fs::write(&f, mine).unwrap();
        plan().unwrap();
        fs::write(&f, b"{\"model\": \"outro\"}").unwrap();
        assert_eq!(apply().unwrap(), Applied::Changed);
        assert_eq!(fs::read(&f).unwrap(), b"{\"model\": \"outro\"}");
        fs::write(&f, mine).unwrap();
        plan().unwrap();
        assert_eq!(apply().unwrap(), Applied::Ok);
        assert_ne!(fs::read(&f).unwrap(), mine);
        undo().unwrap();
        assert_eq!(fs::read(&f).unwrap(), mine);
        assert!(!on());
        // o que não dá para ler fica como está; com o nosso trecho dentro, desligar avisa
        fs::write(&f, b"{ // meu\n}").unwrap();
        assert!(plan().is_err() && undo().is_ok());
        fs::write(&f, b"{ // /claude-aviso\n}").unwrap();
        assert!(undo().is_err());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1); // nenhum .vizu-tmp sobrou
        fs::remove_dir_all(&d).unwrap();
        std::env::remove_var("CLAUDE_CONFIG_DIR");
    }
}
