// perf.rs - "o PC está lento? por quê?": medição, programas mais pesados e a lista do Otimizar.
use super::kit::message_box;
use crate::{app, clean_ui::{self, program_name}, toast};
use std::{cell::RefCell, collections::{BTreeMap, HashMap, HashSet}, time::Duration};
use vizu_core::{clean, diag, disks::{self, size_text, Disk}, i18n::t, reg::*, text::{eq_ignore_case, from_wide, lower}, tf, win::{proc, Handle}};
use windows::{core::{s, w, BOOL, PCWSTR}, Win32::{Foundation::*, Security::*, System::{Diagnostics::ToolHelp::*, Performance::*, ProcessStatus::*, SystemInformation::*, Threading::*}, UI::WindowsAndMessaging::*}};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Use { pub exe: String, pub cpu: f64, pub mem: u64, /** Bytes por segundo. */ pub io: u64, pub window: bool }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause { Cpu, Mem, Disk }
/// Medidas em %. `top`: até 3 programas, do que mais pesa (pela causa) ao que menos pesa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Perf { pub cpu: f64, pub mem: f64, pub disk: f64, pub slow: bool, pub cause: Option<Cause>, pub top: Vec<Use>, hi: [u32; 3], calm: u32 }
#[derive(Default)]
struct Meter { times: Option<[u64; 3]>, query: PDH_HQUERY, idle: PDH_HCOUNTER, prev: HashMap<u32, (u64, u64)>, at: u64, count: u32 }
thread_local! {
    static PERF: RefCell<Perf> = RefCell::default();
    static METER: RefCell<Meter> = RefCell::default();
}
pub fn get() -> Perf { PERF.with_borrow(Perf::clone) }

fn ticks(f: FILETIME) -> u64 { (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64 }
unsafe extern "system" fn see(h: HWND, lp: LPARAM) -> BOOL {
    if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (*(lp.0 as *mut HashSet<u32>)).insert(pid);
    }
    true.into()
}
/// Processos mais pesados, agrupados pelo .exe (o Chrome tem dezenas de processos).
pub fn processes() {
    let mut windows = HashSet::<u32>::new();
    unsafe { let _ = EnumWindows(Some(see), LPARAM(&mut windows as *mut _ as isize)); }
    let Some(snap) = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok().and_then(Handle::new) else { return };
    let (mut by, mut cur) = (BTreeMap::<String, Use>::new(), HashMap::new());
    METER.with_borrow_mut(|m| {
        let now = unsafe { GetTickCount64() };
        let dt = if m.at > 0 { now - m.at } else { 0 };
        m.at = now;
        let mut si = SYSTEM_INFO::default();
        unsafe { GetSystemInfo(&mut si); }
        let mut pe = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = unsafe { Process32FirstW(snap.raw(), &mut pe) };
        while ok.is_ok() {
            let pid = pe.th32ProcessID;
            if pid > 4 { // Ocioso e Sistema ficam de fora
                if let Some(h) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().and_then(Handle::new) {
                    let (mut c, mut e, mut k, mut u, mut io) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default(), IO_COUNTERS::default());
                    let mut pm = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
                    let (time, bytes) = unsafe {
                        let _ = K32GetProcessMemoryInfo(h.raw(), &mut pm as *mut _ as _, pm.cb);
                        (GetProcessTimes(h.raw(), &mut c, &mut e, &mut k, &mut u).map_or(0, |()| ticks(k) + ticks(u)), GetProcessIoCounters(h.raw(), &mut io).map_or(0, |()| io.ReadTransferCount.saturating_add(io.WriteTransferCount)))
                    };
                    cur.insert(pid, (time, bytes));
                    let exe = from_wide(&pe.szExeFile);
                    let p = by.entry(lower(&exe)).or_default();
                    p.exe = exe;
                    p.mem += pm.PrivateUsage as u64;
                    p.window |= windows.contains(&pid);
                    if let Some((t0, b0)) = m.prev.get(&pid).filter(|_| dt > 0) {
                        p.cpu += time.saturating_sub(*t0) as f64 / (dt as f64 * 10000.0) / si.dwNumberOfProcessors.max(1) as f64 * 100.0;
                        p.io += (bytes.saturating_sub(*b0) as f64 * 1000.0 / dt as f64) as u64;
                    }
                }
            }
            ok = unsafe { Process32NextW(snap.raw(), &mut pe) };
        }
        m.prev = cur;
    });
    PERF.with_borrow_mut(|p| p.top = heaviest(by.into_values().collect(), p.cause.unwrap_or(Cause::Cpu)));
}
fn heaviest(mut v: Vec<Use>, cause: Cause) -> Vec<Use> {
    v.sort_by(|a, b| match cause { Cause::Mem => b.mem.cmp(&a.mem), Cause::Disk => b.io.cmp(&a.io), Cause::Cpu => b.cpu.total_cmp(&a.cpu) });
    v.truncate(3);
    v
}
impl Perf {
    /// "Lento" só depois de 5 s seguidos acima do limite (um pico não conta); volta depois de 5 s calmo.
    fn judge(&mut self) {
        for (n, over) in self.hi.iter_mut().zip([self.cpu >= 85.0, self.mem >= 90.0, self.disk >= 90.0]) { *n = if over { *n + 1 } else { 0 }; }
        if let Some((_, c)) = self.hi.iter().zip([Cause::Cpu, Cause::Mem, Cause::Disk]).find(|(n, _)| **n >= 5) { (self.slow, self.cause, self.calm) = (true, Some(c), 0); }
        else if self.slow && self.cpu < 70.0 && self.mem < 85.0 && self.disk < 70.0 {
            self.calm += 1;
            if self.calm >= 5 { (self.slow, self.cause) = (false, None); }
        }
    }
}
/// Uma amostra por segundo. `frozen`: a lista do Otimizar está aberta e não pode mudar sob o mouse; `watched`: alguém olhando.
pub fn sample(frozen: bool, watched: bool) {
    let (cpu, mem, disk) = METER.with_borrow_mut(|m| unsafe {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let mut cpu = None;
        if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
            let now = [i, k, u].map(ticks);
            if let Some(old) = m.times.replace(now) {
                let d = |n: usize| now[n].saturating_sub(old[n]);
                let total = d(1) + d(2);
                cpu = Some(if total > 0 { 100.0 * total.saturating_sub(d(0)) as f64 / total as f64 } else { 0.0 });
            }
        }
        let mut ms = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let mem = GlobalMemoryStatusEx(&mut ms).is_ok().then_some(ms.dwMemoryLoad as f64);
        if m.query.is_invalid() && PdhOpenQueryW(None, 0, &mut m.query) == 0 { PdhAddEnglishCounterW(m.query, w!(r"\PhysicalDisk(_Total)\% Idle Time"), 0, &mut m.idle); }
        let mut disk = None;
        if !m.query.is_invalid() && PdhCollectQueryData(m.query) == 0 && !m.idle.is_invalid() {
            let mut v = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(m.idle, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), None, &mut v) == 0 { disk = Some((100.0 - v.Anonymous.doubleValue).clamp(0.0, 100.0)); }
        }
        (cpu, mem, disk)
    });
    let slow = PERF.with_borrow_mut(|p| {
        (p.cpu, p.mem, p.disk) = (cpu.unwrap_or(p.cpu), mem.unwrap_or(p.mem), disk.unwrap_or(p.disk));
        p.judge();
        p.slow
    });
    if frozen { return; }
    if slow || watched || METER.with_borrow_mut(|m| { m.count += 1; m.count % 5 == 0 }) { processes(); } // ninguém olhando: só a cada 5 s
}
/// "Chrome · 42% da CPU"; vazio quando o PC está leve.
pub fn culprit(p: &Perf) -> String {
    let Some(u) = p.top.first().filter(|_| p.slow) else { return String::new() };
    let n = program_name(&u.exe);
    match p.cause {
        Some(Cause::Mem) => { let m = size_text(u.mem); tf!(("{} · {} de memória", "{} · {} of memory", "{} · {} de memoria"), n, m) }
        Some(Cause::Disk) => tf!(("{} · usando o disco", "{} · using the disk", "{} · usando el disco"), n),
        _ => tf!(("{} · {:.0}% da CPU", "{} · {:.0}% of CPU", "{} · {:.0}% de la CPU"), n, u.cpu),
    }
}
/// O Explorer tem janelas, mas fechar derrubaria a área de trabalho.
pub fn closable(u: &Use) -> bool {
    const NEVER: [&str; 14] = ["explorer.exe", "dwm.exe", "csrss.exe", "winlogon.exe", "svchost.exe", "lsass.exe", "services.exe", "sihost.exe", "ShellExperienceHost.exe",
        "StartMenuExperienceHost.exe", "SearchHost.exe", "Taskmgr.exe", "Vizu.exe", "MsMpEng.exe"];
    u.window && !NEVER.iter().any(|n| eq_ignore_case(n, &u.exe))
}
/// Pede para fechar, como um clique no X; nunca força. A espera fica em outra thread.
pub fn close(exe: String) {
    std::thread::spawn(move || if let Err(e) = clean::close_program(&exe, Duration::from_secs(10)) { diag::log(&format!("fechar programa: {e}")); });
}

// ---------- espaço em disco ----------
fn limit() -> u64 { read_dword("DiskLimit", 10).clamp(1, 50) as u64 }
fn below(d: &Disk, limit: u64) -> bool { d.total > 0 && (d.free as u128) * 100 < d.total as u128 * limit as u128 }
pub fn disk_low(d: &Disk) -> bool { read_bool("DiskWarn", true) && below(d, limit()) }

// ---------- Otimizar ----------
// Só o que comprovadamente ajuda e pode ser desfeito: fechar o que pesa (como um clique no X, nunca à força),
// liberar espaço quando o disco está quase cheio e reiniciar quando o PC está ligado há muitos dias.
// Nada de "limpar memória", mexer no registro ou em serviços do Windows: isso não acelera e pode atrapalhar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act { Close(String), Space, Restart }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tip { pub act: Act, pub title: String, pub sub: String, pub on: bool }
pub fn tips() -> Vec<Tip> { build(&get(), disks::system().filter(disk_low), unsafe { GetTickCount64() } / 86_400_000) }
fn build(p: &Perf, low: Option<Disk>, days: u64) -> Vec<Tip> {
    let mut v: Vec<Tip> = vec![];
    for u in p.top.iter().filter(|u| closable(u) && (u.cpu >= 10.0 || u.mem >= 600 << 20)) { // programas com janela que pesam de verdade
        let (n, m) = (program_name(&u.exe), size_text(u.mem));
        v.push(Tip {
            act: Act::Close(u.exe.clone()), title: tf!(("Fechar {}", "Close {}", "Cerrar {}"), n),
            sub: tf!(("{:.0}% da CPU · {} de memória · salve antes", "{:.0}% CPU · {} of memory · save first", "{:.0}% de CPU · {} de memoria · guarda antes"), u.cpu, m),
            on: p.slow && v.is_empty(), // só o maior culpado vem marcado, e só se estiver lento
        });
    }
    if let Some(d) = low {
        let free = size_text(d.free);
        v.push(Tip {
            act: Act::Space, title: tf!(("Liberar espaço no disco {}:", "Free up space on {}:", "Liberar espacio en {}:"), d.letter),
            sub: tf!(("Só {} livres: disco cheio deixa o Windows lento", "Only {} free: a full disk slows Windows down", "Solo {} libres: un disco lleno hace lento Windows"), free), on: true,
        });
    }
    if days >= 7 { // "Desligar" com inicialização rápida não zera isso; "Reiniciar" zera
        v.push(Tip {
            act: Act::Restart, title: t("Reiniciar o PC", "Restart the PC", "Reiniciar el PC").into(),
            sub: tf!(("Ligado há {} dias · fecha tudo, salve antes", "On for {} days · closes everything, save first", "Encendido hace {} días · cierra todo, guarda antes"), days), on: false,
        });
    }
    v
}
pub fn apply(owner: HWND, tips: Vec<Tip>) {
    let (mut closing, mut space, mut again) = (0, false, false);
    for o in tips.into_iter().filter(|o| o.on) {
        match o.act { Act::Close(exe) => { close(exe); closing += 1; } Act::Space => space = true, Act::Restart => again = true }
    }
    if closing > 0 {
        let b = tf!(("Pedindo para fechar {} programa(s). Quem tiver algo sem salvar vai perguntar.", "Asking {} app(s) to close. Apps with unsaved work will ask first.", "Pidiendo cerrar {} programa(s). Los que tengan algo sin guardar preguntarán."), closing);
        toast::show(t("Otimizar", "Optimize", "Optimizar"), &b, 4000, toast::State::Done);
    }
    if space { app::show(clean_ui::open()); }
    let ask = t("Reiniciar o PC agora? Salve o que estiver aberto antes.", "Restart the PC now? Save your open work first.", "¿Reiniciar el PC ahora? Guarda lo que tengas abierto antes.");
    if again && message_box(Some(owner), ask, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST) == IDYES { app::show(restart()); }
}
/// Reinício normal: os programas podem pedir para salvar (sem EWX_FORCE).
fn restart() -> vizu_core::error::Res<()> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok)?;
        let tok = Handle::new(tok).ok_or_else(windows::core::Error::from_thread)?;
        let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut tp.Privileges[0].Luid)?;
        tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(tok.raw(), false, Some(&tp), 0, None, None)?;
        const EWX_REBOOT: u32 = 2;
        const PLANNED_OTHER: u32 = 0x8000_0000; // SHTDN_REASON_FLAG_PLANNED | SHTDN_REASON_MAJOR_OTHER
        let exit: unsafe extern "system" fn(u32, u32) -> BOOL = proc("user32.dll", s!("ExitWindowsEx")).ok_or_else(|| windows::core::Error::from(E_NOTIMPL))?;
        exit(EWX_REBOOT, PLANNED_OTHER).ok()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn heavy(exe: &str, cpu: f64, mb: u64, window: bool) -> Use { Use { exe: exe.into(), cpu, mem: mb << 20, io: mb, window } }
    #[test]
    fn lento_so_depois_de_cinco_segundos() {
        let mut p = Perf { cpu: 99.0, ..Default::default() };
        for i in 1..=5 { p.judge(); assert_eq!(p.slow, i == 5); }
        assert_eq!(p.cause, Some(Cause::Cpu));
        (p.cpu, p.mem) = (10.0, 95.0);
        for _ in 0..5 { p.judge(); }
        assert_eq!((p.slow, p.cause), (true, Some(Cause::Mem)));
        p.mem = 50.0;
        for i in 1..=5 { p.judge(); assert_eq!(p.slow, i < 5); }
    }
    #[test]
    fn lista_do_otimizar() {
        let _r = vizu_core::testutil::IsolatedRegistry::new();
        let top = heaviest(vec![heavy("a.exe", 1.0, 700, true), heavy("explorer.exe", 50.0, 9, true), heavy("b.exe", 30.0, 5, true), heavy("c.exe", 90.0, 5, false)], Cause::Cpu);
        assert_eq!(top.iter().map(|u| &u.exe[..]).collect::<Vec<_>>(), ["c.exe", "explorer.exe", "b.exe"]);
        let p = Perf { slow: true, top: [top, vec![heavy("a.exe", 1.0, 700, true)]].concat(), ..Default::default() };
        let v = build(&p, Some(Disk { letter: 'C', total: 100, free: 5 }), 8);
        assert_eq!(v.iter().map(|t| (&t.act, t.on)).collect::<Vec<_>>(), [(&Act::Close("b.exe".into()), true), (&Act::Close("a.exe".into()), false), (&Act::Space, true), (&Act::Restart, false)]);
        assert!(build(&Perf::default(), None, 6).is_empty());
        assert!(below(&Disk { letter: 'C', total: u64::MAX, free: u64::MAX / 11 }, 10) && !below(&Disk { letter: 'C', total: 100, free: 10 }, 10) && !below(&Disk { letter: 'C', total: 0, free: 0 }, 10));
    }
    #[test]
    fn mede_este_pc() {
        sample(false, true);
        std::thread::sleep(Duration::from_millis(60));
        sample(false, true);
        let p = get();
        assert!((0.0..=100.0).contains(&p.cpu) && p.mem > 0.0 && p.top.len() <= 3, "{p:?}");
    }
}
