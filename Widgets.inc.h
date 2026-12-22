// Widgets.inc.h - widgets flutuantes: espaço em disco, desempenho ("o PC está lento? por quê?"),
// uso de IA (Claude e ChatGPT), bateria dos aparelhos Bluetooth e música (MusicUi.inc.h).
// Protótipo: docs/design/prototipo/Limpeza-B9 (disco) e Limpeza-B11 (desempenho).
// Janelas em camadas como o relógio: arrastam para qualquer lugar, abrem ao passar o mouse, nunca roubam o foco.
// Incluído no Vizu.cpp depois do CleanUi.inc.h.

#include <pdh.h>
#include <psapi.h>
#include <dbt.h>
#include <map>

enum { kWDisk, kWPerf, kWAi, kWBat, kWMusic, kWCount };

// Prefixo das chaves no registro de cada widget (liga/desliga, posição X/Y).
static const wchar_t* WKey(int k) { return k == kWDisk ? L"DiskWidget" : k == kWPerf ? L"PerfWidget" : k == kWAi ? L"AiWidget" : k == kWMusic ? L"MusicWidget" : L"BatWidget"; }
static std::wstring WKeyXY(int k, bool y) { return std::wstring(WKey(k)) + (y ? L"Y" : L"X"); }
static const wchar_t* WDockKey(int k) { return k == kWBat ? L"BatDocked" : k == kWMusic ? L"MusicDocked" : L"PerfDocked"; }
static const wchar_t* WDockXKey(int k) { return k == kWBat ? L"BatDockX" : k == kWMusic ? L"MusicDockX" : L"PerfDockX"; }
static bool WCanDock(int k) { return k == kWPerf || k == kWBat || k == kWMusic; }

static void WidgetSetTimer(HWND h, int k, bool visible);
struct ProcUse { std::wstring exe; double cpu = 0; ULONGLONG mem = 0, io = 0; bool window = false; };

struct Widget {
    HWND wnd = nullptr;
    bool open = false, pressed = false, dragging = false;
    POINT down{};
    int hot = 0;                      // 1 botão principal, 2 "Fechar" do maior culpado, 3 Otimizar, 4 Aplicar, 5 Voltar, 10+ itens
    int mode = 0;                     // desempenho: 0 medidas, 1 lista do Otimizar
    bool docked = false;              // desempenho: anexado à barra de tarefas (como o relógio)
    D2D1_RECT_F rBtn{}, rClose{}, rOpt{}, rApply{}, rBack{};
    std::vector<D2D1_RECT_F> rItems;
    LONG ax = 0, ay = 0;              // posição do cartão fechado (canto de cima, à esquerda)
    UINT w = 0, h = 0;
    ULONGLONG leaveAt = 0;
};
static Widget g_wd[kWCount];

// ---------- medição do desempenho ----------

struct Perf {
    double cpu = 0, mem = 0, disk = 0;   // %
    int hiCpu = 0, hiMem = 0, hiDisk = 0, calm = 0;
    bool slow = false;
    int cause = 0;                        // 1 CPU, 2 memória, 3 disco
    std::vector<ProcUse> top;             // ordenado pela causa
    ULONGLONG lastIdle = 0, lastKernel = 0, lastUser = 0;
    PDH_HQUERY q = nullptr; PDH_HCOUNTER diskIdle = nullptr;
    std::map<DWORD, std::pair<ULONGLONG, ULONGLONG>> prev; // pid -> (tempo de CPU, bytes de E/S)
    ULONGLONG prevTick = 0;
};
static Perf g_perf;

static ULONGLONG FtU(const FILETIME& f) { return (ULONGLONG)f.dwHighDateTime << 32 | f.dwLowDateTime; }

#include "AiBattery.inc.h"

// Processos mais pesados, agrupados pelo .exe (o Chrome tem dezenas de processos).
static void PerfProcesses() {
    std::set<DWORD> withWindow;
    EnumWindows([](HWND w, LPARAM lp) -> BOOL { if (IsWindowVisible(w) && !GetWindow(w, GW_OWNER)) { DWORD pid = 0; GetWindowThreadProcessId(w, &pid); ((std::set<DWORD>*)lp)->insert(pid); } return TRUE; }, (LPARAM)&withWindow);
    ULONGLONG now = GetTickCount64(), dt = g_perf.prevTick ? now - g_perf.prevTick : 0;
    g_perf.prevTick = now;
    SYSTEM_INFO si; GetSystemInfo(&si);
    std::map<std::wstring, ProcUse> by;
    std::map<DWORD, std::pair<ULONGLONG, ULONGLONG>> cur;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return;
    PROCESSENTRY32W pe = {sizeof(pe)};
    for (BOOL ok = Process32FirstW(snap, &pe); ok; ok = Process32NextW(snap, &pe)) {
        if (pe.th32ProcessID <= 4) continue; // Ocioso e Sistema
        HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pe.th32ProcessID);
        if (!h) continue;
        FILETIME c, e, k, u; IO_COUNTERS io = {}; PROCESS_MEMORY_COUNTERS_EX pm = {}; pm.cb = sizeof(pm);
        ULONGLONG t = GetProcessTimes(h, &c, &e, &k, &u) ? FtU(k) + FtU(u) : 0;
        ULONGLONG iob = GetProcessIoCounters(h, &io) ? io.ReadTransferCount + io.WriteTransferCount : 0;
        K32GetProcessMemoryInfo(h, (PROCESS_MEMORY_COUNTERS*)&pm, sizeof(pm));
        CloseHandle(h);
        cur[pe.th32ProcessID] = {t, iob};
        std::wstring exe = clean::LowerPath(pe.szExeFile);
        ProcUse& p = by[exe];
        p.exe = pe.szExeFile;
        p.mem += pm.PrivateUsage;
        p.window |= withWindow.count(pe.th32ProcessID) > 0;
        auto f = g_perf.prev.find(pe.th32ProcessID);
        if (dt && f != g_perf.prev.end()) {
            if (t >= f->second.first) p.cpu += (double)(t - f->second.first) / (dt * 10000.0) / si.dwNumberOfProcessors * 100.0;
            if (iob >= f->second.second) p.io += iob - f->second.second;
        }
    }
    CloseHandle(snap);
    g_perf.prev.swap(cur);
    g_perf.top.clear();
    for (auto& x : by) g_perf.top.push_back(x.second);
    int cause = g_perf.cause ? g_perf.cause : 1;
    std::sort(g_perf.top.begin(), g_perf.top.end(), [cause](const ProcUse& a, const ProcUse& b) {
        return cause == 2 ? a.mem > b.mem : cause == 3 ? a.io > b.io : a.cpu > b.cpu;
    });
    if (g_perf.top.size() > 3) g_perf.top.resize(3);
}

// Uma amostra por segundo. "Lento" só depois de 5 s seguidos acima do limite (um pico não conta); volta depois de 5 s calmo.
static void PerfSample() {
    FILETIME idle, kern, user;
    if (GetSystemTimes(&idle, &kern, &user)) {
        ULONGLONG i = FtU(idle), k = FtU(kern), u = FtU(user);
        if (g_perf.lastKernel) {
            ULONGLONG di = i - g_perf.lastIdle, dk = k - g_perf.lastKernel, du = u - g_perf.lastUser, tot = dk + du;
            g_perf.cpu = tot ? 100.0 * (double)(tot - di) / tot : 0;
        }
        g_perf.lastIdle = i; g_perf.lastKernel = k; g_perf.lastUser = u;
    }
    MEMORYSTATUSEX ms = {sizeof(ms)};
    if (GlobalMemoryStatusEx(&ms)) g_perf.mem = ms.dwMemoryLoad;
    if (!g_perf.q && PdhOpenQueryW(nullptr, 0, &g_perf.q) == ERROR_SUCCESS)
        PdhAddEnglishCounterW(g_perf.q, L"\\PhysicalDisk(_Total)\\% Idle Time", 0, &g_perf.diskIdle);
    if (g_perf.q && PdhCollectQueryData(g_perf.q) == ERROR_SUCCESS && g_perf.diskIdle) {
        PDH_FMT_COUNTERVALUE v;
        if (PdhGetFormattedCounterValue(g_perf.diskIdle, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, nullptr, &v) == ERROR_SUCCESS) g_perf.disk = max(0.0, min(100.0, 100.0 - v.doubleValue));
    }
    g_perf.hiCpu = g_perf.cpu >= 85 ? g_perf.hiCpu + 1 : 0;
    g_perf.hiMem = g_perf.mem >= 90 ? g_perf.hiMem + 1 : 0;
    g_perf.hiDisk = g_perf.disk >= 90 ? g_perf.hiDisk + 1 : 0;
    int cause = g_perf.hiCpu >= 5 ? 1 : g_perf.hiMem >= 5 ? 2 : g_perf.hiDisk >= 5 ? 3 : 0;
    if (cause) { g_perf.slow = true; g_perf.cause = cause; g_perf.calm = 0; }
    else if (g_perf.slow && g_perf.cpu < 70 && g_perf.mem < 85 && g_perf.disk < 70 && ++g_perf.calm >= 5) { g_perf.slow = false; g_perf.cause = 0; }
    static int every = 0;
    if (g_wd[kWPerf].mode == 1) return; // lista do Otimizar aberta: não muda sob o mouse
    if (g_perf.slow || g_wd[kWPerf].open || ++every % 5 == 0) PerfProcesses(); // ninguém olhando: só a cada 5 s
}

// ---------- Otimizar ----------
// Só o que comprovadamente ajuda e pode ser desfeito: fechar o que pesa (como um clique no X, nunca à força),
// liberar espaço quando o disco está quase cheio e reiniciar quando o PC está ligado há muitos dias.
// Nada de "limpar memória", mexer no registro ou em serviços do Windows: isso não acelera e pode atrapalhar.
enum { kOptClose, kOptSpace, kOptRestart };
struct OptItem { int kind; std::wstring title, sub, exe; bool on; };
static std::vector<OptItem> g_opt;

static const wchar_t* const kNeverClose[] = {L"explorer.exe", L"dwm.exe", L"csrss.exe", L"winlogon.exe", L"svchost.exe", L"lsass.exe", L"services.exe",
                                             L"sihost.exe", L"ShellExperienceHost.exe", L"StartMenuExperienceHost.exe", L"SearchHost.exe", L"Taskmgr.exe", L"Vizu.exe", L"MsMpEng.exe"};
static bool PerfClosable(const ProcUse& p) { if (!p.window) return false; for (auto n : kNeverClose) if (!_wcsicmp(p.exe.c_str(), n)) return false; return true; }
static bool DiskLow(const clean::Disk& d);

static void OptBuild() {
    g_opt.clear();
    wchar_t b[200];
    for (size_t i = 0; i < g_perf.top.size(); ++i) { // programas com janela que pesam de verdade
        const ProcUse& p = g_perf.top[i];
        if (!PerfClosable(p) || (p.cpu < 10 && p.mem < (600ull << 20))) continue;
        swprintf(b, 200, T(L"Fechar %ls", L"Close %ls", L"Cerrar %ls"), CleanProgramName(p.exe).c_str());
        wchar_t sb[160]; swprintf(sb, 160, T(L"%.0f%% da CPU · %ls de memória · salve antes", L"%.0f%% CPU · %ls of memory · save first", L"%.0f%% de CPU · %ls de memoria · guarda antes"), p.cpu, CleanSize(p.mem).c_str());
        g_opt.push_back({kOptClose, b, sb, p.exe, g_perf.slow && g_opt.empty()}); // só o maior culpado vem marcado, e só se estiver lento
    }
    clean::Disk d = clean::SystemDisk();
    if (DiskLow(d)) {
        swprintf(b, 200, T(L"Liberar espaço no disco %lc:", L"Free up space on %lc:", L"Liberar espacio en %lc:"), d.letter);
        wchar_t sb[160]; swprintf(sb, 160, T(L"Só %ls livres: disco cheio deixa o Windows lento", L"Only %ls free: a full disk slows Windows down", L"Solo %ls libres: un disco lleno hace lento Windows"), CleanSize(d.free).c_str());
        g_opt.push_back({kOptSpace, b, sb, L"", true});
    }
    ULONGLONG days = GetTickCount64() / (24ull * 3600 * 1000); // "Desligar" com inicialização rápida não zera isso; "Reiniciar" zera
    if (days >= 7) {
        wchar_t sb[160]; swprintf(sb, 160, T(L"Ligado há %llu dias · fecha tudo, salve antes", L"On for %llu days · closes everything, save first", L"Encendido hace %llu días · cierra todo, guarda antes"), days);
        g_opt.push_back({kOptRestart, T(L"Reiniciar o PC", L"Restart the PC", L"Reiniciar el PC"), sb, L"", false});
    }
}

static void OptApply(HWND owner) {
    int closing = 0; bool space = false, restart = false;
    for (auto& o : g_opt) {
        if (!o.on) continue;
        if (o.kind == kOptClose) { std::wstring exe = o.exe; std::thread([exe]() { clean::CloseProgram(exe); }).detach(); ++closing; } // como um clique no X
        else if (o.kind == kOptSpace) space = true;
        else restart = true;
    }
    if (closing) {
        wchar_t b[120]; swprintf(b, 120, T(L"Pedindo para fechar %d programa(s). Quem tiver algo sem salvar vai perguntar.", L"Asking %d app(s) to close. Apps with unsaved work will ask first.", L"Pidiendo cerrar %d programa(s). Los que tengan algo sin guardar preguntarán."), closing);
        ShowToast(T(L"Otimizar", L"Optimize", L"Optimizar"), b, 4000, 1);
    }
    if (space) OpenCleanWindow();
    if (restart && MessageBoxW(owner, T(L"Reiniciar o PC agora? Salve o que estiver aberto antes.", L"Restart the PC now? Save your open work first.", L"¿Reiniciar el PC ahora? Guarda lo que tengas abierto antes."),
                               L"Vizu", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST) == IDYES) {
        HANDLE tok; // reinício normal: os programas podem pedir para salvar (sem EWX_FORCE)
        if (OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &tok)) {
            TOKEN_PRIVILEGES tp = {1}; LookupPrivilegeValueW(nullptr, SE_SHUTDOWN_NAME, &tp.Privileges[0].Luid); tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            AdjustTokenPrivileges(tok, FALSE, &tp, 0, nullptr, nullptr); CloseHandle(tok);
        }
        ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED);
    }
}

// ---------- desenho ----------

static std::wstring PerfCulprit() {
    if (!g_perf.slow || g_perf.top.empty()) return L"";
    const ProcUse& p = g_perf.top[0];
    wchar_t b[160];
    std::wstring n = CleanProgramName(p.exe);
    if (g_perf.cause == 2) swprintf(b, 160, T(L"%ls · %ls de memória", L"%ls · %ls of memory", L"%ls · %ls de memoria"), n.c_str(), CleanSize(p.mem).c_str());
    else if (g_perf.cause == 3) swprintf(b, 160, T(L"%ls · usando o disco", L"%ls · using the disk", L"%ls · usando el disco"), n.c_str());
    else swprintf(b, 160, T(L"%ls · %.0f%% da CPU", L"%ls · %.0f%% of CPU", L"%ls · %.0f%% de la CPU"), n.c_str(), p.cpu);
    return b;
}

static bool DiskLow(const clean::Disk& d) { return d.total && ReadDword(L"DiskWarn", 1) && d.free * 100 < d.total * min(50ul, max(1ul, (unsigned long)ReadDword(L"DiskLimit", 10))); }

static void WidgetPresent(Widget& wd, HBITMAP bmp, LONG px, LONG py, UINT Wt, UINT Ht) {
    wd.w = Wt; wd.h = Ht;
    HDC screen = GetDC(nullptr), mem = CreateCompatibleDC(screen);
    HGDIOBJ old = SelectObject(mem, bmp);
    POINT pos = {px, py}, zero = {0, 0};
    SIZE size = {(LONG)Wt, (LONG)Ht};
    BLENDFUNCTION bf = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    UpdateLayeredWindow(wd.wnd, screen, &pos, &size, mem, &zero, 0, &bf, ULW_ALPHA);
    SelectObject(mem, old); DeleteDC(mem); ReleaseDC(nullptr, screen); DeleteObject(bmp);
}

static void WidgetEnable(int k, bool on);
#include "AiNotch.inc.h"
#include "MusicUi.inc.h"

// Desempenho anexado à barra de tarefas: cabe na altura dela e segue a cor dela, como o relógio anexado.
static void WidgetRenderDocked(Widget& wd, const RECT& tb) {
    float s = (tb.bottom - tb.top) / 48.0f;
    bool dk = TaskbarDark();
    D2D1_COLOR_F text = dk ? ui::Rgba(0xFFFFFF, 0.95f) : ui::Rgba(0x1D1D1F), text2 = dk ? ui::Rgba(0xFFFFFF, 0.62f) : ui::Rgba(0x000000, 0.58f);
    D2D1_COLOR_F hi = g_cfg.themeMode == ui::kThemeDark ? text : ui::Rgba(g_theme.classic ? 0xFF6633 : 0xFF6633);
    if (g_cfg.themeMode == ui::kThemeWindows) hi = g_theme.accent;
    std::wstring line1 = g_perf.slow ? T(L"Lento", L"Slow", L"Lento") : T(L"Tudo leve", L"All smooth", L"Todo fluido"), line2 = g_perf.slow ? PerfCulprit() : L"";
    wchar_t b[120];
    if (line2.empty()) { swprintf(b, 120, T(L"CPU %.0f%% · Mem. %.0f%%", L"CPU %.0f%% · Mem %.0f%%", L"CPU %.0f%% · Mem. %.0f%%"), g_perf.cpu, g_perf.mem); line2 = b; }
    UINT Wt = (UINT)(176 * s), Ht = (UINT)((tb.bottom - tb.top) * 0.86f);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Tokens tk = ui::MakeTokens(g_theme);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, g_theme, tk, s);
    D2D1_RECT_F card = D2D1::RectF(0, 0, (float)Wt, (float)Ht);
    p.Fill(card, 8 * s, wd.hot || wd.open ? ui::Rgba(dk ? 0xFFFFFF : 0x000000, 0.08f) : ui::Rgba(0x000000, 0.006f)); // quase invisível: a barra aparece por trás e o clique funciona
    float cy = Ht / 2.0f, x = 10 * s;
    p.Feather("M22 12h-4l-3 9L9 3l-3 9H2", D2D1::RectF(x, cy - 9 * s, x + 18 * s, cy + 9 * s), 17 * s, g_perf.slow ? hi : text2);
    x += 26 * s;
    p.Fill(D2D1::RectF(x, cy - 10 * s, x + 7 * s, cy - 3 * s), 3.5f * s, g_perf.slow ? hi : text2);
    ClText(p, line1, D2D1::RectF(x + 12 * s, cy - 16 * s, (float)Wt - 6 * s, cy + 1 * s), 12.5f, text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    ClText(p, line2, D2D1::RectF(x, cy + 1 * s, (float)Wt - 6 * s, cy + 17 * s), 11.5f, text2);
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    LONG px = max(tb.left + 4, min(tb.right - (LONG)Wt - 4, wd.ax)), py = tb.top + ((tb.bottom - tb.top) - (LONG)Ht) / 2;
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
}

static void WidgetRenderInfo(int k);
static void NotchRender();
static void WidgetRender(int k) {
    Widget& wd = g_wd[k];
    if (!wd.wnd) return;
    if (k == kWAi) { NotchRender(); return; }
    if (k == kWBat) { WidgetRenderInfo(k); return; }
    if (k == kWMusic) { MusicRender(wd); return; }
    RECT tb{};
    bool docked = k == kWPerf && wd.docked && TaskbarRect(&tb);
    if (docked && !wd.open) { WidgetRenderDocked(wd, tb); return; }
    const ui::Theme& th = g_theme;
    ClColors c = ClPalette(th);
    float s = GetDpiForWindow(wd.wnd) / 96.0f;
    D2D1_COLOR_F surface = th.classic ? ui::Rgba(0x353A42) : th.neon ? ui::Rgba(0x121215, 0.96f) : th.dark ? ui::Rgba(0x1F1F22, 0.97f) : ui::Rgba(0xFFFFFF, 0.97f);
    D2D1_COLOR_F hi = g_cfg.themeMode == ui::kThemeDark ? th.text : c.accent;
    float M = 14 * s; // margem para a sombra
    std::vector<clean::Disk> disks;
    if (k == kWDisk) { disks = ReadDword(L"DiskAll", 0) ? clean::AllDisks() : std::vector<clean::Disk>{clean::SystemDisk()}; if (disks.empty()) disks.push_back(clean::SystemDisk()); }
    bool alert = g_perf.slow;
    if (k == kWDisk) { alert = false; for (auto& d : disks) alert |= DiskLow(d); }
    float W = (wd.open ? (k == kWPerf ? 280 : 260) : 220) * s, H;
    if (!wd.open) H = (k == kWDisk ? 56 + (disks.size() - 1) * 30 : 60) * s; // "Todos": uma linha por disco
    else if (k == kWDisk) H = (16 + disks.size() * 44 + 12 + 22 + 10 + 36 + 16) * s;
    else if (wd.mode == 1) H = (16 + 48 + (g_opt.empty() ? 40 : g_opt.size() * 54) + 14 + 36 + 16) * s;
    else H = (16 + 48 + 4 * 40 + 22 + g_perf.top.size() * 32 + 14 + 36 + 16) * s;
    UINT Wt = (UINT)(W + 2 * M), Ht = (UINT)(H + 2 * M);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    D2D1_RECT_F card = D2D1::RectF(M, M, M + W, M + H);
    float rad = (wd.open ? 14 : 12) * s;
    p.Shadow(card, rad);
    p.Fill(card, rad, surface);
    if (alert) p.Stroke(card, rad, hi, 1.5f * s); // Crispy: sem neon como sombra do cartão
    else p.Stroke(card, rad, c.line, 1 * s);
    auto bar = [&](D2D1_RECT_F r, double pct, D2D1_COLOR_F col) {
        float hh = r.bottom - r.top; p.Fill(r, hh / 2, c.track);
        float wv = (float)((r.right - r.left) * max(0.0, min(1.0, pct / 100)));
        if (wv > 0) { p.rt->PushAxisAlignedClip(D2D1::RectF(r.left, r.top, r.left + max(wv, hh), r.bottom), D2D1_ANTIALIAS_MODE_ALIASED); p.Fill(r, hh / 2, col); p.rt->PopAxisAlignedClip(); }
    };
    float x = card.left + 14 * s, xr = card.right - 14 * s, y = card.top;
    wd.rBtn = wd.rClose = wd.rOpt = wd.rApply = wd.rBack = D2D1::RectF(0, 0, 0, 0);
    wd.rItems.clear();
    const char* icoDisk = "M22 12H2M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01";
    const char* icoAct = "M22 12h-4l-3 9L9 3l-3 9H2";
    wchar_t b[160];
    if (k == kWDisk && !wd.open) {
        p.Feather(icoDisk, D2D1::RectF(x, card.top, x + 16 * s, card.top + 56 * s), 16 * s, alert ? hi : th.text2);
        float tx = x + 28 * s;
        for (size_t i = 0; i < disks.size(); ++i) {
            const clean::Disk& d = disks[i];
            bool low = DiskLow(d);
            float ry = card.top + i * 30 * s;
            swprintf(b, 160, L"%lc:", d.letter);
            ClText(p, b, D2D1::RectF(tx, ry + 11 * s, xr, ry + 29 * s), 13, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            swprintf(b, 160, T(L"%ls livres", L"%ls free", L"%ls libres"), CleanSize(d.free).c_str());
            ClText(p, b, D2D1::RectF(tx, ry + 11 * s, xr, ry + 29 * s), 13, low ? th.text : th.text2, low ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
            bar(D2D1::RectF(tx, ry + 35 * s, xr, ry + 41 * s), d.total ? 100.0 * (d.total - d.free) / d.total : 0, low ? hi : c.used);
        }
    } else if (k == kWDisk) {
        y += 16 * s;
        for (auto& d : disks) {
            swprintf(b, 160, L"%lc:", d.letter);
            ClText(p, b, D2D1::RectF(x, y, xr, y + 18 * s), 13, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            swprintf(b, 160, T(L"%ls livres de %ls", L"%ls free of %ls", L"%ls libres de %ls"), CleanSize(d.free).c_str(), CleanSize(d.total).c_str());
            ClText(p, b, D2D1::RectF(x, y, xr, y + 18 * s), 13, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
            bar(D2D1::RectF(x, y + 24 * s, xr, y + 30 * s), d.total ? 100.0 * (d.total - d.free) / d.total : 0, DiskLow(d) ? hi : c.used);
            y += 44 * s;
        }
        y += 2 * s; p.Fill(D2D1::RectF(x, y, xr, y + 1 * s), 0, c.line); y += 10 * s;
        DWORD found = ReadDword(L"CleanLastFound", 0xFFFFFFFF);
        if (found == 0xFFFFFFFF) wcscpy_s(b, T(L"Ainda sem análise", L"Not scanned yet", L"Aún sin análisis"));
        else if (found) swprintf(b, 160, T(L"Última análise: %ls para liberar", L"Last scan: %ls to free up", L"Último análisis: %ls para liberar"), CleanSize((ULONGLONG)found << 20).c_str());
        else wcscpy_s(b, T(L"Tudo limpo na última análise", L"All clean at the last scan", L"Todo limpio en el último análisis"));
        ClText(p, b, D2D1::RectF(x, y, xr, y + 20 * s), 12.5f, th.text2);
        y += 32 * s;
        wd.rBtn = D2D1::RectF(x, y, xr, y + 36 * s);
        ClButton(p, c, wd.rBtn, T(L"Abrir a Limpeza", L"Open Cleanup", L"Abrir Limpieza"), true, wd.hot == 1, s);
    } else if (k == kWPerf && wd.open && wd.mode == 1) {
        y += 16 * s;
        ClText(p, T(L"Otimizar", L"Optimize", L"Optimizar"), D2D1::RectF(x, y, xr, y + 20 * s), 16, th.text, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, L"Space Grotesk");
        ClText(p, T(L"Marque o que fazer agora.", L"Choose what to do now.", L"Marca qué hacer ahora."), D2D1::RectF(x, y + 24 * s, xr, y + 42 * s), 12.5f, th.text2);
        y += 48 * s;
        if (g_opt.empty()) {
            ClText(p, T(L"Nada a melhorar agora.", L"Nothing to improve right now.", L"Nada que mejorar ahora."), D2D1::RectF(x, y, xr, y + 30 * s), 13, th.text);
            y += 40 * s;
        }
        for (size_t i = 0; i < g_opt.size(); ++i) {
            D2D1_RECT_F r = D2D1::RectF(x - 6 * s, y, xr + 6 * s, y + 50 * s);
            wd.rItems.push_back(r);
            if (wd.hot == 10 + (int)i) p.Fill(r, 8 * s, c.hover);
            ClCheckbox(p, c, D2D1::RectF(x, y + 9 * s, x + 18 * s, y + 27 * s), g_opt[i].on ? 1 : 0, s);
            ClText(p, g_opt[i].title, D2D1::RectF(x + 28 * s, y + 6 * s, xr, y + 26 * s), 13.5f, th.text, DWRITE_FONT_WEIGHT_MEDIUM);
            ClText(p, g_opt[i].sub, D2D1::RectF(x + 28 * s, y + 26 * s, xr, y + 44 * s), 12, th.text2);
            y += 54 * s;
        }
        y += 14 * s;
        float half = g_opt.empty() ? xr - x : (xr - x - 8 * s) / 2; // nada a fazer: só Voltar
        wd.rBack = D2D1::RectF(x, y, x + half, y + 36 * s);
        ClButton(p, c, wd.rBack, T(L"Voltar", L"Back", L"Volver"), false, wd.hot == 5, s);
        bool any = false; for (auto& o : g_opt) any |= o.on;
        if (!g_opt.empty()) {
        wd.rApply = D2D1::RectF(x + half + 8 * s, y, xr, y + 36 * s);
        ClButton(p, c, wd.rApply, T(L"Aplicar", L"Apply", L"Aplicar"), true, wd.hot == 4 && any, s, any);
        if (!any) wd.rApply = D2D1::RectF(0, 0, 0, 0);
        }
    } else if (!wd.open) {
        p.Feather(icoAct, D2D1::RectF(x, card.top, x + 16 * s, card.bottom), 16 * s, alert ? hi : th.text2);
        float tx = x + 28 * s;
        p.Fill(D2D1::RectF(tx, card.top + 17 * s, tx + 8 * s, card.top + 25 * s), 4 * s, alert ? hi : th.text2);
        ClText(p, alert ? T(L"Lento", L"Slow", L"Lento") : T(L"Tudo leve", L"All smooth", L"Todo fluido"), D2D1::RectF(tx + 14 * s, card.top + 11 * s, xr, card.top + 31 * s), 13, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        std::wstring sub = alert ? PerfCulprit() : L"";
        if (sub.empty()) { swprintf(b, 160, T(L"CPU %.0f%% · Memória %.0f%%", L"CPU %.0f%% · Memory %.0f%%", L"CPU %.0f%% · Memoria %.0f%%"), g_perf.cpu, g_perf.mem); sub = b; }
        ClText(p, sub, D2D1::RectF(tx, card.top + 31 * s, xr, card.top + 49 * s), 12.5f, th.text2);
    } else {
        y += 16 * s;
        p.Fill(D2D1::RectF(x, y + 6 * s, x + 8 * s, y + 14 * s), 4 * s, alert ? hi : th.text2);
        ClText(p, alert ? T(L"O PC está lento", L"Your PC is slow", L"El PC está lento") : T(L"Tudo leve", L"All smooth", L"Todo fluido"),
               D2D1::RectF(x + 16 * s, y, xr, y + 20 * s), 16, th.text, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, L"Space Grotesk");
        const wchar_t* why = !alert ? T(L"Nada pesando agora.", L"Nothing heavy right now.", L"Nada pesado ahora.")
                           : g_perf.cause == 2 ? T(L"A memória está quase cheia.", L"Memory is almost full.", L"La memoria está casi llena.")
                           : g_perf.cause == 3 ? T(L"O disco está ocupado o tempo todo.", L"The disk is busy all the time.", L"El disco está ocupado todo el tiempo.")
                                               : T(L"Um programa está usando quase toda a CPU.", L"An app is using almost all the CPU.", L"Un programa usa casi toda la CPU.");
        ClText(p, why, D2D1::RectF(x, y + 24 * s, xr, y + 42 * s), 12.5f, th.text2);
        y += 48 * s;
        clean::Disk d = clean::SystemDisk();
        struct M2 { const wchar_t* n; std::wstring v; double pct; bool hot; } ms[] = {
            {L"CPU", std::to_wstring((int)(g_perf.cpu + 0.5)) + L"%", g_perf.cpu, alert && g_perf.cause == 1},
            {T(L"Memória", L"Memory", L"Memoria"), std::to_wstring((int)(g_perf.mem + 0.5)) + L"%", g_perf.mem, alert && g_perf.cause == 2},
            {T(L"Disco (atividade)", L"Disk (activity)", L"Disco (actividad)"), std::to_wstring((int)(g_perf.disk + 0.5)) + L"%", g_perf.disk, alert && g_perf.cause == 3},
            {T(L"Espaço livre em C:", L"Free space on C:", L"Espacio libre en C:"), CleanSize(d.free), d.total ? 100.0 * d.free / d.total : 0, DiskLow(d)},
        };
        for (auto& m : ms) {
            ClText(p, m.n, D2D1::RectF(x, y, xr, y + 18 * s), 13, th.text, m.hot ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_MEDIUM);
            ClText(p, m.v, D2D1::RectF(x, y, xr, y + 18 * s), 13, m.hot ? th.text : th.text2, m.hot ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
            bar(D2D1::RectF(x, y + 24 * s, xr, y + 30 * s), m.pct, m.hot ? hi : c.used);
            y += 40 * s;
        }
        p.TextSpaced(T(L"O QUE ESTÁ PESANDO", L"WHAT'S HEAVY", L"LO QUE PESA"), D2D1::RectF(x, y, x + 150 * s, y + 18 * s), 11, th.text2, DWRITE_FONT_WEIGHT_SEMI_BOLD, 0.08f);
        y += 22 * s;
        for (size_t i = 0; i < g_perf.top.size(); ++i) {
            const ProcUse& pu = g_perf.top[i];
            p.Fill(D2D1::RectF(x, y, xr, y + 1 * s), 0, c.line);
            int cause = g_perf.cause ? g_perf.cause : 1;
            std::wstring v = cause == 2 ? CleanSize(pu.mem) : cause == 3 ? CleanSize(pu.io) + L"/s" : std::to_wstring((int)(pu.cpu + 0.5)) + L"% CPU";
            float vr = xr;
            bool closable = PerfClosable(pu); // o Explorer tem janelas, mas fechar derrubaria a área de trabalho
            if (i == 0 && alert && closable) { // só programas com janela, nunca processos do Windows
                float bw = ClMeasure(p, T(L"Fechar", L"Close", L"Cerrar"), 12.5f) + 20 * s;
                wd.rClose = D2D1::RectF(xr - bw, y + 5 * s, xr, y + 27 * s);
                if (wd.hot == 2) p.Fill(wd.rClose, 7 * s, c.hover);
                p.Stroke(wd.rClose, 7 * s, c.line, 1 * s);
                ClText(p, T(L"Fechar", L"Close", L"Cerrar"), wd.rClose, 12.5f, th.text, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
                vr = wd.rClose.left - 10 * s;
            }
            float vw = ClMeasure(p, v, 13) + 4 * s;
            ClText(p, v, D2D1::RectF(vr - vw, y, vr, y + 32 * s), 13, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
            ClText(p, CleanProgramName(pu.exe), D2D1::RectF(x, y, vr - vw - 8 * s, y + 32 * s), 13, th.text);
            y += 32 * s;
        }
        y += 14 * s;
        float half = (xr - x - 8 * s) / 2;
        wd.rBtn = D2D1::RectF(x, y, x + half, y + 36 * s);
        wd.rOpt = D2D1::RectF(x + half + 8 * s, y, xr, y + 36 * s);
        ClButton(p, c, wd.rBtn, T(L"Limpeza", L"Cleanup", L"Limpieza"), false, wd.hot == 1, s);
        ClButton(p, c, wd.rOpt, T(L"Otimizar", L"Optimize", L"Optimizar"), true, wd.hot == 3, s);
    }
    // botões em coordenadas da janela (a margem da sombra conta)
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    // aberto: cresce para baixo; se não couber, para cima (o cartão fechado fica no lugar)
    LONG px = wd.ax - (LONG)M, py = wd.ay - (LONG)M;
    POINT apt = {wd.ax, wd.ay};
    MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(MonitorFromPoint(apt, MONITOR_DEFAULTTONEAREST), &mi);
    if (docked) { // anexado: abre logo acima da barra (ou abaixo, se a barra estiver em cima)
        POINT tp = {tb.left, tb.top}; GetMonitorInfoW(MonitorFromPoint(tp, MONITOR_DEFAULTTONEAREST), &mi);
        px = wd.ax - (LONG)M;
        py = tb.top > mi.rcMonitor.top ? tb.top - (LONG)Ht + (LONG)M : tb.bottom - (LONG)M;
    } else if (py + (LONG)Ht > mi.rcWork.bottom) py = max((LONG)mi.rcWork.top, mi.rcWork.bottom - (LONG)Ht);
    if (px + (LONG)Wt > mi.rcWork.right) px = max((LONG)mi.rcWork.left, mi.rcWork.right - (LONG)Wt);
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
}

// Bateria anexada à barra de tarefas: ícone e porcentagem de cada aparelho numa linha, como o relógio anexado.
static void BatRenderDocked(Widget& wd, const RECT& tb, const std::vector<BatDev>& bat) {
    float s = (tb.bottom - tb.top) / 48.0f;
    bool dk = TaskbarDark();
    D2D1_COLOR_F text = dk ? ui::Rgba(0xFFFFFF, 0.95f) : ui::Rgba(0x1D1D1F), text2 = dk ? ui::Rgba(0xFFFFFF, 0.62f) : ui::Rgba(0x000000, 0.58f);
    D2D1_COLOR_F hi = g_cfg.themeMode == ui::kThemeWindows ? g_theme.accent : ui::Rgba(0xFF6633);
    size_t n = min(bat.size(), (size_t)4);
    UINT Wt = (UINT)((14 + n * 70) * s), Ht = (UINT)((tb.bottom - tb.top) * 0.86f);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Tokens tk = ui::MakeTokens(g_theme);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, g_theme, tk, s);
    p.Fill(D2D1::RectF(0, 0, (float)Wt, (float)Ht), 8 * s, wd.hot || wd.open ? ui::Rgba(dk ? 0xFFFFFF : 0x000000, 0.08f) : ui::Rgba(0x000000, 0.006f));
    float cy = Ht / 2.0f, x = 10 * s;
    for (size_t i = 0; i < n; ++i) {
        bool low = bat[i].pct <= 15;
        p.Feather(BatIcon(bat[i].name), D2D1::RectF(x, cy - 9 * s, x + 18 * s, cy + 9 * s), 17 * s, low ? hi : text2);
        wchar_t b[16]; swprintf(b, 16, L"%d%%", bat[i].pct);
        ClText(p, b, D2D1::RectF(x + 22 * s, cy - 9 * s, x + 66 * s, cy + 9 * s), 12.5f, low ? hi : text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        x += 70 * s;
    }
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    LONG px = max(tb.left + 4, min(tb.right - (LONG)Wt - 4, wd.ax)), py = tb.top + ((tb.bottom - tb.top) - (LONG)Ht) / 2;
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
}

// Bateria: mesmo cartão dos outros widgets. Fechado mostra os aparelhos; aberto, todos e "Atualizar".
static void WidgetRenderInfo(int k) {
    Widget& wd = g_wd[k];
    std::vector<BatDev> bat;
    { std::lock_guard<std::mutex> lk(g_batMx); bat = g_bat; }
    RECT tb{};
    if (wd.docked && bat.empty()) { wd.hot = 0; ShowWindow(wd.wnd, SW_HIDE); return; } // anexada sem aparelhos: some; a janela (e o relógio dela) continua viva
    bool docked = wd.docked && TaskbarRect(&tb);
    if (docked && !wd.open) {
        BatRenderDocked(wd, tb, bat);
        if (!IsWindowVisible(wd.wnd)) SetWindowPos(wd.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); // um aparelho conectou
        return;
    }
    const ui::Theme& th = g_theme;
    ClColors c = ClPalette(th);
    float s = GetDpiForWindow(wd.wnd) / 96.0f;
    D2D1_COLOR_F surface = th.classic ? ui::Rgba(0x353A42) : th.neon ? ui::Rgba(0x121215, 0.96f) : th.dark ? ui::Rgba(0x1F1F22, 0.97f) : ui::Rgba(0xFFFFFF, 0.97f);
    D2D1_COLOR_F hi = g_cfg.themeMode == ui::kThemeDark ? th.text : c.accent;
    float M = 14 * s;
    size_t nb = wd.open ? bat.size() : min(bat.size(), (size_t)4);
    bool alert = false;
    for (auto& b : bat) alert |= b.pct >= 0 && b.pct <= 15;
    float W = (wd.open ? 260 : 220) * s;
    float H = (12 + (nb ? nb : 1) * 34 + 8 + (wd.open ? 8 + 36 + 8 : 0)) * s;
    UINT Wt = (UINT)(W + 2 * M), Ht = (UINT)(H + 2 * M);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    D2D1_RECT_F card = D2D1::RectF(M, M, M + W, M + H);
    float rad = (wd.open ? 14 : 12) * s;
    p.Shadow(card, rad);
    p.Fill(card, rad, surface);
    if (alert) p.Stroke(card, rad, hi, 1.5f * s);
    auto bar = [&](D2D1_RECT_F r, double pct, D2D1_COLOR_F col) {
        float hh = r.bottom - r.top; p.Fill(r, hh / 2, c.track);
        float wv = (float)((r.right - r.left) * max(0.0, min(1.0, pct / 100)));
        if (wv > 0) { p.rt->PushAxisAlignedClip(D2D1::RectF(r.left, r.top, r.left + max(wv, hh), r.bottom), D2D1_ANTIALIAS_MODE_ALIASED); p.Fill(r, hh / 2, col); p.rt->PopAxisAlignedClip(); }
    };
    float x = card.left + 14 * s, xr = card.right - 14 * s, y = card.top + 12 * s;
    wd.rBtn = wd.rClose = wd.rOpt = wd.rApply = wd.rBack = D2D1::RectF(0, 0, 0, 0);
    wd.rItems.clear();
    wchar_t b[160];
    if (bat.empty()) {
        ClText(p, g_batBusy ? T(L"Procurando aparelhos…", L"Looking for devices…", L"Buscando dispositivos…") : T(L"Nenhum aparelho com bateria", L"No device with a battery", L"Ningún dispositivo con batería"),
               D2D1::RectF(x, y, xr, y + 34 * s), 12.5f, th.text2);
        y += 34 * s;
    }
    for (size_t i = 0; i < nb; ++i) {
        const BatDev& d = bat[i];
        bool low = d.pct <= 15;
        p.Feather(BatIcon(d.name), D2D1::RectF(x, y + 1 * s, x + 15 * s, y + 16 * s), 15 * s, low ? hi : th.text2);
        swprintf(b, 160, L"%d%%", d.pct);
        float vw = ClMeasure(p, b, 13) + 4 * s;
        ClText(p, b, D2D1::RectF(xr - vw, y, xr, y + 18 * s), 13, low ? th.text : th.text2, low ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
        ClText(p, d.name, D2D1::RectF(x + 24 * s, y, xr - vw - 6 * s, y + 18 * s), 13, th.text, DWRITE_FONT_WEIGHT_MEDIUM);
        bar(D2D1::RectF(x + 24 * s, y + 23 * s, xr, y + 28 * s), d.pct, low ? hi : c.used);
        y += 34 * s;
    }
    if (wd.open) {
        y += 16 * s;
        wd.rBtn = D2D1::RectF(x, y, xr, y + 36 * s);
        ClButton(p, c, wd.rBtn, T(L"Atualizar", L"Refresh", L"Actualizar"), false, wd.hot == 1, s);
    }
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    LONG px = wd.ax - (LONG)M, py = wd.ay - (LONG)M;
    POINT apt = {wd.ax, wd.ay};
    MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(MonitorFromPoint(apt, MONITOR_DEFAULTTONEAREST), &mi);
    if (docked) { // anexado: abre logo acima da barra (ou abaixo, se a barra estiver em cima)
        POINT tp = {tb.left, tb.top}; GetMonitorInfoW(MonitorFromPoint(tp, MONITOR_DEFAULTTONEAREST), &mi);
        py = tb.top > mi.rcMonitor.top ? tb.top - (LONG)Ht + (LONG)M : tb.bottom - (LONG)M;
    } else if (py + (LONG)Ht > mi.rcWork.bottom) py = max((LONG)mi.rcWork.top, mi.rcWork.bottom - (LONG)Ht);
    if (px + (LONG)Wt > mi.rcWork.right) px = max((LONG)mi.rcWork.left, mi.rcWork.right - (LONG)Wt);
    WidgetPresent(wd, bmp, px, py, Wt, Ht);
}

// Botão direito: anexar/desanexar (desempenho) e ocultar.
static void WidgetDock(int k, bool on);
static void WidgetMenu(int k, POINT pt) {
    HMENU m = CreatePopupMenu();
    enum { kDock = 1, kHide };
    if (WCanDock(k)) AppendMenuW(m, MF_STRING, kDock, g_wd[k].docked ? T(L"Desanexar da barra de tarefas", L"Detach from the taskbar", L"Desanclar de la barra de tareas")
                                                                    : T(L"Anexar à barra de tarefas", L"Attach to the taskbar", L"Anclar a la barra de tareas"));
    AppendMenuW(m, MF_STRING, kHide, T(L"Ocultar widget", L"Hide widget", L"Ocultar widget"));
    SetForegroundWindow(g_wd[k].wnd);
    int cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, g_wd[k].wnd, nullptr);
    DestroyMenu(m);
    if (cmd == kDock) WidgetDock(k, !g_wd[k].docked);
    else if (cmd == kHide) { WriteDword(WKey(k), 0); PostMessageW(g_wd[k].wnd, WM_APP + 70, k, 0); } // fecha fora do laço do menu
}

static void WidgetsRenderAll() { for (int k = 0; k < kWCount; ++k) WidgetRender(k); }

// ---------- janela ----------

static int WidgetKind(HWND h) { for (int k = 0; k < kWCount; ++k) if (g_wd[k].wnd == h) return k; return -1; }

static void WidgetEnable(int k, bool on);
static LRESULT CALLBACK WidgetProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    int k = WidgetKind(h);
    if (k < 0) return DefWindowProcW(h, msg, wp, lp);
    Widget& wd = g_wd[k];
    if (k == kWMusic && MusicMouse(h, wd, msg, lp)) return msg == WM_SETCURSOR ? TRUE : 0;
    switch (msg) {
    case WM_TIMER:
        if (wp == 2) { KillTimer(h, 2); WidgetRender(k); return 0; } // música: logo depois de um comando
        if (wp == 1) { // 1 s
            if (k == kWPerf) PerfSample();
            if (k == kWBat) BatRefresh(h); // o relógio da bateria já é de 60 s (WidgetSetTimer)
            if (wd.docked && !wd.open) SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if (wd.open && wd.leaveAt && GetTickCount64() > wd.leaveAt) { wd.open = false; wd.leaveAt = 0; wd.hot = 0; wd.mode = 0; }
            // Programa em tela cheia (jogo, vídeo, a captura de tela do Windows): não redesenha, mas o relógio de 1 s
            // continua. Antes ele era desligado aqui e nada o religava: o widget parava de vez e, anexado, sumia atrás da barra.
            HWND fg = GetForegroundWindow();
            bool fullscreen = false;
            wchar_t fgCls[32] = L"";
            if (fg) GetClassNameW(fg, fgCls, 32);
            bool shell = !wcscmp(fgCls, L"Progman") || !wcscmp(fgCls, L"WorkerW") || !wcscmp(fgCls, L"Shell_TrayWnd") || !wcscmp(fgCls, L"Shell_SecondaryTrayWnd");
            if (fg && fg != h && !shell) { // a área de trabalho cobre o monitor inteiro, mas não é tela cheia
                RECT fgRect;
                MONITORINFO mi = {sizeof(mi)};
                if (GetWindowRect(fg, &fgRect) && GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mi)) {
                    if (fgRect.left <= mi.rcMonitor.left && fgRect.top <= mi.rcMonitor.top &&
                        fgRect.right >= mi.rcMonitor.right && fgRect.bottom >= mi.rcMonitor.bottom) {
                        fullscreen = true;
                    }
                }
            }
            static int tick = 0;
            if (!fullscreen && (k == kWPerf || k == kWMusic || wd.open || ++tick % 30 == 0)) WidgetRender(k); // disco: muda devagar
        }
        if (wp == 5) { // disco e bateria: o mouse saiu há 0,4 s (se voltou, leaveAt está zerado)
            KillTimer(h, 5);
            if (wd.open && wd.leaveAt) { wd.open = false; wd.leaveAt = 0; wd.hot = 0; wd.mode = 0; WidgetRender(k); }
        }
        if (wp == 4 && !g_batBusy) { KillTimer(h, 4); BatRefresh(h); } // aparelho conectou ou saiu (ocupado: tenta no próximo ciclo)
        if (wp == 3) WidgetRender(k); // música anexada: animação das barrinhas
        return 0;
    case WM_MOUSEMOVE: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        if (wd.pressed && !wd.dragging && (abs(pt.x - wd.down.x) > 4 || abs(pt.y - wd.down.y) > 4)) {
            wd.dragging = true; wd.open = false; WidgetRender(k);
            ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION, 0); // arrastar
            wd.pressed = wd.dragging = false;
            return 0;
        }
        if (k == kWBat && wd.docked) { // anexada: só realça; não abre o cartão em cima da barra de tarefas
            if (!wd.hot) { wd.hot = 1; WidgetRender(k); }
            TRACKMOUSEEVENT te = {sizeof(te), TME_LEAVE, h, 0}; TrackMouseEvent(&te);
            return 0;
        }
        int hot = ui::Hit(wd.rBtn, pt) ? 1 : ui::Hit(wd.rClose, pt) ? 2 : ui::Hit(wd.rOpt, pt) ? 3 : ui::Hit(wd.rApply, pt) ? 4 : ui::Hit(wd.rBack, pt) ? 5 : 0;
        for (size_t i = 0; i < wd.rItems.size(); ++i) if (ui::Hit(wd.rItems[i], pt)) hot = 10 + (int)i;
        bool changed = hot != wd.hot || !wd.open;
        wd.hot = hot; wd.leaveAt = 0;
        if (!wd.open) { wd.open = true; if (k == kWPerf) PerfProcesses(); SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } // aberto fica por cima do outro widget
        if (changed) WidgetRender(k);
        TRACKMOUSEEVENT te = {sizeof(te), TME_LEAVE, h, 0}; TrackMouseEvent(&te);
        return 0;
    }
    case WM_MOUSELEAVE: if (k == kWBat && wd.docked) { wd.hot = 0; WidgetRender(k); return 0; }
        wd.leaveAt = GetTickCount64() + (wd.mode ? 2500 : 400); wd.hot = 0;
        if (k == kWDisk || k == kWBat) SetTimer(h, 5, 400, nullptr); // o relógio deles é de 60 s: fecha com um timer próprio
        return 0; // fecha com um respiro (mais longo no Otimizar)
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, wd.hot ? IDC_HAND : IDC_ARROW)); return TRUE;
    case WM_LBUTTONDOWN: wd.pressed = true; wd.down = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)}; SetCapture(h); return 0;
    case WM_LBUTTONUP: {
        bool was = wd.pressed; wd.pressed = false; ReleaseCapture();
        if (!was) return 0;
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        for (size_t i = 0; i < wd.rItems.size() && i < g_opt.size(); ++i) if (ui::Hit(wd.rItems[i], pt)) { g_opt[i].on = !g_opt[i].on; WidgetRender(k); return 0; }
        if (ui::Hit(wd.rOpt, pt)) { OptBuild(); wd.mode = 1; WidgetRender(k); return 0; }
        if (ui::Hit(wd.rBack, pt)) { wd.mode = 0; WidgetRender(k); return 0; }
        if (ui::Hit(wd.rApply, pt)) { wd.mode = 0; wd.open = false; WidgetRender(k); OptApply(h); return 0; }
        if (k == kWBat) {
            if (wd.docked || ui::Hit(wd.rBtn, pt)) BatRefresh(h); // anexada: clique atualiza
            return 0;
        }
        if (ui::Hit(wd.rClose, pt) && !g_perf.top.empty()) {
            std::wstring exe = g_perf.top[0].exe;
            std::thread([exe]() { clean::CloseProgram(exe); }).detach(); // pede para fechar; nunca força
        } else if (ui::Hit(wd.rBtn, pt) || (k == kWDisk && !wd.open)) OpenCleanWindow();
        return 0;
    }
    case WM_MOVING: {
        RECT tb;
        if (!(wd.docked && TaskbarRect(&tb))) break;
        RECT* r = (RECT*)lp; LONG ww = r->right - r->left, hh = r->bottom - r->top;
        r->top = tb.top + ((tb.bottom - tb.top) - hh) / 2; r->bottom = r->top + hh;
        if (r->left < tb.left + 4) { r->left = tb.left + 4; r->right = r->left + ww; }
        if (r->right > tb.right - 4) { r->right = tb.right - 4; r->left = r->right - ww; }
        return TRUE;
    }
    case WM_RBUTTONUP: { POINT pt; GetCursorPos(&pt); wd.open = false; wd.mode = 0; WidgetRender(k); WidgetMenu(k, pt); return 0; }
    case WM_APP + 70: WidgetEnable((int)wp, false); return 0;
    case WM_APP + 71: WidgetRender(k); return 0; // leitura nova (uso de IA ou bateria)
    case WM_EXITSIZEMOVE: {
        RECT r; GetWindowRect(h, &r);
        if (wd.docked) { wd.ax = r.left; WriteDword(WDockXKey(k), (DWORD)r.left); return 0; }
        float M = 14 * GetDpiForWindow(h) / 96.0f;
        wd.ax = r.left + (LONG)M; wd.ay = r.top + (LONG)M;
        WriteDword(WKeyXY(k, false).c_str(), (DWORD)wd.ax); WriteDword(WKeyXY(k, true).c_str(), (DWORD)wd.ay);
        return 0;
    }
    case WM_DEVICECHANGE: // o Windows avisa várias vezes seguidas: lê uma vez, 2 s depois do último aviso
        if (k == kWBat && wp == DBT_DEVNODES_CHANGED) SetTimer(h, 4, 2000, nullptr);
        break;
    case WM_DISPLAYCHANGE: case WM_SETTINGCHANGE: case WM_DPICHANGED: WidgetRender(k); break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// Widgets anexados voltam para cima da barra de tarefas na hora em que o Windows a traz para a frente
// (Win+D, Alt+Tab, captura de tela), como o relógio anexado (ClockHooks). Sem isso sumiam até o próximo segundo, ou de vez.
static void WidgetsRaise() {
    for (int k = 0; k < kWCount; ++k) {
        Widget& wd = g_wd[k];
        if (wd.wnd && wd.docked && !wd.open && IsWindowVisible(wd.wnd) && ClockCovered(wd.wnd))
            SetWindowPos(wd.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
static void CALLBACK WidgetZEvent(HWINEVENTHOOK, DWORD, HWND, LONG, LONG, DWORD, DWORD) { WidgetsRaise(); }
static HWINEVENTHOOK g_wHooks[3];
static void WidgetHooks() {
    bool any = false;
    for (int k = 0; k < kWCount; ++k) any |= g_wd[k].wnd && g_wd[k].docked;
    if (any == (g_wHooks[0] != nullptr)) return;
    for (auto& hk : g_wHooks) if (hk) { UnhookWinEvent(hk); hk = nullptr; }
    if (!any) return;
    g_wHooks[0] = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, WidgetZEvent, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    g_wHooks[1] = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, nullptr, WidgetZEvent, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    g_wHooks[2] = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, nullptr, WidgetZEvent, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
}

static bool WidgetOn(int k) { return !g_lite && ReadDword(WKey(k), 0) != 0; }

static void WidgetSetTimer(HWND h, int k, bool visible) {
    if (!h) return;
    if (visible) {
        // Perf: 1s for real-time; Bat/Disk: 60s is enough
        UINT interval = (k == kWPerf || k == kWMusic) ? 1000 : 60000; // música: posição a cada 1 s
        SetTimer(h, 1, interval, nullptr);
    } else {
        KillTimer(h, 1);
    }
}

static void WidgetEnable(int k, bool on) {
    if (k == kWAi) { NotchEnable(on && !g_lite); return; }
    Widget& wd = g_wd[k];
    if (!on || g_lite) { if (wd.wnd) { KillTimer(wd.wnd, 1); KillTimer(wd.wnd, 3); DestroyWindow(wd.wnd); wd.wnd = nullptr; } wd.docked = false; if (k == kWMusic) g_music.Stop(); WidgetHooks(); return; }
    if (wd.wnd) { WidgetRender(k); return; }
    static bool reg = false;
    if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = WidgetProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuWidget"; RegisterClassW(&wc); reg = true; }
    wd = Widget();
    wd.wnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE, L"VizuWidget", L"Vizu", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, g_inst, nullptr);
    DWORD x = ReadDword(WKeyXY(k, false).c_str(), 0x80000000), y = ReadDword(WKeyXY(k, true).c_str(), 0x80000000);
    POINT pt = {(LONG)x, (LONG)y};
    if (x == 0x80000000 || !MonitorFromPoint(pt, MONITOR_DEFAULTTONULL)) { // canto de cima, à direita; o de desempenho logo abaixo
        MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &mi);
        float s = GetDpiForSystem() / 96.0f;
        size_t n = ReadDword(L"DiskAll", 0) ? max((size_t)1, clean::AllDisks().size()) : 1; // o de desempenho fica logo abaixo do de disco
        float below = WidgetOn(kWDisk) ? 20 + 56 + (n - 1) * 30 + 16 : 20;
        if (k >= kWAi) below = (WidgetOn(kWPerf) ? below + 76 : below); // a bateria fica embaixo dos outros
        pt.x = mi.rcWork.right - (LONG)(240 * s); pt.y = mi.rcWork.top + (LONG)((k == kWDisk ? 20 : below) * s);
    }
    wd.ax = pt.x; wd.ay = pt.y;
    RECT tb;
    if (WCanDock(k) && ReadDword(WDockKey(k), 0) && TaskbarRect(&tb)) {
        wd.docked = true;
        DWORD dx = ReadDword(WDockXKey(k), 0x80000000);
        wd.ax = dx == 0x80000000 ? tb.right - (LONG)((k == kWBat ? 560 : k == kWMusic ? 700 : 360) * GetDpiForSystem() / 96) : (LONG)dx; // perto da bandeja, sem cobrir o relógio do Windows
    }
    if (k == kWPerf) PerfSample();
    if (k == kWBat) BatRefresh(wd.wnd);
    if (k == kWMusic) g_music.Start(); // primeira leitura chega em até 1 s
    WidgetRender(k);
    if (k != kWBat || !wd.docked) ShowWindow(wd.wnd, SW_SHOWNOACTIVATE); // bateria anexada: WidgetRenderInfo mostra quando há aparelhos
    WidgetSetTimer(wd.wnd, k, true); // visible = true initially
    WidgetHooks();
}

static void WidgetDock(int k, bool on) {
    Widget& wd = g_wd[k];
    RECT tb;
    if (on && !TaskbarRect(&tb)) { MessageBoxW(wd.wnd, T(L"A barra de tarefas precisa estar na horizontal (embaixo ou em cima).", L"The taskbar must be horizontal (bottom or top).", L"La barra de tareas debe estar en horizontal."), L"Vizu", MB_OK | MB_ICONINFORMATION); return; }
    WriteDword(WDockKey(k), on);
    WidgetEnable(k, false); WidgetEnable(k, true); // recria na posição certa
}

static void WidgetsStart() { for (int k = 0; k < kWCount; ++k) WidgetEnable(k, WidgetOn(k)); }
