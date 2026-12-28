// cmdline.rs - linha de comando do Vizu.exe, na mesma ordem de prioridade do wWinMain. Só interpreta: quem age é o main.rs.
// O C++ procura cada comando em qualquer lugar da linha crua (`find`); aqui também, para os atalhos e instaladores antigos continuarem valendo.
use crate::text::is_file;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview { Choose, Progress, Download, Done }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool { Ring, Resize, Pages, Crop }

/// O que abrir depois que o programa subiu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    pub wait_pid: Option<u32>, pub reset: bool, pub settings: bool, pub clean: bool,
    pub tool: Option<Tool>, pub peek: Option<PathBuf>, pub theft_history: bool, pub agenda: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ClaudeNotice,
    Autostart(bool),
    InstallerPreview(Preview),
    Uninstall { silent: bool },
    Install { silent: bool },
    /// Vazio = diagnóstico do teclado.
    Diagnose(Option<PathBuf>),
    NewFolders(PathBuf),
    Quit,
    Run(Launch),
}

fn after<'a>(args: &'a str, cmd: &str) -> Option<&'a str> { args.find(cmd).map(|i| &args[i + cmd.len()..]) }
fn path_after(args: &str, cmd: &str) -> Option<PathBuf> { after(args, cmd).map(|s| s.trim_matches([' ', '"']).into()) }

/// `args`: a linha sem o nome do programa. `installed`: rodando da pasta de instalação.
/// Com "/clean" e o Vizu já aberto, o main.rs só avisa a instância que está rodando.
pub fn parse(args: &str, installed: bool) -> Command {
    let has = |s: &str| args.contains(s);
    if args == "/claude-aviso" { return Command::ClaudeNotice; }
    if has("/noautostart") { return Command::Autostart(false); }
    if has("/autostart") { return Command::Autostart(true); }
    if has("/installer-preview") {
        return Command::InstallerPreview(if has("/installer-preview-done") { Preview::Done } else if has("/installer-preview-download") { Preview::Download }
            else if has("/installer-preview-progress") { Preview::Progress } else { Preview::Choose });
    }
    let silent = has("/S");
    if has("/uninstall") { return Command::Uninstall { silent }; }
    // Rodando de fora da pasta de instalação (o instalador baixado), sem comandos: instala.
    if has("/install") || (!installed && (args.is_empty() || has("/update"))) { return Command::Install { silent }; }
    if let Some(p) = path_after(args, "/diag") { return Command::Diagnose((!p.as_os_str().is_empty()).then_some(p)); }
    let clean = has("/clean"); // vale também para /cleantemp, das versões antigas
    if !clean {
        if let Some(p) = path_after(args, "/newfolders") { return Command::NewFolders(p); }
        if has("/quit") { return Command::Quit; }
    }
    // /waitpid vem por último: o resto da linha é ignorado depois dele
    let (args, wait_pid) = match args.find("/waitpid ") {
        Some(i) => (&args[..i], Some(args[i + 9..].trim_start().chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0))),
        None => (args, None),
    };
    let has = |s: &str| args.contains(s);
    let tool = [("/ring ", Tool::Ring), ("/resize ", Tool::Resize), ("/pages ", Tool::Pages), ("/crop ", Tool::Crop)].into_iter().find(|t| has(t.0)).map(|t| t.1);
    Command::Run(Launch {
        wait_pid, clean, tool, reset: has("/reset-settings"), settings: has("/settings"), peek: path_after(args, "/peek "),
        theft_history: has("/theft-history"), agenda: has("/agenda"),
    })
}
/// Arquivos existentes entre os argumentos já separados (argv sem o programa), para /ring, /resize, /pages e /crop.
pub fn files(argv: impl Iterator<Item = std::ffi::OsString>) -> Vec<PathBuf> {
    argv.filter(|a| !a.to_string_lossy().starts_with('/')).map(PathBuf::from).filter(|p| is_file(Path::new(p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(a: &str) -> Launch { match parse(a, true) { Command::Run(l) => l, c => panic!("{a}: {c:?}") } }
    #[test]
    fn prioridades() {
        assert_eq!(parse("/claude-aviso", false), Command::ClaudeNotice);
        assert_eq!(parse("/noautostart", true), Command::Autostart(false));
        assert_eq!(parse("/installer-preview-download", true), Command::InstallerPreview(Preview::Download));
        assert_eq!(parse("/S /uninstall", true), Command::Uninstall { silent: true });
        assert_eq!(parse("/S /update", false), Command::Install { silent: true });
        assert_eq!(parse("", false), Command::Install { silent: false });
        assert_eq!(parse("", true), Command::Run(Launch::default()));
        assert_eq!(parse("/settings", false), Command::Run(Launch { settings: true, ..Default::default() }));
        assert_eq!(parse("/diag", true), Command::Diagnose(None));
        assert_eq!(parse("/diag \"C:\\a b.psd\"", true), Command::Diagnose(Some(r"C:\a b.psd".into())));
        assert_eq!(parse("/newfolders \"C:\\x\"", true), Command::NewFolders(r"C:\x".into()));
        assert_eq!(parse("/quit", false), Command::Quit);
    }
    #[test]
    fn abertura() {
        assert!(run("/cleantemp").clean);
        assert_eq!(run("/settings /waitpid 123 /agenda"), Launch { settings: true, wait_pid: Some(123), ..Default::default() });
        assert_eq!(run("/peek \"C:\\a.psd\"").peek, Some(r"C:\a.psd".into()));
        assert_eq!(run("/crop \"a.png\"").tool, Some(Tool::Crop));
        assert!(run("/reset-settings").reset && run("/theft-history").theft_history);
        let me = std::env::current_exe().unwrap();
        assert_eq!(files(["/ring".into(), "nao-existe".into(), me.clone().into_os_string()].into_iter()), [me]);
    }
}
