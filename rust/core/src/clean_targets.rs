// clean_targets.rs - tabela do que a Limpeza conhece: os mesmos dados do CleanTargets.h (gerado de limpeza/targets.json), convertidos por script.
// O teste `igual_ao_cpp` compara com o CleanTargets.h: mudou lá, mude aqui.
// Campos: grupo, programa, pasta, caminhos, risco, idade (h; -1 = Configurações), processos, padrão, excluir,
//         recursivo, manter versões mais novas, tipo, marcado, consequência, id.
use crate::clean::{Group::{self, *}, Kind::{self, *}, Risk::{self, *}, Target};

#[allow(clippy::too_many_arguments)]
const fn t(group: Group, item: &'static str, leaf: Option<&'static str>, paths: &'static str, risk: Risk, age_hours: i32, procs: &'static str, pattern: &'static str,
    exclude: &'static str, recursive: bool, keep_newest: usize, kind: Kind, on: bool, note: &'static str, id: &'static str) -> Target {
    Target { group, item, leaf, paths, risk, age_hours, procs, pattern, exclude, recursive, keep_newest, kind, on, note, id }
}

pub static TARGETS: [Target; 50] = [
    t(Adobe, "Photoshop", Some("Arquivos de scratch/temp"), "%TEMP%", Safe, 0, "Photoshop.exe", "Photoshop Temp*", "", false, 0, Folder, true, "Nenhuma. Os arquivos da sessão aberta ficam travados e são pulados.", "photoshop-temp"),
    t(Adobe, "Photoshop", Some("Scratch em outros discos"), "", Safe, 0, "Photoshop.exe", "*", "", true, 0, Scratch, true, "Nenhuma. Só arquivos com esse nome exato são considerados; os que estão em uso são pulados.", "photoshop-scratch-discos"),
    t(Adobe, "Photoshop", Some("Cache de fontes e logs"), "%APPDATA%\\Adobe\\Adobe Photoshop *\\CT Font Cache|%APPDATA%\\Adobe\\Adobe Photoshop *\\FontFeatureCache|%APPDATA%\\Adobe\\Adobe Photoshop *\\Logs", Safe, 0, "Photoshop.exe", "*", "", true, 0, Folder, true, "O Photoshop refaz a lista de fontes na próxima abertura, que pode demorar um pouco mais.", "photoshop-cache"),
    t(Adobe, "Photoshop", Some("AutoRecover"), "%APPDATA%\\Adobe\\Adobe Photoshop *\\AutoRecover", Review, 0, "Photoshop.exe", "*", "", true, 0, Folder, false, "Você perde a chance de recuperar esses documentos. Arquivos .psd e .psb nunca são apagados.", "photoshop-autorecover"),
    t(Adobe, "Illustrator", Some("DataRecovery"), "%APPDATA%\\Adobe\\Adobe Illustrator * Settings\\*\\x64\\DataRecovery", Review, 0, "Illustrator.exe", "*", "", true, 0, Folder, false, "Você perde a chance de recuperar documentos não salvos de travamentos anteriores. Arquivos .ai nunca são apagados.", "illustrator-recovery"),
    t(Adobe, "Illustrator", Some("Cache e logs"), "%APPDATA%\\Adobe\\Adobe Illustrator\\*\\Cache*|%LOCALAPPDATA%\\Adobe\\Adobe Illustrator *\\Cache*|%APPDATA%\\Adobe\\Logs\\Adobe Illustrator", Safe, 0, "Illustrator.exe", "*", "", true, 0, Folder, true, "", "illustrator-cache"),
    t(Adobe, "InDesign", Some("Cache"), "%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches\\HTTPAssetsCache|%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches\\GPULog|%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches\\FontMaskCache|%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches\\TypeQuestCache", Safe, 0, "InDesign.exe", "*", "", true, 0, Folder, true, "", "indesign-cache"),
    t(Adobe, "InDesign", Some("Área de transferência temporária"), "%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches", Safe, 0, "InDesign.exe", "InDesign ClipboardScrap*;InDesign DragDropScrap;FindChangeDataTmp", "", false, 0, Folder, true, "", "indesign-scrap"),
    t(Adobe, "InDesign", Some("Recovery"), "%LOCALAPPDATA%\\Adobe\\InDesign\\Version *\\*\\Caches\\InDesign Recovery", Review, 0, "InDesign.exe", "*", "", true, 0, Folder, false, "Você perde a chance de recuperar documentos não salvos de travamentos anteriores.", "indesign-recovery"),
    t(Adobe, "InDesign", Some("Logs"), "%APPDATA%\\Adobe\\InDesign\\Logs", Safe, 0, "InDesign.exe", "*", "", true, 0, Folder, true, "", "indesign-logs"),
    t(Adobe, "Adobe Media Cache", Some("Adobe Media Cache e Peak Files"), "%APPDATA%\\Adobe\\Common\\Media Cache|%APPDATA%\\Adobe\\Common\\Media Cache Files|%APPDATA%\\Adobe\\Common\\Peak Files|%APPDATA%\\Adobe\\Common\\Analyzer Cache Files", Safe, 0, "Adobe Premiere Pro.exe|AfterFX.exe|Adobe Media Encoder.exe", "*", "", true, 0, Folder, true, "Premiere e After Effects reconstroem o cache ao reabrir cada projeto.", "adobe-media-cache"),
    t(Adobe, "Camera Raw", Some("Cache"), "%LOCALAPPDATA%\\Adobe\\CameraRaw\\Cache*", Safe, 0, "Photoshop.exe|Adobe Bridge.exe", "*", "", true, 0, Folder, true, "", "cameraraw-cache"),
    t(Adobe, "Bridge", Some("Cache e logs"), "%APPDATA%\\Adobe\\Bridge *\\Cache|%APPDATA%\\Adobe\\Bridge *\\CT Font Cache|%APPDATA%\\Adobe\\Bridge *\\logs|%LOCALAPPDATA%\\Adobe\\Bridge *\\Cache|%TEMP%\\Adobe\\Bridge", Safe, 0, "Adobe Bridge.exe", "*", "", true, 0, Folder, true, "", "bridge-cache"),
    t(Adobe, "After Effects", Some("Disk cache"), "%LOCALAPPDATA%\\Temp\\Adobe\\After Effects *\\Disk Cache*|%APPDATA%\\Adobe\\After Effects\\*\\Cache*|%APPDATA%\\Adobe\\After Effects\\*\\logs", Safe, 0, "AfterFX.exe", "*", "", true, 0, Folder, true, "", "aftereffects-cache"),
    t(Adobe, "Premiere", Some("Logs"), "%APPDATA%\\Adobe\\Premiere Pro\\Logs|%APPDATA%\\Adobe\\Premiere Pro\\*\\Logs", Safe, 0, "Adobe Premiere Pro.exe", "*", "", true, 0, Folder, true, "", "premiere-cache"),
    t(Adobe, "Adobe (painéis UXP)", Some("Cache dos painéis (UXP)"), "%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\Shared\\EBWebView\\*\\Cache|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\Shared\\EBWebView\\*\\Code Cache|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\Shared\\EBWebView\\*\\GPUCache|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\WebView\\*\\EBWebView\\*\\Cache|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\WebView\\*\\EBWebView\\*\\Code Cache|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\WebView\\*\\EBWebView\\*\\GPUCache", Safe, 0, "Photoshop.exe|Illustrator.exe|InDesign.exe", "*", "", true, 0, Folder, true, "", "adobe-uxp-webview"),
    t(Adobe, "Adobe (painéis UXP)", Some("Dados de plugins de versões anteriores"), "%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*", Review, 0, "", "*", "com.adobe.cclibrariespanel|Cache|Code Cache|GPUCache", true, 1, Folder, false, "Se você voltar a usar a versão antiga do programa, os plugins dela começam sem dados salvos.", "adobe-uxp-versoes-antigas"),
    t(Adobe, "Adobe (GrowthSDK)", Some("Conteúdo de dicas e novidades (GrowthSDK)"), "%USERPROFILE%\\AppData\\LocalLow\\Adobe\\GrowthSDK\\*\\*\\content", Review, 0, "", "*", "", true, 0, Folder, false, "Os programas baixam o conteúdo de novo quando precisarem.", "adobe-growthsdk"),
    t(Adobe, "Adobe (temporários)", Some("Temporários (UXP, CEP e logs)"), "%TEMP%\\Adobe|%TEMP%\\CreativeCloud|%TEMP%\\cep_cache", Safe, 24, "", "*", "Bridge", true, 0, Folder, true, "", "adobe-temp"),
    t(Adobe, "Creative Cloud Libraries", Some("Cópia local"), "%APPDATA%\\Adobe\\Creative Cloud Libraries\\LIBS|%APPDATA%\\Adobe\\UXP\\PluginsStorage\\*\\*\\Internal\\com.adobe.cclibrariespanel", Inform, 0, "", "*", "", true, 0, Folder, false, "Apague ou arquive bibliotecas que não usa mais no painel Bibliotecas ou no site da Creative Cloud. Apagar por fora pode perder o que ainda não sincronizou.", "adobe-cc-libraries"),
    t(Adobe, "Lightroom", Some("Originais e edições locais"), "%LOCALAPPDATA%\\Adobe\\Lightroom CC\\Data", Inform, 0, "", "*", "", true, 0, Folder, false, "No Lightroom: Editar > Preferências > Armazenamento local > Limpar cache. O Lightroom só remove o que já está na nuvem.", "lightroom-dados"),
    t(Browsers, "Chrome", Some("Cache"), "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Cache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Code Cache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\GPUCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\DawnGraphiteCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\DawnWebGPUCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\CacheStorage|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Service Worker\\ScriptCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\ShaderCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\GrShaderCache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\GraphiteDawnCache", Safe, 0, "chrome.exe", "*", "", true, 0, Folder, true, "Sites carregam um pouco mais devagar na primeira visita. Senhas, histórico, favoritos, cookies e extensões não são tocados.", "chrome"),
    t(Browsers, "Edge", Some("Cache"), "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Cache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Code Cache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\GPUCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\DawnGraphiteCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\DawnWebGPUCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Service Worker\\CacheStorage|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Service Worker\\ScriptCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\ShaderCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\GrShaderCache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\GraphiteDawnCache", Safe, 0, "msedge.exe", "*", "", true, 0, Folder, true, "Sites carregam um pouco mais devagar na primeira visita. Senhas, histórico, favoritos, cookies e extensões não são tocados.", "edge"),
    t(Browsers, "Firefox", Some("Cache"), "%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\cache2|%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\startupCache|%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles\\*\\jumpListCache", Safe, 0, "firefox.exe", "*", "", true, 0, Folder, true, "Sites carregam um pouco mais devagar na primeira visita. Senhas, histórico, favoritos, cookies e extensões não são tocados.", "firefox"),
    t(Browsers, "Brave", Some("Cache"), "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Cache|%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Code Cache|%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\GPUCache|%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\CacheStorage|%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\*\\Service Worker\\ScriptCache", Safe, 0, "brave.exe", "*", "", true, 0, Folder, true, "", "brave"),
    t(Browsers, "Opera", Some("Cache"), "%LOCALAPPDATA%\\Opera Software\\Opera*\\Cache|%LOCALAPPDATA%\\Opera Software\\Opera*\\System Cache|%LOCALAPPDATA%\\Opera Software\\Opera*\\*\\Cache|%APPDATA%\\Opera Software\\Opera*\\Code Cache|%APPDATA%\\Opera Software\\Opera*\\GPUCache|%APPDATA%\\Opera Software\\Opera*\\ShaderCache|%APPDATA%\\Opera Software\\Opera*\\GrShaderCache|%APPDATA%\\Opera Software\\Opera*\\DawnGraphiteCache|%APPDATA%\\Opera Software\\Opera*\\DawnWebGPUCache|%APPDATA%\\Opera Software\\Opera*\\Service Worker\\CacheStorage|%APPDATA%\\Opera Software\\Opera*\\Service Worker\\ScriptCache|%APPDATA%\\Opera Software\\Opera*\\*\\Code Cache|%APPDATA%\\Opera Software\\Opera*\\*\\GPUCache|%APPDATA%\\Opera Software\\Opera*\\*\\DawnGraphiteCache|%APPDATA%\\Opera Software\\Opera*\\*\\DawnWebGPUCache|%APPDATA%\\Opera Software\\Opera*\\*\\Service Worker\\CacheStorage|%APPDATA%\\Opera Software\\Opera*\\*\\Service Worker\\ScriptCache", Safe, 0, "opera.exe", "*", "", true, 0, Folder, true, "Sites carregam um pouco mais devagar na primeira visita. Senhas, histórico, favoritos, cookies e extensões não são tocados.", "opera"),
    t(System, "Temporários do Windows", Some("Temporários do usuário (mais de 24 h)"), "%TEMP%", Safe, -1, "", "*", "Photoshop Temp*|Adobe|CreativeCloud|cep_cache|claude", true, 0, Folder, true, "Nenhuma. Arquivos de trabalho (.psd, .psb, .ai, .indd, .pdf) que estiverem ali são preservados.", "temp-usuario"),
    t(System, "Miniaturas do Windows", Some("Cache de miniaturas e ícones"), "%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer", Safe, 0, "", "thumbcache_*.db;iconcache_*.db", "", false, 0, Folder, true, "O Explorador refaz as miniaturas das pastas conforme você as abre.", "miniaturas"),
    t(System, "Shaders (DirectX)", Some("Cache de shaders da placa de vídeo"), "%LOCALAPPDATA%\\D3DSCache|%LOCALAPPDATA%\\NVIDIA\\DXCache|%LOCALAPPDATA%\\NVIDIA\\GLCache|%LOCALAPPDATA%\\AMD\\DxCache|%LOCALAPPDATA%\\AMD\\DxcCache|%LOCALAPPDATA%\\AMD\\GLCache|%LOCALAPPDATA%\\AMD\\VkCache", Safe, 0, "", "*", "", true, 0, Folder, true, "Jogos e programas 3D recompilam os shaders na primeira abertura, o que pode causar engasgos iniciais.", "shaders"),
    t(System, "Windows (INetCache)", Some("Cache de internet do Windows (INetCache)"), "%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache", Safe, 0, "", "*", "", true, 0, Folder, true, "", "inet-cache"),
    t(System, "Logs do Windows", Some("Despejos de falha e relatórios de erro"), "%LOCALAPPDATA%\\CrashDumps|%LOCALAPPDATA%\\Microsoft\\Windows\\WER\\ReportArchive|%LOCALAPPDATA%\\Microsoft\\Windows\\WER\\ReportQueue", Safe, 0, "", "*", "", true, 0, Folder, true, "", "crash-dumps"),
    t(System, "Sobras de atualizações", Some("Instaladores baixados por atualizadores"), "%LOCALAPPDATA%\\*-updater", Safe, 0, "", "*", "", true, 0, Folder, true, "Se uma atualização estiver pendente, o app baixa o instalador de novo.", "sobras-atualizadores"),
    t(System, "Lixeira", None, "", Review, 0, "", "*", "", true, 0, RecycleBin, false, "A Lixeira é esvaziada de forma definitiva.", "lixeira"),
    t(System, "Google Drive", Some("Cache de arquivos"), "%LOCALAPPDATA%\\Google\\DriveFS\\*\\content_cache", Inform, 0, "", "*", "", true, 0, Folder, false, "No Google Drive: Configurações > Preferências > engrenagem > Limpar arquivos em cache. Apagar por fora pode perder alterações ainda não enviadas.", "google-drive-cache"),
    t(System, "Google Drive", Some("Logs"), "%LOCALAPPDATA%\\Google\\DriveFS\\Logs", Safe, 24, "", "*", "", true, 0, Folder, true, "", "google-drive-logs"),
    t(Games, "Steam", Some("Cache do navegador interno e logs"), "%LOCALAPPDATA%\\Steam\\htmlcache\\Default\\Cache|%LOCALAPPDATA%\\Steam\\htmlcache\\Default\\Code Cache|%LOCALAPPDATA%\\Steam\\htmlcache\\Default\\GPUCache|%LOCALAPPDATA%\\Steam\\htmlcache\\ShaderCache|%LOCALAPPDATA%\\Steam\\htmlcache\\GrShaderCache|%LOCALAPPDATA%\\Steam\\htmlcache\\GraphiteDawnCache", Safe, 0, "steam.exe", "*", "", true, 0, Folder, true, "", "steam"),
    t(Games, "GOG Galaxy", Some("Cache e logs"), "%ProgramData%\\GOG.com\\Galaxy\\webcache|%ProgramData%\\GOG.com\\Galaxy\\logs", Safe, 0, "GalaxyClient.exe", "*", "", true, 0, Folder, true, "", "gog"),
    t(Games, "Ubisoft Connect", Some("Patches já aplicados"), "%ProgramData%\\Ubisoft\\Ubisoft Game Launcher\\patch", Review, 0, "upc.exe|UbisoftConnect.exe", "*", "", true, 0, Folder, false, "O launcher pode baixar um patch de novo na próxima atualização.", "ubisoft"),
    t(Other, "Logitech G HUB", Some("Downloads em cache"), "%ProgramData%\\LGHUB\\cache", Review, 0, "lghub.exe", "*", "", true, 0, Folder, false, "O G HUB baixa de novo o que precisar para atualizar.", "lghub"),
    t(Other, "Versões antigas de apps", Some("Versões anteriores de apps (Discord, WeMod e similares)"), "%LOCALAPPDATA%\\Discord\\app-*|%LOCALAPPDATA%\\WeMod\\app-*|%LOCALAPPDATA%\\slack\\app-*|%LOCALAPPDATA%\\GitHubDesktop\\app-*", Review, 0, "", "*", "", true, 1, Folder, false, "O app perde a versão de reserva para voltar atrás se uma atualização falhar.", "apps-versoes-antigas"),
    t(Dev, "npm", Some("Cache de pacotes"), "%LOCALAPPDATA%\\npm-cache\\_cacache|%LOCALAPPDATA%\\npm-cache\\_logs|%LOCALAPPDATA%\\npm-cache\\_npx", Safe, 0, "", "*", "", true, 0, Folder, false, "O npm baixa os pacotes de novo na próxima instalação.", "npm-cache"),
    t(Dev, "Gradle", Some("Cache de builds"), "%USERPROFILE%\\.gradle\\caches|%USERPROFILE%\\.gradle\\daemon", Safe, 0, "studio64.exe", "*", "", true, 0, Folder, false, "O próximo build baixa as dependências de novo e demora bem mais.", "gradle-cache"),
    t(Dev, "pip / Yarn", Some("Cache de pacotes"), "%LOCALAPPDATA%\\pip\\cache|%LOCALAPPDATA%\\Yarn\\Cache", Safe, 0, "", "*", "", true, 0, Folder, false, "", "pip-yarn-cache"),
    t(Dev, "VS Code", Some("Cache e logs"), "%APPDATA%\\Code\\Cache|%APPDATA%\\Code\\Code Cache|%APPDATA%\\Code\\GPUCache|%APPDATA%\\Code\\CachedData|%APPDATA%\\Code\\CachedExtensionVSIXs|%APPDATA%\\Code\\logs", Safe, 0, "Code.exe", "*", "", true, 0, Folder, true, "", "vscode"),
    t(Messengers, "Discord", Some("Cache"), "%APPDATA%\\discord\\Cache|%APPDATA%\\discord\\Code Cache|%APPDATA%\\discord\\GPUCache", Safe, 0, "Discord.exe", "*", "", true, 0, Folder, true, "", "discord"),
    t(Messengers, "Slack", Some("Cache"), "%APPDATA%\\Slack\\Cache|%APPDATA%\\Slack\\Code Cache|%APPDATA%\\Slack\\GPUCache", Safe, 0, "slack.exe", "*", "", true, 0, Folder, true, "", "slack"),
    t(Messengers, "Teams", Some("Cache"), "%APPDATA%\\Microsoft\\Teams\\Cache|%APPDATA%\\Microsoft\\Teams\\Code Cache|%APPDATA%\\Microsoft\\Teams\\GPUCache|%LOCALAPPDATA%\\Packages\\MSTeams_8wekyb3d8bbwe\\LocalCache\\Microsoft\\MSTeams\\EBWebView\\*\\Cache|%LOCALAPPDATA%\\Packages\\MSTeams_8wekyb3d8bbwe\\LocalCache\\Microsoft\\MSTeams\\EBWebView\\*\\Code Cache|%LOCALAPPDATA%\\Packages\\MSTeams_8wekyb3d8bbwe\\LocalCache\\Microsoft\\MSTeams\\EBWebView\\*\\GPUCache", Safe, 0, "Teams.exe|ms-teams.exe", "*", "", true, 0, Folder, true, "", "teams"),
    t(Messengers, "Telegram", Some("Cache de mídia"), "%APPDATA%\\Telegram Desktop\\tdata\\user_data\\cache|%APPDATA%\\Telegram Desktop\\tdata\\user_data\\media_cache", Safe, 0, "Telegram.exe", "*", "", true, 0, Folder, false, "Fotos e vídeos das conversas são baixados de novo quando você os abrir.", "telegram"),
    t(Other, "Claude", Some("Cache"), "%APPDATA%\\Claude\\Cache|%APPDATA%\\Claude\\Code Cache|%APPDATA%\\Claude\\GPUCache", Safe, 0, "claude.exe", "*", "", true, 0, Folder, true, "", "claude"),
    t(Other, "Figma", Some("Cache"), "%APPDATA%\\Figma\\Cache|%APPDATA%\\Figma\\Code Cache|%APPDATA%\\Figma\\GPUCache|%APPDATA%\\Figma\\*\\Cache|%APPDATA%\\Figma\\*\\Code Cache|%APPDATA%\\Figma\\*\\GPUCache", Safe, 0, "Figma.exe", "*", "", true, 0, Folder, true, "", "figma"),
];

// Detecção automática de caches de apps Chromium/Electron/WebView2 (bloco "deteccao").
pub const DETECT_ON: bool = true;
pub const DETECT_DEPTH: u32 = 4;
pub const DETECT_BASES: &[&str] = &["%APPDATA%", "%LOCALAPPDATA%", "%USERPROFILE%\\AppData\\LocalLow", "%LOCALAPPDATA%\\Packages\\*\\LocalCache"];
pub const DETECT_MARKERS: &[&str] = &["Cache", "Code Cache", "GPUCache"];
pub const DETECT_FOLDERS: &[&str] = &["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "Service Worker\\CacheStorage", "Service Worker\\ScriptCache", "Crashpad\\reports"];
pub const DETECT_PARENT_FOLDERS: &[&str] = &["ShaderCache", "GrShaderCache", "GraphiteDawnCache", "Crashpad\\reports"];
pub const DETECT_NAMES: &[(&str, &str)] = &[("discord", "Discord"), ("Opera Software", "Opera"), ("Google", "Google (outros apps)"), ("Voicemod.exe", "Voicemod"), ("EpicGamesLauncher", "Epic Games Launcher"), ("Epic Games", "Epic Games"), ("hydralauncher", "Hydra Launcher"), ("WhatsAppDesktop", "WhatsApp"), ("SpotifyMusic", "Spotify"), ("com.freepik.magnific.desktop", "Magnific"), ("CocCoc", "Cốc Cốc"), ("Code", "VS Code"), ("Codex", "Codex"), ("AcroCef", "Acrobat")];
pub const DETECT_GROUPS: &[(&str, &str)] = &[("Steam", "Jogos"), ("EpicGamesLauncher", "Jogos"), ("Epic Games", "Jogos"), ("hydralauncher", "Jogos"), ("WeMod", "Jogos"), ("GOG.com", "Jogos"), ("Battle.net", "Jogos"), ("WhatsAppDesktop", "Mensageiros"), ("Telegram Desktop", "Mensageiros"), ("Signal", "Mensageiros"), ("Code", "Desenvolvimento"), ("Cursor", "Desenvolvimento"), ("Codex", "Desenvolvimento"), ("GitHub Desktop", "Desenvolvimento"), ("Postman", "Desenvolvimento"), ("Adobe", "Adobe"), ("AcroCef", "Adobe")];

#[cfg(test)]
mod tests {
    use super::*;
    /// Textos entre aspas do C++ (L"..."), na ordem, com \\ e \" desfeitos.
    fn strings(line: &str) -> Vec<String> {
        let (mut out, mut c) = (vec![], line.chars().peekable());
        while let Some(x) = c.next() {
            if x != 'L' || c.peek() != Some(&'"') { continue; }
            c.next();
            let mut s = String::new();
            while let Some(y) = c.next() { match y { '"' => break, '\\' => s.extend(c.next()), y => s.push(y) } }
            out.push(s);
        }
        out
    }
    #[test]
    fn igual_ao_cpp() {
        let src = include_str!("../../../CleanTargets.h");
        let rows: Vec<&str> = src.lines().filter(|l| l.starts_with("    {kG")).collect();
        assert_eq!(rows.len(), TARGETS.len());
        for (l, t) in rows.iter().zip(&TARGETS) {
            let mut want = vec![t.item];
            want.extend(t.leaf);
            want.extend([t.paths, t.procs, t.pattern, t.exclude, t.note, t.id]);
            assert_eq!(strings(l), want);
            let risk = match t.risk { Safe => "kSafe", Review => "kReview", Inform => "kInform" };
            let kind = match t.kind { Folder => "kFolder", Scratch => "kScratch", RecycleBin => "kRecycleBin" };
            let group = ["kGSystem", "kGBrowsers", "kGAdobe", "kGMessengers", "kGDev", "kGGames", "kGOther"][t.group as usize];
            assert!(l.starts_with(&format!("    {{{group}, ")) && l.contains(&format!(", {risk}, {}, L\"", t.age_hours)) && l.contains(&format!(", {}, {}, {kind}, {}, L\"", t.recursive, t.keep_newest, t.on)), "{}", t.id);
        }
        let list = |n: &str| strings(src.lines().find(|l| l.contains(&format!(" {n}["))).unwrap());
        assert_eq!((list("kDetectBases"), list("kDetectMarkers")), (own(DETECT_BASES), own(DETECT_MARKERS)));
        assert_eq!((list("kDetectFolders"), list("kDetectParentFolders")), (own(DETECT_FOLDERS), own(DETECT_PARENT_FOLDERS)));
        let flat = |p: &[(&str, &str)]| p.iter().flat_map(|x| [x.0.to_string(), x.1.to_string()]).collect::<Vec<_>>();
        assert_eq!((list("kDetectNames"), list("kDetectGroups")), (flat(DETECT_NAMES), flat(DETECT_GROUPS)));
        assert!(src.contains(&format!("kDetectDepth = {DETECT_DEPTH};")) && src.contains(&format!("kDetectOn = {DETECT_ON};")));
    }
    fn own(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
}
