// clean.rs - Limpeza (antigo Crispy Clean): encontra e remove arquivos descartáveis (Clean.h). A janela fica em app/clean_ui.rs.
//
// Regras de segurança, conferidas de novo a cada arquivo, na hora de apagar:
//  - só raízes da tabela TARGETS, dentro do perfil, do ProgramData ou da TEMP; nunca a raiz em si;
//  - nada dentro de Documentos, Área de Trabalho, Downloads, Imagens, Vídeos, Músicas e OneDrive;
//  - arquivos de trabalho (.psd, .ai, .indd, .prproj, .aep, .pdf…) nunca saem, mesmo dentro de um alvo;
//  - links (junções, links simbólicos) nunca são seguidos, nem como raiz nem no meio do caminho;
//  - as pastas do próprio Vizu ficam de fora (o instalador e as atualizações passam pela TEMP);
//  - respeita a idade mínima de cada alvo (o que foi mexido há pouco pode estar em uso);
//  - o que estiver em uso fica: o Windows recusa e a Limpeza só conta como "ficou".
// Risco: Seguro sai de vez; Revisar vai para a Lixeira; Informar só mede.
//
// Caminhos são UTF-16 cru (`Wide`): um nome inválido em Unicode precisa ser comparado e apagado exatamente como é.
// Discos e textos de tamanho estão em disks.rs.
use crate::{clean_targets::*, disks, error::Res, text::{from_wide, hs}, win::Handle};
use std::{collections::HashSet, sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex, OnceLock}, time::{Duration, Instant}};
use windows::{core::{BOOL, HSTRING}, Win32::{
    Foundation::*, Storage::FileSystem::*, System::{Com::*, Diagnostics::ToolHelp::*, Environment::ExpandEnvironmentStringsW, LibraryLoader::GetModuleFileNameW, SystemInformation::GetSystemTimeAsFileTime}, UI::{Shell::*, WindowsAndMessaging::*}}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group { System, Browsers, Adobe, Messengers, Dev, Games, Other }
pub const GROUPS: [Group; 7] = [Group::System, Group::Browsers, Group::Adobe, Group::Messengers, Group::Dev, Group::Games, Group::Other];
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Risk { #[default] Safe, Review, Inform }
/// Scratch: "Photoshop Temp<n>" na raiz de cada disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Folder, Scratch, RecycleBin }

/// Mesmos campos do targets.json do Crispy Clean. Listas separadas por '|'.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub group: Group,
    /// Programa ou local ("Google Chrome").
    pub item: &'static str,
    /// Pasta dentro dele ("Cache"); None = o item é a própria pasta.
    pub leaf: Option<&'static str>,
    /// Com variáveis de ambiente; "*" e "?" casam com uma pasta por nível.
    pub paths: &'static str,
    pub risk: Risk,
    /// Idade mínima; -1 = a das Configurações (temporários).
    pub age_hours: i32,
    /// Programas que usam a pasta (precisam estar fechados para limpar tudo).
    pub procs: &'static str,
    /// Nomes de arquivo ("*" = todos) e nomes a pular (arquivo ou pasta).
    pub pattern: &'static str, pub exclude: &'static str,
    pub recursive: bool,
    /// Entre pastas irmãs de versão (app-1.0.9, app-1.0.10), poupa as N mais novas.
    pub keep_newest: usize,
    pub kind: Kind,
    /// Marcado por padrão.
    pub on: bool,
    /// Consequência (ou como limpar, nos que só informam).
    pub note: &'static str,
    pub id: &'static str,
}

// ---------- utilidades ----------

pub type Wide = Vec<u16>;
const SEP: u16 = b'\\' as u16;
const HOUR: u64 = 3600 * 10_000_000;
fn wide(s: &str) -> Wide { s.encode_utf16().collect() }
fn ft(f: FILETIME) -> u64 { (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 }
fn now() -> u64 { ft(unsafe { GetSystemTimeAsFileTime() }) }
fn join(a: &[u16], b: &[u16]) -> Wide { let mut v = Vec::with_capacity(a.len() + b.len() + 1); v.extend(a); v.push(SEP); v.extend(b); v }
fn has(s: &[u16], part: &str) -> bool { let p = wide(part); s.windows(p.len()).any(|w| w == p) }

/// Minúsculas como o Windows compara nomes, com '/' virando '\'.
fn lower(s: &[u16]) -> Wide {
    let mut v: Wide = s.iter().map(|&c| match c { 0x2F => SEP, 0x41..=0x5A => c + 32, c => c }).collect();
    if !v.iter().all(|c| *c < 128) { unsafe { CharLowerBuffW(&mut v); } }
    v
}
fn same(a: &[u16], b: &[u16]) -> bool { a == b || lower(a) == lower(b) }

/// Troca as %VARIÁVEIS%, tira a barra do fim e o nome curto 8.3. Vazio se alguma variável não existir.
fn expand(s: &str) -> Wide {
    if s.is_empty() { return vec![]; }
    let mut b = [0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(&hs(s), Some(&mut b)) } as usize;
    if n == 0 || n > b.len() { return vec![]; }
    let mut r = b[..n - 1].to_vec();
    if r.contains(&(b'%' as u16)) { return vec![]; } // variável que não existe
    while r.len() > 3 && matches!(r.last(), Some(0x5C | 0x2F)) { r.pop(); }
    if r.contains(&(b'~' as u16)) && !wild(&r) {
        let n = unsafe { GetLongPathNameW(&HSTRING::from_wide(&r), Some(&mut b)) } as usize;
        if n > 0 && n < b.len() { r = b[..n].to_vec(); }
    }
    r
}
fn wild(s: &[u16]) -> bool { s.iter().any(|&c| c == b'*' as u16 || c == b'?' as u16) }
/// Listas da tabela. ';' só separa padrões de nome, nunca caminhos.
pub fn split(s: &str) -> impl Iterator<Item = &str> { s.split(['|', ';']).filter(|x| !x.is_empty()) }
/// Curinga de nome de arquivo (* e ?), sem diferenciar maiúsculas; os dois já em minúsculas.
fn matches(pat: &[u16], s: &[u16]) -> bool {
    const STAR: u16 = b'*' as u16;
    match pat.first() {
        None => s.is_empty(),
        Some(&STAR) => {
            let rest = &pat[pat.iter().take_while(|c| **c == STAR).count()..];
            rest.is_empty() || (0..s.len()).any(|i| matches(rest, &s[i..]))
        }
        Some(&c) => s.first().is_some_and(|&x| c == b'?' as u16 || c == x) && matches(&pat[1..], &s[1..]),
    }
}

/// `child` está estritamente dentro de `parent`?
fn inside(parent: &[u16], child: &[u16]) -> bool { inside_low(&lower(parent), &lower(child)) }
fn inside_low(p: &[u16], c: &[u16]) -> bool {
    let p = &p[..p.iter().rposition(|x| *x != SEP).map_or(0, |i| i + 1)];
    c.len() > p.len() + 1 && c.starts_with(p) && c[p.len()] == SEP
}
fn same_or_inside(a: &[u16], b: &[u16]) -> bool { let (a, b) = (lower(a), lower(b)); a == b || inside_low(&a, &b) }

/// Caminhos com mais de 248 caracteres (caches do Service Worker passam fácil) só funcionam com o prefixo \\?\.
fn long(p: &[u16]) -> HSTRING {
    if p.len() < 240 || p.starts_with(&wide(r"\\?\")) || p[1] != b':' as u16 { return HSTRING::from_wide(p); }
    HSTRING::from_wide(&[&wide(r"\\?\")[..], p].concat())
}
fn attributes(p: &[u16]) -> Option<u32> { match unsafe { GetFileAttributesW(&long(p)) } { INVALID_FILE_ATTRIBUTES => None, a => Some(a) } }
fn is_dir(a: u32) -> bool { a & FILE_ATTRIBUTE_DIRECTORY.0 != 0 }
fn is_link(a: u32) -> bool { a & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 }
/// Pasta de verdade: existe e não é link.
fn real_dir(p: &[u16]) -> bool { attributes(p).is_some_and(|a| is_dir(a) && !is_link(a)) }

/// Caminho real (resolve links no meio do caminho). None se não existir.
fn real_path(p: &[u16]) -> Option<Wide> {
    let h = Handle::new(unsafe { CreateFileW(&long(p), 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok()?)?;
    let mut b = [0u16; 4096];
    let n = unsafe { GetFinalPathNameByHandleW(h.raw(), &mut b, FILE_NAME_NORMALIZED) } as usize;
    if n == 0 || n >= b.len() { return None; }
    let r = &b[..n];
    Some(if let Some(x) = r.strip_prefix(&wide(r"\\?\UNC\")[..]) { [&wide(r"\\")[..], x].concat() } else { r.strip_prefix(&wide(r"\\?\")[..]).unwrap_or(r).to_vec() })
}

/// Arquivos de trabalho: nunca saem, mesmo dentro de um alvo.
fn blocked_ext(path: &[u16]) -> bool {
    const EXT: [&str; 20] = [".psd", ".psb", ".psdt", ".ai", ".ait", ".indd", ".indt", ".idml", ".prproj", ".aep", ".aet", ".pdf", ".cdr", ".af", ".afdesign", ".afphoto", ".afpub", ".sketch", ".fig", ".xd"];
    let Some(dot) = path.iter().rposition(|&c| c == b'.' as u16 || c == SEP).filter(|&i| path[i] == b'.' as u16) else { return false };
    let e = lower(&path[dot..]);
    EXT.iter().any(|x| e == wide(x))
}

/// Entradas de uma pasta, sem "." e "..". Err(código) se não deu para abrir.
struct Find { h: HANDLE, fd: WIN32_FIND_DATAW, first: bool }
impl Find {
    fn new(pattern: &[u16], dirs_only: bool) -> Result<Self, WIN32_ERROR> {
        let mut fd = WIN32_FIND_DATAW::default();
        let op = if dirs_only { FindExSearchLimitToDirectories } else { FindExSearchNameMatch };
        match unsafe { FindFirstFileExW(&long(pattern), FindExInfoBasic, &mut fd as *mut _ as _, op, None, FIND_FIRST_EX_LARGE_FETCH) } {
            Ok(h) => Ok(Self { h, fd, first: true }),
            Err(_) => Err(unsafe { GetLastError() }),
        }
    }
}
struct Entry { name: Wide, attr: u32, size: u64, written: u64, created: u64 }
impl Iterator for Find {
    type Item = Entry;
    fn next(&mut self) -> Option<Entry> {
        loop {
            if !std::mem::take(&mut self.first) { unsafe { FindNextFileW(self.h, &mut self.fd) }.ok()?; }
            let n = &self.fd.cFileName;
            let name = &n[..n.iter().position(|c| *c == 0).unwrap_or(n.len())];
            if name == [b'.' as u16] || name == [b'.' as u16; 2] { continue; }
            return Some(Entry { name: name.to_vec(), attr: self.fd.dwFileAttributes, size: (self.fd.nFileSizeHigh as u64) << 32 | self.fd.nFileSizeLow as u64, written: ft(self.fd.ftLastWriteTime), created: ft(self.fd.ftCreationTime) });
        }
    }
}
impl Drop for Find { fn drop(&mut self) { unsafe { let _ = FindClose(self.h); } } }
/// Nomes das subpastas de verdade (sem links).
fn sub_dirs(dir: &[u16]) -> Vec<Wide> {
    Find::new(&join(dir, &[b'*' as u16]), true).into_iter().flatten().filter(|e| is_dir(e.attr) && !is_link(e.attr)).map(|e| e.name).collect()
}

// ---------- contexto de proteção ----------

#[derive(Debug, Clone, Default)]
struct Context {
    /// Raízes onde um alvo pode estar (estritamente dentro).
    allowed: Vec<Wide>,
    /// Nada dentro delas.
    personal: Vec<Wide>,
    /// Um alvo nunca pode ser igual a uma destas nem conter uma delas.
    ancestors: Vec<Wide>,
    /// Windows e Arquivos de Programas: proibidos (o Vizu não pede administrador).
    system: Vec<Wide>,
    /// Pastas e arquivos do próprio Vizu.
    own: Vec<Wide>,
    /// Única raiz permitida que pode ser limpa por inteiro.
    temp: Wide,
}
/// O contexto deste PC, montado uma vez.
fn ctx() -> &'static Context { static C: OnceLock<Context> = OnceLock::new(); C.get_or_init(Context::of_this_pc) }

impl Context {
    fn of_this_pc() -> Self {
        let vars = |l: &[&str]| -> Vec<Wide> { l.iter().map(|v| expand(v)).filter(|e| e.len() > 3).collect() };
        let mut c = Self {
            allowed: vars(&["%USERPROFILE%", "%ProgramData%", "%LOCALAPPDATA%", "%APPDATA%", "%TEMP%"]),
            ancestors: vars(&["%USERPROFILE%", "%APPDATA%", "%LOCALAPPDATA%", r"%USERPROFILE%\AppData\LocalLow", "%ProgramData%"]),
            system: vars(&["%SystemRoot%", "%ProgramFiles%", "%ProgramFiles(x86)%"]),
            temp: expand("%TEMP%"), ..Default::default()
        };
        let home = expand("%USERPROFILE%");
        if home.len() > 3 {
            c.personal.extend(["Documents", "Desktop", "Downloads", "Pictures", "Videos", "Music"].map(|n| join(&home, &wide(n))));
            c.personal.extend(Find::new(&join(&home, &wide("OneDrive*")), true).into_iter().flatten().map(|e| join(&home, &e.name)));
        }
        for id in [&FOLDERID_Documents, &FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music] { // pastas redirecionadas (OneDrive, outro disco)
            unsafe { if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) { c.personal.push(p.as_wide().to_vec()); CoTaskMemFree(Some(p.0 as _)); } }
        }
        let local = expand("%LOCALAPPDATA%");
        if local.len() > 3 { c.own.extend([r"Programs\DesignThumbs", "DesignThumbs"].map(|n| join(&local, &wide(n)))); }
        let mut me = [0u16; 2048];
        let n = unsafe { GetModuleFileNameW(None, &mut me) } as usize;
        c.own.push(me[..n].to_vec());
        c.own.retain(|o| !o.is_empty());
        c
    }

    /// Pode ser a raiz de um alvo? Pasta real, sem link no caminho, dentro de uma raiz permitida, fora das pessoais.
    fn safe_root(&self, path: &[u16]) -> bool {
        if path.len() < 4 || path[1] != b':' as u16 || path[2] != SEP || has(path, r"\..") || has(path, r"..\") || !real_dir(path) { return false; }
        if real_path(path).is_none_or(|r| lower(&r) != lower(path)) { return false; } // algum trecho do caminho é link
        let mut ok = !self.temp.is_empty() && same(path, &self.temp);
        ok |= self.allowed.iter().any(|r| inside(r, path));
        ok && !self.personal.iter().any(|p| same_or_inside(p, path) || inside(path, p))
            && !self.ancestors.iter().any(|a| same_or_inside(path, a))
            && !self.system.iter().any(|s| same_or_inside(path, s) || inside(s, path))
            && !self.own.iter().any(|o| same_or_inside(o, path) || inside(path, o))
    }

    /// Confere um arquivo ou pasta imediatamente antes de apagar (validarItem do Crispy Clean).
    /// `parent_ok`: a pasta do arquivo anterior, já conferida.
    fn safe_item(&self, root: &[u16], path: &[u16], dir: bool, parent_ok: Option<&mut Wide>) -> bool {
        if !inside(root, path) || has(path, r"\..") || (!dir && blocked_ext(path)) { return false; }
        if self.personal.iter().chain(&self.own).any(|p| same_or_inside(p, path)) { return false; }
        if attributes(path).is_none_or(|a| is_link(a) || is_dir(a) != dir) { return false; }
        let parent = parent_of(path);
        if parent_ok.as_ref().is_some_and(|p| p.as_slice() == parent) { return true; }
        // Nenhuma pasta entre a raiz (já conferida por safe_root) e o arquivo pode ser link: um link trocado depois da
        // análise apontaria para fora do alvo. Olha pasta por pasta (funciona com caminhos longos, ao contrário do caminho real).
        let mut i = root.len();
        while i < parent.len() {
            i = parent[i + 1..].iter().position(|c| *c == SEP).map_or(parent.len(), |j| i + 1 + j);
            if !real_dir(&parent[..i]) { return false; }
        }
        if let Some(p) = parent_ok { *p = parent.to_vec(); }
        true
    }

    // ---------- raízes ----------

    fn roots(&self, t: &Target) -> Vec<Wide> {
        let mut out: Vec<Wide> = vec![];
        for raw in t.paths.split('|').filter(|p| !p.is_empty()) {
            let mut cand = expand_wildcards(&expand(raw));
            if t.keep_newest > 0 { // poupa as N versões mais novas entre pastas irmãs
                cand.sort_by(|a, b| lower(parent_of(a)).cmp(&lower(parent_of(b))).then_with(|| version_cmp(name_of(a), name_of(b))));
                cand = cand.chunk_by(|a, b| same(parent_of(a), parent_of(b))).flat_map(|g| &g[..g.len().saturating_sub(t.keep_newest)]).cloned().collect();
            }
            for c in cand { if self.safe_root(&c) && !out.iter().any(|o| same(o, &c)) { out.push(c); } }
        }
        out
    }

    // ---------- percorrer ----------

    /// Percorre o conteúdo de uma raiz sem seguir links. `on_file(caminho, tamanho)` para cada arquivo que pode sair.
    /// `dirs` recebe as subpastas com a data de criação lida antes de apagar (para tirar as vazias depois).
    fn walk(&self, root: &[u16], t: &Target, cutoff: u64, c: &mut Counters, on_file: &mut dyn FnMut(&[u16], u64), mut dirs: Option<&mut Vec<(Wide, u64)>>, stop: &AtomicBool) {
        let list = |s: &str| split(s).map(|p| lower(&wide(p))).collect::<Vec<_>>();
        let (mut pats, excl) = (list(t.pattern), list(t.exclude));
        if pats.is_empty() { pats.push(vec![b'*' as u16]); }
        let own: Vec<Wide> = self.own.iter().map(|o| lower(o)).collect();
        let mut stack = vec![root.to_vec()];
        while let Some(dir) = stack.pop() {
            if stop.load(Relaxed) { return; }
            let found = match Find::new(&join(&dir, &[b'*' as u16]), false) { Ok(f) => f, Err(e) => { if e == ERROR_ACCESS_DENIED { c.no_access += 1; } continue; } };
            for e in found {
                let name = lower(&e.name);
                if excl.iter().any(|p| matches(p, &name)) { continue; }
                if is_link(e.attr) { c.links += 1; continue; }
                let full = join(&dir, &e.name);
                let low = lower(&full);
                if own.iter().any(|o| *o == low || inside_low(o, &low)) { continue; }
                if is_dir(e.attr) {
                    if t.recursive && stack.len() < 100_000 { if let Some(d) = &mut dirs { d.push((full.clone(), e.created)); } stack.push(full); }
                    continue;
                }
                if !pats.iter().any(|p| matches(p, &name)) { continue; }
                if cutoff != 0 && e.written > cutoff { c.recent += 1; continue; }
                if blocked_ext(&full) { c.protected_files += 1; c.protected_bytes += e.size; continue; }
                on_file(&full, e.size);
            }
        }
    }

    /// Mede uma folha. Com o programa aberto, arquivos grandes em uso ficam fora do total.
    fn measure(&self, l: &mut Leaf, age_days: u32, stop: &AtomicBool) {
        let t = l.target;
        let (mut c, cutoff, test) = (Counters::default(), cutoff(t, age_days), t.kind == Kind::Scratch || any_running(t.procs));
        let (mut bytes, mut files, mut in_use) = (0, 0, 0);
        let mut on_file = |p: &[u16], size: u64| { if test && size >= 1 << 20 && file_in_use(p) { in_use += size; } else { bytes += size; files += 1; } };
        l.roots.clear();
        if t.kind == Kind::Scratch {
            for d in disks::roots() { let d = wide(&d); let mut any = false; scratch(&d, &mut |p, s| { any = true; on_file(p, s); }); if any { l.roots.push(d); } }
        } else {
            for r in self.roots(t) { self.walk(&r, t, cutoff, &mut c, &mut on_file, None, stop); l.roots.push(r); }
        }
        (l.bytes, l.files, l.in_use, l.protected_bytes, l.protected_files) = (bytes, files, in_use, c.protected_bytes, c.protected_files);
    }

    // ---------- detecção automática (detect.js do Crispy Clean) ----------
    // Um "perfil" é uma pasta com pelo menos duas pastas-marcador (Cache, Code Cache, GPUCache). Só entram as pastas da
    // lista DETECT_FOLDERS (e DETECT_PARENT_FOLDERS, ao lado do perfil); safe_root continua valendo para cada uma.
    fn detect(&self, bases: &[Wide]) -> Vec<&'static Target> {
        if !DETECT_ON { return vec![]; }
        const SKIP: [&str; 6] = ["temp", "node_modules", ".git", "packages", "programs", "microsoft"];
        struct App { name: Wide, roots: Vec<Wide>, browser: bool }
        let covered: Vec<Wide> = TARGETS.iter().flat_map(|t| self.roots(t)).collect(); // raízes que a tabela já cobre
        let is = |k: &[u16], s: &str| same(k, &wide(s));
        let mut apps: Vec<App> = vec![];
        for base in bases.iter().flat_map(|b| expand_wildcards(b)) {
            let mut stack = vec![(base.clone(), 0)];
            while let Some((dir, depth)) = stack.pop() {
                let kids = sub_dirs(&dir);
                let profile = dir != base && DETECT_MARKERS.iter().filter(|m| kids.iter().any(|k| is(k, m))).count() >= 2;
                if profile {
                    let near = |at: &[u16], l: &[&str]| l.iter().map(|f| join(at, &wide(f))).filter(|p| real_dir(p) && !covered.iter().any(|c| same_or_inside(c, p) || same_or_inside(p, c))).collect::<Vec<_>>();
                    let roots = [near(&dir, DETECT_FOLDERS), near(parent_of(&dir), DETECT_PARENT_FOLDERS)].concat();
                    if !roots.is_empty() {
                        let (name, full) = (app_name(&base, &dir), lower(&join(&dir, &[])));
                        let at = apps.iter().position(|a| same(&a.name, &name)).unwrap_or_else(|| { apps.push(App { name, roots: vec![], browser: false }); apps.len() - 1 });
                        let a = &mut apps[at];
                        for r in roots { if !a.roots.iter().any(|q| same(q, &r)) { a.roots.push(r); } }
                        a.browser |= has(&full, r"\user data\");
                    }
                }
                if depth >= DETECT_DEPTH { continue; }
                for k in kids {
                    if SKIP.iter().any(|x| is(&k, x)) || (profile && DETECT_FOLDERS.iter().any(|f| is(&k, f.split('\\').next().unwrap_or(f)))) { continue; }
                    stack.push((join(&dir, &k), depth + 1));
                }
            }
        }
        apps.sort_by_key(|a| lower(&a.name));
        apps.into_iter().map(|a| detected(&from_wide(&a.name), &a.roots, a.browser)).collect()
    }

    // ---------- limpeza ----------

    /// Limpa uma folha marcada. Refaz a varredura com as mesmas regras (o que mudou desde a análise fica)
    /// e confere cada arquivo de novo. Seguro: apaga de vez. Revisar: Lixeira (ou de vez, se `permanent`).
    fn clean(&self, l: &Leaf, age_days: u32, permanent: bool, stop: &AtomicBool, tick: &mut dyn FnMut(u64)) -> Outcome {
        let (mut o, t) = (Outcome::default(), l.target);
        if t.risk == Risk::Inform { return o; }
        if t.kind == Kind::RecycleBin {
            let before = recycle_bin().map_or(0, |x| x.0);
            empty_recycle_bin(None);
            o.removed = before.saturating_sub(recycle_bin().map_or(0, |x| x.0));
            o.kept = before - o.removed;
            tick(o.removed);
            return o;
        }
        let recycle = t.risk == Risk::Review && !permanent;
        o.recycled = recycle;
        let cutoff = cutoff(t, age_days);
        let mut to_recycle: Vec<(Wide, u64)> = vec![];
        let mut run = |root: &[u16], scr: bool| {
            let (mut c, mut dirs, mut parent_ok) = (Counters::default(), vec![], vec![]);
            let mut on_file = |p: &[u16], size: u64| {
                if stop.load(Relaxed) { return; }
                let ok = if scr { p.len() > 3 && !p[3..].contains(&SEP) && !file_in_use(p) } else { self.safe_item(root, p, false, Some(&mut parent_ok)) };
                if !ok { o.keep(size); } else if recycle { to_recycle.push((p.to_vec(), size)); }
                else if unsafe { DeleteFileW(&long(p)).is_ok() || GetLastError() == ERROR_FILE_NOT_FOUND } { o.remove(size); tick(size); } else { o.keep(size); }
            };
            if scr { scratch(root, &mut on_file); } else { self.walk(root, t, cutoff, &mut c, &mut on_file, Some(&mut dirs), stop); }
            if recycle || scr || stop.load(Relaxed) { return; }
            dirs.sort_by_key(|d| std::cmp::Reverse(d.0.len())); // subpastas que ficaram vazias (nunca a raiz); RemoveDirectory falha se houver conteúdo
            for (d, created) in dirs {
                if cutoff != 0 && created > cutoff { continue; } // criada há pouco: pode ser de um programa rodando
                if self.safe_item(root, &d, true, None) { unsafe { let _ = RemoveDirectoryW(&long(&d)); } }
            }
        };
        if t.kind == Kind::Scratch { for d in disks::roots() { run(&wide(&d), true); } } else { for r in self.roots(t) { if stop.load(Relaxed) { break; } run(&r, false); } }
        if !to_recycle.is_empty() && !stop.load(Relaxed) {
            if let Err(e) = recycle_files(to_recycle.iter().map(|f| f.0.as_slice())) { crate::diag_hr!("limpeza: Lixeira falhou", e); }
        }
        for (p, size) in to_recycle { if attributes(&p).is_none() { o.remove(size); tick(size); } else { o.keep(size); } }
        o
    }
}

/// Expande curingas (uma pasta por nível, nunca seguindo links) e devolve as pastas que existem.
fn expand_wildcards(path: &[u16]) -> Vec<Wide> {
    if path.len() < 3 || path[1] != b':' as u16 { return vec![]; }
    let mut cur = vec![path[..2].to_vec()];
    for seg in path[3..].split(|c| *c == SEP).filter(|s| !s.is_empty()) {
        cur = if wild(seg) {
            let pat = lower(seg);
            cur.iter().flat_map(|b| sub_dirs(b).into_iter().filter(|n| matches(&pat, &lower(n))).map(|n| join(b, &n)).collect::<Vec<_>>()).collect()
        } else { cur.iter().map(|b| join(b, seg)).collect() };
    }
    cur.retain(|p| attributes(p).is_some_and(is_dir));
    cur
}
/// "app-1.0.10" > "app-1.0.9"
fn version_cmp(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    let (a, b) = (lower(a), lower(b));
    let (mut i, mut j) = (0, 0);
    let digit = |s: &[u16], i: usize| s.get(i).and_then(|c| char::from_u32(*c as u32)).and_then(|c| c.to_digit(10));
    let number = |s: &[u16], i: &mut usize| { let mut n = 0u64; while let Some(d) = digit(s, *i) { n = n.wrapping_mul(10).wrapping_add(d as u64); *i += 1; } n };
    while i < a.len() && j < b.len() {
        let o = if digit(&a, i).is_some() && digit(&b, j).is_some() { number(&a, &mut i).cmp(&number(&b, &mut j)) } else { i += 1; j += 1; a[i - 1].cmp(&b[j - 1]) };
        if o.is_ne() { return o; }
    }
    (a.len() - i).cmp(&(b.len() - j))
}
fn parent_of(p: &[u16]) -> &[u16] { &p[..p.iter().rposition(|c| *c == SEP).unwrap_or(0)] }
fn name_of(p: &[u16]) -> &[u16] { &p[p.iter().rposition(|c| *c == SEP).map_or(0, |i| i + 1)..] }

#[derive(Debug, Clone, Default)]
struct Counters { protected_bytes: u64, recent: usize, links: usize, no_access: usize, protected_files: usize }

fn cutoff(t: &Target, age_days: u32) -> u64 {
    match if t.age_hours < 0 { age_days as u64 * 24 } else { t.age_hours as u64 } { 0 => 0, h => now() - h * HOUR }
}

/// Arquivos de rascunho do Photoshop: só "Photoshop Temp<números>", direto na raiz do disco ("C:\"), sem subpastas.
fn scratch(disk: &[u16], on_file: &mut dyn FnMut(&[u16], u64)) {
    let prefix = wide("photoshop temp");
    for e in Find::new(&[disk, &wide("Photoshop Temp*")].concat(), false).into_iter().flatten() {
        if is_dir(e.attr) || is_link(e.attr) { continue; }
        let digits = |n: &[u16]| !n.is_empty() && n.iter().all(|c| (0x30..=0x39).contains(c));
        if lower(&e.name).strip_prefix(&prefix[..]).is_some_and(digits) { on_file(&[disk, &e.name].concat(), e.size); }
    }
}
fn file_in_use(p: &[u16]) -> bool {
    unsafe {
        match CreateFileW(&long(p), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) {
            Ok(h) => { let _ = CloseHandle(h); false }
            Err(_) => matches!(GetLastError(), ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_ACCESS_DENIED),
        }
    }
}

// ---------- Lixeira ----------

/// Tamanho e quantidade de itens. None: vazia ou não deu para ler.
fn recycle_bin() -> Option<(u64, usize)> {
    let mut q = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut q) }.ok().filter(|_| { q.i64Size > 0 }).map(|_| (q.i64Size as u64, q.i64NumItems as usize))
}
/// Esvazia sem perguntar: quem chama já perguntou.
pub fn empty_recycle_bin(owner: Option<HWND>) { unsafe { let _ = SHEmptyRecycleBinW(owner, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND); } }
/// Precisa de COM na thread. O que estiver em uso é pulado.
fn recycle_files<'a>(files: impl Iterator<Item = &'a [u16]>) -> windows::core::Result<()> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD)?; // sem estas opções não apaga nada
        for f in files { if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from_wide(f), None) { let _ = op.DeleteItem(&i, None); } }
        op.PerformOperations()
    }
}

// ---------- programas abertos ----------

fn processes() -> Vec<(u32, String)> {
    let mut out = vec![];
    unsafe {
        let Some(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok().and_then(Handle::new) else { return out };
        let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s.raw(), &mut pe).is_ok();
        while ok { out.push((pe.th32ProcessID, crate::text::lower(&from_wide(&pe.szExeFile)))); ok = Process32NextW(s.raw(), &mut pe).is_ok(); }
    }
    out
}
/// Nomes dos .exe abertos, em minúsculas.
pub fn running_exes() -> HashSet<String> { processes().into_iter().map(|p| p.1).collect() }
fn any_running(procs: &str) -> bool { if procs.is_empty() { return false; } let r = running_exes(); split(procs).any(|p| r.contains(&crate::text::lower(p))) }

/// Pede para o programa fechar como um clique no X: quem tem trabalho não salvo pergunta antes. Nunca força.
/// false = continuou aberto.
pub fn close_program(exe: &str, timeout: Duration) -> Res<bool> {
    let exe = crate::text::lower(exe);
    let pids: Vec<u32> = processes().into_iter().filter(|p| p.1 == exe).map(|p| p.0).collect();
    unsafe extern "system" fn ask(w: HWND, lp: LPARAM) -> BOOL {
        let (pids, mut pid) = (&*(lp.0 as *const Vec<u32>), 0);
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pids.contains(&pid) && IsWindowVisible(w).as_bool() && GetWindow(w, GW_OWNER).is_err() { let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)); }
        true.into()
    }
    unsafe { let _ = EnumWindows(Some(ask), LPARAM(&pids as *const _ as isize)); }
    let start = Instant::now();
    loop {
        if !running_exes().contains(&exe) { return Ok(true); }
        if start.elapsed() >= timeout { return Ok(false); }
        std::thread::sleep(Duration::from_millis(250));
    }
}

// ---------- análise ----------

#[derive(Debug, Clone)]
pub struct Leaf {
    pub target: &'static Target,
    pub name: &'static str,
    pub roots: Vec<Wide>,
    pub bytes: u64, pub in_use: u64, pub protected_bytes: u64, pub files: usize, pub protected_files: usize,
    pub on: bool,
}
impl Leaf {
    pub fn new(target: &'static Target) -> Self { Self { target, name: target.leaf.unwrap_or(target.item), roots: vec![], bytes: 0, in_use: 0, protected_bytes: 0, files: 0, protected_files: 0, on: false } }
    pub fn actionable(&self) -> bool { self.target.risk != Risk::Inform }
}
#[derive(Debug, Clone, Default)]
pub struct Item { pub name: &'static str, pub procs: Vec<String>, pub leaves: Vec<Leaf>, pub bytes: u64, pub risk: Risk }
#[derive(Debug, Clone, Default)]
pub struct GroupRes { pub items: Vec<Item>, pub bytes: u64, pub done: bool }
/// Um GroupRes por Group, na ordem de GROUPS.
#[derive(Debug, Clone, Default)]
pub struct Found { pub groups: [GroupRes; 7], pub total: u64 }
impl Found {
    pub fn leaves(&self) -> impl Iterator<Item = &Leaf> { self.groups.iter().flat_map(|g| &g.items).flat_map(|i| &i.leaves) }
    /// Tamanho do que está marcado.
    pub fn selected(&self) -> u64 { self.leaves().filter(|l| l.on).map(|l| l.bytes).sum() }
}

/// Analisa todos os grupos. `progress(número do grupo, resultado)` ao terminar cada um.
pub fn scan(age_days: u32, include_recycle: bool, stop: &AtomicBool, progress: &mut dyn FnMut(usize, &GroupRes)) -> Found {
    let c = ctx();
    let bases: Vec<Wide> = DETECT_BASES.iter().map(|b| expand(b)).filter(|b| !b.is_empty()).collect();
    let all: Vec<&'static Target> = TARGETS.iter().chain(c.detect(&bases)).collect();
    c.scan(&all, age_days, include_recycle, stop, progress)
}
/// Limpa uma folha marcada (precisa de COM na thread, por causa da Lixeira). `tick`: bytes que acabaram de sair.
pub fn clean_leaf(l: &Leaf, age_days: u32, permanent: bool, stop: &AtomicBool, tick: &mut dyn FnMut(u64)) -> Outcome { ctx().clean(l, age_days, permanent, stop, tick) }

impl Context {
    fn scan(&self, all: &[&'static Target], age_days: u32, include_recycle: bool, stop: &AtomicBool, progress: &mut dyn FnMut(usize, &GroupRes)) -> Found {
        let mut r = Found::default();
        for (n, g) in GROUPS.iter().enumerate() {
            if stop.load(Relaxed) { break; }
            let gr = &mut r.groups[n];
            for t in all.iter().filter(|t| t.group == *g) {
                if stop.load(Relaxed) { break; }
                let mut l = Leaf::new(t);
                if t.kind == Kind::RecycleBin {
                    let Some((b, n)) = recycle_bin().filter(|_| include_recycle) else { continue };
                    (l.bytes, l.files) = (b, n);
                } else { self.measure(&mut l, age_days, stop); }
                if l.bytes == 0 { continue; }
                l.on = t.on && t.risk != Risk::Inform;
                let at = gr.items.iter().position(|x| x.name == t.item).unwrap_or_else(|| {
                    gr.items.push(Item { name: t.item, procs: split(t.procs).map(Into::into).collect(), ..Default::default() });
                    gr.items.len() - 1
                });
                let it = &mut gr.items[at];
                it.risk = it.risk.max(t.risk);
                it.bytes += l.bytes;
                it.leaves.push(l);
            }
            gr.items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
            gr.bytes = gr.items.iter().map(|i| i.bytes).sum();
            r.total += gr.bytes;
            gr.done = true;
            progress(n, gr);
        }
        r
    }
}

/// "5319275A.WhatsAppDesktop_cv1g1gvanyjgm" -> "WhatsAppDesktop"; fora dos pacotes da loja, a primeira pasta depois da base.
fn app_name(base: &[u16], profile: &[u16]) -> Wide {
    let full = join(profile, &[]);
    let mark = wide(r"\packages\");
    if let Some(at) = lower(&full).windows(mark.len()).position(|w| w == mark) {
        let pkg = full[at + mark.len()..].split(|c| *c == SEP).next().unwrap_or_default();
        let pkg = &pkg[..pkg.iter().rposition(|c| *c == b'_' as u16).unwrap_or(pkg.len())];
        return pkg[pkg.iter().rposition(|c| *c == b'.' as u16).map_or(0, |i| i + 1)..].to_vec();
    }
    profile[base.len() + 1..].split(|c| *c == SEP).next().unwrap_or_default().to_vec()
}
/// O alvo deste app; o mesmo de uma análise anterior é reaproveitado (por isso pode viver para sempre).
fn detected(name: &str, roots: &[Wide], browser: bool) -> &'static Target {
    static SEEN: Mutex<Vec<&'static Target>> = Mutex::new(vec![]);
    let paths = roots.iter().map(|r| String::from_utf16_lossy(r)).collect::<Vec<_>>().join("|");
    let mut seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(t) = seen.iter().find(|t| t.paths == paths) { return t; }
    let look = |l: &[(&'static str, &'static str)]| l.iter().find(|x| crate::text::eq_ignore_case(x.0, name)).map(|x| x.1);
    let item: &'static str = look(DETECT_NAMES).unwrap_or_else(|| name.to_string().leak());
    let group = TARGETS.iter().find(|t| crate::text::eq_ignore_case(t.item, item)).map(|t| t.group) // "Discord" detectado fica junto do Discord da tabela
        .unwrap_or_else(|| match look(DETECT_GROUPS).unwrap_or(if browser { "Navegadores" } else { "Outros" }) {
            "Navegadores" => Group::Browsers, "Jogos" => Group::Games, "Mensageiros" => Group::Messengers, "Desenvolvimento" => Group::Dev, "Adobe" => Group::Adobe, "Sistema" => Group::System, _ => Group::Other });
    let t: &'static Target = Box::leak(Box::new(Target {
        group, item, leaf: None, paths: paths.leak(), risk: Risk::Safe, age_hours: 0, procs: "", pattern: "*", exclude: "", recursive: true, keep_newest: 0, kind: Kind::Folder, on: true,
        note: "Cache encontrado automaticamente. O app recria esses arquivos sozinho; a primeira abertura depois da limpeza pode ser um pouco mais lenta.", id: "auto",
    }));
    seen.push(t);
    t
}

#[derive(Debug, Clone, Default)]
pub struct Outcome { pub removed: u64, pub kept: u64, pub files_removed: usize, pub files_kept: usize, pub recycled: bool }
impl Outcome {
    fn remove(&mut self, size: u64) { self.removed += size; self.files_removed += 1; }
    fn keep(&mut self, size: u64) { self.kept += size; self.files_kept += 1; }
}

/// Mesmos casos do tests/clean_tests.cpp, numa pasta temporária isolada: o contexto de teste não alcança nada fora dela.
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::windows::{ffi::OsStrExt, fs::OpenOptionsExt}, path::{Path, PathBuf}};

    fn w(p: &Path) -> Wide { p.as_os_str().encode_wide().collect() }
    fn file(p: &Path, bytes: usize) { fs::write(p, vec![b'x'; bytes]).unwrap(); }
    fn age(p: &Path, days: u64) {
        unsafe {
            let h = Handle::new(CreateFileW(&long(&w(p)), FILE_WRITE_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).unwrap()).unwrap();
            let t = now() - days * 24 * HOUR;
            let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
            SetFileTime(h.raw(), Some(&f), Some(&f), Some(&f)).unwrap();
        }
    }
    fn target(paths: &Path) -> Target {
        Target { group: Group::System, item: "teste", leaf: None, paths: paths.to_str().unwrap().to_string().leak(), risk: Risk::Safe, age_hours: 0, procs: "", pattern: "*", exclude: "", recursive: true, keep_newest: 0, kind: Kind::Folder, on: true, note: "", id: "teste" }
    }
    /// base\perfil é a raiz permitida; base\fora, o que nunca pode ser tocado.
    struct Bed { c: Context, base: PathBuf, cache: PathBuf }
    impl Bed {
        fn new(name: &str) -> Self {
            let base = crate::text::temp_dir().join(format!("vizu-clean-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            fs::create_dir_all(&base).unwrap();
            let base = PathBuf::from(String::from_utf16(&real_path(&w(&base)).unwrap()).unwrap());
            let p = base.join("perfil");
            for d in [p.join(r"App\Cache"), base.join("fora"), p.join("Documentos"), p.join("Vizu"), p.join("AppData"), base.join("Windows")] { fs::create_dir_all(d).unwrap(); }
            let c = Context { allowed: vec![w(&p), w(&base.join("Windows"))], personal: vec![w(&p.join("Documentos"))], own: vec![w(&p.join("Vizu"))], ancestors: vec![w(&p), w(&p.join("AppData"))], system: vec![w(&base.join("Windows"))], temp: vec![] };
            Self { c, cache: p.join(r"App\Cache"), base }
        }
        fn root(&self, p: &Path) -> bool { self.c.safe_root(&w(p)) }
        fn item(&self, p: &Path, dir: bool) -> bool { self.c.safe_item(&w(&self.cache), &w(p), dir, None) }
        fn measure(&self, t: Target) -> Leaf { let mut l = Leaf::new(Box::leak(Box::new(t))); self.c.measure(&mut l, 1, &AtomicBool::new(false)); l }
        fn run(&self, t: Target, permanent: bool) -> Outcome { let mut n = 0; let o = self.c.clean(&Leaf::new(Box::leak(Box::new(t))), 1, permanent, &AtomicBool::new(false), &mut |b| n += b); assert_eq!(n, o.removed); o }
    }
    impl Drop for Bed { fn drop(&mut self) { let _ = fs::remove_dir_all(PathBuf::from(format!(r"\\?\{}", self.base.display()))); } }

    #[test]
    fn utilidades() {
        let m = |p: &str, s: &str| matches(&lower(&wide(p)), &lower(&wide(s)));
        assert!(m("*.nupkg", "app-1.2.nupkg") && !m("*.nupkg", "app.nupkg.txt"));
        assert!(m("photoshop temp*", "Photoshop Temp12345") && m("a?c", "ABC") && !m("a?c", "ac") && m("**", ""));
        let v = |a: &str, b: &str| version_cmp(&wide(a), &wide(b)).is_lt();
        assert!(v("app-1.0.9", "app-1.0.10") && !v("app-2.0", "app-1.9") && v("app-1", "app-1.0"));
        let b = |s: &str| blocked_ext(&wide(s));
        assert!(b(r"C:\x\arte.PSD") && b(r"C:\x\a.indd") && !b(r"C:\x\cache.tmp") && !b(r"C:\x.psd\semponto"));
        let i = |a: &str, b: &str| inside(&wide(a), &wide(b));
        assert!(i(r"C:\a\b", r"C:\A\B\c") && i(r"C:\a\b\", "C:/a/b/c") && !i(r"C:\a\b", r"C:\a\bc") && !i(r"C:\a\b", r"C:\a\b") && !i(r"C:\a\b", r"C:\a\b\"[..6].trim_end()));
        assert!(i(r"C:\Usuários\É", r"c:\usuÁRIOS\é\x")); // acento em maiúscula é a mesma pasta para o Windows
        assert!(expand("%NAO_EXISTE_VIZU%\\x").is_empty() && expand("").is_empty() && expand("%SystemRoot%\\").len() > 3 && !expand("%SystemRoot%\\").ends_with(&[SEP]));
        assert_eq!(split("a|b;c||").collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(app_name(&wide(r"C:\L\Packages\5319275A.WhatsAppDesktop_cv1g\LocalCache"), &wide(r"C:\L\Packages\5319275A.WhatsAppDesktop_cv1g\LocalCache\EBWebView\Default")), wide("WhatsAppDesktop"));
        assert_eq!(app_name(&wide(r"C:\L"), &wide(r"C:\L\discord\Default")), wide("discord"));
    }

    #[test]
    fn raizes_permitidas() {
        let b = Bed::new("raiz");
        let p = b.base.join("perfil");
        assert!(b.root(&b.cache), "pasta dentro do perfil é permitida");
        assert!(!b.root(&p), "a raiz permitida em si não é limpa");
        assert!(!b.root(&b.base.join("fora")), "pasta fora do perfil é recusada");
        assert!(!b.root(Path::new(r"C:\")), "raiz do disco é recusada");
        assert!(!b.root(&PathBuf::from(format!(r"{}\App\..\..\fora", p.display()))), "caminho com .. é recusado");
        assert!(!b.root(&p.join("naoexiste")) && !b.root(Path::new(r"perfil\App")), "inexistente ou relativo é recusado");
        fs::create_dir(p.join(r"Documentos\Cache")).unwrap();
        assert!(!b.root(&p.join("Documentos")) && !b.root(&p.join(r"documentos\Cache")), "nada dentro de pasta pessoal");
        assert!(!b.root(&p.join("Vizu")), "pasta do próprio Vizu é recusada");
        assert!(!b.root(&p.join("AppData")), "AppData em si nunca é alvo");
        fs::create_dir(p.join(r"AppData\App")).unwrap();
        assert!(b.root(&p.join(r"AppData\App")), "pasta dentro de AppData pode ser alvo");
        fs::create_dir(b.base.join(r"Windows\Temp")).unwrap();
        assert!(!b.root(&b.base.join(r"Windows\Temp")), "nada dentro do Windows (pede administrador)");
        file(&p.join("arquivo"), 1);
        assert!(!b.root(&p.join("arquivo")), "arquivo não é raiz");
        // a TEMP é a única raiz permitida que pode ser limpa inteira; o Vizu dentro dela, não
        let mut c = b.c.clone();
        c.temp = w(&b.base.join("fora"));
        assert!(c.safe_root(&w(&b.base.join("fora"))));
        c.own.push(w(&b.base.join(r"fora\Vizu.exe")));
        assert!(!c.safe_root(&w(&b.base.join("fora"))));
    }

    #[test]
    fn curingas_e_versoes() {
        let b = Bed::new("curinga");
        let p = b.base.join("perfil");
        for d in [r"Nav\Default\Cache", r"Nav\Profile 1\Cache", r"Nav\Vazio", r"Up\app-1.0.9", r"Up\app-1.0.10", r"Up\app-1.0.2"] { fs::create_dir_all(p.join(d)).unwrap(); }
        assert_eq!(b.c.roots(&target(&p.join(r"Nav\*\Cache"))).len(), 2, "um Cache por perfil, sem inventar pasta");
        let old = b.c.roots(&Target { keep_newest: 1, ..target(&p.join(r"Up\app-*")) });
        assert!(old.len() == 2 && !old.iter().any(|r| has(r, "1.0.10")), "a mais nova (1.0.10) nunca é raiz");
        assert!(b.c.roots(&Target { keep_newest: 9, ..target(&p.join(r"Up\app-*")) }).is_empty());
        let twice = format!("{0}|{0}", b.cache.display());
        assert_eq!(b.c.roots(&target(Path::new(&twice))).len(), 1, "a mesma pasta duas vezes conta uma");
    }

    #[test]
    fn mede_e_limpa_so_o_que_pode() {
        let b = Bed::new("limpa");
        let c = &b.cache;
        for (n, size, days) in [("velho.tmp", 1000, 3), (r"sub\a.bin", 200, 5), ("arte.psd", 4000, 9), ("manter.lock", 50, 9)] { fs::create_dir_all(c.join("sub")).unwrap(); file(&c.join(n), size); age(&c.join(n), days); }
        file(&c.join("novo.tmp"), 500);
        age(&c.join("sub"), 5); // pasta criada há pouco fica (pode ser de um programa rodando)
        let t = |pattern, exclude, hours| Target { pattern, exclude, age_hours: hours, ..target(c) };
        let m = b.measure(t("*", "*.lock", 24));
        assert_eq!((m.bytes, m.files, m.protected_bytes, m.protected_files), (1200, 2, 4000, 1), "só os velhos; .psd contado como protegido");
        assert_eq!(b.measure(t("*.tmp", "", 0)).bytes, 1500, "padrão de nome");
        assert_eq!(b.measure(Target { recursive: false, ..target(c) }).bytes, 1550, "sem recursão: só a primeira pasta");

        let o = b.run(t("*", "*.lock", 24), true);
        assert!(!c.join("velho.tmp").exists() && !c.join("sub").exists(), "o que é velho e a subpasta vazia saíram");
        assert!(["novo.tmp", "arte.psd", "manter.lock"].iter().all(|n| c.join(n).exists()), "novo, arquivo de trabalho e exclusão ficam");
        assert_eq!((o.removed, o.files_removed), (1200, 2));

        // a limpeza refaz a varredura: arquivo mexido depois da análise fica
        file(&c.join("mudou.tmp"), 400); age(&c.join("mudou.tmp"), 3);
        assert!(b.measure(t("*", "", 24)).bytes >= 400);
        file(&c.join("mudou.tmp"), 400);
        b.run(t("*", "", 24), true);
        assert!(c.join("mudou.tmp").exists(), "arquivo que voltou a ser usado fica");

        file(&c.join("preso.tmp"), 700);
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(c.join("preso.tmp")).unwrap();
        let o = b.run(t("preso.tmp", "", 0), true);
        assert!(c.join("preso.tmp").exists() && file_in_use(&w(&c.join("preso.tmp"))), "arquivo aberto por outro programa fica");
        assert_eq!((o.kept, o.removed), (700, 0));
        drop(lock);
        assert!(!file_in_use(&w(&c.join("preso.tmp"))));

        file(&c.join("ro.tmp"), 10);
        let mut perm = fs::metadata(c.join("ro.tmp")).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(c.join("ro.tmp"), perm.clone()).unwrap();
        b.run(t("ro.tmp", "", 0), true);
        assert!(c.join("ro.tmp").exists(), "somente leitura não é forçado");
        #[allow(clippy::permissions_set_readonly_false)] perm.set_readonly(false);
        fs::set_permissions(c.join("ro.tmp"), perm).unwrap();

        file(&c.join("info.tmp"), 300);
        let info = Target { risk: Risk::Inform, ..t("info.tmp", "", 0) };
        b.run(info, true);
        assert!(c.join("info.tmp").exists() && !Leaf::new(Box::leak(Box::new(info))).actionable(), "alvo que só informa nunca apaga");

        // parado antes de começar: nada sai
        let o = b.c.clean(&Leaf::new(Box::leak(Box::new(target(c)))), 1, true, &AtomicBool::new(true), &mut |_| {});
        assert!(o.removed == 0 && c.join("info.tmp").exists());

        // alvo que contém o próprio Vizu é recusado inteiro; e, percorrendo, a pasta dele é pulada
        fs::create_dir(c.join("Vizu")).unwrap();
        file(&c.join(r"Vizu\Vizu.exe"), 10);
        let mut own = b.c.clone();
        own.own = vec![w(&c.join("vizu"))];
        own.clean(&Leaf::new(Box::leak(Box::new(target(c)))), 1, true, &AtomicBool::new(false), &mut |_| {});
        assert!(c.join("info.tmp").exists() && c.join(r"Vizu\Vizu.exe").exists());
        let mut seen = vec![];
        own.walk(&w(c), &target(c), 0, &mut Counters::default(), &mut |p, _| seen.push(from_wide(name_of(p))), None, &AtomicBool::new(false));
        assert!(seen.contains(&"info.tmp".to_string()) && !seen.contains(&"Vizu.exe".to_string()));
        b.run(target(c), true);
        assert!(c.exists() && c.join("arte.psd").exists() && !c.join("info.tmp").exists() && !c.join(r"Vizu\Vizu.exe").exists(), "a raiz fica");
    }

    /// "Revisar" nunca é apagado de vez: ou vai para a Lixeira, ou fica (o wine não tem a operação da Lixeira).
    #[test]
    fn revisar_vai_para_a_lixeira() {
        let _com = crate::win::Com::sta();
        let b = Bed::new("lixeira");
        file(&b.cache.join("rever.tmp"), 300);
        let t = Target { risk: Risk::Review, ..target(&b.cache) };
        let o = b.run(t, false);
        assert!(o.recycled && o.removed + o.kept == 300);
        assert_eq!(b.cache.join("rever.tmp").exists(), o.kept == 300);
        file(&b.cache.join("rever.tmp"), 300);
        let o = b.run(t, true);
        assert!(!o.recycled && o.removed == 300 && !b.cache.join("rever.tmp").exists());
    }

    #[test]
    fn links_nunca_sao_seguidos() {
        let b = Bed::new("link");
        let (out, link) = (b.base.join("fora"), b.cache.join("atalho"));
        file(&out.join("importante.txt"), 100);
        // junção: não pede privilégio, ao contrário do link simbólico. O wine 9 não cria nenhum dos dois, mas mostra como junção um link do Linux
        if let Err(e) = junction::create(&out, &link) { let _ = fs::remove_dir(&link); junction::by_wine(&out, &link).unwrap_or_else(|| panic!("criar junção: {e}")); }
        assert!(attributes(&w(&link)).is_some_and(is_link), "sem link de verdade este teste não prova nada");
        assert_eq!(b.measure(Target { pattern: "importante.txt", ..target(&b.cache) }).bytes, 0, "a análise não entra no link");
        b.run(target(&b.cache), true);
        assert!(out.join("importante.txt").exists(), "o destino de um link nunca é apagado");
        assert!(!b.root(&link), "link não vale como raiz");
        assert!(!b.item(&link.join("importante.txt"), false), "arquivo atrás de link é recusado");
        assert!(b.c.roots(&target(&b.cache.join("*"))).is_empty(), "curinga não casa com link");
        let mut c = b.c.clone();
        c.allowed.push(w(&b.base));
        fs::create_dir(out.join("Dentro")).unwrap();
        assert!(c.safe_root(&w(&out.join("Dentro"))) && !c.safe_root(&w(&link.join("Dentro"))), "raiz com link no meio do caminho é recusada");
        junction::remove(&link);
        assert!(out.join("importante.txt").exists());
    }
    mod junction {
        use super::super::*;
        use windows::Win32::System::IO::DeviceIoControl;
        fn linux(args: &[&str]) -> Option<()> { std::process::Command::new("start.exe").arg("/unix").args(args).status().ok().map(|_| ()) }
        fn unix(p: &std::path::Path) -> Option<String> {
            use windows::{core::{s, w}, Win32::System::LibraryLoader::*};
            unsafe {
                let f = GetProcAddress(GetModuleHandleW(w!("kernel32")).ok()?, s!("wine_get_unix_file_name"))?;
                let f: extern "C" fn(windows::core::PCWSTR) -> *const i8 = std::mem::transmute(f);
                let u = f(windows::core::PCWSTR(HSTRING::from(p).as_ptr()));
                (!u.is_null()).then(|| std::ffi::CStr::from_ptr(u).to_string_lossy().into_owned())
            }
        }
        /// O link em si (nunca o destino).
        pub fn remove(at: &std::path::Path) {
            if std::fs::remove_dir(at).is_err() { if let Some(u) = unix(at) { linux(&["/bin/unlink", &u]); } }
            for _ in 0..100 { if attributes(&at.to_string_lossy().encode_utf16().collect::<Vec<_>>()).is_none() { break; } std::thread::sleep(Duration::from_millis(20)); }
        }
        pub fn by_wine(to: &std::path::Path, at: &std::path::Path) -> Option<()> {
            linux(&["/bin/ln", "-sn", &unix(to)?, &unix(at)?])?;
            (0..100).any(|_| { std::thread::sleep(Duration::from_millis(20)); at.exists() }).then_some(())
        }
        /// Junção de pasta (FSCTL_SET_REPARSE_POINT com IO_REPARSE_TAG_MOUNT_POINT).
        pub fn create(to: &std::path::Path, at: &std::path::Path) -> windows::core::Result<()> {
            std::fs::create_dir(at)?;
            let (sub, print) = (wide(&format!(r"\??\{}", to.display())), wide(&to.display().to_string()));
            let (s, p) = (sub.len() as u16 * 2, print.len() as u16 * 2);
            let mut b: Vec<u8> = 0xA000_0003u32.to_le_bytes().to_vec();
            for v in [8 + s + 2 + p + 2, 0, 0, s, s + 2, p] { b.extend(v.to_le_bytes()); }
            for x in sub.iter().chain(&[0]).chain(&print).chain(&[0]) { b.extend(x.to_le_bytes()); }
            unsafe {
                let h = Handle::new(CreateFileW(&HSTRING::from(at), GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, None)?).unwrap();
                DeviceIoControl(h.raw(), 0x900A4, Some(b.as_ptr() as _), b.len() as u32, None, 0, Some(&mut 0), None)
            }
        }
    }

    #[test]
    fn itens() {
        let b = Bed::new("item");
        let (y, x) = (b.cache.join("y.tmp"), b.base.join(r"fora\x.tmp"));
        file(&y, 1); file(&x, 1); file(&b.cache.join("a.PSD"), 1);
        assert!(!b.item(&x, false), "fora da raiz é recusado");
        assert!(!b.item(&b.cache, true), "a raiz em si é recusada");
        assert!(b.item(&y, false), "arquivo comum dentro da raiz é aceito");
        assert!(!b.item(&y, true), "tipo trocado (arquivo x pasta) é recusado");
        assert!(!b.item(&b.cache.join("a.PSD"), false) && !b.item(&b.cache.join("sumiu.tmp"), false));
        assert!(!b.item(&PathBuf::from(format!(r"{}\..\y.tmp", b.cache.display())), false));
        let mut c = b.c.clone();
        c.personal.push(w(&b.cache));
        assert!(!c.safe_item(&w(&b.cache), &w(&y), false, None), "pasta que virou pessoal depois da análise");
    }

    #[test]
    fn caminho_longo() { // mais de 260 caracteres (caches do Service Worker)
        let b = Bed::new("longo");
        let mut deep = b.cache.clone();
        while deep.as_os_str().len() < 300 { deep.push("pasta_bem_comprida_de_cache"); unsafe { CreateDirectoryW(&long(&w(&deep)), None).unwrap(); } }
        let f = deep.join("fundo.bin");
        unsafe { let _ = Handle::new(CreateFileW(&long(&w(&f)), GENERIC_WRITE.0, FILE_SHARE_NONE, None, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, None).unwrap()); }
        let t = Target { pattern: "fundo.bin", ..target(&b.cache) };
        assert_eq!(b.measure(t).files, 1, "a análise enxerga arquivo em caminho longo");
        b.run(t, true);
        assert!(attributes(&w(&f)).is_none(), "e a limpeza apaga");
    }

    #[test]
    fn deteccao_automatica() { // app Electron com Cache + Code Cache
        let b = Bed::new("detecta");
        let r = b.base.join(r"perfil\AppData\Roaming");
        for d in [r"MeuApp\Cache", r"MeuApp\Code Cache", r"MeuApp\Outra", r"SoUmCache\Cache", r"Steam\User Data\Default\Cache", r"Steam\User Data\Default\GPUCache", r"Steam\User Data\ShaderCache", r"Temp\X\Cache", r"Temp\X\GPUCache"] { fs::create_dir_all(r.join(d)).unwrap(); }
        file(&r.join(r"MeuApp\Cache\data_1"), 4096);
        let found = b.c.detect(&[w(&r)]);
        assert_eq!(found.iter().map(|t| t.item).collect::<Vec<_>>(), ["MeuApp", "Steam"], "um marcador só não é perfil; Temp é pulada");
        assert!(!found[0].paths.contains("Outra") && found[0].paths.split('|').count() == 2 && found[0].group == Group::Other, "só as pastas de cache do perfil");
        assert!(found[1].paths.ends_with(r"User Data\ShaderCache") && found[1].group == Group::Games);
        let again = b.c.detect(&[w(&r)]);
        assert!(again.len() == 2 && found.iter().zip(&again).all(|(a, b)| std::ptr::eq(*a, *b)), "detecção repetida reaproveita os mesmos alvos");

        let mut seen = vec![];
        let res = b.c.scan(&found, 1, false, &AtomicBool::new(false), &mut |g, r| seen.push((g, r.bytes)));
        assert_eq!((seen.len(), seen[6], res.total, res.selected()), (7, (6, 4096), 4096, 4096));
        assert!(res.groups[6].items[0].name == "MeuApp" && res.groups[6].items[0].leaves[0].on);
    }

    #[test]
    fn tabela() {
        for t in &TARGETS {
            assert!(!t.id.is_empty() && !t.item.is_empty(), "todo alvo tem id e programa");
            assert!(t.risk != Risk::Inform || !t.on, "{}: o que só informa nunca vem marcado", t.id);
            for p in split(t.paths) {
                assert!(!p.contains("%SystemRoot%") && !p.contains("%ProgramFiles"), "{}: nada que peça administrador", t.id);
                assert!(p.len() > 2 && p.starts_with('%'), "{}: todo caminho começa numa pasta conhecida (%VAR%)", t.id);
            }
        }
    }

    #[test]
    fn contexto_deste_pc() {
        let c = Context::of_this_pc();
        assert!(c.allowed.len() == 5 && c.system.len() >= 2 && c.personal.len() >= 6 && c.own.len() == 3 && !c.temp.is_empty());
        for bad in ["%USERPROFILE%", "%APPDATA%", "%LOCALAPPDATA%", "%SystemRoot%", r"%SystemRoot%\System32", r"%USERPROFILE%\Documents", r"%USERPROFILE%\Desktop", r"%LOCALAPPDATA%\DesignThumbs"] { assert!(!c.safe_root(&expand(bad)), "{bad}"); }
    }

    #[test]
    fn programas_abertos() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(any_running(&format!("nao-existe.exe|{}", me.to_uppercase())) && !any_running("nao-existe.exe") && !any_running(""));
        assert!(close_program("nao-existe.exe", Duration::ZERO).unwrap());
    }
}
