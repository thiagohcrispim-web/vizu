// Vizu - "Quick Look" para o Explorer: selecione um arquivo e aperte Espaço.
//   Espaço/Esc: fecha         Setas/clique em outro arquivo: troca o preview
//   Roda do mouse/+/-: zoom   Arrastar: mover        Z: 100%   0: ajustar   Duplo clique: alterna
//   PgUp/PgDn: páginas        Enter: abre no programa padrão  Ctrl+C: copia a imagem
// Visual de vidro (acrylic) com cantos arredondados, seguindo o tema claro/escuro do Windows.
// Segurar Alt com arquivos selecionados mostra botões para converter em PNG, JPG ou PDF.
// Sem hook de teclado: o Espaço só vira atalho (RegisterHotKey) enquanto o foco está na lista de
// arquivos, detectado por eventos de foco de acessibilidade (WinEvents).
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#ifndef NTDDI_VERSION
#define NTDDI_VERSION 0x0A000003 // Windows 10 1703 (SVG no Direct2D)
#endif
#include <windows.h>
#include <windowsx.h>
#include <tlhelp32.h>
#include <shlobj.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <exdisp.h>
#include <shobjidl.h>
#include <dwmapi.h>
#include <commctrl.h>
#include <commdlg.h>
#include <algorithm>
#include "Convert.h" // antes do dwrite.h (ordem dos headers do MinGW)
#include "Jobs.h"
#include "VectorBundle.h"
#include <dwrite.h>
#include "Ui.h"
#include "Update.h"
#include "InstallerUi.h"
#include "ColorInfo.h"
#include "Rain.inc.h"
#include "ClipStore.h"
#include "ClaudeHook.h"
#include <condition_variable>
#include <deque>
#include <mutex>
#include <set>
#include <map>
#include <thread>
#include <atomic>

using std::min; using std::max;
using conv::SafeRelease; using conv::Lower;

enum {
    WM_LOADED = WM_APP + 1, WM_CONV_PROGRESS, WM_CONV_DONE, WM_OPEN_SETTINGS, WM_UPDATE_FOUND, WM_UPDATE_NONE, WM_UPDATE_PROGRESS, WM_UPDATE_READY, WM_OPEN_CLEAN,
};

// ---------- configurações (HKCU\Software\DesignThumbs) ----------

struct Config { DWORD themeMode = 0, webpQuality = 75, neon = 0xFF6633; bool tray = true; bool space = true, alt = true, picker = true, autoUpdate = true, dpi300 = false, pdfRaw = false, vectorTextPaths = false, tempPermanent = false; DWORD altDelay = 500, quality = 75;
    bool rainEnabled = false; DWORD rainColor = 0x0E1014, rainOpacity = 22, rainCycleMs = 20000, rainHeadRatio = 15, rainCharset = 0, rainFps = 24; std::wstring rainCustomChars;
    bool eyeOn = false; DWORD eyeGrid = 0, eyeSize = 100; // LiveWallpaper The_Eye (grade 0 = fina, 1 = grossa)
    // WallEngine (v19.8): WallClock e Calendário no fundo. Cores iniciais do tema Vizu Classic.
    bool wcOn = false, wcGlass = false; DWORD wcColor[3] = {0xFF6633, 0xFFFFFF, 0x4A4F57}, wcCount = 1, wcOpacity = 60, wcSize = 60, wcFontWeight = 600; bool wcFontItalic = false; std::wstring wcFont;
    bool calOn = false; DWORD calBox = 0x000000, calOpacity = 40, calNum = 0xFFFFFF, calScale = 100; LONG calX = LONG_MIN, calY = LONG_MIN;
    DWORD animSpeed = 1; }; // velocidade da animação: 0 lenta, 1 normal, 2 rápida
static const float kAnimRate[3] = {0.6f, 1.0f, 1.6f};
static Config g_cfg;
static bool g_lite = false; // Vizu Lite: só prévia com Espaço e miniaturas
static const wchar_t* kCfgKey = L"Software\\DesignThumbs";

static DWORD ReadDword(const wchar_t* name, DWORD def) {
    DWORD v = def, sz = sizeof(v);
    RegGetValueW(HKEY_CURRENT_USER, kCfgKey, name, RRF_RT_REG_DWORD, nullptr, &v, &sz);
    return v;
}
static void WriteDword(const wchar_t* name, DWORD v) { RegSetKeyValueW(HKEY_CURRENT_USER, kCfgKey, name, REG_DWORD, &v, sizeof(v)); }
static void LoadConfig() {
    g_cfg.space = ReadDword(L"SpacePreview", 1) != 0;
    g_lite = vec::Edition() == vec::kLite;
    g_cfg.alt = !g_lite && ReadDword(L"AltButtons", 1) != 0;
    g_cfg.altDelay = max(150ul, min(3000ul, (unsigned long)ReadDword(L"AltDelay", 500)));
    g_cfg.quality = max(50ul, min(100ul, (unsigned long)ReadDword(L"JpgQuality", 75)));
    g_cfg.dpi300 = ReadDword(L"ConvertDpi", 72) == 300;
    g_cfg.picker = ReadDword(L"ColorPicker", 1) != 0;
    g_cfg.themeMode = min(4ul, (unsigned long)ReadDword(L"Theme2", ui::kThemeWindows));
    g_cfg.webpQuality = max(30ul, min(100ul, (unsigned long)ReadDword(L"WebpQuality", 75)));
    g_cfg.tray = ReadDword(L"TrayIcon", 1) != 0;
    g_cfg.autoUpdate = ReadDword(L"AutoUpdate", 1) != 0;
    g_cfg.pdfRaw = ReadDword(L"PdfUncompressed", 0) != 0;
    g_cfg.vectorTextPaths = ReadDword(L"VectorTextPaths", 0) != 0;
    g_cfg.tempPermanent = ReadDword(L"TempPermanent", 0) != 0;
    g_cfg.neon = ReadDword(L"NeonColor", 0xFF6633) & 0xFFFFFF; ui::NeonColor() = g_cfg.neon;
    // Chuva digital (tema Classic)
    g_cfg.rainEnabled = ReadDword(L"RainEnabled", 0) != 0;
    g_cfg.rainColor = ReadDword(L"RainColor", 0x0E1014) & 0xFFFFFF;
    g_cfg.rainOpacity = max(5ul, min(60ul, (unsigned long)ReadDword(L"RainOpacity", 22)));
    g_cfg.rainCycleMs = (max(10000ul, min(40000ul, (unsigned long)ReadDword(L"RainCycleMs", 20000))) + 2500) / 5000 * 5000;
    g_cfg.rainHeadRatio = min(60ul, (unsigned long)ReadDword(L"RainHeadRatio", 15));
    g_cfg.rainCharset = min(2ul, (unsigned long)ReadDword(L"RainCharset", 0));
    g_cfg.rainFps = ReadDword(L"RainFps", 24);
    g_cfg.eyeOn = ReadDword(L"EyeOn", 0) != 0; g_cfg.eyeGrid = min(1ul, (unsigned long)ReadDword(L"EyeGrid", 0));
    g_cfg.eyeSize = (max(30ul, min(100ul, (unsigned long)ReadDword(L"EyeSize", 100))) + 5) / 10 * 10;
    if (g_cfg.eyeOn) g_cfg.rainEnabled = false; // LiveWallpaper: uma opção por vez
    if (g_cfg.rainFps != 20 && g_cfg.rainFps != 24 && g_cfg.rainFps != 30) g_cfg.rainFps = 24;
    { wchar_t buf[512] = {}; DWORD cb = sizeof(buf);
      g_cfg.rainCustomChars = RegGetValueW(HKEY_CURRENT_USER, kCfgKey, L"RainCustomChars", RRF_RT_REG_SZ, nullptr, buf, &cb) == ERROR_SUCCESS ? buf : L""; }
    // WallEngine
    g_cfg.wcOn = ReadDword(L"WallClock", 0) != 0;
    g_cfg.wcGlass = ReadDword(L"WallClockGlass", 0) != 0;
    g_cfg.wcCount = max(1ul, min(3ul, (unsigned long)ReadDword(L"WallClockColors", 1)));
    g_cfg.wcColor[0] = ReadDword(L"WallClockColor1", 0xFF6633) & 0xFFFFFF;
    g_cfg.wcColor[1] = ReadDword(L"WallClockColor2", 0xFFFFFF) & 0xFFFFFF;
    g_cfg.wcColor[2] = ReadDword(L"WallClockColor3", 0x4A4F57) & 0xFFFFFF;
    g_cfg.wcOpacity = max(5ul, min(100ul, (unsigned long)ReadDword(L"WallClockOpacity", 60)));
    g_cfg.wcSize = max(1ul, min(100ul, (unsigned long)ReadDword(L"WallClockSize", 60)));
    { wchar_t buf[128] = {}; DWORD cb = sizeof(buf);
      g_cfg.wcFont = RegGetValueW(HKEY_CURRENT_USER, kCfgKey, L"WallClockFont", RRF_RT_REG_SZ, nullptr, buf, &cb) == ERROR_SUCCESS ? buf : L""; }
    g_cfg.wcFontWeight = max(100ul, min(900ul, (unsigned long)ReadDword(L"WallClockFontWeight", 600)));
    g_cfg.wcFontItalic = ReadDword(L"WallClockFontItalic", 0) != 0;
    g_cfg.calOn = ReadDword(L"WallCalendar", 0) != 0;
    g_cfg.calBox = ReadDword(L"WallCalBox", 0x000000) & 0xFFFFFF;
    g_cfg.calOpacity = max(0ul, min(95ul, (unsigned long)ReadDword(L"WallCalOpacity", 40)));
    g_cfg.calNum = ReadDword(L"WallCalNumbers", 0xFFFFFF) & 0xFFFFFF;
    g_cfg.calScale = max(60ul, min(250ul, (unsigned long)ReadDword(L"WallCalScale", 100)));
    g_cfg.calX = (LONG)ReadDword(L"WallCalX", 0x80000000); g_cfg.calY = (LONG)ReadDword(L"WallCalY", 0x80000000);
    g_cfg.animSpeed = min(2ul, (unsigned long)ReadDword(L"AnimSpeed", 1)); ui::SetAnimSpeed(kAnimRate[g_cfg.animSpeed]);
}
static void SaveConfig() {
    WriteDword(L"SpacePreview", g_cfg.space); WriteDword(L"AltButtons", g_cfg.alt);
    WriteDword(L"AltDelay", g_cfg.altDelay); WriteDword(L"JpgQuality", g_cfg.quality);
    WriteDword(L"ConvertDpi", g_cfg.dpi300 ? 300 : 72); WriteDword(L"ColorPicker", g_cfg.picker); WriteDword(L"Theme2", g_cfg.themeMode); WriteDword(L"WebpQuality", g_cfg.webpQuality); WriteDword(L"TrayIcon", g_cfg.tray); WriteDword(L"AutoUpdate", g_cfg.autoUpdate); WriteDword(L"PdfUncompressed", g_cfg.pdfRaw); WriteDword(L"VectorTextPaths", g_cfg.vectorTextPaths); WriteDword(L"TempPermanent", g_cfg.tempPermanent); WriteDword(L"NeonColor", g_cfg.neon);
    WriteDword(L"RainEnabled", g_cfg.rainEnabled); WriteDword(L"RainColor", g_cfg.rainColor); WriteDword(L"RainOpacity", g_cfg.rainOpacity); WriteDword(L"RainCycleMs", g_cfg.rainCycleMs);
    WriteDword(L"RainHeadRatio", g_cfg.rainHeadRatio); WriteDword(L"RainCharset", g_cfg.rainCharset); WriteDword(L"RainFps", g_cfg.rainFps);
    WriteDword(L"EyeOn", g_cfg.eyeOn); WriteDword(L"EyeGrid", g_cfg.eyeGrid); WriteDword(L"EyeSize", g_cfg.eyeSize);
    RegSetKeyValueW(HKEY_CURRENT_USER, kCfgKey, L"RainCustomChars", REG_SZ, g_cfg.rainCustomChars.c_str(), (DWORD)((g_cfg.rainCustomChars.size() + 1) * sizeof(wchar_t)));
    WriteDword(L"WallClock", g_cfg.wcOn); WriteDword(L"WallClockGlass", g_cfg.wcGlass); WriteDword(L"WallClockColors", g_cfg.wcCount);
    WriteDword(L"WallClockColor1", g_cfg.wcColor[0]); WriteDword(L"WallClockColor2", g_cfg.wcColor[1]); WriteDword(L"WallClockColor3", g_cfg.wcColor[2]);
    WriteDword(L"WallClockOpacity", g_cfg.wcOpacity); WriteDword(L"WallClockSize", g_cfg.wcSize);
    WriteDword(L"WallClockFontWeight", g_cfg.wcFontWeight); WriteDword(L"WallClockFontItalic", g_cfg.wcFontItalic);
    RegSetKeyValueW(HKEY_CURRENT_USER, kCfgKey, L"WallClockFont", REG_SZ, g_cfg.wcFont.c_str(), (DWORD)((g_cfg.wcFont.size() + 1) * sizeof(wchar_t)));
    WriteDword(L"WallCalendar", g_cfg.calOn); WriteDword(L"WallCalBox", g_cfg.calBox); WriteDword(L"WallCalOpacity", g_cfg.calOpacity);
    WriteDword(L"WallCalNumbers", g_cfg.calNum); WriteDword(L"WallCalScale", g_cfg.calScale);
    WriteDword(L"WallCalX", (DWORD)g_cfg.calX); WriteDword(L"WallCalY", (DWORD)g_cfg.calY);
    WriteDword(L"AnimSpeed", g_cfg.animSpeed);
}

// ---------- estado ----------

static HINSTANCE g_inst;
static HWND g_wnd, g_altWnd, g_toastWnd, g_settingsWnd, g_dimWnd;
static DWORD g_mainThread;
static HWINEVENTHOOK g_focusHook, g_fgHook, g_selHook;
static bool g_open, g_spaceKey, g_openKeys;
static HWND g_defView;           // lista de arquivos de onde veio o Espaço
static UINT g_screen = 2048;     // lado maior da área de trabalho (tamanho do preview)

// arquivo atual
static std::wstring g_path, g_name, g_flash;
static fmt::Info g_info;
static bool g_hasInfo;
static UINT64 g_fileSize;
static int g_page, g_pages = 1;

// imagem exibida (DIB 32bpp pré-multiplicado) e sua cópia na GPU
static HBITMAP g_dib;
static bool g_dibOwned;          // miniatura temporária (não está no cache)
static UINT g_bw, g_bh, g_dibCx;
static bool g_alpha, g_full, g_loading, g_firstFull;

// visualização: escala em pixels de tela por pixel "nativo" (g_nw x g_nh)
static float g_nw = 1, g_nh = 1, g_scale = 1, g_ox, g_oy, g_ui = 1;
static bool g_fitMode = true, g_nativeKnown, g_dragging, g_gearHot;
static int g_arrowHot;            // seta de página sob o mouse (-1/1)
static bool g_pickOn;              // conta-gotas: cursor sobre a imagem
static COLORREF g_pickColor;
static POINT g_pickPt, g_downPt;
static POINT g_dragFrom;

// Direct2D / DirectWrite
static ID2D1Factory* g_d2d;
static IDWriteFactory* g_dw;
static ID2D1HwndRenderTarget* g_rt;
static ID2D1Bitmap* g_gpuBmp;
static ID2D1BitmapBrush* g_checker;

enum { kHotSpace = 1, kHotEsc, kHotEnter, kHotCopy, kHotZ, kHot0, kHotNum0, kHotPlus, kHotMinus, kHotAdd, kHotSub, kHotPgUp, kHotPgDn };
static const struct { int id; UINT mod, vk; } kOpenKeys[] = {
    {kHotEsc, 0, VK_ESCAPE}, {kHotEnter, 0, VK_RETURN}, {kHotCopy, MOD_CONTROL, 'C'}, {kHotZ, 0, 'Z'},
    {kHot0, 0, '0'}, {kHotNum0, 0, VK_NUMPAD0}, {kHotPlus, 0, VK_OEM_PLUS}, {kHotMinus, 0, VK_OEM_MINUS},
    {kHotAdd, 0, VK_ADD}, {kHotSub, 0, VK_SUBTRACT}, {kHotPgUp, 0, VK_PRIOR}, {kHotPgDn, 0, VK_NEXT},
};
enum { kRefreshTimer = 1, kFlashTimer, kAltTimer, kToastTimer, kSelTimer, kAnimTimer, kUpdateTimer, kFocusPoll };
static void InspectTick(); // Inspect.inc.h
static const float kCaption = 56, kPad = 18;
static ui::Theme g_theme = ui::MakeTheme(ui::kThemeDark, false);
static std::wstring g_uiFont; // fonte da interface escolhida pelo usuário (vazio = padrão: Inter)
static void ClockRender();
void ClockSync();
static bool FontInstalled(const wchar_t* face) {
    HDC dc = GetDC(nullptr);
    LOGFONTW lf = {}; lf.lfCharSet = DEFAULT_CHARSET; wcsncpy(lf.lfFaceName, face, LF_FACESIZE - 1);
    bool found = false;
    EnumFontFamiliesExW(dc, &lf, [](const LOGFONTW*, const TEXTMETRICW*, DWORD, LPARAM p) -> int { *(bool*)p = true; return 0; }, (LPARAM)&found, 0);
    ReleaseDC(nullptr, dc);
    return found;
}
static const wchar_t* DefaultUiFont() { // Inter, como no Design System Vizu; sem ela, a fonte do Windows
    static const wchar_t* f = nullptr;
    if (!f) f = (fonts::Has(L"Inter") || FontInstalled(L"Inter")) ? L"Inter" : FontInstalled(L"Segoe UI Variable Text") ? L"Segoe UI Variable Text" : L"Segoe UI";
    return f;
}
static DWORD g_animStart;

static std::wstring ClassOf(HWND h) {
    wchar_t c[64] = {};
    GetClassNameW(h, c, 64);
    return c;
}

// ---------- Explorer: foco e seleção ----------

// O foco está na lista de arquivos de uma janela do Explorer (ou da área de trabalho)?
static HWND FocusedFileList() {
    HWND fg = GetForegroundWindow();
    if (!fg) return nullptr;
    GUITHREADINFO gti = {sizeof(gti)};
    if (!GetGUIThreadInfo(GetWindowThreadProcessId(fg, nullptr), &gti)) return nullptr;
    // Na área de trabalho, segurar Alt põe a janela do desktop em "modo menu" (o Windows espera um atalho de menu
    // que ela nem tem); no Explorer isso não acontece. Por isso o modo menu só barra fora da área de trabalho.
    std::wstring fgc = ClassOf(fg);
    bool desk = fgc == L"Progman" || fgc == L"WorkerW";
    if (gti.flags & (GUI_POPUPMENUMODE | GUI_INMOVESIZE)) return nullptr;
    if ((gti.flags & GUI_INMENUMODE) && !(desk && GetAsyncKeyState(VK_MENU) < 0)) return nullptr;
    HWND f = gti.hwndFocus;
    // Explorer: DirectUIHWND. Área de trabalho (Progman/WorkerW): SysListView32, também filho do SHELLDLL_DefView.
    if (!f) return nullptr;
    std::wstring fc = ClassOf(f);
    if (fc != L"DirectUIHWND" && fc != L"SysListView32") return nullptr;
    // Cursor de texto em outra janela = renomeando ou digitando. Na própria lista ele aparece com
    // acessibilidade (Lupa, Narrador, indicador do cursor) e alguns teclados/IMEs: não é digitação.
    if (gti.hwndCaret && gti.hwndCaret != f) return nullptr;
    HWND parent = GetParent(f);
    return parent && ClassOf(parent) == L"SHELLDLL_DefView" ? parent : nullptr;
}

static IShellView* ViewFromBrowser(IDispatch* disp, HWND defView) {
    IServiceProvider* sp = nullptr; IShellBrowser* sb = nullptr; IShellView* sv = nullptr;
    if (SUCCEEDED(disp->QueryInterface(IID_PPV_ARGS(&sp))) &&
        SUCCEEDED(sp->QueryService(SID_STopLevelBrowser, IID_PPV_ARGS(&sb))) &&
        SUCCEEDED(sb->QueryActiveShellView(&sv))) {
        HWND h = nullptr;
        sv->GetWindow(&h);
        if (h != defView) SafeRelease(sv);
    }
    SafeRelease(sb); SafeRelease(sp);
    return sv;
}

// IShellView da lista `defView` (janelas/abas do Explorer e área de trabalho).
// 1º: a vista ativa cuja janela é exatamente `defView`. 2º (Explorer novo, com partes em WinUI, em que o
// identificador não bate): a vista ativa da mesma janela principal, visível. g_viewProbe conta o que achou.
static std::wstring g_viewProbe;
static IShellView* ShellViewFor(HWND defView) {
    IShellWindows* sw = nullptr;
    HRESULT hr = CoCreateInstance(CLSID_ShellWindows, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&sw));
    if (FAILED(hr)) { wchar_t b[64]; swprintf(b, 64, L"ShellWindows falhou (0x%08X)", (unsigned)hr); g_viewProbe = b; return nullptr; }
    IShellView* view = nullptr;
    long count = 0;
    sw->get_Count(&count);
    for (long i = 0; i < count && !view; ++i) {
        VARIANT v; VariantInit(&v); v.vt = VT_I4; v.lVal = i;
        IDispatch* d = nullptr;
        if (SUCCEEDED(sw->Item(v, &d)) && d) { view = ViewFromBrowser(d, defView); d->Release(); }
    }
    const wchar_t* how = view ? L"exata" : nullptr;
    if (!view) { // mesma janela principal: a aba ativa
        HWND root = GetAncestor(defView, GA_ROOT);
        for (long i = 0; i < count && !view; ++i) {
            VARIANT v; VariantInit(&v); v.vt = VT_I4; v.lVal = i;
            IDispatch* d = nullptr; IWebBrowser2* wb = nullptr;
            if (SUCCEEDED(sw->Item(v, &d)) && d && SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&wb)))) {
                SHANDLE_PTR hw = 0;
                if (SUCCEEDED(wb->get_HWND(&hw)) && (HWND)hw == root) {
                    IServiceProvider* sp = nullptr; IShellBrowser* sb = nullptr; IShellView* sv = nullptr;
                    if (SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&sp))) && SUCCEEDED(sp->QueryService(SID_STopLevelBrowser, IID_PPV_ARGS(&sb))) &&
                        SUCCEEDED(sb->QueryActiveShellView(&sv))) {
                        HWND h = nullptr; sv->GetWindow(&h);
                        if (h && IsWindowVisible(h)) { view = sv; sv = nullptr; how = L"pela janela principal"; }
                    }
                    SafeRelease(sv); SafeRelease(sb); SafeRelease(sp);
                }
            }
            SafeRelease(wb); SafeRelease(d);
        }
    }
    if (!view) {
        VARIANT empty; VariantInit(&empty);
        long hwnd; IDispatch* d = nullptr;
        if (sw->FindWindowSW(&empty, &empty, SWC_DESKTOP, &hwnd, SWFO_NEEDDISPATCH, &d) == S_OK && d) { view = ViewFromBrowser(d, defView); d->Release(); if (view) how = L"área de trabalho"; }
    }
    sw->Release();
    wchar_t b[160]; swprintf(b, 160, L"janelas do Explorer: %ld · vista da lista: %ls", count, how ? how : L"NÃO encontrada");
    g_viewProbe = b;
    return view;
}

static std::wstring ItemPath(IShellItem* item) {
    PWSTR p = nullptr;
    std::wstring s;
    if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &p)) && p) { s = p; CoTaskMemFree(p); }
    return s;
}

static bool IsFile(const std::wstring& p) {
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && !(a & FILE_ATTRIBUTE_DIRECTORY);
}

static void KeyLog(const std::wstring& line);
// Arquivos selecionados, na ordem em que foram selecionados (ordem padrão do Explorer, sem SVGIO_FLAG_VIEWORDER).
static std::vector<std::wstring> SelectedFiles(HWND defView) {
    std::vector<std::wstring> files;
    IShellView* sv = ShellViewFor(defView);
    IShellItemArray* arr = nullptr;
    if (sv && SUCCEEDED(sv->GetItemObject(SVGIO_SELECTION, IID_PPV_ARGS(&arr)))) {
        DWORD n = 0;
        arr->GetCount(&n);
        for (DWORD i = 0; i < n; ++i) {
            IShellItem* it = nullptr;
            if (SUCCEEDED(arr->GetItemAt(i, &it))) {
                std::wstring p = ItemPath(it);
                if (IsFile(p)) files.push_back(p);
                it->Release();
            }
        }
    }
    KeyLog(L"seleção: " + std::to_wstring(files.size()) + L" arquivo(s) · " + g_viewProbe); // para o diagnóstico
    SafeRelease(arr); SafeRelease(sv);
    return files;
}

// Ordem em que os arquivos foram selecionados (cliques). O Explorer não guarda essa ordem, então ela é
// acompanhada aqui: a cada mudança de seleção, itens novos entram no fim e os desmarcados saem.
static HWND g_orderView;
static std::vector<std::wstring> g_selOrder;

static void SyncSelectionOrder(HWND defView) {
    std::vector<std::wstring> cur = SelectedFiles(defView);
    if (defView != g_orderView) { g_orderView = defView; g_selOrder = cur; return; }
    std::set<std::wstring> now(cur.begin(), cur.end());
    std::vector<std::wstring> kept;
    for (auto& f : g_selOrder) if (now.count(f)) kept.push_back(f);
    std::set<std::wstring> had(kept.begin(), kept.end());
    for (auto& f : cur) if (!had.count(f)) kept.push_back(f); // novos (Shift+clique/Ctrl+A entram na ordem da pasta)
    g_selOrder.swap(kept);
}

// Arquivo com foco e vizinhos (para pré-carregar).
static std::wstring FocusedFile(HWND defView, std::vector<std::wstring>* neighbors = nullptr) {
    std::wstring path;
    IShellView* sv = ShellViewFor(defView);
    IFolderView2* fv = nullptr;
    if (sv && SUCCEEDED(sv->QueryInterface(IID_PPV_ARGS(&fv)))) {
        int idx = -1, count = 0;
        if (SUCCEEDED(fv->GetSelectedItem(-1, &idx)) && idx >= 0) {
            int focused = -1;
            if (SUCCEEDED(fv->GetFocusedItem(&focused)) && focused >= 0) {
                // com vários selecionados, o item com foco é o que acabou de ser escolhido
                IShellItemArray* sel = nullptr;
                BOOL isSel = FALSE;
                if (SUCCEEDED(fv->GetSelection(FALSE, &sel))) {
                    IShellItem* fi = nullptr;
                    if (SUCCEEDED(fv->GetItem(focused, IID_PPV_ARGS(&fi)))) {
                        DWORD n = 0; sel->GetCount(&n);
                        for (DWORD i = 0; i < n && !isSel; ++i) {
                            IShellItem* si = nullptr; int order = 1;
                            if (SUCCEEDED(sel->GetItemAt(i, &si))) { si->Compare(fi, SICHINT_CANONICAL, &order); si->Release(); }
                            isSel = order == 0;
                        }
                        fi->Release();
                    }
                    sel->Release();
                }
                if (isSel) idx = focused;
            }
            IShellItem* it = nullptr;
            if (SUCCEEDED(fv->GetItem(idx, IID_PPV_ARGS(&it)))) { path = ItemPath(it); it->Release(); }
            fv->ItemCount(SVGIO_ALLVIEW, &count);
            if (neighbors)
                for (int d : {1, -1, 2}) {
                    int j = idx + d;
                    if (j < 0 || j >= count) continue;
                    IShellItem* ni = nullptr;
                    if (SUCCEEDED(fv->GetItem(j, IID_PPV_ARGS(&ni)))) {
                        std::wstring np = ItemPath(ni);
                        if (IsFile(np)) neighbors->push_back(np);
                        ni->Release();
                    }
                }
        }
    }
    SafeRelease(fv); SafeRelease(sv);
    return path;
}

// ---------- carregamento em segundo plano + cache ----------

struct Job { std::wstring path; UINT cx; int page; bool info; UINT screen; };
struct Loaded { std::wstring path; UINT cx = 0; int page = 0; HBITMAP bmp = nullptr; bool alpha = false; int pages = 1; bool hasInfo = false; fmt::Info info; };

static std::mutex g_qm;
static std::condition_variable g_qcv;
static std::deque<Job> g_queue;
static std::set<std::wstring> g_pending;

static std::wstring JobKey(const std::wstring& path, int page, UINT cx) { return path + L"|" + std::to_wstring(page) + L"|" + std::to_wstring(cx); }

static void WorkerLoop() {
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    for (;;) {
        Job j;
        {
            std::unique_lock<std::mutex> lk(g_qm);
            g_qcv.wait(lk, [] { return !g_queue.empty(); });
            j = g_queue.front();
            g_queue.pop_front();
        }
        auto* L = new Loaded;
        L->path = j.path; L->page = j.page;
        if (j.info) { conv::FileInfo(j.path, &L->info); L->hasInfo = true; }
        UINT cx = j.cx;
        if (!cx) { // automático: tamanho da tela, sem passar do nativo
            fmt::Info in = L->info;
            cx = j.screen;
            if (L->hasInfo && in.w && in.h && in.note.empty()) cx = min(cx, max(in.w, in.h));
        }
        L->cx = j.cx ? j.cx : 0;
        bool drawn = false;
        try { drawn = conv::RenderFile(j.path, cx, j.page, &L->bmp, &L->alpha, &L->pages); } catch (...) { drawn = false; } // arquivo ruim não derruba o app
        if (!drawn) { L->bmp = conv::IconImage(j.path); L->alpha = true; }
        if (!PostMessage(g_wnd, WM_LOADED, 0, (LPARAM)L)) { if (L->bmp) DeleteObject(L->bmp); delete L; }
    }
}

static void Enqueue(const std::wstring& path, UINT cx, int page, bool info, bool urgent) {
    std::wstring key = JobKey(path, page, cx);
    if (!g_pending.insert(key).second) return;
    std::lock_guard<std::mutex> lk(g_qm);
    Job j{path, cx, page, info, g_screen};
    if (urgent) g_queue.push_front(j); else g_queue.push_back(j);
    g_qcv.notify_one();
}

struct CacheEntry { std::wstring path; int page; UINT cx; HBITMAP bmp; bool alpha; int pages; DWORD used; };
static std::vector<CacheEntry> g_cache;
static std::vector<std::pair<std::wstring, fmt::Info>> g_infoCache;

static const fmt::Info* CachedInfo(const std::wstring& path) {
    for (auto& e : g_infoCache) if (e.first == path) return &e.second;
    return nullptr;
}

static CacheEntry* Cached(const std::wstring& path, int page) {
    CacheEntry* best = nullptr;
    for (auto& e : g_cache) if (e.path == path && e.page == page && (!best || e.cx > best->cx)) best = &e;
    if (best) best->used = GetTickCount();
    return best;
}

static void CachePut(Loaded* L) {
    g_cache.push_back({L->path, L->page, L->cx, L->bmp, L->alpha, L->pages, GetTickCount()});
    while (g_cache.size() > 6) { // remove o menos usado (nunca o exibido)
        auto victim = g_cache.end();
        for (auto it = g_cache.begin(); it != g_cache.end(); ++it)
            if (it->bmp != g_dib && (victim == g_cache.end() || it->used < victim->used)) victim = it;
        if (victim == g_cache.end()) break;
        DeleteObject(victim->bmp);
        g_cache.erase(victim);
    }
    if (L->hasInfo) {
        for (auto it = g_infoCache.begin(); it != g_infoCache.end(); ++it) if (it->first == L->path) { g_infoCache.erase(it); break; }
        g_infoCache.push_back({L->path, L->info});
        if (g_infoCache.size() > 32) g_infoCache.erase(g_infoCache.begin());
    }
}

// ---------- fontes instaladas ----------

static int CALLBACK FontEnum(const LOGFONTW* lf, const TEXTMETRICW*, DWORD, LPARAM p) {
    auto* set = (std::set<std::wstring>*)p;
    const wchar_t* face = lf->lfFaceName[0] == L'@' ? lf->lfFaceName + 1 : lf->lfFaceName;
    set->insert(Lower(face));
    set->insert(Lower(((const ENUMLOGFONTEXW*)lf)->elfFullName));
    return 1;
}

static bool FontInstalled(const std::wstring& family) {
    static std::set<std::wstring> fonts;
    static DWORD builtAt;
    if (fonts.empty() || GetTickCount() - builtAt > 60000) { // fontes ativadas há pouco (Adobe Fonts) também contam
        fonts.clear();
        HDC dc = GetDC(nullptr);
        LOGFONTW lf = {};
        lf.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &lf, FontEnum, (LPARAM)&fonts, 0);
        ReleaseDC(nullptr, dc);
        builtAt = GetTickCount();
    }
    return fonts.count(Lower(family)) > 0;
}

// ---------- layout ----------

// Altura reservada embaixo: cápsula de informações e, se houver, a de fontes.
// Vizu Classic (protótipo 3.1): barra de cima de 48 px e barra de baixo de 52 px, com a imagem entre elas.
static bool ClassicBars() { return g_theme.classic; }
static float BottomH() { return (ClassicBars() ? 68 : 66) + (g_hasInfo && !g_info.fonts.empty() ? 38 : 0); }

static D2D1_RECT_F ImageArea() {
    RECT rc; GetClientRect(g_wnd, &rc);
    float top = ClassicBars() ? 64 : kCaption, pad = ClassicBars() ? 16 : kPad;
    return D2D1::RectF(pad * g_ui, top * g_ui, rc.right - pad * g_ui, rc.bottom - BottomH() * g_ui);
}

static float FitScale() {
    D2D1_RECT_F a = ImageArea();
    float s = min((a.right - a.left) / g_nw, (a.bottom - a.top) / g_nh);
    return min(s, g_nativeKnown ? 1.0f : 2.0f); // não amplia além do tamanho real
}

// Pede uma versão maior quando o zoom passa da resolução atual.
static void EnsureResolution() {
    if (g_full || g_nw * g_scale <= g_bw * 1.1f) return;
    UINT maxTex = g_rt ? min(8192u, g_rt->GetMaximumBitmapSize()) : 8192u;
    g_full = true;
    Enqueue(g_path, min(conv::ExportSize(g_info), maxTex), g_page, false, true);
}

static void SetZoom(float scale, float cx, float cy) {
    D2D1_RECT_F a = ImageArea();
    float fit = FitScale();
    scale = max(min(scale, 64.0f), fit * 0.25f);
    float acx = (a.left + a.right) / 2, acy = (a.top + a.bottom) / 2;
    // mantém fixo o ponto sob o cursor
    g_ox = cx - acx - (cx - acx - g_ox) * scale / g_scale;
    g_oy = cy - acy - (cy - acy - g_oy) * scale / g_scale;
    g_scale = scale;
    g_fitMode = std::fabs(scale - fit) < 1e-4f;
    if (g_fitMode) g_ox = g_oy = 0;
    EnsureResolution();
    InvalidateRect(g_wnd, nullptr, FALSE);
}

static void ZoomAtCenter(float factor) {
    D2D1_RECT_F a = ImageArea();
    SetZoom(g_scale * factor, (a.left + a.right) / 2, (a.top + a.bottom) / 2);
}

static void Fit() { g_scale = FitScale(); g_ox = g_oy = 0; g_fitMode = true; InvalidateRect(g_wnd, nullptr, FALSE); }

static void ActualSize() {
    D2D1_RECT_F a = ImageArea();
    float one = g_nativeKnown ? 1.0f : g_bw / g_nw; // sem tamanho nativo: 1 pixel do preview
    SetZoom(one, (a.left + a.right) / 2, (a.top + a.bottom) / 2);
}

// ---------- exibição ----------

static void UpdateHotkeys();

// Cor do pixel sob o cursor (para o conta-gotas). false fora da imagem ou em área transparente.
static bool PixelAt(POINT pt, COLORREF* c) {
    if (!g_dib) return false;
    D2D1_RECT_F a = ImageArea();
    float w = g_nw * g_scale, h = g_nh * g_scale;
    float left = (a.left + a.right) / 2 + g_ox - w / 2, top = (a.top + a.bottom) / 2 + g_oy - h / 2;
    if (pt.x < a.left || pt.x >= a.right || pt.y < a.top || pt.y >= a.bottom) return false;
    float fx = (pt.x - left) / w, fy = (pt.y - top) / h;
    if (fx < 0 || fx >= 1 || fy < 0 || fy >= 1) return false;
    DIBSECTION ds;
    if (GetObject(g_dib, sizeof(ds), &ds) != sizeof(ds) || !ds.dsBm.bmBits) return false;
    const BYTE* px = (const BYTE*)ds.dsBm.bmBits + ((size_t)(fy * g_bh) * g_bw + (size_t)(fx * g_bw)) * 4;
    if (px[3] < 8) return false;
    auto un = [&](BYTE v) { return (BYTE)min(255, v * 255 / px[3]); }; // tira a pré-multiplicação
    *c = RGB(un(px[2]), un(px[1]), un(px[0]));
    return true;
}

static std::wstring HexOf(COLORREF c) { wchar_t t[16]; swprintf(t, 16, L"#%02X%02X%02X", GetRValue(c), GetGValue(c), GetBValue(c)); return t; }

static void CopyText(const std::wstring& t) {
    HGLOBAL m = GlobalAlloc(GMEM_MOVEABLE, (t.size() + 1) * sizeof(wchar_t));
    if (!m) return;
    memcpy(GlobalLock(m), t.c_str(), (t.size() + 1) * sizeof(wchar_t));
    GlobalUnlock(m);
    if (OpenClipboard(g_wnd)) { EmptyClipboard(); if (SetClipboardData(CF_UNICODETEXT, m)) m = nullptr; CloseClipboard(); }
    if (m) GlobalFree(m);
}

static void SetDisplay(HBITMAP bmp, bool owned, bool alpha, UINT cx) {
    if (g_dib && g_dibOwned && g_dib != bmp) DeleteObject(g_dib);
    g_dib = bmp; g_dibOwned = owned; g_alpha = alpha; g_dibCx = cx;
    BITMAP bm = {};
    if (bmp) GetObject(bmp, sizeof(bm), &bm);
    g_bw = max(1L, bm.bmWidth); g_bh = max(1L, (LONG)std::abs(bm.bmHeight));
    SafeRelease(g_gpuBmp);
}

// Tamanho "nativo" usado pela escala (pixels reais quando conhecidos).
static void UpdateNativeSize() {
    g_nativeKnown = g_hasInfo && g_info.w && g_info.h && g_info.note.empty();
    if (g_hasInfo && g_info.w && g_info.h) { g_nw = (float)g_info.w; g_nh = (float)g_info.h; }
    else { g_nw = (float)g_bw; g_nh = (float)g_bh; }
    g_full = g_nativeKnown ? max(g_bw, g_bh) >= conv::ExportSize(g_info) : g_dibCx >= 4096;
}

static void ResizeToContent() {
    HMONITOR mon = MonitorFromWindow(g_defView, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(mon, &mi);
    RECT wa = mi.rcWork;
    float maxW = (wa.right - wa.left) * 0.85f - 2 * kPad * g_ui, maxH = (wa.bottom - wa.top) * 0.85f - (kCaption + BottomH()) * g_ui;
    float s = min(maxW / g_nw, maxH / g_nh);
    s = min(s, g_nativeKnown ? 1.0f : 2.0f);
    int w = max((int)(g_nw * s + 2 * kPad * g_ui), (int)(640 * g_ui));
    int h = max((int)(g_nh * s + (kCaption + BottomH()) * g_ui), (int)(320 * g_ui));
    SetWindowPos(g_wnd, HWND_TOPMOST, wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2,
                 w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    if (g_rt) g_rt->Resize(D2D1::SizeU(w, h));
}

static void ClosePreview() {
    g_open = false;
    g_dragging = false;
    ReleaseCapture();
    KillTimer(g_wnd, kRefreshTimer);
    ShowWindow(g_wnd, SW_HIDE);
    SetDisplay(nullptr, false, false, 0);
    g_path.clear();
    UpdateHotkeys();
}

static void Prefetch(const std::vector<std::wstring>& files) {
    for (auto& f : files)
        if (!Cached(f, 0)) Enqueue(f, 0, 0, CachedInfo(f) == nullptr, false);
}

// Abre (ou troca para) o arquivo com foco: mostra na hora o que houver em cache e carrega o resto em segundo plano.
static bool OpenPath(const std::wstring& p, const std::vector<std::wstring>& neighbors);

static bool OpenSelection() {
    std::vector<std::wstring> neighbors;
    std::wstring p = FocusedFile(g_defView, &neighbors);
    return OpenPath(p, neighbors);
}

// Abre o preview de um arquivo (seleção do Explorer ou "Vizu.exe /peek arquivo").
static bool OpenPath(const std::wstring& p, const std::vector<std::wstring>& neighbors) {
    if (p.empty() || !IsFile(p)) return g_open;
    if (g_open && p == g_path) return true;

    g_path = p;
    g_name = PathFindFileNameW(p.c_str());
    g_page = 0; g_pages = 1;
    WIN32_FILE_ATTRIBUTE_DATA fa;
    g_fileSize = GetFileAttributesExW(p.c_str(), GetFileExInfoStandard, &fa) ? ((UINT64)fa.nFileSizeHigh << 32 | fa.nFileSizeLow) : 0;
    const fmt::Info* ci = CachedInfo(p);
    g_hasInfo = ci != nullptr;
    g_info = ci ? *ci : fmt::Info();

    g_ui = (g_defView ? GetDpiForWindow(g_defView) : GetDpiForSystem()) / 96.0f;
    // Sem janela do Explorer ("Abrir com" ou /peek) usa o monitor principal; nunca fica com tamanho zero.
    HMONITOR mon = g_defView ? MonitorFromWindow(g_defView, MONITOR_DEFAULTTONEAREST) : MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFO mi = {sizeof(mi)};
    UINT side = GetMonitorInfoW(mon, &mi) ? (UINT)max(mi.rcWork.right - mi.rcWork.left, mi.rcWork.bottom - mi.rcWork.top) : 0;
    g_screen = side ? side : 2048;

    CacheEntry* e = Cached(p, 0);
    g_loading = !e;
    g_firstFull = !e;
    if (e) {
        SetDisplay(e->bmp, false, e->alpha, e->cx);
        g_pages = e->pages;
        if (!g_hasInfo) Enqueue(p, 1, 0, true, true); // só faltam as informações
    }
    else {
        HBITMAP t = conv::CachedThumb(p); // instantâneo; a versão nítida chega depois
        SetDisplay(t, true, t && conv::PrepareAlpha(t), 0);
        Enqueue(p, 0, 0, !g_hasInfo, true);
    }
    UpdateNativeSize();
    if (!g_open) { g_animStart = GetTickCount(); SetTimer(g_wnd, kAnimTimer, 15, nullptr); } // leve fade + escala ao abrir
    g_open = true;
    ResizeToContent();
    Fit();
    UpdateHotkeys();
    Prefetch(neighbors);
    return true;
}

static void OnLoaded(Loaded* L) {
    g_pending.erase(JobKey(L->path, L->page, L->cx));
    if (L->cx == 1) { // pedido só das informações
        if (L->bmp) DeleteObject(L->bmp);
        L->bmp = nullptr;
        if (L->hasInfo && g_open && L->path == g_path) { g_info = L->info; g_hasInfo = true; UpdateNativeSize(); Fit(); }
        if (L->hasInfo) g_infoCache.push_back({L->path, L->info});
        delete L;
        return;
    }
    if (!L->bmp) { delete L; return; }
    CachePut(L);
    if (g_open && L->path == g_path) {
        if (L->hasInfo) { g_info = L->info; g_hasInfo = true; }
        g_pages = L->pages;
        if (L->page == g_page && (g_loading || g_dibOwned || L->cx >= g_dibCx)) {
            SetDisplay(L->bmp, false, L->alpha, L->cx ? L->cx : g_screen);
            g_loading = false;
            float oldW = g_nw;
            UpdateNativeSize();
            if (g_firstFull) { // primeira versão nítida: ajusta a janela ao tamanho real
                g_firstFull = false;
                ResizeToContent();
                Fit();
            } else if (g_fitMode || oldW != g_nw) Fit();
            if (L->cx) g_full = true;
        }
        InvalidateRect(g_wnd, nullptr, FALSE);
    }
    delete L;
}

static void ChangePage(int delta) {
    if (g_pages <= 1) return;
    int p = max(0, min(g_pages - 1, g_page + delta));
    if (p == g_page) return;
    g_page = p;
    if (CacheEntry* e = Cached(g_path, p)) SetDisplay(e->bmp, false, e->alpha, e->cx);
    else { g_loading = true; Enqueue(g_path, 0, p, false, true); }
    InvalidateRect(g_wnd, nullptr, FALSE);
}

static void Flash(const wchar_t* text) {
    g_flash = text;
    SetTimer(g_wnd, kFlashTimer, 1500, nullptr);
    InvalidateRect(g_wnd, nullptr, FALSE);
}

// Ctrl+C: copia como PNG (mantém transparência) e como bitmap (sobre branco), na maior resolução.
static void CopyImage() {
    HBITMAP bmp = nullptr; bool alpha; int pages;
    bool own = false;
    if (!g_full && conv::RenderFile(g_path, conv::ExportSize(g_info), g_page, &bmp, &alpha, &pages)) own = true;
    else bmp = g_dib;
    BYTE* px; UINT w, h;
    if (!conv::PixelsOf(bmp, &px, &w, &h)) return;

    size_t rowBytes = ((size_t)w * 3 + 3) & ~(size_t)3;
    HGLOBAL dibMem = GlobalAlloc(GMEM_MOVEABLE, sizeof(BITMAPINFOHEADER) + rowBytes * h);
    if (dibMem) {
        auto* bih = (BITMAPINFOHEADER*)GlobalLock(dibMem);
        *bih = {};
        bih->biSize = sizeof(*bih); bih->biWidth = w; bih->biHeight = h; bih->biPlanes = 1; bih->biBitCount = 24;
        BYTE* dst = (BYTE*)(bih + 1);
        for (UINT y = 0; y < h; ++y) {
            const BYTE* s = px + (size_t)(h - 1 - y) * w * 4;
            BYTE* d = dst + y * rowBytes;
            for (UINT x = 0; x < w; ++x, s += 4, d += 3) // pré-multiplicado sobre branco
                for (int c = 0; c < 3; ++c) d[c] = (BYTE)(s[c] + (255 - s[3]));
        }
        GlobalUnlock(dibMem);
    }
    HGLOBAL pngMem = nullptr;
    IStream* st = nullptr;
    if (SUCCEEDED(CreateStreamOnHGlobal(nullptr, FALSE, &st)) && conv::Encode(bmp, GUID_ContainerFormatPng, 1, st))
        GetHGlobalFromStream(st, &pngMem);
    SafeRelease(st);
    if (own) DeleteObject(bmp);

    if (OpenClipboard(g_wnd)) {
        EmptyClipboard();
        if (pngMem && SetClipboardData(RegisterClipboardFormatW(L"PNG"), pngMem)) pngMem = nullptr;
        if (dibMem && SetClipboardData(CF_DIB, dibMem)) dibMem = nullptr;
        CloseClipboard();
        Flash(T(L"Imagem copiada", L"Image copied", L"Imagen copiada"));
    }
    if (pngMem) GlobalFree(pngMem);
    if (dibMem) GlobalFree(dibMem);
}

// ---------- conversão (botões do Alt) ----------

static std::vector<std::wstring> g_convFiles;
static bool g_converting;
static void IslandRenderAll(); // Island.inc.h: a ilha mostra a conversão
static void ClaudeArrived(const COPYDATASTRUCT* c); // ClaudeUi.inc.h
static std::wstring g_toastTitle, g_toastText;
static int g_toastState;           // 0 convertendo, 1 pronto, 2 erro
static std::wstring g_toastLog;    // detalhes do último erro de conversão
static int g_toastAction;          // clique: 0 mostra os arquivos, 1 instala a atualização
static upd::Release g_release;
static UINT g_toastDone, g_toastTotal;
static std::vector<std::wstring> g_toastOutputs;
static void ShowAltPopup();
static void HideAltPopup();
enum { WM_TRAY = WM_APP + 40, kTrayId = 1, kMenuSettings = 1, kMenuRestart, kMenuQuit, kMenuUpdates, kMenuClean, kMenuClip };
static UINT g_taskbarCreated;
static void UpdateTrayIcon();
static void RemoveTrayIcon();
static void ShowTrayMenu();
static std::wstring g_jobLabel;

static bool CursorOver(HWND h) {
    if (!h || !IsWindowVisible(h)) return false;
    POINT pt; GetCursorPos(&pt);
    RECT rc; GetWindowRect(h, &rc);
    return PtInRect(&rc, pt) != 0;
}
static ULONGLONG g_altDownAt;
static bool g_altFired;          // botões já mostrados neste toque

// Avisos: entram deslizando de baixo com fade (~240 ms) e saem com fade (~180 ms).
static int g_toastX, g_toastY; static double g_toastAt; static bool g_toastHiding;
enum : UINT_PTR { kToastAnim = 0x7A12 };
static void ToastAnimStep(HWND h) {
    bool red = ui::ReducedMotion();
    float dur = g_toastHiding ? 180.0f : (red ? 150.0f : 240.0f), t = (float)((ui::AnimMs() - g_toastAt) / dur);
    if (t > 1) t = 1;
    float k = ui::EaseOut(t);
    if (g_toastHiding) {
        SetLayeredWindowAttributes(h, 0, (BYTE)(255 * (1 - k)), LWA_ALPHA);
        if (t >= 1) { KillTimer(h, kToastAnim); ShowWindow(h, SW_HIDE); g_toastHiding = false; SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA); }
        return;
    }
    SetLayeredWindowAttributes(h, 0, (BYTE)(255 * k), LWA_ALPHA);
    int dy = red ? 0 : (int)((1 - k) * 24 * GetDpiForWindow(h) / 96.0f);
    SetWindowPos(h, HWND_TOPMOST, g_toastX, g_toastY + dy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    if (t >= 1) KillTimer(h, kToastAnim);
}
static void HideToast(HWND h) {
    if (!IsWindowVisible(h) || g_toastHiding) return;
    g_toastHiding = true; g_toastAt = ui::AnimMs();
    SetTimer(h, kToastAnim, 16, nullptr);
}

static void ShowToast(const std::wstring& title, const std::wstring& text, DWORD hideAfterMs, int state) {
    g_toastTitle = title; g_toastText = text; g_toastState = state;
    HMONITOR mon = MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY);
    if (g_defView) mon = MonitorFromWindow(g_defView, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(mon, &mi);
    float ui = GetDpiForWindow(g_defView ? g_defView : GetDesktopWindow()) / 96.0f;
    int w = (int)(380 * ui), h = (int)(80 * ui), m = (int)(18 * ui);
    bool wasShown = IsWindowVisible(g_toastWnd) && !g_toastHiding;
    g_toastX = mi.rcWork.right - w - m; g_toastY = mi.rcWork.bottom - h - m; g_toastHiding = false;
    if (!wasShown) { // entra: começa 24 px abaixo e transparente
        g_toastAt = ui::AnimMs();
        SetLayeredWindowAttributes(g_toastWnd, 0, 0, LWA_ALPHA);
        SetWindowPos(g_toastWnd, HWND_TOPMOST, g_toastX, g_toastY + (ui::ReducedMotion() ? 0 : (int)(24 * ui)), w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        SetTimer(g_toastWnd, kToastAnim, 16, nullptr);
    } else { KillTimer(g_toastWnd, kToastAnim); SetLayeredWindowAttributes(g_toastWnd, 0, 255, LWA_ALPHA); SetWindowPos(g_toastWnd, HWND_TOPMOST, g_toastX, g_toastY, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    InvalidateRect(g_toastWnd, nullptr, TRUE);
    KillTimer(g_toastWnd, kToastTimer);
    if (hideAfterMs) SetTimer(g_toastWnd, kToastTimer, hideAfterMs, nullptr);
}

// Procura versão nova (no máximo uma vez por dia, exceto quando pedido nas configurações).
static void CheckForUpdates(bool manual) {
    FILETIME ft; GetSystemTimeAsFileTime(&ft);
    ULONGLONG t = ((ULONGLONG)ft.dwHighDateTime << 32 | ft.dwLowDateTime) / 10000000ULL; // segundos
    DWORD sz = sizeof(ULONGLONG);
    ULONGLONG last = 0;
    RegGetValueW(HKEY_CURRENT_USER, kCfgKey, L"LastUpdateCheck", RRF_RT_REG_QWORD, nullptr, &last, &sz);
    if (!manual && t - last < 24 * 3600) return;
    RegSetKeyValueW(HKEY_CURRENT_USER, kCfgKey, L"LastUpdateCheck", REG_QWORD, &t, sizeof(t));
    HWND wnd = g_wnd;
    std::thread([manual, wnd] {
        upd::Release r;
        bool ok = false;
        try { ok = upd::Latest(&r); } catch (...) { ok = false; }
        if (ok && upd::Compare(upd::kVersion, r.tag) < 0) {
            auto* p = new upd::Release(r);
            if (!PostMessage(wnd, WM_UPDATE_FOUND, manual, (LPARAM)p)) delete p; // manual: instala direto
        } else if (manual) PostMessage(wnd, WM_UPDATE_NONE, ok, 0);
    }).detach();
}

// Alt segurado parado por g_cfg.altDelay ms com a lista de arquivos em foco mostra os botões.
// Qualquer clique ou outra tecla com o Alt apertado reinicia a contagem (Alt+Tab, Alt+Enter...).
static void AltTick() {
    bool alt = GetAsyncKeyState(VK_MENU) < 0;
    if (!alt) {
        g_altDownAt = 0;
        g_altFired = false;
        if (IsWindowVisible(g_altWnd) && !CursorOver(g_altWnd)) HideAltPopup();
        return;
    }
    ULONGLONG now = GetTickCount64();
    if (!g_altDownAt) g_altDownAt = now;
    for (int vk = 1; vk < 255; ++vk)
        if (vk != VK_MENU && vk != VK_LMENU && vk != VK_RMENU && GetAsyncKeyState(vk) < 0) { g_altDownAt = now; g_altFired = false; break; }
    if (!g_altFired && !g_open && !IsWindowVisible(g_altWnd) && now - g_altDownAt >= g_cfg.altDelay) {
        g_altFired = true;
        HWND dv = FocusedFileList();
        KeyLog(dv ? L"alt: segurado com a lista em foco" : L"alt: segurado, mas a lista de arquivos não está em foco");
        if (dv) { g_defView = dv; ShowAltPopup(); }
    }
}

// ---------- atalhos ----------

// Registro do teclado para o diagnóstico (%TEMP%\Vizu-teclado.log): só quando algo muda, no máximo ~64 KB.
static std::wstring KeyLogPath() { wchar_t t[MAX_PATH]; GetTempPathW(MAX_PATH, t); return std::wstring(t) + L"Vizu-teclado.log"; }
static void KeyLog(const std::wstring& line) {
    static std::wstring last;
    if (line == last) return;
    last = line;
    std::wstring path = KeyLogPath();
    WIN32_FILE_ATTRIBUTE_DATA fa;
    if (GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &fa) && fa.nFileSizeLow > 64 * 1024) DeleteFileW(path.c_str());
    SYSTEMTIME st; GetLocalTime(&st);
    wchar_t ts[32]; swprintf(ts, 32, L"%02d:%02d:%02d ", st.wHour, st.wMinute, st.wSecond);
    std::wstring w = ts + line + L"\r\n";
    int n = WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), nullptr, 0, nullptr, nullptr);
    std::string u(n, 0); WideCharToMultiByte(CP_UTF8, 0, w.c_str(), (int)w.size(), &u[0], n, nullptr, nullptr);
    HANDLE f = CreateFileW(path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS, 0, nullptr);
    if (f != INVALID_HANDLE_VALUE) { DWORD wr; WriteFile(f, u.data(), (DWORD)u.size(), &wr, nullptr); CloseHandle(f); }
}
static void ShowToast(const std::wstring& title, const std::wstring& text, DWORD hideAfterMs, int state);
static DWORD g_spaceErr; // última falha ao reservar o Espaço (0 = nenhuma)

// Registra os atalhos só quando fazem sentido, para não atrapalhar a digitação.
static void UpdateHotkeys() {
    HWND list = FocusedFileList();
    { // o que o Vizu vê agora (para o diagnóstico)
        HWND fg = GetForegroundWindow();
        GUITHREADINFO gti = {sizeof(gti)};
        if (fg) GetGUIThreadInfo(GetWindowThreadProcessId(fg, nullptr), &gti);
        HWND par = gti.hwndFocus ? GetParent(gti.hwndFocus) : nullptr;
        wchar_t b[400];
        swprintf(b, 400, L"janela=%ls foco=%ls pai=%ls cursor=%ls menu=%d lista=%ls espaço=%ls alt=%ls",
                 fg ? ClassOf(fg).c_str() : L"-", gti.hwndFocus ? ClassOf(gti.hwndFocus).c_str() : L"-", par ? ClassOf(par).c_str() : L"-",
                 gti.hwndCaret ? (gti.hwndCaret == gti.hwndFocus ? L"na lista" : ClassOf(gti.hwndCaret).c_str()) : L"-",
                 (gti.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)) ? 1 : 0, list ? L"SIM" : L"não",
                 g_cfg.space ? L"ligado" : L"DESLIGADO", g_cfg.alt ? L"ligado" : L"DESLIGADO");
        KeyLog(b);
    }
    bool space = g_open || (g_cfg.space && list);
    if (space != g_spaceKey) {
        if (space) {
            g_spaceKey = RegisterHotKey(g_wnd, kHotSpace, MOD_NOREPEAT, VK_SPACE);
            if (!g_spaceKey) { // outro programa já reservou o Espaço: avisa uma vez por sessão
                DWORD e = GetLastError();
                wchar_t b[96]; swprintf(b, 96, L"ERRO: não deu para reservar o Espaço (código %lu)", e); KeyLog(b);
                if (!g_spaceErr) { g_toastAction = 3; g_toastLog = KeyLogPath(); } // clicar abre o registro
                if (!g_spaceErr) ShowToast(T(L"A barra de espaço está ocupada", L"The Space bar is taken", L"La barra espaciadora está ocupada"),
                                           T(L"Outro programa reservou o Espaço. Feche-o para ver com o Vizu.", L"Another program reserved Space. Close it to preview with Vizu.",
                                             L"Otro programa reservó el Espacio. Ciérralo para ver con Vizu."), 8000, 2);
                g_spaceErr = e ? e : 1;
            } else g_spaceErr = 0;
        } else { UnregisterHotKey(g_wnd, kHotSpace); g_spaceKey = false; }
    }
    if (g_open != g_openKeys) {
        for (auto& k : kOpenKeys) {
            if (g_open) RegisterHotKey(g_wnd, k.id, k.mod, k.vk);
            else UnregisterHotKey(g_wnd, k.id);
        }
        g_openKeys = g_open;
    }
    // Alt só é observado com a lista de arquivos em foco (ou com os botões visíveis)
    static bool watching;
    bool watch = g_cfg.alt && (list || IsWindowVisible(g_altWnd));
    if (watch != watching) {
        if (watch) SetTimer(g_wnd, kAltTimer, 40, nullptr); else { KillTimer(g_wnd, kAltTimer); g_altDownAt = 0; }
        watching = watch;
    }
}

static void CALLBACK FocusEvent(HWINEVENTHOOK, DWORD event, HWND hwnd, LONG, LONG, DWORD, DWORD) {
    if (g_cfg.alt && event != EVENT_SYSTEM_FOREGROUND && hwnd) {
        HWND list = FocusedFileList();
        if (list && (GetParent(hwnd) == list || hwnd == list)) SetTimer(g_wnd, kSelTimer, 60, nullptr); // seleção pode ter mudado
    }
    if (g_open && event == EVENT_OBJECT_FOCUS && hwnd && GetParent(hwnd) == g_defView)
        SetTimer(g_wnd, kRefreshTimer, 90, nullptr); // seleção mudou (setas/clique): atualiza o preview
    if (event == EVENT_SYSTEM_FOREGROUND && hwnd != g_wnd && hwnd != g_altWnd && hwnd != g_toastWnd) {
        if (g_open && GetAncestor(hwnd, GA_ROOT) != GetAncestor(g_defView, GA_ROOT)) ClosePreview(); // foi para outro programa
        if (!CursorOver(g_altWnd)) HideAltPopup();
    }
    UpdateHotkeys();
}

static void OpenSettings();
static void OpenCleanWindow();
static void CleanOnTheme();
static void CloseCleanBeforeQuit();

static void StartOcr();
static void RecordShortcut();
static void RecShutdown();
static const int kHotOcr = 77;   // ler texto da tela (padrão Ctrl+Alt+T; chave OcrHotkey)
static const int kHotClean = 78; // abrir a Limpeza (sem padrão; chave CleanHotkey)
static const int kHotRec = 79;   // gravar a tela (padrão Ctrl+Alt+R; chave RecHotkey)
static const int kHotAgenda = 80, kHotFocus = 81, kHotPlay = 82, kHotSettings = 83, kHotClip = 84; // sem tecla por padrão (AgendaHotkey, FocusHotkey, PlayHotkey, SettingsHotkey, ClipHotkey)
static void OpenAgendaWindow();
static void FocusShortcut();
static void PlayShortcut();
static void OpenClipWindow();
static void ClipShutdown();
static void OnHotkey(int id) {
    if (id == kHotAgenda) { OpenAgendaWindow(); return; }
    if (id == kHotFocus) { FocusShortcut(); return; }
    if (id == kHotPlay) { PlayShortcut(); return; }
    if (id == kHotSettings) { OpenSettings(); return; }
    if (id == kHotClip) { OpenClipWindow(); return; }
    if (id == kHotOcr) { StartOcr(); return; }
    if (id == kHotClean) { OpenCleanWindow(); return; }
    if (id == kHotRec) { RecordShortcut(); return; }
    switch (id) {
    case kHotSpace:
        if (g_open) ClosePreview();
        else if (HWND dv = FocusedFileList()) { HideAltPopup(); g_defView = dv; OpenSelection(); }
        break;
    case kHotEsc: ClosePreview(); break;
    case kHotEnter: {
        std::wstring p = g_path;
        ClosePreview();
        ShellExecuteW(nullptr, nullptr, p.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
        break;
    }
    case kHotCopy: CopyImage(); break;
    case kHotZ: ActualSize(); break;
    case kHot0: case kHotNum0: Fit(); break;
    case kHotPlus: case kHotAdd: ZoomAtCenter(1.25f); break;
    case kHotMinus: case kHotSub: ZoomAtCenter(0.8f); break;
    case kHotPgUp: ChangePage(-1); break;
    case kHotPgDn: ChangePage(1); break;
    }
    UpdateHotkeys();
}

// ---------- desenho do preview ----------

static std::wstring FormatSize(UINT64 b) {
    wchar_t t[32];
    if (b >= (1ull << 30)) swprintf(t, 32, L"%.1f GB", b / 1073741824.0);
    else if (b >= (1ull << 20)) swprintf(t, 32, L"%.1f MB", b / 1048576.0);
    else swprintf(t, 32, L"%.0f KB", max(1.0, b / 1024.0));
    for (wchar_t* c = t; *c; ++c) if (*c == L'.') *c = L',';
    return t;
}

static void CreateDeviceResources() {
    if (!g_rt) {
        RECT rc; GetClientRect(g_wnd, &rc);
        D2D1_RENDER_TARGET_PROPERTIES rp = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96, 96); // pixels; transparência para o vidro
        if (FAILED(g_d2d->CreateHwndRenderTarget(rp, D2D1::HwndRenderTargetProperties(g_wnd, D2D1::SizeU(rc.right, rc.bottom)), &g_rt))) return;
        g_rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    }
    if (!g_checker) { // xadrez para transparência
        UINT32 a = g_theme.dark ? 0xFF3A3A3C : 0xFFFFFFFF, b = g_theme.dark ? 0xFF2C2C2E : 0xFFE5E5EA;
        UINT32 cells[16 * 16];
        for (int y = 0; y < 16; ++y) for (int x = 0; x < 16; ++x) cells[y * 16 + x] = ((x < 8) ^ (y < 8)) ? a : b;
        ID2D1Bitmap* cb = nullptr;
        if (SUCCEEDED(g_rt->CreateBitmap(D2D1::SizeU(16, 16), cells, 64, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &cb))) {
            g_rt->CreateBitmapBrush(cb, D2D1::BitmapBrushProperties(D2D1_EXTEND_MODE_WRAP, D2D1_EXTEND_MODE_WRAP), &g_checker);
            cb->Release();
        }
    }
}

static void DiscardDeviceResources() { SafeRelease(g_gpuBmp); SafeRelease(g_checker); SafeRelease(g_rt); }

static D2D1_RECT_F GearRectF() { return ClassicBars() ? D2D1::RectF(16 * g_ui, 8 * g_ui, 48 * g_ui, 40 * g_ui) : D2D1::RectF(14 * g_ui, 12 * g_ui, 46 * g_ui, 44 * g_ui); }
// Botões da barra de cima no Vizu Classic: 1 copiar imagem, 2 abrir no programa padrão, 3 fechar.
static int g_barHot;
static ui::Anim g_pvAnim;                       // Espiar: hover dos botões e luz do cursor nas cápsulas
static POINT g_pvMouse = {-100000, -100000};
static D2D1_RECT_F BarButton(int id) {
    RECT rc; GetClientRect(g_wnd, &rc);
    float right = rc.right - 16 * g_ui - (3 - id) * 44 * g_ui;
    return D2D1::RectF(right - 36 * g_ui, 6 * g_ui, right, 42 * g_ui);
}
static int BarButtonAt(POINT pt) {
    if (!ClassicBars()) return 0;
    for (int id = 1; id <= 3; ++id) if (ui::Hit(BarButton(id), pt)) return id;
    return 0;
}
// Setas de página nas laterais da imagem (InDesign e outros com várias páginas).
static D2D1_RECT_F PageArrow(int dir) {
    D2D1_RECT_F a = ImageArea();
    float d = 40 * g_ui, cy = (a.top + a.bottom) / 2, x = dir < 0 ? a.left + 10 * g_ui : a.right - 10 * g_ui - d;
    return D2D1::RectF(x, cy - d / 2, x + d, cy + d / 2);
}
static int PageArrowAt(POINT pt) {
    if (g_pages <= 1) return 0;
    if (g_page > 0 && ui::Hit(PageArrow(-1), pt)) return -1;
    if (g_page < g_pages - 1 && ui::Hit(PageArrow(1), pt)) return 1;
    return 0;
}

static RECT GearRect() { D2D1_RECT_F r = GearRectF(); return {(LONG)r.left, (LONG)r.top, (LONG)r.right, (LONG)r.bottom}; }

// Informações em "chips" na cápsula flutuante de baixo.
static std::vector<std::wstring> InfoChips() {
    std::vector<std::wstring> parts;
    wchar_t t[128];
    const fmt::Info& in = g_info;
    if (!g_hasInfo) { parts.push_back(T(L"Carregando informações…", L"Loading details…", L"Cargando información…")); return parts; }
    if (in.w && in.h) {
        swprintf(t, 128, L"%u × %u px", in.w, in.h);
        parts.push_back(t);
        if (in.dpi >= 1 && in.note.empty()) {
            swprintf(t, 128, L"%.0f dpi · %.1f × %.1f cm", in.dpi, in.w / in.dpi * 2.54, in.h / in.dpi * 2.54);
            for (wchar_t* c = t; *c; ++c) if (*c == L'.' && c[1] != L' ') *c = L',';
            parts.push_back(t);
        }
    }
    if (!in.pageSize.empty()) parts.push_back(in.pageSize);
    if (in.pages > 1) { swprintf(t, 128, T(L"%u páginas", L"%u pages", L"%u páginas"), in.pages); parts.push_back(t); }
    if (!in.color.empty()) {
        std::wstring c = in.color;
        if (in.bits) { swprintf(t, 128, L" · %u bits", in.bits); c += t; }
        parts.push_back(c);
    }
    if (!in.camera.empty()) parts.push_back(in.camera);
    if (g_fileSize) parts.push_back(FormatSize(g_fileSize));
    if (!in.app.empty()) parts.push_back(in.app);
    if (!in.note.empty()) parts.push_back(in.note);
    return parts;
}

// Faixa com as fontes do documento, logo acima de `bottom`; as que faltam no PC aparecem em vermelho.
static void PaintFontStrip(ui::Painter& p, float width, float bottom, float padX, float maxW, bool flat, D2D1_COLOR_F ink, D2D1_COLOR_F ink2, D2D1_COLOR_F danger) {
    if (g_info.fonts.empty()) return;
    const wchar_t* label = T(L"Fontes", L"Fonts", L"Fuentes");
    std::wstring l2 = std::wstring(label) + L"   ";
    std::vector<DWRITE_TEXT_RANGE> missing;
    for (size_t i = 0; i < g_info.fonts.size(); ++i) {
        if (i) l2 += L"  \u00B7  ";
        bool ok = FontInstalled(g_info.fontFamilies[i]);
        if (!ok) missing.push_back({(UINT32)l2.size(), (UINT32)g_info.fonts[i].size() + 2});
        l2 += g_info.fonts[i];
        if (!ok) l2 += L" \u26A0";
    }
    float s = p.s, fh = 30 * s, fw = min(p.Measure(l2, 11.5f) * 1.15f + 2 * padX, maxW); // folga para os nomes em negrito
    D2D1_RECT_F fr = D2D1::RectF((width - fw) / 2, bottom - fh, (width + fw) / 2, bottom);
    if (flat) p.Fill(fr, 8 * s, ui::Rgba(0x2E333B)); else p.Glass(fr, fh / 2);
    IDWriteTextFormat* f = p.Format(11.5f, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    IDWriteTextLayout* lay = nullptr;
    ID2D1SolidColorBrush *txt = nullptr, *red = nullptr, *lbl = nullptr;
    g_rt->CreateSolidColorBrush(ink, &txt); g_rt->CreateSolidColorBrush(danger, &red); g_rt->CreateSolidColorBrush(ink2, &lbl);
    if (f && txt && red && lbl && SUCCEEDED(g_dw->CreateTextLayout(l2.c_str(), (UINT32)l2.size(), f, fr.right - fr.left - 2 * padX, fh, &lay))) {
        lay->SetDrawingEffect(lbl, {0, (UINT32)wcslen(label)});
        for (auto& r : missing) { lay->SetDrawingEffect(red, r); lay->SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, r); }
        g_rt->DrawTextLayout(D2D1::Point2F(fr.left + padX, fr.top), lay, txt);
        lay->Release();
    }
    SafeRelease(txt); SafeRelease(red); SafeRelease(lbl);
    if (f) f->Release();
}

static std::wstring ZoomText() {
    wchar_t t[64];
    swprintf(t, 64, L"%.0f%%", g_scale * 100 * (g_nativeKnown ? 1.0f : g_nw / g_bw));
    return t;
}

// Vizu Classic (protótipo 3.1 Espiar): barras chapadas em cima e embaixo, informações em etiquetas e atalhos à direita.
static void PaintClassicBars(ui::Painter& p, D2D1_SIZE_F size, float s) {
    const D2D1_COLOR_F bar = ui::Rgba(0x2E333B), sunken = ui::Rgba(0x23272E), ink = ui::Rgba(0xFFFFFF), ink2 = ui::Rgba(0xBCC2CC),
                       line = ui::Rgba(0x9AA1AD), hair = ui::Rgba(0x5C6472), orange = ui::Rgba(0xFF6633);
    float w = size.width, h = size.height;
    float chipRad = p.tk.r_chip;
    float ctrlRad = p.tk.r_control;
    auto tag = [&](float x, float cy, const std::wstring& text) {
        float tw = p.Measure(text, 11, DWRITE_FONT_WEIGHT_MEDIUM) + 16 * s;
        D2D1_RECT_F r = D2D1::RectF(x, cy - 11 * s, x + tw, cy + 11 * s);
        p.Fill(r, chipRad, sunken);
        p.Text(text, r, 11, ink, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
        return tw;
    };
    auto key = [&](float right, float cy, const std::wstring& text) { // tecla com contorno, alinhada pela direita
        float kw = max(22 * s, p.Measure(text, 11, DWRITE_FONT_WEIGHT_MEDIUM) + 12 * s);
        D2D1_RECT_F r = D2D1::RectF(right - kw, cy - 11 * s, right, cy + 11 * s);
        p.Stroke(r, chipRad, line);
        p.Text(text, r, 11, ink, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
        return kw;
    };
    // barra de cima: configurações, nome, zoom e botões
    p.Fill(D2D1::RectF(0, 0, w, 48 * s), 0, bar);
    D2D1_RECT_F gear = GearRectF();
    if (g_gearHot) p.Fill(gear, ctrlRad, ui::Rgba(0xFFFFFF, 0.08f));
    p.Stroke(gear, ctrlRad, g_gearHot ? line : hair);
    p.Icon(L"", gear, 12, ink);
    const char* icons[4] = {nullptr, "copy", "external-link", "x"};
    for (int id = 1; id <= 3; ++id) {
        D2D1_RECT_F r = BarButton(id);
        bool hot = g_barHot == id;
        if (hot) p.Fill(r, ctrlRad, id == 3 ? orange : ui::Rgba(0xFFFFFF, 0.08f));
        p.Stroke(r, ctrlRad, hot ? (id == 3 ? orange : line) : hair);
        p.FeatherIcon(icons[id], r, 18 * s, hot && id == 3 ? ui::Rgba(0x000000) : ink);
    }
    float x = BarButton(1).left - 8 * s;
    std::wstring zoom = ZoomText();
    x -= p.Measure(zoom, 11, DWRITE_FONT_WEIGHT_MEDIUM) + 16 * s;
    tag(x, 24 * s, zoom);
    if (g_pages > 1) {
        wchar_t t[64]; swprintf(t, 64, L"%d / %d", g_page + 1, g_pages);
        x -= p.Measure(t, 11, DWRITE_FONT_WEIGHT_MEDIUM) + 24 * s;
        tag(x, 24 * s, t);
    }
    float side = max(w - x, gear.right) + 12 * s;
    p.Text(g_name, D2D1::RectF(side, 0, w - side, 48 * s), 14, ink, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
    if (!g_flash.empty() || g_loading) {
        std::wstring f = g_flash.empty() ? std::wstring(T(L"Carregando…", L"Loading…", L"Cargando…")) : g_flash;
        p.Text(f, D2D1::RectF(gear.right + 12 * s, 0, side, 48 * s), 12, g_flash.empty() ? ink2 : orange);
    }
    // barra de baixo: etiquetas à esquerda, atalhos à direita (somem se a janela for estreita)
    float top = h - 52 * s, cy = h - 26 * s;
    p.Fill(D2D1::RectF(0, top, w, h), 0, bar);
    float kx = w - 16 * s;
    struct Hint { const wchar_t* keys[2]; const wchar_t* text; };
    Hint hints[3] = {{{L"←", L"→"}, T(L"arquivos", L"files", L"archivos")}, {{L"Z", nullptr}, L"100%"}, {{T(L"Espaço", L"Space", L"Espacio"), nullptr}, T(L"fecha", L"closes", L"cierra")}};
    bool showHints = w > 640 * s;
    if (showHints)
        for (const Hint& hnt : hints) {
            float tw = p.Measure(hnt.text, 12) + 2 * s;
            p.Text(hnt.text, D2D1::RectF(kx - tw, top, kx, h), 12, ink2);
            kx -= tw + 6 * s;
            for (int k = 1; k >= 0; --k) if (hnt.keys[k]) kx -= key(kx, cy, hnt.keys[k]) + 4 * s;
            kx -= 8 * s;
        }
    float tx = 16 * s, limit = showHints ? kx - 8 * s : w - 16 * s;
    for (const std::wstring& c : InfoChips()) {
        float tw = p.Measure(c, 11, DWRITE_FONT_WEIGHT_MEDIUM) + 16 * s;
        if (tx + tw > limit) break; // o que não cabe fica de fora
        tx += tag(tx, cy, c) + 8 * s;
    }
    PaintFontStrip(p, w, top - 8 * s, 16 * s, w - 32 * s, true, ink, ink2, ui::Rgba(0xFF6961));
}

static float Ease(float t) { t = max(0.0f, min(1.0f, t)); return 1 - (1 - t) * (1 - t) * (1 - t); }

static void Paint() {
    CreateDeviceResources();
    if (!g_rt) return;
    if (!g_gpuBmp && g_dib) {
        DIBSECTION ds;
        if (GetObject(g_dib, sizeof(ds), &ds) == sizeof(ds))
            g_rt->CreateBitmap(D2D1::SizeU(g_bw, g_bh), ds.dsBm.bmBits, g_bw * 4,
                               D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &g_gpuBmp);
    }
    const ui::Theme& th = g_theme;
    D2D1_SIZE_F size = g_rt->GetSize();
    float s = g_ui, anim = Ease((GetTickCount() - g_animStart) * ui::AnimSpeed() / 160.0f);
    g_rt->BeginDraw();
    bool bars = ClassicBars();
    g_rt->Clear(bars ? ui::Rgba(0x23272E) : th.tint);
    if (!bars) ui::Backdrop(g_rt, th, size.width, size.height);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(g_rt, g_dw, th, tk, s);
    g_pvAnim.Frame(); p.an = &g_pvAnim; p.mx = (float)g_pvMouse.x; p.my = (float)g_pvMouse.y;

    // imagem flutuando, com cantos arredondados
    D2D1_RECT_F a = ImageArea();
    if (g_gpuBmp) {
        float k = 0.97f + 0.03f * anim;
        float w = g_nw * g_scale * k, h = g_nh * g_scale * k;
        float cx = (a.left + a.right) / 2 + g_ox, cy = (a.top + a.bottom) / 2 + g_oy;
        D2D1_RECT_F dst = D2D1::RectF(cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2);
        float radius = (bars ? 8 : 14) * s;
        if (g_fitMode && !bars) p.Shadow(dst, radius);
        ID2D1RoundedRectangleGeometry* clip = nullptr;
        D2D1_RECT_F clipRect = g_fitMode ? dst : a;
        g_d2d->CreateRoundedRectangleGeometry(D2D1::RoundedRect(clipRect, radius, radius), &clip);
        ID2D1Layer* layer = nullptr;
        g_rt->CreateLayer(&layer);
        if (clip && layer) g_rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), anim), layer);
        if (g_alpha && g_checker) g_rt->FillRectangle(dst, g_checker);
        ID2D1DeviceContext* dc = nullptr;
        bool pixelPeep = w / g_bw >= 3; // zoom alto: pixels nítidos
        if (SUCCEEDED(g_rt->QueryInterface(IID_PPV_ARGS(&dc)))) {
            dc->DrawBitmap(g_gpuBmp, &dst, 1.0f, pixelPeep ? D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR : D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, nullptr, nullptr);
            dc->Release();
        } else g_rt->DrawBitmap(g_gpuBmp, dst, 1.0f, pixelPeep ? D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR : D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        if (clip && layer) g_rt->PopLayer();
        SafeRelease(layer); SafeRelease(clip);
        if (g_fitMode && !bars) p.Stroke(dst, radius, th.stroke);
    } else p.Text(T(L"Carregando…", L"Loading…", L"Cargando…"), a, 13, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);

    // setas de página
    if (g_pages > 1)
        for (int d : {-1, 1}) {
            D2D1_RECT_F r = PageArrow(d);
            bool enabled = d < 0 ? g_page > 0 : g_page < g_pages - 1;
            float rad = (r.bottom - r.top) / 2;
            if (th.neon) { // Crispy: translúcido; acende em laranja com neon ao passar o mouse (~200 ms)
                float k = p.A(0x20 + d, g_arrowHot == d && enabled ? 1.0f : 0.0f, 200);
                p.Fill(r, rad, ui::Rgba(0x101013, 0.55f));
                p.Neon(r, rad, k);
                p.Fill(r, rad, ui::Rgba(ui::NeonColor(), 0.16f * k));
                p.Stroke(r, rad, ui::Mix(ui::Rgba(0xFFFFFF, 0.14f), th.accent, k));
                p.Icon(d < 0 ? L"\uE76B" : L"\uE76C", r, 14, enabled ? ui::Mix(th.text, th.accent, k) : th.text2);
                continue;
            }
            p.Fill(r, rad, th.dark ? ui::Rgba(0x1C1C1E, g_arrowHot == d ? 0.85f : 0.6f) : ui::Rgba(0xFFFFFF, g_arrowHot == d ? 0.95f : 0.75f));
            p.Stroke(r, rad, th.stroke);
            p.Icon(d < 0 ? L"\uE76B" : L"\uE76C", r, 14, enabled ? th.text : th.text2);
        }

    // conta-gotas: cartão com a cor, o HEX e, embaixo, CMYK e PANTONE aproximados (clique copia só o HEX)
    if (g_cfg.picker && g_pickOn && !g_dragging) {
        std::wstring hex = HexOf(g_pickColor);
        const cinfo::Info& ci = cinfo::For(g_pickColor);
        const wchar_t* lead = T(L"Sugestão: ", L"Suggestion: ", L"Sugerencia: ");
        std::wstring cmykLine = lead + ci.cmyk;
        std::wstring pmsLine = lead + (ci.pantone.empty() ? std::wstring(T(L"PANTONE sem equivalente próximo", L"no close PANTONE match", L"sin PANTONE cercano")) : L"PANTONE " + ci.pantone);
        // protótipo 3.4: cartão claro com sombra, legível sobre qualquer imagem
        float tw = max(p.Measure(hex, 13, DWRITE_FONT_WEIGHT_BOLD), max(p.Measure(cmykLine, 11), p.Measure(pmsLine, 11)));
        float pw = tw + 50 * s, ph = 64 * s;
        float px = min(g_pickPt.x + 18 * s, size.width - pw - 8 * s), py = min(g_pickPt.y + 18 * s, size.height - ph - 8 * s);
        D2D1_RECT_F pr = D2D1::RectF(px, py, px + pw, py + ph);
        for (int i = 4; i >= 1; --i) { float g = i * 2.5f * s; p.Fill(D2D1::RectF(pr.left - g, pr.top - g + 4 * s, pr.right + g, pr.bottom + g + 4 * s), 12 * s + g, ui::Rgba(0x000000, 0.05f)); }
        p.Fill(pr, 12 * s, ui::Rgba(0xFFFFFF, 0.96f));
        D2D1_RECT_F dot = D2D1::RectF(px + 10 * s, py + 13 * s, px + 28 * s, py + 31 * s);
        p.Fill(dot, 9 * s, D2D1::ColorF(GetRValue(g_pickColor) / 255.0f, GetGValue(g_pickColor) / 255.0f, GetBValue(g_pickColor) / 255.0f));
        p.Stroke(dot, 9 * s, ui::Rgba(0x000000, 0.15f));
        p.Text(hex, D2D1::RectF(px + 36 * s, py + 9 * s, pr.right - 10 * s, py + 27 * s), 13, ui::Rgba(0x141413), DWRITE_FONT_WEIGHT_BOLD);
        p.Text(cmykLine, D2D1::RectF(px + 36 * s, py + 28 * s, pr.right - 10 * s, py + 43 * s), 11, ui::Rgba(0x4A4F57));
        p.Text(pmsLine, D2D1::RectF(px + 36 * s, py + 43 * s, pr.right - 10 * s, py + 58 * s), 11, ui::Rgba(0x4A4F57));
    }

    if (bars) { PaintClassicBars(p, size, s); HRESULT ehr = g_rt->EndDraw(); if (ehr == D2DERR_RECREATE_TARGET) DiscardDeviceResources(); else if (FAILED(ehr)) DIAG_HR("desenho falhou", ehr); return; }
    // barra de cima: engrenagem, nome, zoom/página
    p.CircleButton(GearRectF(), L"", g_gearHot, 0x10);
    float side = 170 * s;
    p.Text(g_name, D2D1::RectF(side, 12 * s, size.width - side, 44 * s), 14, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    wchar_t t[64];
    swprintf(t, 64, L"%.0f%%", g_scale * 100 * (g_nativeKnown ? 1.0f : g_nw / g_bw));
    std::wstring zoom = t;
    float zw = p.Measure(zoom, 12, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 24 * s, x = size.width - 14 * s;
    D2D1_RECT_F zr = D2D1::RectF(x - zw, 14 * s, x, 42 * s);
    p.Glass(zr, 14 * s, false, 0x11);
    p.Text(zoom, zr, 12, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    x = zr.left - 8 * s;
    if (g_pages > 1) {
        swprintf(t, 64, L"%d / %d", g_page + 1, g_pages);
        std::wstring pg = t;
        float pw = p.Measure(pg, 12, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 24 * s;
        D2D1_RECT_F pr = D2D1::RectF(x - pw, 14 * s, x, 42 * s);
        p.Glass(pr, 14 * s, false, 0x12);
        p.Text(pg, pr, 12, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    if (!g_flash.empty() || g_loading) {
        std::wstring f = g_flash.empty() ? std::wstring(T(L"Carregando…", L"Loading…", L"Cargando…")) : g_flash;
        p.Text(f, D2D1::RectF(54 * s, 12 * s, side, 44 * s), 12, g_flash.empty() ? th.text2 : th.accent);
    }

    // cápsula flutuante (ornament) com as informações
    std::vector<std::wstring> chips = InfoChips();
    float gap = 22 * s, padX = 18 * s, maxW = size.width - 40 * s;
    std::vector<float> widths;
    float total = padX * 2;
    for (auto& c : chips) {
        float w = p.Measure(c, widths.empty() ? 12 : 12, widths.empty() ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL) + 4 * s;
        if (total + w + (widths.empty() ? 0 : gap) > maxW) break; // o que não cabe fica de fora
        total += w + (widths.empty() ? 0 : gap);
        widths.push_back(w);
    }
    float ob = size.height - 14 * s, oh = 36 * s;
    D2D1_RECT_F orn = D2D1::RectF((size.width - total) / 2, ob - oh, (size.width + total) / 2, ob);
    p.Glass(orn, oh / 2, false, 0x13);
    float cxp = orn.left + padX;
    for (size_t i = 0; i < widths.size(); ++i) {
        if (i) { // separador fino
            D2D1_RECT_F sep = D2D1::RectF(cxp + gap / 2 - 0.5f * s, orn.top + 11 * s, cxp + gap / 2 + 0.5f * s, orn.bottom - 11 * s);
            p.Fill(sep, 0, th.stroke);
            cxp += gap;
        }
        p.Text(chips[i], D2D1::RectF(cxp, orn.top, cxp + widths[i] + 2, orn.bottom), 12, i == 0 ? th.text : th.text2, i == 0 ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL);
        cxp += widths[i];
    }

    PaintFontStrip(p, size.width, orn.top - 8 * s, padX, maxW, false, th.text, th.text2, th.danger);
    { HRESULT ehr = g_rt->EndDraw(); if (ehr == D2DERR_RECREATE_TARGET) DiscardDeviceResources(); else if (FAILED(ehr)) DIAG_HR("desenho falhou", ehr); }
    g_pvAnim.Pump(g_wnd, ui::kAnimTick);
}

// Tema do Windows mudou (claro/escuro): reaplica o vidro e redesenha tudo.
// Menus nativos (bandeja) escuros quando o tema é escuro/Crispy (API não documentada do uxtheme, ordinal 135).
static void SetMenuDarkMode(bool dark) {
    typedef int(WINAPI * SetMode)(int);
    typedef void(WINAPI * Flush)();
    HMODULE ux = LoadLibraryW(L"uxtheme.dll");
    if (!ux) return;
    auto set = (SetMode)(void*)GetProcAddress(ux, MAKEINTRESOURCEA(135));
    auto flush = (Flush)(void*)GetProcAddress(ux, MAKEINTRESOURCEA(136));
    if (set) set(dark ? 2 /* ForceDark */ : 3 /* ForceLight */);
    if (flush) flush();
}

// Tema: segue o Windows, claro, escuro ou Crispy. Reaplica o vidro e redesenha tudo.
// WallEngine: a camada do papel de parede (Rain.inc.h) desenha o WallClock e a chuva; o calendário é uma janela à parte.
static rain::Config RainCfg() {
    rain::Config c{g_cfg.rainEnabled, g_cfg.rainColor, g_cfg.rainOpacity / 100.0f, (int)g_cfg.rainCycleMs, g_cfg.rainHeadRatio / 100.0f,
                   (int)g_cfg.rainCharset, (int)g_cfg.rainFps, g_cfg.rainCustomChars};
    c.clock = g_cfg.wcOn && !g_lite;
    c.eye = g_cfg.eyeOn && !g_lite; c.eyeCoarse = g_cfg.eyeGrid == 1; c.eyeSize = (int)g_cfg.eyeSize;
    for (int i = 0; i < 3; ++i) c.clockColors[i] = g_cfg.wcColor[i];
    c.clockCount = (int)g_cfg.wcCount; c.clockOpacity = g_cfg.wcOpacity / 100.0f; c.clockSize = (int)g_cfg.wcSize; c.clockGlass = g_cfg.wcGlass;
    c.clockFont = g_cfg.wcFont.empty() ? std::wstring(g_uiFont.empty() ? DefaultUiFont() : g_uiFont.c_str()) : g_cfg.wcFont;
    c.clockWeight = (int)g_cfg.wcFontWeight; c.clockItalic = g_cfg.wcFontItalic;
    return c;
}
static void WallCalEnable(bool on);
static void WallCalRender();
// Liga, desliga ou redesenha a camada e o calendário depois de qualquer mudança no WallEngine.
static void WallApply() {
    rain::UpdateConfig(RainCfg());
    bool run = rain::ShouldRun((int)g_cfg.themeMode);
    if (run && !rain::g_running) rain::Start();
    else if (!run && rain::g_running) rain::Stop();
    WallCalEnable(g_cfg.calOn && !g_lite);
    WallCalRender();
}

static void ApplyTheme() {
    bool dark = g_cfg.themeMode == ui::kThemeWindows ? ui::SystemDark() : g_cfg.themeMode != ui::kThemeLight;
    bool glass = true;
    for (HWND w : {g_wnd, g_toastWnd, g_settingsWnd})
        if (w) glass &= ui::EnableGlass(w, dark);
    g_theme = ui::MakeTheme((int)g_cfg.themeMode, glass);
    g_theme.font = g_uiFont.empty() ? DefaultUiFont() : g_uiFont.c_str();
    SetMenuDarkMode(dark);
    SafeRelease(g_checker);
    for (HWND w : {g_wnd, g_toastWnd, g_settingsWnd}) if (w) InvalidateRect(w, nullptr, FALSE);
    ClockRender();
    CleanOnTheme();

    // Atualizar chuva digital baseado no tema - PLANO-CHUVA-DIGITAL
    bool shouldRun = rain::ShouldRun((int)g_cfg.themeMode);
    if (shouldRun && !rain::g_running) {
        rain::UpdateConfig(RainCfg());
        rain::Start();
    } else if (!shouldRun && rain::g_running) {
        rain::Stop();
    }
    WallCalRender(); // o calendário no fundo usa a cor de destaque do tema
}

// ---------- janela do preview ----------

static LRESULT CALLBACK WndProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_HOTKEY: OnHotkey((int)wp); return 0;
    case WM_LOADED: OnLoaded((Loaded*)lp); return 0;
    case WM_CONV_PROGRESS: {
        wchar_t t[96];
        g_toastDone = (UINT)wp; g_toastTotal = (UINT)lp;
        swprintf(t, 96, T(L"%u de %u arquivo(s)", L"%u of %u file(s)", L"%u de %u archivo(s)"), (unsigned)wp, (unsigned)lp);
        g_toastText = t;
        InvalidateRect(g_toastWnd, nullptr, FALSE);
        IslandRenderAll();
        return 0;
    }
    case WM_CONV_DONE: {
        auto* r = (jobs::Result*)lp;
        g_converting = false;
        IslandRenderAll();
        g_toastOutputs = r->outputs;
        if (r->outputs.empty()) ShowToast(T(L"Não foi possível concluir", L"Couldn't finish", L"No se pudo completar"), g_jobLabel, 6000, 2);
        else {
            std::wstring text = r->outputs.size() == 1 ? std::wstring(PathFindFileNameW(r->outputs[0].c_str()))
                                                       : std::to_wstring(r->outputs.size()) + T(L" arquivos gerados", L" files created", L" archivos generados");
            if (r->failed) text += L" · " + std::to_wstring(r->failed) + T(L" com erro", L" failed", L" con error");
            g_toastAction = 0;
            ShowToast(T(L"Pronto · clique para ver na pasta", L"Done · click to show in folder", L"Listo · clic para ver en la carpeta"), text, 7000, 1);
        }
        if (!r->errors.empty()) { // detalhes técnicos vão para um arquivo; o aviso fica curto
            std::wstring details;
            for (const auto& e : r->errors) details += e + L"\r\n\r\n";
            wchar_t tmp[MAX_PATH]; GetTempPathW(MAX_PATH, tmp);
            g_toastLog = std::wstring(tmp) + L"Vizu-conversao.txt";
            std::string u = vec::Utf8(L"\xFEFF" + details);
            HANDLE f = CreateFileW(g_toastLog.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
            if (f != INVALID_HANDLE_VALUE) { DWORD n; WriteFile(f, u.data(), (DWORD)u.size(), &n, nullptr); CloseHandle(f); }
            if (r->outputs.empty()) {
                std::wstring first = r->errors[0].substr(0, r->errors[0].find(L'\n'));
                if (first.size() > 140) first = first.substr(0, 140) + L"…";
                g_toastAction = 3;
                ShowToast(T(L"Não foi possível converter · clique para detalhes", L"Couldn't convert · click for details", L"No se pudo convertir · clic para detalles"), first, 9000, 2);
            }
        }
        delete r;
        return 0;
    }
    case WM_OPEN_SETTINGS: OpenSettings(); return 0;
    case WM_OPEN_CLEAN: OpenCleanWindow(); return 0;
    case WM_COPYDATA: ClaudeArrived((const COPYDATASTRUCT*)lp); return TRUE;
    case WM_TRAY:
        if (LOWORD(lp) == WM_LBUTTONUP || LOWORD(lp) == WM_RBUTTONUP || LOWORD(lp) == WM_CONTEXTMENU || LOWORD(lp) == NIN_SELECT || LOWORD(lp) == NIN_KEYSELECT) ShowTrayMenu();
        return 0;
    case WM_UPDATE_FOUND: {
        auto* r = (upd::Release*)lp;
        g_release = *r;
        delete r;
        g_toastAction = 1;
        ShowToast(std::wstring(T(L"Nova versão ", L"New version ", L"Nueva versión ")) + g_release.tag,
                  T(L"Clique para atualizar", L"Click to update", L"Clic para actualizar"), 15000, 1);
        if (wp) PostMessage(g_toastWnd, WM_LBUTTONUP, 0, 0); // botão "Atualizações": a pessoa já pediu, não precisa clicar no aviso
        return 0;
    }
    case WM_UPDATE_NONE:
        g_toastAction = 2;
        ShowToast(wp ? T(L"Você já tem a versão mais recente", L"You're up to date", L"Ya tienes la versión más reciente")
                     : T(L"Não foi possível procurar atualização", L"Couldn't check for updates", L"No se pudo buscar actualización"),
                  std::wstring(T(L"Versão ", L"Version ", L"Versión ")) + upd::kVersion, 5000, wp ? 1 : 2);
        return 0;
    case WM_UPDATE_PROGRESS: {
        wchar_t t[64]; swprintf(t, 64, L"%ls · %u%%", g_release.tag.c_str(), (unsigned)wp);
        g_toastDone = (UINT)wp; g_toastTotal = 100; g_toastText = t;
        InvalidateRect(g_toastWnd, nullptr, FALSE);
        return 0;
    }
    case WM_UPDATE_READY: {
        auto* path = (std::wstring*)lp;
        if (path->empty()) ShowToast(T(L"Falha ao baixar a atualização", L"Update download failed", L"Error al descargar la actualización"), g_release.tag, 6000, 2);
        else if (wp) ShowToast(T(L"Não foi possível abrir o instalador", L"Couldn't open the installer", L"No se pudo abrir el instalador"), g_release.tag, 6000, 2);
        else {
            g_toastDone = g_toastTotal = 100;
            ShowToast(T(L"Instalando a atualização…", L"Installing the update…", L"Instalando la actualización…"), T(L"O Vizu fecha e abre de novo sozinho", L"Vizu closes and reopens by itself", L"Vizu se cierra y se abre solo"), 0, 0);
            // Fora da thread da tela: o antivírus pode segurar a abertura do instalador por vários segundos.
            std::thread([file = *path, h] {
                CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
                const bool ok = (INT_PTR)ShellExecuteW(nullptr, L"open", file.c_str(), L"/S /update", nullptr, SW_SHOWNORMAL) > 32; // modo silencioso
                CoUninitialize();
                auto* p = ok ? nullptr : new std::wstring(file);
                if (p && !PostMessage(h, WM_UPDATE_READY, 1, (LPARAM)p)) delete p;
            }).detach();
        }
        delete path;
        return 0;
    }
    case WM_SETTINGCHANGE:
        if (lp && wcscmp((const wchar_t*)lp, L"ImmersiveColorSet") == 0) ApplyTheme();
        return 0;
    case WM_TIMER:
        if (wp == kAltTimer) { AltTick(); return 0; }
        if (wp == kFocusPoll) { UpdateHotkeys(); return 0; }
        if (wp == 0x7A20) { InspectTick(); return 0; } // inspeção (Inspect.inc.h) // reserva: funciona mesmo se os eventos de foco não chegarem
        if (wp == kUpdateTimer) { if (g_cfg.autoUpdate) CheckForUpdates(false); SetTimer(h, kUpdateTimer, 6 * 3600 * 1000, nullptr); return 0; }
        if (wp == kAnimTimer) { InvalidateRect(h, nullptr, FALSE); if ((GetTickCount() - g_animStart) * ui::AnimSpeed() > 180) KillTimer(h, wp); return 0; }
        if (wp == ui::kAnimTick) { KillTimer(h, wp); InvalidateRect(h, nullptr, FALSE); return 0; }
        if (wp == kSelTimer) { KillTimer(h, wp); if (HWND dv = FocusedFileList()) SyncSelectionOrder(dv); return 0; }
        KillTimer(h, wp);
        if (wp == kRefreshTimer && g_open) OpenSelection();
        if (wp == kFlashTimer) { g_flash.clear(); InvalidateRect(h, nullptr, FALSE); }
        return 0;
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE; // o foco continua no Explorer (setas funcionam)
    case WM_SETCURSOR: {
        POINT pt; GetCursorPos(&pt); ScreenToClient(h, &pt);
        RECT gr = GearRect();
        if (PtInRect(&gr, pt) || PageArrowAt(pt)) { SetCursor(LoadCursor(nullptr, IDC_HAND)); return TRUE; }
        break;
    }
    case WM_MOUSEWHEEL: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(h, &pt);
        SetZoom(g_scale * (GET_WHEEL_DELTA_WPARAM(wp) > 0 ? 1.2f : 1 / 1.2f), (float)pt.x, (float)pt.y);
        return 0;
    }
    case WM_LBUTTONDOWN: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        RECT gr = GearRect();
        if (PtInRect(&gr, pt)) { ClosePreview(); OpenSettings(); return 0; }
        if (int b = BarButtonAt(pt)) {
            if (b == 1) CopyImage();
            else if (b == 2) { std::wstring path = g_path; ClosePreview(); ShellExecuteW(nullptr, nullptr, path.c_str(), nullptr, nullptr, SW_SHOWNORMAL); }
            else ClosePreview();
            return 0;
        }
        if (int d = PageArrowAt(pt)) { ChangePage(d); return 0; }
        g_dragging = true;
        g_dragFrom = g_downPt = pt;
        SetCapture(h);
        return 0;
    }
    case WM_MOUSEMOVE: {
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        RECT gr = GearRect();
        bool gearNow = PtInRect(&gr, p) != 0;
        int barNow = g_dragging ? 0 : BarButtonAt(p);
        RECT crc; GetClientRect(h, &crc);
        bool hotNow = gearNow || barNow || (ClassicBars() && (p.y < 48 * g_ui || p.y > crc.bottom - 52 * g_ui)); // sem conta-gotas sobre as barras
        int arrow = g_dragging ? 0 : PageArrowAt(p);
        g_pvMouse = p;
        if (g_theme.neon && !g_dragging && (p.y < 56 * g_ui || p.y > crc.bottom - 64 * g_ui)) { // luz do cursor nas cápsulas de cima e de baixo
            TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0}; TrackMouseEvent(&tme);
            InvalidateRect(h, nullptr, FALSE);
        }
        if (gearNow != g_gearHot || barNow != g_barHot || arrow != g_arrowHot) {
            g_gearHot = gearNow; g_barHot = barNow;
            g_arrowHot = arrow;
            TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0};
            TrackMouseEvent(&tme);
            InvalidateRect(h, nullptr, FALSE);
        }
        if (g_cfg.picker && !g_dragging) {
            COLORREF c;
            bool on = !hotNow && !arrow && PixelAt(p, &c);
            if (on || g_pickOn) {
                g_pickOn = on; g_pickPt = p; if (on) g_pickColor = c;
                TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0};
                TrackMouseEvent(&tme);
                InvalidateRect(h, nullptr, FALSE);
            }
        }
        if (g_dragging) {
            g_ox += p.x - g_dragFrom.x; g_oy += p.y - g_dragFrom.y;
            g_dragFrom = p;
            g_fitMode = false;
            InvalidateRect(h, nullptr, FALSE);
        }
        return 0;
    }
    case WM_MOUSELEAVE: g_pvMouse = {-100000, -100000}; if (g_theme.neon) InvalidateRect(h, nullptr, FALSE);
        if (g_gearHot || g_barHot || g_arrowHot || g_pickOn) { g_gearHot = false; g_barHot = 0; g_arrowHot = 0; g_pickOn = false; InvalidateRect(h, nullptr, FALSE); } return 0;
    case WM_LBUTTONUP: {
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        bool click = g_dragging && abs(p.x - g_downPt.x) < 4 && abs(p.y - g_downPt.y) < 4;
        g_dragging = false;
        ReleaseCapture();
        COLORREF c;
        if (click && g_cfg.picker && PixelAt(p, &c)) { // clique sem arrastar: copia o HEX
            std::wstring hex = HexOf(c);
            CopyText(hex);
            Flash((hex + T(L" copiado", L" copied", L" copiado")).c_str());
        }
        return 0;
    }
    case WM_LBUTTONDBLCLK: {
        POINT dp = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        if (int d = PageArrowAt(dp)) { ChangePage(d); return 0; } // cliques rápidos nas setas
        if (g_fitMode) {
            float one = g_nativeKnown ? 1.0f : g_bw / g_nw;
            SetZoom(max(one, FitScale() * 2), (float)GET_X_LPARAM(lp), (float)GET_Y_LPARAM(lp));
        } else Fit();
        return 0;
    }
    case WM_RBUTTONUP: ClosePreview(); return 0;
    case WM_SIZE: if (g_rt) g_rt->Resize(D2D1::SizeU(LOWORD(lp), HIWORD(lp))); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        BeginPaint(h, &ps);
        Paint();
        EndPaint(h, &ps);
        return 0;
    }
    case WM_DESTROY: rain::Stop(); RecShutdown(); ClipShutdown(); CloseCleanBeforeQuit(); RemoveTrayIcon(); PostQuitMessage(0); return 0;
    }
    if (msg == g_taskbarCreated && g_taskbarCreated) { UpdateTrayIcon(); return 0; } // Explorer reiniciou: recoloca o ícone
    return DefWindowProcW(h, msg, wp, lp);
}

// ---------- botões do Alt e aviso (vidro, Direct2D) ----------

static ui::Surface g_toastSurf, g_setSurf;

static float WndScale(HWND h) { return GetDpiForWindow(h) / 96.0f; }

// ---------- execução das ações (em segundo plano, com aviso de progresso) ----------

struct Batch { std::vector<std::wstring> files; jobs::Job job; };

static jobs::Job BaseJob() {
    jobs::Job j;
    j.quality = g_cfg.quality / 100.0f;
    j.webpQuality = g_cfg.webpQuality / 100.0f;
    j.dpi = g_cfg.dpi300 ? 300 : 72;
    j.pdfRaw = g_cfg.pdfRaw;
    j.textToPaths = g_cfg.vectorTextPaths;
    return j;
}

static void StartBatches(std::vector<Batch> batches, const std::wstring& label) {
    if (g_converting) { ShowToast(T(L"Aguarde", L"Please wait", L"Espera"), T(L"Já há uma conversão em andamento.", L"A conversion is already running.", L"Ya hay una conversión en curso."), 3000, 0); return; }
    size_t total = 0;
    for (auto& b : batches) total += b.files.size();
    if (!total) return;
    g_converting = true;
    g_toastOutputs.clear();
    g_jobLabel = label;
    g_toastDone = 0; g_toastTotal = (UINT)total;
    g_toastAction = 0;
    IslandRenderAll();
    ShowToast(label, T(L"Preparando…", L"Preparing…", L"Preparando…"), 0, 0);
    HWND wnd = g_wnd;
    std::thread([batches, total, wnd] {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        auto* all = new jobs::Result;
        size_t base = 0;
        try { // erro inesperado num lote não pode fechar o app: os demais arquivos continuam sendo tratados
            for (auto& b : batches) {
                jobs::Result r = jobs::Run(b.files, b.job, [wnd, base, total](size_t d, size_t) { PostMessage(wnd, WM_CONV_PROGRESS, base + d, total); });
                all->outputs.insert(all->outputs.end(), r.outputs.begin(), r.outputs.end());
                all->failed += r.failed;
                all->errors.insert(all->errors.end(), r.errors.begin(), r.errors.end());
                base += b.files.size();
            }
        } catch (...) { all->errors.push_back(L"Erro inesperado durante a conversão."); all->failed += (int)(total > base ? total - base : 0); }
        if (!PostMessage(wnd, WM_CONV_DONE, 0, (LPARAM)all)) delete all;
        CoUninitialize();
    }).detach();
}

static void StartJob(const std::vector<std::wstring>& files, const jobs::Job& j, const std::wstring& label) { StartBatches({{files, j}}, label); }

// ZIP simples (sem compressão) para quando o tar.exe não existir; inclui subpastas.
static bool WriteStoredZip(const std::wstring& out, const std::vector<std::wstring>& files, const std::wstring& dir) {
    struct Entry { std::string name; uint32_t crc, size, offset; };
    std::vector<Entry> entries;
    FILE* z = _wfopen(out.c_str(), L"wb");
    if (!z) return false;
    static uint32_t table[256];
    if (!table[1]) for (uint32_t i = 0; i < 256; ++i) { uint32_t c = i; for (int k = 0; k < 8; ++k) c = c & 1 ? 0xEDB88320u ^ (c >> 1) : c >> 1; table[i] = c; }
    auto put16 = [&](uint16_t v) { fwrite(&v, 2, 1, z); };
    auto put32 = [&](uint32_t v) { fwrite(&v, 4, 1, z); };
    bool ok = true;
    std::function<void(const std::wstring&, const std::wstring&)> add = [&](const std::wstring& path, const std::wstring& rel) {
        DWORD at = GetFileAttributesW(path.c_str());
        if (at == INVALID_FILE_ATTRIBUTES) return;
        if (at & FILE_ATTRIBUTE_DIRECTORY) {
            WIN32_FIND_DATAW fd; HANDLE h = FindFirstFileW((path + L"\\*").c_str(), &fd);
            if (h == INVALID_HANDLE_VALUE) return;
            do { if (wcscmp(fd.cFileName, L".") && wcscmp(fd.cFileName, L"..")) add(path + L"\\" + fd.cFileName, rel + L"/" + fd.cFileName); } while (FindNextFileW(h, &fd));
            FindClose(h);
            return;
        }
        // lê em blocos: o arquivo nunca vai inteiro para a memória (o tamanho e o CRC são gravados depois)
        WIN32_FILE_ATTRIBUTE_DATA fa;
        if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &fa) || fa.nFileSizeHigh || fa.nFileSizeLow > 0xFFFFFFF0u) { ok = false; return; } // sem ZIP64
        FILE* f = _wfopen(path.c_str(), L"rb");
        if (!f) { ok = false; return; }
        Entry e{vec::Utf8(rel), 0, 0, (uint32_t)ftell(z)};
        put32(0x04034b50); put16(20); put16(0x0800); put16(0); put16(0); put16(0x21); put32(0); put32(0); put32(0);
        put16((uint16_t)e.name.size()); put16(0); fwrite(e.name.data(), 1, e.name.size(), z);
        char buf[1 << 16]; size_t n;
        uint32_t crc = 0xFFFFFFFFu, size = 0;
        while ((n = fread(buf, 1, sizeof(buf), f)) > 0) {
            for (size_t i = 0; i < n; ++i) crc = table[(crc ^ (uint8_t)buf[i]) & 255] ^ (crc >> 8);
            fwrite(buf, 1, n, z); size += (uint32_t)n;
        }
        fclose(f);
        e.crc = crc ^ 0xFFFFFFFFu; e.size = size;
        long end = ftell(z);
        fseek(z, (long)e.offset + 14, SEEK_SET); put32(e.crc); put32(e.size); put32(e.size); // completa o cabeçalho
        fseek(z, end, SEEK_SET);
        entries.push_back(e);
    };
    for (auto& f : files) add(f, conv::DirOf(f) == dir ? std::wstring(PathFindFileNameW(f.c_str())) : std::wstring(PathFindFileNameW(f.c_str())));
    uint32_t cd = (uint32_t)ftell(z);
    for (auto& e : entries) {
        put32(0x02014b50); put16(20); put16(20); put16(0x0800); put16(0); put16(0); put16(0x21); put32(e.crc); put32(e.size); put32(e.size);
        put16((uint16_t)e.name.size()); put16(0); put16(0); put16(0); put16(0); put32(0); put32(e.offset); fwrite(e.name.data(), 1, e.name.size(), z);
    }
    uint32_t cdSize = (uint32_t)ftell(z) - cd;
    put32(0x06054b50); put16(0); put16(0); put16((uint16_t)entries.size()); put16((uint16_t)entries.size()); put32(cdSize); put32(cd); put16(0);
    fclose(z);
    return ok && !entries.empty();
}

// Compacta os itens selecionados em um .zip na mesma pasta, usando o tar.exe que vem no Windows 10/11.
static void StartZip(std::vector<std::wstring> files) {
    if (g_converting) { ShowToast(T(L"Aguarde", L"Please wait", L"Espera"), T(L"Já há uma conversão em andamento.", L"A conversion is already running.", L"Ya hay una conversión en curso."), 3000, 0); return; }
    if (files.empty()) return;
    g_converting = true;
    g_toastOutputs.clear();
    g_jobLabel = T(L"Compactando em ZIP", L"Compressing to ZIP", L"Comprimiendo en ZIP");
    g_toastDone = 0; g_toastTotal = (UINT)files.size(); g_toastAction = 0;
    IslandRenderAll();
    ShowToast(g_jobLabel, T(L"Preparando…", L"Preparing…", L"Preparando…"), 0, 0);
    HWND wnd = g_wnd;
    std::thread([files, wnd] {
        auto* res = new jobs::Result;
        std::wstring dir = conv::DirOf(files[0]);
        std::wstring base;
        if (files.size() == 1) { base = PathFindFileNameW(files[0].c_str()); size_t dot = base.rfind(L'.'); if (dot != std::wstring::npos && dot > 0 && !(GetFileAttributesW(files[0].c_str()) & FILE_ATTRIBUTE_DIRECTORY)) base.resize(dot); }
        else { base = PathFindFileNameW(dir.c_str()); if (base.empty() || base.back() == L':') base = L"Arquivos"; }
        std::wstring out = dir + L"\\" + base + L".zip";
        for (int n = 2; GetFileAttributesW(out.c_str()) != INVALID_FILE_ATTRIBUTES; ++n) out = dir + L"\\" + base + L" (" + std::to_wstring(n) + L").zip";
        wchar_t sys[MAX_PATH]; GetSystemDirectoryW(sys, MAX_PATH);
        std::wstring cmd = L"\"" + std::wstring(sys) + L"\\tar.exe\" -a -c -f \"" + out + L"\" --"; // "--": nomes começando com "-" não viram opção
        for (auto& f : files) {
            std::wstring name = conv::DirOf(f) == dir ? std::wstring(PathFindFileNameW(f.c_str())) : f;
            cmd += L" \"" + name + L"\"";
        }
        STARTUPINFOW si = {sizeof(si)}; si.dwFlags = STARTF_USESHOWWINDOW; si.wShowWindow = SW_HIDE;
        PROCESS_INFORMATION pi = {};
        std::vector<wchar_t> buf(cmd.begin(), cmd.end()); buf.push_back(0);
        DWORD code = 1;
        if (CreateProcessW(nullptr, buf.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, dir.c_str(), &si, &pi)) {
            WaitForSingleObject(pi.hProcess, INFINITE);
            GetExitCodeProcess(pi.hProcess, &code);
            CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
        }
        if (code != 0) { DeleteFileW(out.c_str()); if (WriteStoredZip(out, files, dir)) code = 0; } // sem tar.exe: ZIP sem compressão
        if (code == 0 && GetFileAttributesW(out.c_str()) != INVALID_FILE_ATTRIBUTES) res->outputs.push_back(out);
        else { DeleteFileW(out.c_str()); res->failed = (int)files.size(); }
        if (!PostMessage(wnd, WM_CONV_DONE, 0, (LPARAM)res)) delete res;
    }).detach();
}

// ---------- tipos de arquivo da seleção ----------

enum { kSelImage = 1, kSelPdf = 2, kSelPsd = 4, kSelPalette = 8, kSelFont = 16 };

static UINT SelectionKinds(const std::vector<std::wstring>& files) {
    static const wchar_t* images[] = {L".jpg", L".jpeg", L".jfif", L".png", L".bmp", L".gif", L".tif", L".tiff", L".webp", L".heic", L".heif",
                                      L".avif", L".jxl", L".ico", L".jxr", L".wdp", L".dds"};
    UINT k = 0;
    for (auto& f : files) {
        std::wstring e = conv::ExtOf(f);
        if (e == L".pdf" || e == L".ai") k |= kSelPdf | kSelImage;
        else if (e == L".psd" || e == L".psb") k |= kSelPsd | kSelImage;
        else if (fmt::IsPaletteExt(e)) k |= kSelPalette;
        else if (fmt::IsFontExt(e)) k |= kSelFont;
        else if (fmt::Handles(e) || fmt::InList(e, images, ARRAYSIZE(images)) || cdrv::IsCdr(f)) k |= kSelImage;
    }
    return k;
}

// ---------- menu circular (segurar Alt) ----------

struct Slice { std::wstring label; const wchar_t* icon; std::function<void()> act; std::wstring exe; int slot = -1; }; // exe/slot: atalho de programa
struct Side { std::wstring name; std::vector<Slice> items; };
static std::vector<Side> g_sides;
static int g_side, g_ringHot = -2;   // -1 = centro (troca de lado), -2 = nada
static BYTE g_ringAlpha;
static double g_ringShownAt; // abertura: escala 0,92 -> 1 e fade (~180 ms)
static double g_ringHotAt;   // a fatia ativa acende em ~150 ms quando troca
static double g_ringCloseAt; static bool g_ringClosing; // fechar: fade + escala 1 -> 0,96 (~120 ms)
static float g_ringScale = 1;
static void ShowToast(const std::wstring& title, const std::wstring& text, DWORD hideAfterMs, int state);

// ---------- atalhos de programas (Alt sem nada selecionado) ----------
// 8 espaços; cada um guarda o caminho de um .exe em RingApp0..RingApp7 (HKCU\Software\DesignThumbs).
static const int kRingApps = 8;
static bool g_ringLaunch; // o menu aberto é o de atalhos
static std::wstring RingAppName(int i) { return L"RingApp" + std::to_wstring(i); }
static std::wstring ReadStr(const wchar_t* name, const wchar_t* def);
static void WriteStr(const wchar_t* name, const std::wstring& v);
static void DefineRingApp(int slot) {
    wchar_t file[MAX_PATH] = {};
    std::wstring filter = std::wstring(T(L"Programas (*.exe)", L"Programs (*.exe)", L"Programas (*.exe)")) + L'\0' + L"*.exe" + L'\0' + L'\0';
    OPENFILENAMEW of = {sizeof(of)};
    of.hwndOwner = g_wnd; of.lpstrFilter = filter.c_str(); of.lpstrFile = file; of.nMaxFile = MAX_PATH;
    of.lpstrTitle = T(L"Escolha o programa do atalho", L"Choose the program for the shortcut", L"Elige el programa del acceso");
    of.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_DONTADDTORECENT;
    wchar_t pf[MAX_PATH]; if (GetEnvironmentVariableW(L"ProgramFiles", pf, MAX_PATH)) of.lpstrInitialDir = pf;
    SetForegroundWindow(g_wnd);
    if (GetOpenFileNameW(&of)) WriteStr(RingAppName(slot).c_str(), file);
}
static void LaunchRingApp(const std::wstring& exe) {
    std::wstring dir = exe.substr(0, exe.find_last_of(L"\\/"));
    if ((INT_PTR)ShellExecuteW(nullptr, L"open", exe.c_str(), nullptr, dir.c_str(), SW_SHOWNORMAL) <= 32)
        ShowToast(T(L"Não deu para abrir o programa", L"Couldn't open the program", L"No se pudo abrir el programa"), exe, 6000, 2);
}
static void BuildLauncher() {
    g_sides.clear();
    Side s{T(L"Atalhos", L"Shortcuts", L"Accesos"), {}};
    for (int i = 0; i < kRingApps; ++i) {
        std::wstring exe = ReadStr(RingAppName(i).c_str(), L"");
        if (!exe.empty() && GetFileAttributesW(exe.c_str()) == INVALID_FILE_ATTRIBUTES) exe.clear(); // programa removido: volta a ficar livre
        Slice sl;
        sl.slot = i; sl.exe = exe; sl.icon = L"";
        if (exe.empty()) { sl.label = T(L"Clique para definir o atalho", L"Click to set the shortcut", L"Haz clic para definir el acceso"); sl.act = [i] { DefineRingApp(i); }; }
        else {
            size_t a = exe.find_last_of(L"\\/") + 1, b = exe.find_last_of(L'.');
            sl.label = exe.substr(a, b > a ? b - a : std::wstring::npos);
            sl.act = [exe] { LaunchRingApp(exe); };
        }
        s.items.push_back(sl);
    }
    g_sides.push_back(s);
}
// Ícone do programa como bitmap do Direct2D. O ícone extraído fica guardado (o menu redesenha a cada quadro da animação).
static ID2D1Bitmap* ExeIconBitmap(ID2D1RenderTarget* rt, const std::wstring& exe, int px) {
    static std::map<std::wstring, IWICBitmap*> cache; // por caminho + tamanho
    std::wstring key = exe + L"|" + std::to_wstring(px);
    IWICBitmap*& wb = cache[key];
    if (!wb) {
        HICON hi = nullptr;
        if (FAILED(SHDefExtractIconW(exe.c_str(), 0, 0, &hi, nullptr, (UINT)px)) || !hi) {
            SHFILEINFOW fi = {}; if (SHGetFileInfoW(exe.c_str(), 0, &fi, sizeof(fi), SHGFI_ICON | SHGFI_LARGEICON)) hi = fi.hIcon;
        }
        if (!hi) { cache.erase(key); return nullptr; }
        IWICImagingFactory* wic = nullptr; IWICBitmap* raw = nullptr; IWICFormatConverter* cv = nullptr;
        IWICBitmap* made = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&wic))) &&
            SUCCEEDED(wic->CreateBitmapFromHICON(hi, &raw)) && SUCCEEDED(wic->CreateFormatConverter(&cv)) &&
            SUCCEEDED(cv->Initialize(raw, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0, WICBitmapPaletteTypeCustom)))
            wic->CreateBitmapFromSource(cv, WICBitmapCacheOnLoad, &made);
        if (cv) cv->Release();
        if (raw) raw->Release();
        if (wic) wic->Release();
        DestroyIcon(hi);
        if (!made) { cache.erase(key); return nullptr; }
        cache[key] = made;
        return ExeIconBitmap(rt, exe, px);
    }
    ID2D1Bitmap* out = nullptr;
    rt->CreateBitmapFromWicBitmap(wb, nullptr, &out);
    return out;
}


static void OpenResizeDialog();
static void OpenPagesDialog();
static void OpenCropEditor();

static void BuildSides() {
    g_sides.clear();
    const std::vector<std::wstring>& files = g_convFiles;
    UINT k = SelectionKinds(files);
    auto job = [](jobs::Action a) { jobs::Job j = BaseJob(); j.action = a; return j; };
    auto run = [](jobs::Job j, std::wstring label) { return [j, label] { StartJob(g_convFiles, j, label); }; };

    { // Converter: formatos (só para imagens, paletas e fontes) e ZIP (qualquer arquivo)
        Side s{T(L"Converter", L"Convert", L"Convertir"), {}};
        if (k & (kSelImage | kSelPalette | kSelFont)) {
            static const ops::Format order[] = {ops::kPng, ops::kJpg, ops::kPdf, ops::kWebp, ops::kTiff, ops::kSvg, ops::kEps};
            bool allVector = !files.empty() && vec::Available(), allCdr = !files.empty();
            for (const auto& file : files) { allVector &= vec::IsInput(file); allCdr &= cdrv::IsCdr(file); }
            for (ops::Format f : order) {
                if (f == ops::kEps && !allVector) continue;            // EPS: motor Inkscape (Vizu Ultra)
                if (f == ops::kSvg && !allVector && !allCdr) continue; // SVG: CorelDRAW já sai sem o Inkscape
                jobs::Job j = BaseJob(); j.format = f;
                std::wstring name = ops::Name(f);
                const wchar_t* icon = f == ops::kPdf ? L"\uE8A5" : L"\uE91B";
                if (f == ops::kPdf && files.size() > 1) name += L" \u00D7" + std::to_wstring(files.size());
                s.items.push_back({name, icon, run(j, std::wstring(T(L"Convertendo para ", L"Converting to ", L"Convirtiendo a ")) + ops::Name(f))});
            }
        }
        bool allPdf = !files.empty(); // PPT só aparece quando a seleção é de PDFs
        for (const auto& file : files) allPdf &= conv::ExtOf(file) == L".pdf";
        bool allOffice = !files.empty(); // Word, Excel, PowerPoint -> PDF
        for (const auto& file : files) allOffice &= office::IsOfficeDoc(file);
        if (allOffice) s.items.push_back({files.size() > 1 ? L"PDF \u00D7" + std::to_wstring(files.size()) : std::wstring(L"PDF"), L"\uE8A5",
                                          run(job(jobs::kOfficePdf), T(L"Convertendo para PDF", L"Converting to PDF", L"Convirtiendo a PDF"))});
        if (allPdf) s.items.push_back({L"PPT", L"\uE786", run(job(jobs::kPdfPptx), T(L"Convertendo para PowerPoint", L"Converting to PowerPoint", L"Convirtiendo a PowerPoint"))});
        s.items.push_back({L"ZIP", L"\uE7B8", [] { StartZip(g_convFiles); }});
        g_sides.push_back(s);
    }
    if (k & kSelImage) {
        Side s{T(L"Ferramentas", L"Tools", L"Herramientas"), {}};
        s.items.push_back({T(L"Redimensionar", L"Resize", L"Redimensionar"), L"", [] { OpenResizeDialog(); }});
        if (k & ~kSelPdf) s.items.push_back({T(L"Recortar", L"Crop", L"Recortar"), L"", [] { OpenCropEditor(); }});
        jobs::Job j = job(jobs::kEditSame);
        j.edit.rotate = 90; j.suffix = T(L"(girado)", L"(rotated)", L"(girado)");
        s.items.push_back({T(L"Girar 90°", L"Rotate 90°", L"Girar 90°"), L"", run(j, T(L"Girando", L"Rotating", L"Girando"))});
        j = job(jobs::kEditSame); j.edit.flipH = true; j.suffix = T(L"(espelhado)", L"(mirrored)", L"(espejado)");
        s.items.push_back({T(L"Espelhar", L"Mirror", L"Espejar"), L"", run(j, T(L"Espelhando", L"Mirroring", L"Espejando"))});
        j = job(jobs::kEditSame); j.edit.gray = true; j.suffix = T(L"(cinza)", L"(grayscale)", L"(gris)");
        s.items.push_back({T(L"Tons de cinza", L"Grayscale", L"Escala de grises"), L"", run(j, T(L"Convertendo para cinza", L"Converting to grayscale", L"Convirtiendo a grises"))});
        j = job(jobs::kEditSame); j.suffix = T(L"(sem metadados)", L"(no metadata)", L"(sin metadatos)");
        s.items.push_back({T(L"Sem metadados", L"Strip metadata", L"Sin metadatos"), L"", run(j, T(L"Removendo metadados", L"Removing metadata", L"Quitando metadatos"))});
        g_sides.push_back(s);
    }
    if (k & kSelPdf) {
        Side s{L"PDF", {}};
        if (files.size() > 1) {
            jobs::Job j = BaseJob(); j.format = ops::kPdf;
            s.items.push_back({T(L"Juntar", L"Merge", L"Unir"), L"", run(j, T(L"Juntando PDFs", L"Merging PDFs", L"Uniendo PDFs"))});
        }
        s.items.push_back({T(L"Dividir", L"Split", L"Dividir"), L"", run(job(jobs::kPdfSplit), T(L"Dividindo PDF", L"Splitting PDF", L"Dividiendo PDF"))});
        s.items.push_back({T(L"Páginas…", L"Pages…", L"Páginas…"), L"", [] { OpenPagesDialog(); }});
        jobs::Job j = job(jobs::kPdfCompress); j.suffix = T(L"(comprimido)", L"(compressed)", L"(comprimido)");
        s.items.push_back({T(L"Comprimir", L"Compress", L"Comprimir"), L"", run(j, T(L"Comprimindo PDF", L"Compressing PDF", L"Comprimiendo PDF"))});
        g_sides.push_back(s);
    }
    if (k & (kSelPsd | kSelPalette | kSelFont)) {
        Side s{T(L"Extras", L"Extras", L"Extras"), {}};
        if (k & kSelPsd) {
            jobs::Job j = job(jobs::kPsdLayers); j.suffix = T(L"- camadas", L"- layers", L"- capas");
            s.items.push_back({T(L"Camadas", L"Layers", L"Capas"), L"", run(j, T(L"Exportando camadas", L"Exporting layers", L"Exportando capas"))});
        }
        if (k & kSelPalette) {
            jobs::Job j = job(jobs::kPaletteSheet); j.suffix = T(L"(folha)", L"(sheet)", L"(hoja)");
            s.items.push_back({T(L"Folha de cores", L"Color sheet", L"Hoja de colores"), L"", run(j, T(L"Gerando folha de cores", L"Building color sheet", L"Generando hoja de colores"))});
            s.items.push_back({L"HEX / CSS", L"", run(job(jobs::kPaletteText), T(L"Gerando lista de cores", L"Building color list", L"Generando lista de colores"))});
            s.items.push_back({L"ASE ⇄ ACO", L"", run(job(jobs::kPaletteSwap), T(L"Convertendo paleta", L"Converting palette", L"Convirtiendo paleta"))});
        }
        if (k & kSelFont) {
            jobs::Job j = job(jobs::kFontSheet); j.suffix = T(L"(amostra)", L"(specimen)", L"(muestra)");
            s.items.push_back({T(L"Folha da fonte", L"Font specimen", L"Muestra de fuente"), L"", run(j, T(L"Gerando amostra", L"Building specimen", L"Generando muestra"))});
        }
        g_sides.push_back(s);
    }
    if (g_side >= (int)g_sides.size()) g_side = 0;
}

// Geometria do anel (em pixels da janela).
static float RingS() { return 400 * g_ringScale; }
static float RingIn() { return 64 * g_ringScale; }
static float RingOut() { return 180 * g_ringScale; }

static int RingHit(POINT p) {
    float c = RingS() / 2, dx = p.x - c, dy = p.y - c, r = sqrtf(dx * dx + dy * dy);
    if (r < RingIn() - 4 * g_ringScale) return -1;
    if (r > RingOut() + 6 * g_ringScale || g_sides.empty()) return -2;
    size_t n = g_sides[g_side].items.size();
    if (!n) return -2;
    float step = 2 * 3.14159265f / n, a = atan2f(dy, dx) + 3.14159265f / 2 + step / 2; // 0 = item no topo
    while (a < 0) a += 2 * 3.14159265f;
    return (int)(a / step) % (int)n;
}



// Desenha o anel (lado e fatia atuais, tema atual) num bitmap S×S com transparência. Usado pela janela do Alt e pelo tutorial.
static HBITMAP RingBitmap() {
    if (g_sides.empty()) return nullptr;
    UINT S = (UINT)RingS();
    fmt::Canvas cv(S, S); // bitmap com transparência (janela "layered", sem moldura)
    if (!cv.rt) return nullptr;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    const ui::Theme& th = g_theme;
    float s = g_ringScale, c = S / 2.0f, rIn = RingIn(), rOut = RingOut();
    D2D1_POINT_2F C = D2D1::Point2F(c, c);
    { float t = (float)((ui::AnimMs() - g_ringShownAt) / 180.0), k = ui::EaseOut(t > 1 ? 1 : t), sc = ui::ReducedMotion() ? 1.0f : 0.92f + 0.08f * k;
      if (g_ringClosing) { float u = (float)((ui::AnimMs() - g_ringCloseAt) / 120.0); u = u > 1 ? 1 : u; sc = ui::ReducedMotion() ? 1.0f : 1 - 0.04f * ui::EaseInOut(u); }
      if (sc < 0.999f) rt->SetTransform(D2D1::Matrix3x2F::Scale(sc, sc, C)); }
    float hotK; { float t = (float)((ui::AnimMs() - g_ringHotAt) / 150.0); hotK = ui::EaseOut(t > 1 ? 1 : t); } // brilho que acompanha a troca de fatia
    ID2D1Factory* fac = nullptr; rt->GetFactory(&fac);
    ID2D1SolidColorBrush* br = nullptr;
    auto solid = [&](D2D1_COLOR_F col) { if (br) br->Release(); rt->CreateSolidColorBrush(col, &br); return br; };
    bool crispy = th.neon;
    bool classic = th.classic, winTheme = g_cfg.themeMode == ui::kThemeWindows;
    D2D1_COLOR_F orange = ui::Rgba(ui::NeonColor());

    // sombra suave
    if (!th.dark) for (int i = 12; i >= 1; --i) rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(c, c + 5 * s), rOut + i * 2.2f * s, rOut + i * 2.2f * s), solid(ui::Rgba(0x1E2232, 0.011f)));
    else for (int i = 5; i >= 1; --i) rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(c, c + 3 * s), rOut + i * 3.5f * s, rOut + i * 3.5f * s), solid(ui::Rgba(0x000000, th.dark ? 0.07f : 0.035f)));
    // Vidro líquido calculado pixel a pixel (idêntico em qualquer PC): base translúcida, brilho laranja que segue
    // o mouse, reflexo no alto, borda de luz e granulado fino.
    {
        // Disco esculpido (v9.4.2): Crispy (neon), Minimalista Escuro (sem luzes) e Minimalista Claro (porcelana).
        // Vincos/divisórias entre fatias, centro rebaixado e a fatia ativa em vidro com cantos arredondados.
        size_t cn = g_sides[g_side].items.size();
        float cstep = 2 * 3.14159265f / max<size_t>(1, cn), hotA0 = 0, hotA1 = 0;
        if (g_ringHot >= 0) { hotA0 = -3.14159265f / 2 - cstep / 2 + g_ringHot * cstep; hotA1 = hotA0 + cstep; }
        float well = classic ? rIn + 3.5f * s : rIn - 6 * s;   // raio do centro (Classic: 60/160 do disco, como no protótipo)
        UINT nc = ui::NeonColor();
        float nR = (float)(nc >> 16 & 255), nG = (float)(nc >> 8 & 255), nB = (float)(nc & 255);
        struct Style {
            float discA[3], discB[3], discAlpha, rim[3], rimA;
            bool ticks, creases, lines, wellLight;
            float lineA, plate[3], plateShadeA, plateShade[3], wellA[3], wellB[3], wellRim[3], wellRimA;
            float hot[3], hotIn, hotOut, edge[3], edgeA, halo[3], haloA;
        } st;
        if (crispy) st = {{30, 30, 33}, {5, 5, 6}, 0.98f, {140, 140, 150}, 0.6f, false, true, false, false, 0,
                          {20, 20, 22}, 0.55f, {0, 0, 0}, {28, 28, 30}, {2, 2, 3}, {70, 70, 74}, 0.5f,
                          {nR, nG, nB}, 0.95f, 0.10f, {nR + (255 - nR) * 0.3f, nG + (255 - nG) * 0.3f, nB + (255 - nB) * 0.3f}, 0.85f, {nR, nG, nB}, 0.20f};
        else if (classic) // Vizu Classic: Ardósia chapada, divisórias finas, fatia ativa laranja sólida
            st = {{74, 79, 87}, {74, 79, 87}, 1.0f, {92, 100, 114}, 0.0f, false, false, true, false, 1.0f,
                  {35, 39, 46}, 0.0f, {0, 0, 0}, {35, 39, 46}, {35, 39, 46}, {92, 100, 114}, 0.0f,
                  {255, 102, 51}, 1.0f, 1.0f, {0, 0, 0}, 0, {0, 0, 0}, 0};
        else if (g_cfg.themeMode == ui::kThemeDark || (winTheme && th.dark))
            st = {{30, 30, 33}, {5, 5, 6}, 0.98f, {160, 160, 168}, 0.45f, false, true, false, false, 0,
                  {20, 20, 22}, 0.55f, {0, 0, 0}, {28, 28, 30}, {2, 2, 3}, {70, 70, 74}, 0.5f,
                  {74, 79, 87}, 0.95f, 0.45f, {154, 161, 173}, 0.35f, {0, 0, 0}, 0}; // fatia ativa no grafite da Vizu
        else // Minimalista Claro
            st = {{251, 251, 252}, {220, 222, 227}, 1.0f, {255, 255, 255}, 1.0f, false, false, true, false, 0.22f,
                  {236, 238, 241}, 0.06f, {30, 34, 50}, {255, 255, 255}, {227, 229, 234}, {0, 0, 0}, 0.06f,
                  {255, 255, 255}, 1.0f, 0.55f, {0, 0, 0}, 0, {30, 34, 50}, 0.11f};
        if (winTheme) {
            UINT ac = ui::SystemAccent();
            float aR = (float)(ac >> 16 & 255), aG = (float)(ac >> 8 & 255), aB = (float)(ac & 255);
            st.hot[0] = aR; st.hot[1] = aG; st.hot[2] = aB;
            if (th.dark) { st.hotIn = 0.62f; st.hotOut = 0.14f; st.edge[0] = aR; st.edge[1] = aG; st.edge[2] = aB; st.edgeA = 0.45f; }
            else { st.hotIn = 0.34f; st.hotOut = 0.08f; st.halo[0] = aR; st.halo[1] = aG; st.halo[2] = aB; st.haloA = 0.14f; }
        }
        float lineCol[3] = {40, 44, 60};
        if (classic) { lineCol[0] = 92; lineCol[1] = 100; lineCol[2] = 114; }
        auto SculptPixel = [&](float dx, float dy, float r, float rO) -> UINT32 {
            float ang = atan2f(dy, dx);
            float t = max(0.0f, min(1.0f, 0.5f + 0.35f * (dy / rO) + 0.15f * (dx / rO)));
            float R = st.discA[0] + (st.discB[0] - st.discA[0]) * t, G = st.discA[1] + (st.discB[1] - st.discA[1]) * t, B = st.discA[2] + (st.discB[2] - st.discA[2]) * t, A = st.discAlpha;
            auto mix = [&](float cr, float cg, float cb, float a) { a = max(0.0f, min(1.0f, a)); R += (cr - R) * a; G += (cg - G) * a; B += (cb - B) * a; };
            auto mixv = [&](const float* c3, float a) { mix(c3[0], c3[1], c3[2], a); };
            float top = 0.5f - 0.5f * dy / max(r, 1.0f);
            float rim = fabsf(r - (rO - 1.0f * s));
            if (rim < 1.3f * s) mixv(st.rim, (1 - rim / (1.3f * s)) * st.rimA * (0.25f + 0.75f * top));
            float rel0 = fmodf(ang + 3.14159265f / 2 + cstep / 2 + 8 * 3.14159265f, cstep); // posição dentro da fatia
            if (st.ticks) { // régua: 72 marcas; as das divisões são maiores
                float tstep = 2 * 3.14159265f / 72, q = fmodf(rel0, tstep), da = min(q, tstep - q) * r;
                int idx = (int)floorf(rel0 / tstep + 0.5f);
                bool major = idx % max(1, 72 / (int)max<size_t>(1, cn)) == 0 && 72 % max<size_t>(1, cn) == 0;
                float r0 = rO - (major ? 13 : 9) * s, r1 = rO - 5 * s;
                if (r >= r0 && r <= r1 && da < 0.6f * s) mix(255, 255, 255, 0.16f * (1 - da / (0.6f * s)));
                if (g_ringHot >= 0) { // trecho aceso da fatia ativa
                    float a = ang; while (a < hotA0) a += 2 * 3.14159265f; while (a > hotA0 + 2 * 3.14159265f) a -= 2 * 3.14159265f;
                    if (a > hotA0 + 0.03f && a < hotA1 - 0.03f) {
                        float d = fabsf(r - (rO - 7 * s));
                        if (d < 0.9f * s) mix(nR, nG, nB, 0.95f);
                        else if (d < 4 * s) mix(nR, nG, nB, 0.35f * (1 - (d - 0.9f * s) / (3.1f * s)));
                    }
                }
            }
            if (cn > 1 && r > well) {
                float da = min(rel0, cstep - rel0) * r;
                int boundary = (int)floorf((ang + 3.14159265f / 2 + cstep / 2 + 8 * 3.14159265f) / cstep + 0.5f) % (int)cn;
                bool nearHot = g_ringHot >= 0 && (boundary == g_ringHot || boundary == (g_ringHot + 1) % (int)cn);
                if (st.creases) { // vinco afilado
                    float rel = (r - well) / ((rO - well) * 0.55f);
                    if (rel < 1) {
                        float w = (4.0f * s) * (1 - rel) + 0.6f * s;
                        float d = expf(-(da * da) / (w * w)) * (1 - rel * rel) * 0.75f;
                        R *= 1 - d; G *= 1 - d; B *= 1 - d;
                    }
                }
                if (st.lines && !nearHot) { // linha fina que some em direção à borda
                    float r0 = well + (classic ? 9 : 12) * s, r1 = rO - (classic ? 9 : 14) * s;
                    if (r > r0 && r < r1 && da < 0.7f * s) mix(lineCol[0], lineCol[1], lineCol[2], st.lineA * (classic ? 1.0f : 1 - (r - r0) / (r1 - r0)) * (1 - da / (0.7f * s)));
                }
            }
            // centro rebaixado
            if (!classic && r < well + 14 * s && r >= well) {
                float k = (r - well) / (14 * s);
                if (st.plateShadeA > 0) mixv(st.plateShade, st.plateShadeA * (1 - k));
                else { R *= 0.45f + 0.55f * k; G *= 0.45f + 0.55f * k; B *= 0.45f + 0.55f * k; }
            }
            if (r < well) {
                float inner = well - 10 * s;
                if (r >= inner) { R = st.plate[0]; G = st.plate[1]; B = st.plate[2]; }
                else {
                    float k = r / inner, kk = k * k * k;
                    for (int ch = 0; ch < 3; ++ch) { float v = st.wellA[ch] + (st.wellB[ch] - st.wellA[ch]) * kk; (ch == 0 ? R : ch == 1 ? G : B) = v; }
                }
                if (fabsf(r - inner) < 1.0f * s) mixv(st.wellRim, st.wellRimA);
                if (st.wellLight && g_ringHot >= 0 && r > inner - 16 * s) {
                    float am = (hotA0 + hotA1) / 2, cc = cosf(ang - am);
                    if (cc > 0) { float k = powf(cc, 5) * max(0.0f, 1 - fabsf(r - inner + 3 * s) / (13 * s)); mix(nR, nG, nB, k * 0.9f); }
                }
            }
            // fatia ativa
            if (g_ringHot >= 0) {
                float ri = well + (classic ? 3.5f : 16) * s, ro = rO - (st.ticks ? 18 : classic ? 3.5f : 12) * s, gap = (classic ? 1.2f : 4) * s, rad = (classic ? 3.5f : 11) * s;
                float a = ang; while (a < hotA0 - 3.14159265f) a += 2 * 3.14159265f; while (a > hotA0 + 3 * 3.14159265f) a -= 2 * 3.14159265f;
                float dA0 = r * sinf(a - hotA0) - gap, dA1 = r * sinf(hotA1 - a) - gap;
                if (cosf(a - (hotA0 + hotA1) / 2) < 0) dA0 = dA1 = -999;
                float ex = min(dA0, dA1), ey = min(r - ri, ro - r), dist;
                if (ex < rad && ey < rad && min(ex, ey) > -999) { float qx = rad - ex, qy = rad - ey; dist = (qx > 0 && qy > 0) ? rad - sqrtf(qx * qx + qy * qy) : min(ex, ey); }
                else dist = min(ex, ey);
                float hotCov = max(0.0f, min(1.0f, dist + 0.5f)); // borda da fatia suavizada (antes: corte seco em dist > 0, serrilhado)
                if (hotCov > 0) {
                    float R0 = R, G0 = G, B0 = B, A0 = A;
                    float tt = (r - ri) / (ro - ri);
                    float al = (st.hotOut + (st.hotIn - st.hotOut) * powf(max(0.0f, 1 - tt), 2.0f)) * hotK;
                    if (crispy) { R = R * (1 - al) + st.hot[0] * al; G = G * (1 - al) + st.hot[1] * al; B = B * (1 - al) + st.hot[2] * al; R *= 0.92f; G *= 0.92f; B *= 0.92f; }
                    else mixv(st.hot, al);
                    A = max(A, 0.99f);
                    if (st.edgeA > 0 && dist < 1.4f * s) mixv(st.edge, (1 - max(0.0f, dist) / (1.4f * s)) * st.edgeA);
                    R = R0 + (R - R0) * hotCov; G = G0 + (G - G0) * hotCov; B = B0 + (B - B0) * hotCov; A = A0 + (A - A0) * hotCov;
                }
                if (hotCov < 1 && st.haloA > 0 && dist > -16 * s && dist <= 0) {
                    float k = 1 + dist / (16 * s); mixv(st.halo, k * k * st.haloA);
                }
            }
            UINT32 hsh = ((UINT32)(dx + 1000) * 73856093u) ^ ((UINT32)(dy + 1000) * 19349663u); hsh ^= hsh >> 13; hsh *= 0x5bd1e995u; hsh ^= hsh >> 15;
            float nz = ((hsh & 255) / 255.0f - 0.5f) * (st.lines ? 2.5f : 5);
            R = max(0.0f, min(255.0f, R + nz)); G = max(0.0f, min(255.0f, G + nz)); B = max(0.0f, min(255.0f, B + nz));
            float cov = max(0.0f, min(1.0f, rO + 0.5f - r)); A *= cov;
            return (UINT32)(A * 255) << 24 | (UINT32)(R * A) << 16 | (UINT32)(G * A) << 8 | (UINT32)(B * A);
        };
        std::vector<UINT32> px((size_t)S * S, 0);
        for (UINT y = 0; y < S; ++y)
            for (UINT x = 0; x < S; ++x) {
                float dx = x + 0.5f - c, dy = y + 0.5f - c, r = sqrtf(dx * dx + dy * dy);
                if (r > rOut + 1) continue;
                px[(size_t)y * S + x] = SculptPixel(dx, dy, r, rOut);
            }
        ID2D1Bitmap* bg = nullptr;
        if (SUCCEEDED(rt->CreateBitmap(D2D1::SizeU(S, S), px.data(), S * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &bg))) {
            rt->DrawBitmap(bg, D2D1::RectF(0, 0, (float)S, (float)S));
            bg->Release();
        }
    }

    const Side& side = g_sides[g_side];
    size_t n = side.items.size();
    float step = 2 * 3.14159265f / max<size_t>(1, n);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    bool formats = g_side == 0 && side.name == T(L"Converter", L"Convert", L"Convertir");
    for (size_t i = 0; i < n; ++i) {
        float a0 = -3.14159265f / 2 - step / 2 + i * step, a1 = a0 + step, am = (a0 + a1) / 2;
        bool hot = (int)i == g_ringHot;
        float rm = (rIn + rOut) / 2 + 3 * s, cx = c + rm * cosf(am), cy = c + rm * sinf(am);
        D2D1_COLOR_F col = hot ? (classic ? ui::Rgba(0x000000) : th.dark ? ui::Rgba(0xFFFFFF) : ui::Rgba(0x1D1D1F))
                              : classic ? ui::Rgba(0xFFFFFF) : crispy ? ui::Rgba(0x6C6C73) : th.dark ? ui::Rgba(0x66666C) : ui::Rgba(0xBDBDC3);
        if (hot && crispy) // sombra escura atrás do nome, para separar do brilho
            for (int q = 8; q >= 1; --q) rt->FillEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy + 2 * s), (26 + q * 1.6f) * s, (14 + q * 1.2f) * s), solid(ui::Rgba(0x000000, 0.035f)));
        float bw = min(rm * step * 0.95f, 96 * s);
        if (formats) { // só o nome do formato
            const std::wstring& lab = side.items[i].label;
            D2D1_RECT_F lr = D2D1::RectF(cx - bw / 2, cy - 11 * s, cx + bw / 2, cy + 11 * s);
            p.TextSpaced(lab, lr, hot && !classic ? 15.5f : 13, col, classic ? DWRITE_FONT_WEIGHT_MEDIUM : hot ? DWRITE_FONT_WEIGHT_BOLD : DWRITE_FONT_WEIGHT_SEMI_BOLD, 0.08f); // letras espaçadas
        } else {
            if (side.items[i].slot >= 0) { // atalho de programa: ícone do .exe, ou o convite para definir
                const Slice& sl = side.items[i];
                if (sl.exe.empty()) {
                    p.Feather("M12 5v14M5 12h14", D2D1::RectF(cx - 10 * s, cy - 28 * s, cx + 10 * s, cy - 12 * s), 14 * s, col, 2); // +
                    IDWriteTextFormat* tf = p.Format(10, hot ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, nullptr, true);
                    ID2D1SolidColorBrush* tb = nullptr;
                    if (tf && SUCCEEDED(rt->CreateSolidColorBrush(col, &tb))) {
                        rt->DrawText(sl.label.c_str(), (UINT32)sl.label.size(), tf, D2D1::RectF(cx - bw / 2, cy - 8 * s, cx + bw / 2, cy + 28 * s), tb);
                        tb->Release();
                    }
                    if (tf) tf->Release();
                } else {
                    float ip = (hot ? 34.0f : 30.0f) * s;
                    if (ID2D1Bitmap* ib = ExeIconBitmap(rt, sl.exe, (int)(48 * s))) {
                        rt->DrawBitmap(ib, D2D1::RectF(cx - ip / 2, cy - ip / 2 - 8 * s, cx + ip / 2, cy + ip / 2 - 8 * s), 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
                        ib->Release();
                    }
                    p.Text(sl.label, D2D1::RectF(cx - bw / 2, cy + 10 * s, cx + bw / 2, cy + 26 * s), 10.5f, col, hot ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                continue;
            }
            p.Icon(side.items[i].icon, D2D1::RectF(cx - 20 * s, cy - 23 * s, cx + 20 * s, cy - 3 * s), 14, col);
            p.Text(side.items[i].label, D2D1::RectF(cx - bw / 2, cy, cx + bw / 2, cy + 18 * s), 11, col, hot ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
    // centro: lente de vidro com o nome do lado
    D2D1_ELLIPSE lens = D2D1::Ellipse(C, rIn - 8 * s, rIn - 8 * s);
    std::wstring cnt = g_ringLaunch ? std::wstring(T(L"Programas", L"Programs", L"Programas"))
                                    : std::to_wstring(g_convFiles.size()) + (g_convFiles.size() == 1 ? T(L" arquivo", L" file", L" archivo") : T(L" arquivos", L" files", L" archivos"));
    {
        D2D1_COLOR_F titleCol = crispy ? orange : th.dark ? ui::Rgba(0xFFFFFF) : ui::Rgba(0x1D1D1F), muted = classic ? ui::Rgba(0xBCC2CC) : th.dark ? ui::Rgba(0x8E8E95) : ui::Rgba(0x7A7A82);
        if (g_ringHot == -1 && !classic) {
            if (crispy) { rt->DrawEllipse(lens, solid(ui::Rgba(ui::NeonColor(), 0.9f)), 1.5f * s); rt->DrawEllipse(lens, solid(ui::Rgba(ui::NeonColor(), 0.25f)), 5 * s); }
            else rt->DrawEllipse(lens, solid(th.dark ? ui::Rgba(0xFFFFFF, 0.35f) : ui::Rgba(0x000000, 0.18f)), 1.2f * s);
        }
        if (classic) { // protótipo 3.2: nome do lado, quantidade de arquivos e pontinhos dos lados
            if (g_ringHot == -1) rt->DrawEllipse(D2D1::Ellipse(C, rIn + 2 * s, rIn + 2 * s), solid(ui::Rgba(0xFF6633)), 1.5f * s);
            p.Text(side.name, D2D1::RectF(c - rIn, c - 22 * s, c + rIn, c - 2 * s), 15.5f, ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
            p.Text(cnt, D2D1::RectF(c - rIn, c + 1 * s, c + rIn, c + 17 * s), 12, ui::Rgba(0xBCC2CC), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
            size_t ns = g_sides.size();
            float dw = 6.5f * s, dl = 16 * s, gapd = 4.5f * s, total = (ns - 1) * dw + dl + (ns - 1) * gapd, x = c - total / 2;
            for (size_t i = 0; ns > 1 && i < ns; ++i) {
                float w2 = (int)i == g_side ? dl : dw;
                rt->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(x, c + 26 * s, x + w2, c + 29.5f * s), 1.7f * s, 1.7f * s), solid(ui::Rgba((int)i == g_side ? 0xFF6633 : 0x5C6472)));
                x += w2 + gapd;
            }
        } else {
        std::wstring up; for (wchar_t ch : cnt) up += (wchar_t)towupper(ch);
        p.Text(up, D2D1::RectF(c - rIn, c - 26 * s, c + rIn, c - 14 * s), 8.5f, muted, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
        p.Text(side.name, D2D1::RectF(c - rIn, c - 14 * s, c + rIn, c + 6 * s), 15, titleCol, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
        if (g_sides.size() > 1) {
            auto shortName = [](std::wstring n) { return n.size() > 7 ? n.substr(0, 6) + L"." : n; };
            size_t ns = g_sides.size();
            std::wstring nb = L"\u2039 " + shortName(g_sides[(g_side + ns - 1) % ns].name) + L" \u00B7 " + shortName(g_sides[(g_side + 1) % ns].name) + L" \u203A";
            p.Text(nb, D2D1::RectF(c - rIn, c + 6 * s, c + rIn, c + 18 * s), 8.5f, muted, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
            float dw = 6 * s, dl = 14 * s, gapd = 4 * s, total = (ns - 1) * dw + dl + (ns - 1) * gapd, x = c - total / 2;
            for (size_t i = 0; i < ns; ++i) {
                float w2 = (int)i == g_side ? dl : dw;
                rt->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(x, c + 24 * s, x + w2, c + 27 * s), 1.5f * s, 1.5f * s),
                                         solid((int)i == g_side ? (crispy ? orange : classic ? ui::Rgba(0xFF6633) : winTheme ? th.accent : th.dark ? ui::Rgba(0x9AA1AD) : ui::Rgba(0x1D1D1F)) : (th.dark ? ui::Rgba(0xFFFFFF, 0.18f) : ui::Rgba(0x000000, 0.14f))));
                x += w2 + gapd;
            }
        }
        }
    }
    if (br) br->Release();
    fac->Release();
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp))) return nullptr;
    return bmp;
}

static void RenderRing() {
    if (!g_altWnd || g_sides.empty()) return;
    UINT S = (UINT)RingS();
    HBITMAP bmp = RingBitmap();
    if (!bmp) return;
    RECT wr; GetWindowRect(g_altWnd, &wr);
    HDC screen = GetDC(nullptr), mem = CreateCompatibleDC(screen);
    HGDIOBJ old = SelectObject(mem, bmp);
    POINT pos = {wr.left, wr.top}, zero = {0, 0};
    SIZE size = {(LONG)S, (LONG)S};
    BLENDFUNCTION bf = {AC_SRC_OVER, 0, g_ringAlpha, AC_SRC_ALPHA};
    UpdateLayeredWindow(g_altWnd, screen, &pos, &size, mem, &zero, 0, &bf, ULW_ALPHA);
    SelectObject(mem, old);
    DeleteDC(mem); ReleaseDC(nullptr, screen);
    DeleteObject(bmp);
}

static void HideAltPopup() {
    g_ringHot = -2;
    if (!g_altWnd || !IsWindowVisible(g_altWnd) || g_ringClosing) return;
    g_ringClosing = true; g_ringCloseAt = ui::AnimMs(); // some com fade + leve escala; a janela é escondida no fim
    KillTimer(g_altWnd, 1); KillTimer(g_altWnd, 2);
    SetTimer(g_altWnd, 3, 16, nullptr);
}

static void ShowAltPopup() {
    SyncSelectionOrder(g_defView);
    g_convFiles = g_selOrder;
    g_ringLaunch = g_convFiles.empty(); // nada selecionado: atalhos de programas
    if (g_ringLaunch) { g_side = 0; BuildLauncher(); }
    else BuildSides();
    { wchar_t b[160]; swprintf(b, 160, L"alt: %zu arquivo(s) selecionado(s), menu de %ls com %zu lado(s)", g_convFiles.size(), g_ringLaunch ? L"atalhos" : L"converter", g_sides.size()); KeyLog(b); }
    if (g_sides.empty()) return;
    POINT pt; GetCursorPos(&pt);
    g_ringScale = GetDpiForWindow(g_defView) / 96.0f;
    int S = (int)RingS();
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mi);
    int x = max((int)mi.rcWork.left, min((int)mi.rcWork.right - S, (int)pt.x - S / 2));
    int y = max((int)mi.rcWork.top, min((int)mi.rcWork.bottom - S, (int)pt.y - S / 2));
    g_ringHot = -2;
    g_ringAlpha = 0; g_ringShownAt = ui::AnimMs(); g_ringHotAt = 0; g_ringClosing = false; KillTimer(g_altWnd, 3);
    SetWindowPos(g_altWnd, HWND_TOPMOST, x, y, S, S, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    RenderRing();
    SetTimer(g_altWnd, 1, 15, nullptr); // aparece suavemente
}

static LRESULT CALLBACK AltProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_NCHITTEST: { // fora do disco, os cliques passam para o que está atrás
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(h, &p);
        return RingHit(p) == -2 ? HTTRANSPARENT : HTCLIENT;
    }
    case WM_TIMER:
        if (wp == 2) { RenderRing(); if (ui::AnimMs() - g_ringHotAt > 160) KillTimer(h, 2); return 0; } // troca de fatia
        if (wp == 3) { // fechando
            float u = (float)((ui::AnimMs() - g_ringCloseAt) / 120.0);
            if (u >= 1) { KillTimer(h, 3); g_ringClosing = false; ShowWindow(h, SW_HIDE); return 0; }
            g_ringAlpha = (BYTE)(255 * (1 - u)); RenderRing(); return 0;
        }
        { float t = (float)((ui::AnimMs() - g_ringShownAt) / (ui::ReducedMotion() ? 150.0 : 180.0)); g_ringAlpha = (BYTE)(255 * ui::EaseOut(t > 1 ? 1 : t)); }
        RenderRing();
        if (g_ringAlpha == 255) KillTimer(h, 1);
        return 0;
    case WM_MOUSEMOVE: {
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        int hot = RingHit(p);
        if (hot != g_ringHot && !g_ringClosing) { g_ringHot = hot; g_ringHotAt = ui::AnimMs(); RenderRing(); SetTimer(h, 2, 16, nullptr); } // a fatia nova acende em ~150 ms
        TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0};
        TrackMouseEvent(&tme);
        return 0;
    }
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, g_ringHot >= -1 ? IDC_HAND : IDC_ARROW)); return TRUE;
    case WM_MOUSEWHEEL: // roda do mouse: troca de lado
        if (g_sides.size() > 1) {
            int n = (int)g_sides.size();
            g_side = (g_side + (GET_WHEEL_DELTA_WPARAM(wp) < 0 ? 1 : n - 1)) % n;
            g_ringHot = -2;
            RenderRing();
        }
        return 0;
    case WM_MOUSELEAVE:
        g_ringHot = -2;
        if (GetAsyncKeyState(VK_MENU) >= 0) HideAltPopup(); // soltou o Alt e saiu de cima: some
        else RenderRing();
        return 0;
    case WM_LBUTTONUP: {
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        int hit = RingHit(p);
        if (hit == -1 && g_sides.size() > 1) { g_side = (g_side + 1) % (int)g_sides.size(); RenderRing(); return 0; }
        if (hit >= 0 && hit < (int)g_sides[g_side].items.size()) {
            auto act = g_sides[g_side].items[hit].act;
            HideAltPopup();
            act();
        }
        return 0;
    }
    case WM_RBUTTONUP: { // atalhos: botão direito num espaço já definido troca o programa
        POINT p = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        int hit = RingHit(p);
        bool redefine = g_ringLaunch && hit >= 0 && !g_sides.empty() && hit < (int)g_sides[0].items.size();
        HideAltPopup();
        if (redefine) DefineRingApp(hit);
        return 0;
    }
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// ---------- diálogos: redimensionar e páginas ----------

static HWND g_dlgWnd, g_dlgEdit;
static int g_dlgMode;                 // 0 redimensionar, 1 páginas
static int g_dlgFormat;               // redimensionar: 0 manter, 1 JPG, 2 PNG, 3 WEBP
static int g_dlgHot;
static std::vector<std::pair<int, D2D1_RECT_F>> g_dlgHits;
static ui::Surface g_dlgSurf;
static HBRUSH g_dlgEditBrush;
static HFONT g_dlgFont;
static const UINT kResizeChoices[] = {25, 50, 75, 1080, 1600, 1920, 2048, 3840}; // até 100: porcentagem; acima: maior lado em px

static void CloseDialog() { if (g_dlgWnd) DestroyWindow(g_dlgWnd); }

static void DialogAction(int id) {
    if (id == 1) { CloseDialog(); return; }                                 // cancelar
    if (id >= 10 && id < 14) { g_dlgFormat = id - 10; InvalidateRect(g_dlgWnd, nullptr, FALSE); return; }
    jobs::Job j = BaseJob();
    if (g_dlgMode == 0 && id >= 20 && id < 20 + (int)ARRAYSIZE(kResizeChoices)) {
        UINT v = kResizeChoices[id - 20];
        if (v <= 100) { j.edit.scalePct = v; j.suffix = L"(" + std::to_wstring(v) + L"%)"; }
        else { j.edit.maxW = j.edit.maxH = v; j.suffix = L"(" + std::to_wstring(v) + L"px)"; }
        static const ops::Format fmts[] = {ops::kPng, ops::kJpg, ops::kPng, ops::kWebp};
        if (g_dlgFormat == 0) j.action = jobs::kEditSame; else j.format = fmts[g_dlgFormat];
        CloseDialog();
        StartJob(g_convFiles, j, T(L"Redimensionando", L"Resizing", L"Redimensionando"));
        return;
    }
    if (g_dlgMode == 1 && id == 2) { // extrair páginas
        wchar_t buf[256] = {};
        GetWindowTextW(g_dlgEdit, buf, 256);
        j.action = jobs::kPdfExtract;
        j.pages = buf;
        j.suffix = std::wstring(L"(p") + buf + L")";
        for (auto& c : j.suffix) if (c == L',' || c == L' ') c = c == L',' ? L'_' : c;
        CloseDialog();
        StartJob(g_convFiles, j, T(L"Extraindo páginas", L"Extracting pages", L"Extrayendo páginas"));
    }
}

static void PaintDialog(HWND h) {
    g_dlgSurf.hwnd = h;
    if (!g_dlgSurf.Begin(g_d2d)) return;
    float s = WndScale(h);
    ID2D1RenderTarget* rt = g_dlgSurf.rt;
    D2D1_SIZE_F sz = rt->GetSize();
    const ui::Theme& th = g_theme;
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    rt->Clear(th.tint);
    ui::Painter p(rt, g_dw, th, tk, s);
    g_dlgHits.clear();
    auto hit = [&](int id, D2D1_RECT_F r) { g_dlgHits.push_back({id, r}); return g_dlgHot == id; };
    float x = 24 * s, w = sz.width - 48 * s, y = 22 * s;
    std::wstring title = g_dlgMode == 0 ? T(L"Redimensionar", L"Resize", L"Redimensionar") : T(L"Extrair páginas", L"Extract pages", L"Extraer páginas");
    p.Text(title, D2D1::RectF(x, y, x + w, y + 28 * s), 18, th.text, DWRITE_FONT_WEIGHT_BOLD);
    std::wstring sub = std::to_wstring(g_convFiles.size()) + (g_convFiles.size() == 1 ? T(L" arquivo", L" file", L" archivo") : T(L" arquivos", L" files", L" archivos"));
    p.Text(sub, D2D1::RectF(x, y + 28 * s, x + w, y + 46 * s), 12, th.text2);
    y += 62 * s;
    if (g_dlgMode == 0) {
        float bw = (w - 3 * 8 * s) / 4, bh = 38 * s;
        for (int i = 0; i < (int)ARRAYSIZE(kResizeChoices); ++i) {
            UINT v = kResizeChoices[i];
            D2D1_RECT_F r = D2D1::RectF(x + (i % 4) * (bw + 8 * s), y + (i / 4) * (bh + 8 * s), x + (i % 4) * (bw + 8 * s) + bw, y + (i / 4) * (bh + 8 * s) + bh);
            p.Pill(r, std::to_wstring(v) + (v <= 100 ? L"%" : L" px"), hit(20 + i, r));
        }
        y += 2 * (bh + 8 * s) + 10 * s;
        p.Text(T(L"Formato", L"Format", L"Formato"), D2D1::RectF(x, y, x + 120 * s, y + 32 * s), 13, th.text);
        D2D1_RECT_F seg = D2D1::RectF(x + w - 280 * s, y, x + w, y + 32 * s), parts[4];
        std::wstring l[4] = {T(L"Manter", L"Keep", L"Mantener"), L"JPG", L"PNG", L"WEBP"};
        p.Segmented(seg, l, 4, g_dlgFormat, g_dlgHot >= 10 && g_dlgHot < 14 ? g_dlgHot - 10 : -1, parts);
        for (int i = 0; i < 4; ++i) hit(10 + i, parts[i]);
        y += 48 * s;
        p.Text(T(L"Porcentagem reduz/amplia; px limita o maior lado.", L"Percent scales; px limits the longest side.", L"Porcentaje escala; px limita el lado mayor."),
               D2D1::RectF(x, y, x + w, y + 18 * s), 11, th.text2);
    } else {
        p.Text(T(L"Exemplos: 1-3   ·   2, 5, 9   ·   4-", L"Examples: 1-3   ·   2, 5, 9   ·   4-", L"Ejemplos: 1-3   ·   2, 5, 9   ·   4-"), D2D1::RectF(x, y, x + w, y + 20 * s), 12, th.text2);
        y += 28 * s;
        D2D1_RECT_F box = D2D1::RectF(x, y, x + w - 130 * s, y + 36 * s);
        p.Fill(box, 10 * s, th.dark ? ui::Rgba(0x2C2C2E) : ui::Rgba(0xFFFFFF));
        p.Stroke(box, 10 * s, th.stroke);
        if (g_dlgEdit) SetWindowPos(g_dlgEdit, nullptr, (int)(box.left + 12 * s), (int)(box.top + 8 * s), (int)(box.right - box.left - 24 * s), (int)(20 * s), SWP_NOZORDER | SWP_NOACTIVATE);
        D2D1_RECT_F go = D2D1::RectF(x + w - 120 * s, y, x + w, y + 36 * s);
        p.Pill(go, T(L"Extrair", L"Extract", L"Extraer"), hit(2, go), true);
    }
    D2D1_RECT_F cancel = D2D1::RectF(sz.width - 24 * s - 110 * s, sz.height - 52 * s, sz.width - 24 * s, sz.height - 18 * s);
    p.Pill(cancel, T(L"Cancelar", L"Cancel", L"Cancelar"), hit(1, cancel));
    p.Stroke(D2D1::RectF(0, 0, sz.width, sz.height), 8 * s, th.stroke);
    g_dlgSurf.End();
}

static LRESULT CALLBACK DialogProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_NCHITTEST: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(h, &pt);
        for (auto& e : g_dlgHits) if (ui::Hit(e.second, pt)) return HTCLIENT;
        return pt.y < 70 * WndScale(h) ? HTCAPTION : HTCLIENT;
    }
    case WM_MOUSEMOVE: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        int hot = 0;
        for (auto& e : g_dlgHits) if (ui::Hit(e.second, pt)) hot = e.first;
        if (hot != g_dlgHot) { g_dlgHot = hot; InvalidateRect(h, nullptr, FALSE); }
        TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0};
        TrackMouseEvent(&tme);
        return 0;
    }
    case WM_MOUSELEAVE: if (g_dlgHot) { g_dlgHot = 0; InvalidateRect(h, nullptr, FALSE); } return 0;
    case WM_SETCURSOR: if (LOWORD(lp) == HTCLIENT) { SetCursor(LoadCursor(nullptr, g_dlgHot ? IDC_HAND : IDC_ARROW)); return TRUE; } break;
    case WM_LBUTTONUP: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        for (auto& e : g_dlgHits) if (ui::Hit(e.second, pt)) { DialogAction(e.first); break; }
        return 0;
    }
    case WM_CTLCOLOREDIT: {
        HDC dc = (HDC)wp;
        COLORREF bg = g_theme.dark ? RGB(0x2C, 0x2C, 0x2E) : RGB(255, 255, 255);
        SetBkColor(dc, bg);
        SetTextColor(dc, g_theme.dark ? RGB(245, 245, 245) : RGB(29, 29, 31));
        if (!g_dlgEditBrush) g_dlgEditBrush = CreateSolidBrush(bg);
        return (LRESULT)g_dlgEditBrush;
    }
    case WM_KEYDOWN: if (wp == VK_ESCAPE) CloseDialog(); return 0;
    case WM_SIZE: g_dlgSurf.Resize(LOWORD(lp), HIWORD(lp)); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(h, &ps); PaintDialog(h); EndPaint(h, &ps); return 0; }
    case WM_DESTROY:
        g_dlgSurf.Release(); g_dlgHits.clear(); g_dlgWnd = g_dlgEdit = nullptr;
        if (g_dlgEditBrush) { DeleteObject(g_dlgEditBrush); g_dlgEditBrush = nullptr; }
        if (g_dlgFont) { DeleteObject(g_dlgFont); g_dlgFont = nullptr; }
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void OpenDialog(int mode) {
    CloseDialog();
    g_dlgMode = mode; g_dlgHot = 0; g_dlgFormat = 0;
    POINT pt; GetCursorPos(&pt);
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mi);
    float s = g_defView ? GetDpiForWindow(g_defView) / 96.0f : 1;
    int w = (int)(460 * s), h = (int)((mode == 0 ? 330 : 230) * s);
    int x = max((int)mi.rcWork.left, min((int)mi.rcWork.right - w, (int)pt.x - w / 2));
    int y = max((int)mi.rcWork.top, min((int)mi.rcWork.bottom - h, (int)pt.y - h / 2));
    g_dlgWnd = CreateWindowExW(WS_EX_TOPMOST, L"VizuDialog", L"Vizu", WS_POPUP, x, y, w, h, nullptr, nullptr, g_inst, nullptr);
    ui::EnableGlass(g_dlgWnd, g_theme.dark);
    if (mode == 1) {
        g_dlgEdit = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL, 0, 0, 10, 10, g_dlgWnd, nullptr, g_inst, nullptr);
        g_dlgFont = CreateFontW(-(int)(14 * s), 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, L"Segoe UI");
        SendMessageW(g_dlgEdit, WM_SETFONT, (WPARAM)g_dlgFont, TRUE);
        SetWindowTextW(g_dlgEdit, L"");
    }
    ShowWindow(g_dlgWnd, SW_SHOW);
    SetForegroundWindow(g_dlgWnd);
    if (g_dlgEdit) { SetFocus(g_dlgEdit); SendMessageW(g_dlgEdit, EM_SETSEL, 0, -1); }
}

static void OpenResizeDialog() { OpenDialog(0); }
static void OpenPagesDialog() { OpenDialog(1); }

// ---------- editor de recorte (uma imagem por vez) ----------

static HWND g_cropWnd;
static ui::Surface g_cropSurf;
static ID2D1Bitmap* g_cropGpu;
static HBITMAP g_cropBmp;
static size_t g_cropIndex;
static std::vector<std::pair<std::wstring, ops::Edit>> g_cropDone;
static D2D1_RECT_F g_cropRect = {0.1f, 0.1f, 0.9f, 0.9f}; // normalizado
static int g_cropAspect;   // 0 livre, 1 1:1, 2 4:5, 3 3:2, 4 16:9, 5 9:16
static int g_cropDrag;     // 0 nada, 1 mover, 2..5 cantos
static POINT g_cropFrom;
static D2D1_RECT_F g_cropStart, g_cropImg;
static int g_cropHot;
static std::vector<std::pair<int, D2D1_RECT_F>> g_cropHits;
static const float kAspects[] = {0, 1, 4.0f / 5, 3.0f / 2, 16.0f / 9, 9.0f / 16};

static void CropApplyAspect(bool fromTopLeft) {
    if (!g_cropAspect || !g_cropBmp) return;
    float iw = g_cropImg.right - g_cropImg.left, ih = g_cropImg.bottom - g_cropImg.top;
    float a = kAspects[g_cropAspect] * ih / iw; // proporção em coordenadas normalizadas
    D2D1_RECT_F& r = g_cropRect;
    float w = r.right - r.left, h = r.bottom - r.top;
    if (w / h > a) w = h * a; else h = w / a;
    if (fromTopLeft) { r.right = r.left + w; r.bottom = r.top + h; }
    else { float cx = (r.left + r.right) / 2, cy = (r.top + r.bottom) / 2; r = D2D1::RectF(cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2); }
    if (r.left < 0) { r.right -= r.left; r.left = 0; }
    if (r.top < 0) { r.bottom -= r.top; r.top = 0; }
    if (r.right > 1) { r.left -= r.right - 1; r.right = 1; }
    if (r.bottom > 1) { r.top -= r.bottom - 1; r.bottom = 1; }
}

static bool CropLoad() {
    SafeRelease(g_cropGpu);
    if (g_cropBmp) { DeleteObject(g_cropBmp); g_cropBmp = nullptr; }
    while (g_cropIndex < g_convFiles.size()) {
        bool alpha; int pages;
        if (conv::RenderFile(g_convFiles[g_cropIndex], 2048, 0, &g_cropBmp, &alpha, &pages)) break;
        ++g_cropIndex;
    }
    g_cropRect = D2D1::RectF(0.1f, 0.1f, 0.9f, 0.9f);
    if (g_cropWnd) InvalidateRect(g_cropWnd, nullptr, FALSE);
    return g_cropBmp != nullptr;
}

static void CropNext(bool apply) {
    if (apply) {
        ops::Edit e;
        e.crop = true;
        e.cx0 = max(0.0f, g_cropRect.left); e.cy0 = max(0.0f, g_cropRect.top); e.cx1 = min(1.0f, g_cropRect.right); e.cy1 = min(1.0f, g_cropRect.bottom);
        g_cropDone.push_back({g_convFiles[g_cropIndex], e});
    }
    ++g_cropIndex;
    if (g_cropIndex < g_convFiles.size() && CropLoad()) { CropApplyAspect(false); return; }
    // terminou: executa os recortes, cada arquivo com o seu
    std::vector<Batch> batches;
    for (auto& d : g_cropDone) {
        jobs::Job j = BaseJob();
        j.action = jobs::kEditSame; j.edit = d.second; j.suffix = T(L"(recorte)", L"(cropped)", L"(recorte)");
        batches.push_back({{d.first}, j});
    }
    DestroyWindow(g_cropWnd);
    if (!batches.empty()) StartBatches(batches, T(L"Recortando", L"Cropping", L"Recortando"));
}

static void PaintCrop(HWND h) {
    g_cropSurf.hwnd = h;
    if (!g_cropSurf.Begin(g_d2d)) return;
    float s = WndScale(h);
    ID2D1RenderTarget* rt = g_cropSurf.rt;
    D2D1_SIZE_F sz = rt->GetSize();
    const ui::Theme& th = g_theme;
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    rt->Clear(th.tint);
    ui::Painter p(rt, g_dw, th, tk, s);
    g_cropHits.clear();
    auto hit = [&](int id, D2D1_RECT_F r) { g_cropHits.push_back({id, r}); return g_cropHot == id; };
    std::wstring title = std::wstring(T(L"Recortar", L"Crop", L"Recortar")) + L"  ·  " + PathFindFileNameW(g_convFiles[min(g_cropIndex, g_convFiles.size() - 1)].c_str());
    p.Text(title, D2D1::RectF(20 * s, 12 * s, sz.width - 140 * s, 40 * s), 14, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    p.Text(std::to_wstring(g_cropIndex + 1) + L" / " + std::to_wstring(g_convFiles.size()), D2D1::RectF(sz.width - 140 * s, 12 * s, sz.width - 20 * s, 40 * s), 12, th.text2,
           DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    if (g_cropBmp && !g_cropGpu) {
        BYTE* px; UINT w, hh;
        if (ops::Pixels(g_cropBmp, &px, &w, &hh))
            rt->CreateBitmap(D2D1::SizeU(w, hh), px, w * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &g_cropGpu);
    }
    D2D1_RECT_F area = D2D1::RectF(20 * s, 52 * s, sz.width - 20 * s, sz.height - 70 * s);
    if (g_cropGpu) {
        D2D1_SIZE_F bs = g_cropGpu->GetSize();
        float k = min((area.right - area.left) / bs.width, (area.bottom - area.top) / bs.height);
        float w = bs.width * k, hh = bs.height * k, cx = (area.left + area.right) / 2, cy = (area.top + area.bottom) / 2;
        g_cropImg = D2D1::RectF(cx - w / 2, cy - hh / 2, cx + w / 2, cy + hh / 2);
        rt->DrawBitmap(g_cropGpu, g_cropImg, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        D2D1_RECT_F c = D2D1::RectF(g_cropImg.left + g_cropRect.left * w, g_cropImg.top + g_cropRect.top * hh, g_cropImg.left + g_cropRect.right * w, g_cropImg.top + g_cropRect.bottom * hh);
        ID2D1SolidColorBrush* dim = nullptr; rt->CreateSolidColorBrush(ui::Rgba(0x000000, 0.55f), &dim);
        rt->FillRectangle(D2D1::RectF(g_cropImg.left, g_cropImg.top, g_cropImg.right, c.top), dim);
        rt->FillRectangle(D2D1::RectF(g_cropImg.left, c.bottom, g_cropImg.right, g_cropImg.bottom), dim);
        rt->FillRectangle(D2D1::RectF(g_cropImg.left, c.top, c.left, c.bottom), dim);
        rt->FillRectangle(D2D1::RectF(c.right, c.top, g_cropImg.right, c.bottom), dim);
        dim->Release();
        ID2D1SolidColorBrush* white = nullptr; rt->CreateSolidColorBrush(ui::Rgba(0xFFFFFF, 0.95f), &white);
        rt->DrawRectangle(c, white, 1.5f * s);
        white->SetOpacity(0.35f); // regra dos terços
        for (int i = 1; i < 3; ++i) {
            rt->DrawLine(D2D1::Point2F(c.left + (c.right - c.left) * i / 3, c.top), D2D1::Point2F(c.left + (c.right - c.left) * i / 3, c.bottom), white, 1);
            rt->DrawLine(D2D1::Point2F(c.left, c.top + (c.bottom - c.top) * i / 3), D2D1::Point2F(c.right, c.top + (c.bottom - c.top) * i / 3), white, 1);
        }
        white->SetOpacity(1);
        float hs = 7 * s;
        for (D2D1_POINT_2F q : {D2D1::Point2F(c.left, c.top), D2D1::Point2F(c.right, c.top), D2D1::Point2F(c.left, c.bottom), D2D1::Point2F(c.right, c.bottom)})
            rt->FillEllipse(D2D1::Ellipse(q, hs, hs), white);
        white->Release();
    }
    float by = sz.height - 52 * s;
    D2D1_RECT_F seg = D2D1::RectF(20 * s, by, 20 * s + 380 * s, by + 34 * s), parts[6];
    std::wstring l[6] = {T(L"Livre", L"Free", L"Libre"), L"1:1", L"4:5", L"3:2", L"16:9", L"9:16"};
    p.Segmented(seg, l, 6, g_cropAspect, g_cropHot >= 10 && g_cropHot < 16 ? g_cropHot - 10 : -1, parts);
    for (int i = 0; i < 6; ++i) hit(10 + i, parts[i]);
    D2D1_RECT_F ok = D2D1::RectF(sz.width - 20 * s - 120 * s, by, sz.width - 20 * s, by + 34 * s);
    D2D1_RECT_F skip = D2D1::RectF(ok.left - 10 * s - 100 * s, by, ok.left - 10 * s, by + 34 * s);
    p.Pill(ok, T(L"Aplicar", L"Apply", L"Aplicar"), hit(2, ok), true);
    p.Pill(skip, T(L"Pular", L"Skip", L"Omitir"), hit(3, skip));
    p.Stroke(D2D1::RectF(0, 0, sz.width, sz.height), 8 * s, th.stroke);
    if (!g_cropSurf.End()) SafeRelease(g_cropGpu);
}

static int CropGrab(POINT pt) {
    float w = g_cropImg.right - g_cropImg.left, h = g_cropImg.bottom - g_cropImg.top, tol = 14;
    float l = g_cropImg.left + g_cropRect.left * w, t = g_cropImg.top + g_cropRect.top * h, r = g_cropImg.left + g_cropRect.right * w, b = g_cropImg.top + g_cropRect.bottom * h;
    auto near_ = [&](float x, float y) { return fabsf(pt.x - x) < tol && fabsf(pt.y - y) < tol; };
    if (near_(l, t)) return 2; if (near_(r, t)) return 3; if (near_(l, b)) return 4; if (near_(r, b)) return 5;
    if (pt.x > l && pt.x < r && pt.y > t && pt.y < b) return 1;
    return 0;
}

static LRESULT CALLBACK CropProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_NCHITTEST: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(h, &pt);
        return pt.y < 46 * WndScale(h) ? HTCAPTION : HTCLIENT;
    }
    case WM_LBUTTONDOWN: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        for (auto& e : g_cropHits) if (ui::Hit(e.second, pt)) return 0;
        g_cropDrag = CropGrab(pt);
        g_cropFrom = pt; g_cropStart = g_cropRect;
        if (g_cropDrag) SetCapture(h);
        return 0;
    }
    case WM_MOUSEMOVE: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        if (g_cropDrag) {
            float w = g_cropImg.right - g_cropImg.left, hh = g_cropImg.bottom - g_cropImg.top;
            float dx = (pt.x - g_cropFrom.x) / w, dy = (pt.y - g_cropFrom.y) / hh;
            D2D1_RECT_F r = g_cropStart;
            if (g_cropDrag == 1) {
                float cw = r.right - r.left, ch = r.bottom - r.top;
                r.left = max(0.0f, min(1 - cw, r.left + dx)); r.top = max(0.0f, min(1 - ch, r.top + dy));
                r.right = r.left + cw; r.bottom = r.top + ch;
            } else {
                if (g_cropDrag == 2 || g_cropDrag == 4) r.left = max(0.0f, min(r.right - 0.02f, r.left + dx));
                if (g_cropDrag == 3 || g_cropDrag == 5) r.right = min(1.0f, max(r.left + 0.02f, r.right + dx));
                if (g_cropDrag == 2 || g_cropDrag == 3) r.top = max(0.0f, min(r.bottom - 0.02f, r.top + dy));
                if (g_cropDrag == 4 || g_cropDrag == 5) r.bottom = min(1.0f, max(r.top + 0.02f, r.bottom + dy));
                if (g_cropAspect) { // mantém a proporção a partir do canto oposto
                    float a = kAspects[g_cropAspect] * hh / w, cw = r.right - r.left, ch = cw / a;
                    if (g_cropDrag == 2 || g_cropDrag == 3) r.top = r.bottom - ch; else r.bottom = r.top + ch;
                    if (r.top < 0 || r.bottom > 1) { r = g_cropRect; }
                }
            }
            g_cropRect = r;
            InvalidateRect(h, nullptr, FALSE);
        } else {
            int hot = 0;
            for (auto& e : g_cropHits) if (ui::Hit(e.second, pt)) hot = e.first;
            if (hot != g_cropHot) { g_cropHot = hot; InvalidateRect(h, nullptr, FALSE); }
        }
        return 0;
    }
    case WM_SETCURSOR:
        if (LOWORD(lp) == HTCLIENT) {
            POINT pt; GetCursorPos(&pt); ScreenToClient(h, &pt);
            int g = g_cropDrag ? g_cropDrag : CropGrab(pt);
            SetCursor(LoadCursor(nullptr, g_cropHot ? IDC_HAND : g == 1 ? IDC_SIZEALL : g == 2 || g == 5 ? IDC_SIZENWSE : g ? IDC_SIZENESW : IDC_ARROW));
            return TRUE;
        }
        break;
    case WM_LBUTTONUP: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        if (g_cropDrag) { g_cropDrag = 0; ReleaseCapture(); return 0; }
        for (auto& e : g_cropHits)
            if (ui::Hit(e.second, pt)) {
                if (e.first >= 10 && e.first < 16) { g_cropAspect = e.first - 10; CropApplyAspect(false); InvalidateRect(h, nullptr, FALSE); }
                else if (e.first == 2) CropNext(true);
                else if (e.first == 3) CropNext(false);
                break;
            }
        return 0;
    }
    case WM_KEYDOWN:
        if (wp == VK_ESCAPE) DestroyWindow(h);
        else if (wp == VK_RETURN) CropNext(true);
        return 0;
    case WM_SIZE: g_cropSurf.Resize(LOWORD(lp), HIWORD(lp)); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(h, &ps); PaintCrop(h); EndPaint(h, &ps); return 0; }
    case WM_DESTROY:
        g_cropSurf.Release(); SafeRelease(g_cropGpu);
        if (g_cropBmp) { DeleteObject(g_cropBmp); g_cropBmp = nullptr; }
        g_cropWnd = nullptr;
        return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void OpenCropEditor() {
    if (g_cropWnd) DestroyWindow(g_cropWnd);
    g_cropIndex = 0; g_cropDone.clear(); g_cropAspect = 0; g_cropDrag = 0; g_cropHot = 0;
    if (!CropLoad()) return;
    POINT pt; GetCursorPos(&pt);
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mi);
    int w = (int)((mi.rcWork.right - mi.rcWork.left) * 0.7), h = (int)((mi.rcWork.bottom - mi.rcWork.top) * 0.8);
    g_cropWnd = CreateWindowExW(WS_EX_APPWINDOW, L"VizuCrop", T(L"Vizu — Recortar", L"Vizu — Crop", L"Vizu — Recortar"), WS_POPUP,
                                mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2, mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2, w, h,
                                nullptr, nullptr, g_inst, nullptr);
    ui::EnableGlass(g_cropWnd, g_theme.dark);
    ShowWindow(g_cropWnd, SW_SHOW);
    SetForegroundWindow(g_cropWnd);
}

// Mostra as saídas no Explorer (todas da mesma pasta selecionadas).
static void RevealOutputs() {
    if (g_toastOutputs.empty()) return;
    std::wstring dir = conv::DirOf(g_toastOutputs[0]);
    PIDLIST_ABSOLUTE folder = nullptr;
    if (FAILED(SHParseDisplayName(dir.c_str(), nullptr, &folder, 0, nullptr))) return;
    std::vector<PIDLIST_ABSOLUTE> items;
    for (auto& o : g_toastOutputs) {
        PIDLIST_ABSOLUTE p = nullptr;
        if (conv::DirOf(o) == dir && SUCCEEDED(SHParseDisplayName(o.c_str(), nullptr, &p, 0, nullptr))) items.push_back(p);
    }
    std::vector<PCUITEMID_CHILD> children;
    for (auto p : items) children.push_back(ILFindLastID(p));
    SHOpenFolderAndSelectItems(folder, (UINT)children.size(), children.data(), 0);
    for (auto p : items) CoTaskMemFree(p);
    CoTaskMemFree(folder);
}

static LRESULT CALLBACK ToastProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_TIMER: if (wp == kToastAnim) { ToastAnimStep(h); return 0; } KillTimer(h, wp); HideToast(h); return 0;
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, g_converting ? IDC_ARROW : IDC_HAND)); return TRUE;
    case WM_LBUTTONUP:
        if (g_converting) return 0;
        ShowWindow(h, SW_HIDE);
        if (g_toastAction == 1) { // baixa e roda o instalador (ele fecha e reabre o Vizu)
            g_toastAction = 2;
            g_toastDone = 0; g_toastTotal = 0;
            ShowToast(T(L"Baixando atualização…", L"Downloading update…", L"Descargando actualización…"), g_release.tag, 0, 0);
            std::wstring url = g_release.url; std::string sha = g_release.sha256;
            HWND wnd = g_wnd;
            std::thread([url, sha, wnd] {
                std::wstring path;
                bool got = false;
                try { got = upd::Download(url, &path, sha, [wnd](int pct) { PostMessage(wnd, WM_UPDATE_PROGRESS, (WPARAM)pct, 0); }); } catch (...) { got = false; }
                auto* p = new std::wstring(got ? path : L"");
                if (!PostMessage(wnd, WM_UPDATE_READY, 0, (LPARAM)p)) delete p;
            }).detach();
        } else if (g_toastAction == 0) RevealOutputs();
        else if (g_toastAction == 3) ShellExecuteW(nullptr, L"open", g_toastLog.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
        return 0;
    case WM_RBUTTONUP: if (!g_converting) HideToast(h); return 0;
    case WM_SIZE: g_toastSurf.Resize(LOWORD(lp), HIWORD(lp)); return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        BeginPaint(h, &ps);
        g_toastSurf.hwnd = h;
        if (g_toastSurf.Begin(g_d2d)) {
            float s = WndScale(h);
            ID2D1RenderTarget* rt = g_toastSurf.rt;
            D2D1_SIZE_F sz = rt->GetSize();
            ui::Tokens tk = ui::MakeTokens(g_theme);
            ui::g_tokens = tk;
            ui::Painter p(rt, g_dw, g_theme, tk, s);
            if (g_theme.classic) { // protótipo 3.3: cartão chapado com um ponto laranja (vermelho se deu erro)
                rt->Clear(ui::Rgba(0x4A4F57));
                // medidas da 9.14.5: na 19.5 a segunda linha ("Clique para atualizar") caía fora do aviso
                float cy = g_toastState == 0 ? 33 * s : sz.height / 2;
                p.Fill(D2D1::RectF(18 * s, cy - 5 * s, 28 * s, cy + 5 * s), 5 * s, g_toastState == 2 ? g_theme.danger : ui::Rgba(0xFF6633));
                float x = 42 * s, ty = g_toastState == 0 ? 13 * s : sz.height / 2 - 22 * s;
                p.Text(g_toastTitle, D2D1::RectF(x, ty, sz.width - 18 * s, ty + 22 * s), 15, ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_SEMI_BOLD);
                p.Text(g_toastText, D2D1::RectF(x, ty + 23 * s, sz.width - 18 * s, ty + 42 * s), 13, ui::Rgba(0xCDD2DA));
                if (g_toastState == 0) {
                    D2D1_RECT_F bar = D2D1::RectF(x, sz.height - 17 * s, sz.width - 18 * s, sz.height - 13 * s);
                    p.Fill(bar, 2 * s, ui::Rgba(0x23272E));
                    float f = g_toastTotal ? (float)g_toastDone / g_toastTotal : 0.05f;
                    bar.right = bar.left + max(4 * s, (bar.right - bar.left) * f);
                    p.Fill(bar, 2 * s, ui::Rgba(0xFF6633));
                }
                g_toastSurf.End();
                EndPaint(h, &ps);
                return 0;
            }
            rt->Clear(g_theme.tint);
            p.Stroke(D2D1::RectF(0, 0, sz.width, sz.height), 8 * s, g_theme.stroke);
            // ícone redondo: progresso, pronto ou erro
            D2D1_RECT_F ic = D2D1::RectF(16 * s, (sz.height - 40 * s) / 2, 56 * s, (sz.height + 40 * s) / 2);
            p.Fill(ic, 20 * s, g_toastState == 2 ? g_theme.danger : g_theme.accent);
            p.Icon(g_toastState == 0 ? L"" : g_toastState == 1 ? L"" : L"", ic, 16, g_theme.onAccent);
            float x = 70 * s;
            p.Text(g_toastTitle, D2D1::RectF(x, 14 * s, sz.width - 16 * s, 36 * s), 13.5f, g_theme.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            p.Text(g_toastText, D2D1::RectF(x, 36 * s, sz.width - 16 * s, 56 * s), 12, g_theme.text2);
            if (g_toastState == 0) { // barra de progresso arredondada
                D2D1_RECT_F bar = D2D1::RectF(x, sz.height - 18 * s, sz.width - 18 * s, sz.height - 13 * s);
                p.Fill(bar, 2.5f * s, g_theme.track);
                float f = g_toastTotal ? (float)g_toastDone / g_toastTotal : 0.05f;
                bar.right = bar.left + max(5 * s, (bar.right - bar.left) * f);
                p.Fill(bar, 2.5f * s, g_theme.accent);
            }
            g_toastSurf.End();
        }
        EndPaint(h, &ps);
        return 0;
    }
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// ---------- configurações (painel de vidro desenhado à mão) ----------

static void SetAutostart(bool on);
static bool AutostartEnabled();

#include "Clock.inc.h"
#include "OcrUi.inc.h"
#include "Media.inc.h"  // motor do widget de música (fase 1: ainda sem interface)
#include "RecordUi.inc.h"
#include "GoogleCal.inc.h" // Google Agenda só leitura (iCal)
#include "Agenda.inc.h"
#include "WallCal.inc.h"
#include "Tutorial.inc.h"
#include "Hearts.inc.h"
#include "CleanUi.inc.h"
#include "Clipboard.inc.h" // histórico da área de transferência
#include "Widgets.inc.h"
#include "Game.inc.h"   // segredo do Agradecimento especial

// Encerrando o Vizu: a limpeza em andamento para entre um arquivo e outro.
static void CloseCleanBeforeQuit() { if (g_cl.wnd) { g_cl.stop = true; DestroyWindow(g_cl.wnd); } }

// Tema trocado: a Limpeza refaz o vidro e os widgets redesenham.
static void CleanOnTheme() {
    if (g_cl.wnd) { ui::EnableGlass(g_cl.wnd, g_theme.dark); InvalidateRect(g_cl.wnd, nullptr, FALSE); }
    WidgetsRenderAll();
}

enum { kTogSpace = 1, kTogAlt, kDelayMinus, kDelayPlus, kDpi72, kDpi300, kPdfSmall, kPdfRaw, kQualMinus, kQualPlus, kTogAuto, kBtnFolder, kBtnQuit, kBtnClose,
       kTogPicker, kBtnFolders, kLangPt, kLangEn, kLangEs, kTogUpdate, kBtnUpdate, kTheme0, kTheme1, kTheme2, kTheme3, kWebpMinus, kWebpPlus, kTogTray, kTogTempDel, kNeon0, kNeon1, kNeon2, kNeon3, kNeon4, kNeon5, kNeonRgb,
       kClockOn, kClockFont, kPomoT0, kPomoT1, kPomoT2, kPomoC0, kPomoC1, kPomoC2, kPomoC3, kTheftHist, kUiFont, kOcrOn, kOcrKeep, kOcrJoin, kOcrLang, kClk100, kClk90, kClk70, kClockDock, kSte, kTheme4, kTheftOn, kFocoOn, kAgendaOn, kVecText, kVecCurves, kSysToggle,
       kClOpen, kAge1, kAge7, kAge30, kTogCleanBin, kTogDiskW, kTogDiskWarn, kDiskLimMinus, kDiskLimPlus, kDiskAll0, kDiskAll1, kTogPerfW, kTogAiW, kTogBatW, kAiInstall, kAiEdge0, kAiEdge1, kAiEdge2, kAiEdge3, kAiRecenter, kAiShowLeft, kAiWarnMinus, kAiWarnPlus, kAiCritMinus, kAiCritPlus, kAiLimReset,
       kAiWeek0, kAiWeek1, kAiWeek2, kAiShow0, kAiShow1, kAiShow2, kAiHideFull, kAiNotify, kAiSound, kAiPreview, kAiSize0, kAiSize1, kAiSize2, kTogBatDock, kTogMusicW, kTogMusicDock, kTogMusicCompact, kTogClockClean, kPrimao,
       kPreset0, kPreset1, kPreset2, kTogOcrBtn, kHkOcr, kHkClean, kRecOpen, kTogRecBtn, kHkRec, kAdv0, kAdv1, kAdv2, kAdv3, kAdv4, kAdv5, kLinkAbout, kLinkThanks, kBack, kBtnUninstall, kBtnLiteUpgrade, kTogChat, kChatEdit, kRingReset, kInspect, kTogReports, kLinkTerms,
       // Chuva digital (tema Classic) - PLANO-CHUVA-DIGITAL
       kRainEnabled, kRainColor0, kRainColor1, kRainColor2, kRainColor3, kRainColor4, kRainColorCustom,
       kRainOpacityMinus, kRainOpacityPlus, kRainCycleMinus, kRainCyclePlus,
       kRainHeadMinus, kRainHeadPlus, kRainChar0, kRainChar1, kRainChar2,
       kRainFps0, kRainFps1, kRainFps2, kRainCustomChars, kSecRain,
       kLive0, kLive1, kLive2, kEyeGrid0, kEyeGrid1, kEyeSizeMinus, kEyeSizePlus, // LiveWallpaper: Desligado / Into_the_Matrix / The_Eye
       // WallEngine (v19.8): WallClock e Calendário no fundo
       kWcOn, kWcFont, kWcCol0, kWcCol1, kWcCol2, kWcColMinus, kWcColPlus, kWcOpMinus, kWcOpPlus, kWcSizeMinus, kWcSizePlus, kWcGlass,
       kCalOn, kCalBox, kCalOpMinus, kCalOpPlus, kCalNum, kCalReset, kTutOpen,
       kTogIsle, kIsleForm0, kIsleForm1, kIsleOpen0, kIsleOpen1, kIsleSizeMinus, kIsleSizePlus, kTogIsleLive, kTogIsleDrop, kIsleMon0, kIsleMon1, kIsleMon2, kIsleMon3, kIsleSpeed0, kIsleSpeed1, kIsleSpeed2,
       kIsleTab0, kIsleTab1, kIsleTab2, kIsleTab3, kIsleTab4, kIsleBlk0, kIsleBlk1, kIsleBlk2, kIsleBlk3, kIsleBlk4, kIsleBlk5, kIsleEdge0, kIsleEdge1, kIsleEdge2, kIsleEdge3, kTogIsleHide, kTogIsleClaude, kClaudeYes, // ilha
       // v20: barra lateral, busca, Teclado e confirmação de desinstalar
       kNav0, kNav7 = kNav0 + 7, kNavToggle, kSearchBox, kKeysReset, kUninstYes, kUninstNo, kSearch0, kSearchLast = kSearch0 + 63,
       kNavBack, kNavFwd, kBtnMax, kAnim0, kAnim1, kAnim2, kBtnReset, kResetYes, // voltar, avançar, maximizar, velocidade da animação e Redefinir ajustes
       kHkAgenda, kHkFocus, kHkPlay, kHkSettings, kHkClip, kHkRest0, kHkRestLast = kHkRest0 + 7, // atalhos novos e o botão de restaurar de cada linha
       kWSel0, kWSelLast = kWSel0 + 4, kWAdd0, kWAddLast = kWAdd0 + 4, // página Widgets: escolher um ligado e adicionar um desligado
       kTogClip, kClipOpen, kClipApps, // Ferramentas: histórico da área de transferência
       kGcLink, kGcNow, kGcOff }; // Relógio e Agenda: Google Agenda
static const UINT kNeonPresets[6] = {0xFF6633, 0xFF2D95, 0x00E5FF, 0xB6FF3B, 0xA855F7, 0xFFD400};


static std::vector<std::wstring> FolderList();
static std::wstring FolderListPath(bool create);
static void CheckForUpdates(bool manual);

static const wchar_t* kTerms = L"Termos de uso\n1. O Vizu é um programa da CrispyPixel. Ao instalar ou usar, você concorda com estes termos. Se não concordar, desinstale.\n2. Você pode usar o Vizu em quantos computadores quiser, para uso pessoal ou profissional. Não é permitido vender, alugar, redistribuir modificado ou se apresentar como autor do programa.\n3. O Vizu é fornecido \"como está\". Fazemos o possível para que funcione bem, mas não garantimos que estará livre de erros ou que servirá para um fim específico.\n4. Seus arquivos são responsabilidade sua. Conversões criam arquivos novos e não sobrescrevem os originais; a Limpeza move itens para a Lixeira ou apaga temporários que você escolheu. Mantenha cópias de segurança do que for importante.\n5. Na extensão permitida pela lei, a CrispyPixel não responde por perdas de dados, lucros cessantes, prazos perdidos ou danos indiretos decorrentes do uso ou da impossibilidade de uso do Vizu.\n6. Marcas citadas (Adobe, Photoshop, Illustrator, InDesign, CorelDRAW, Windows e outras) pertencem a seus donos. O Vizu não é afiliado a elas. Componentes de código aberto seguem suas próprias licenças.\n7. Os termos podem mudar em versões novas; a versão em vigor é sempre a que aparece aqui.\n\nPrivacidade\n• Seus arquivos nunca saem do computador. Prévias, miniaturas, conversões, OCR e Limpeza acontecem só no seu PC.\n• Histórico da área de transferência (desligado por padrão): se você ligar, até 200 itens ficam cifrados em %LOCALAPPDATA%\\DesignThumbs\\area-de-transferencia, só para o seu usuário do Windows. Não entra o que o programa de origem marca como privado, nem o que vem de KeePass, KeePassXC, 1Password, Bitwarden e dos programas que você escolher. Dá para apagar um item ou tudo.\n• Google Agenda (só se você conectar): o Vizu baixa a sua agenda do Google pelo link iCal que você colar, por https, a cada 15 minutos. O link e a última cópia ficam cifrados em %LOCALAPPDATA%\\DesignThumbs\\google-agenda. Só leitura: nada é enviado nem mudado no Google. O link nunca entra no log, nos relatórios nem no histórico da área de transferência. Desconectar apaga os dois.\n• Avisos do Claude Code (desligados por padrão): se você ligar, o Vizu acrescenta dois hooks oficiais ao settings.json do Claude Code e mostra o trecho antes. Do que o Claude Code manda, usa só o evento (terminou ou precisa de resposta) e o nome da pasta do projeto, para mostrar na ilha: nada é guardado nem enviado. Desligar, redefinir ou desinstalar tira só esse trecho.\n• Relatórios de erro anônimos (ligados por padrão; desligue em Configurações › Sistema): quando algo falha, o Vizu envia versão do Vizu e do Windows, escala da tela, tema, idioma, edição, recursos ligados, onde e qual foi o erro, o resultado do autoteste e um número aleatório da instalação. Nunca envia nomes de arquivo, pastas, conteúdo, nome de usuário ou do computador.\n• Para que servem: só para encontrar e corrigir defeitos. Não vendemos, não usamos para publicidade e não juntamos com outros dados.\n• Onde ficam: o relatório passa por um servidor da Cloudflare, que apaga caminhos e e-mails por segurança, e vira uma issue pública no repositório do Vizu no GitHub (github.com/thiagohcrispim-web/vizu). Por isso ele não contém nada que identifique você.\n• O registro local de erros fica em %LOCALAPPDATA%\\DesignThumbs\\erros.log e você pode apagá-lo quando quiser.\n• Atualizações: o Vizu consulta o GitHub para saber se há versão nova; essa consulta não envia dados seus.\n• Seus direitos (LGPD): você pode desligar o envio a qualquer momento e pedir a remoção de um relatório pelo GitHub do Vizu.";
static const wchar_t* kTermsEn = L"Terms of use\n1. Vizu is made by CrispyPixel. By installing or using it you agree to these terms. If you don't agree, uninstall it.\n2. You may use Vizu on as many computers as you like, for personal or professional work. You may not sell, rent, redistribute modified copies or claim authorship.\n3. Vizu is provided \"as is\", without warranty that it is error-free or fit for a particular purpose.\n4. Your files are your responsibility. Conversions create new files and never overwrite originals; Cleanup moves items to the Recycle Bin or deletes temporary files you chose. Keep backups of anything important.\n5. To the extent permitted by law, CrispyPixel is not liable for data loss, lost profits, missed deadlines or indirect damages arising from using or being unable to use Vizu.\n6. Trademarks mentioned belong to their owners; Vizu is not affiliated with them. Open-source components keep their own licenses.\n7. These terms may change in new versions; the one shown here is the one in force.\n\nPrivacy\n• Your files never leave your computer.\n• Clipboard history (off by default): if you turn it on, up to 200 items are kept encrypted in %LOCALAPPDATA%\\DesignThumbs\\area-de-transferencia, for your Windows user only. Content flagged as private by the source program is skipped, and so is anything from KeePass, KeePassXC, 1Password, Bitwarden and programs you choose. You can delete one item or everything.\n• Google Calendar (only if you connect it): Vizu downloads your Google calendar through the iCal link you paste, over https, every 15 minutes. The link and the last copy are kept encrypted in %LOCALAPPDATA%\\DesignThumbs\\google-agenda. Read only: nothing is sent to or changed in Google. The link never goes into the log, the reports or the clipboard history. Disconnecting deletes both.\n• Claude Code alerts (off by default): if you turn them on, Vizu adds two official hooks to Claude Code's settings.json and shows them first. From what Claude Code sends, it uses only the event (finished or needs an answer) and the project folder name, to show on the island: nothing is stored or sent. Turning off, resetting or uninstalling removes only that part.\n• Anonymous error reports (on by default; turn off in Settings › System): Vizu and Windows version, display scale, theme, language, edition, features in use, where and what failed, the self-test result and a random install number. Never file names, folders, contents, user or computer names.\n• Used only to find and fix bugs. Never sold or used for ads.\n• Reports pass through a Cloudflare server, which strips paths and e-mails, and become public issues in Vizu's GitHub repository (github.com/thiagohcrispim-web/vizu), so they contain nothing that identifies you.\n• The local log is %LOCALAPPDATA%\\DesignThumbs\\erros.log; delete it whenever you like.\n• You can turn sending off at any time and ask for a report to be removed through Vizu's GitHub.";

static const wchar_t* kAbout =
    L"O Vizu ensina o Explorer a entender arquivos de design e fotografia: miniaturas e painel de visualização (Alt+P) "
    L"para Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fontes, paletas e RAW de câmeras.\n\n"
    L"Preview com Espaço: selecione um arquivo e aperte Espaço. Setas trocam de arquivo, a roda do mouse dá zoom e arrastar move. "
    L"Z mostra em 100%, 0 ajusta, PgUp/PgDn troca páginas, Enter abre no programa e Ctrl+C copia a imagem. "
    L"Embaixo aparecem tamanho, DPI, cor, câmera e as fontes usadas (as que faltam ficam em vermelho).\n\n"
    L"Menu circular: selecione arquivos e segure Alt. Converta para PNG, JPG, PDF, WEBP ou TIFF, ou compacte em ZIP; use ferramentas "
    L"(redimensionar, recortar, girar, cinza, sem metadados), PDF (juntar na ordem dos cliques, dividir, extrair páginas, comprimir), "
    L"extras (camadas do PSD, folha de cores, HEX/CSS, ASE↔ACO, amostra de fonte). Gire a roda do mouse ou clique no centro para trocar de lado.\n\n"
    L"Conta-gotas: no preview, passe o mouse para ver o HEX da cor e clique para copiar (ótimo com paletas .ase/.aco).\n\n"
    L"Novo › Pastas Padrão Vizu cria as pastas da lista, cada uma com _Morto (edite em Outros › Pastas Padrão Vizu).\n\n"
    L"Leve: não escuta o teclado e só trabalha quando você pede.";

static const wchar_t* kAboutEn =
    L"Vizu teaches File Explorer to understand design and photo files: thumbnails and the preview pane (Alt+P) "
    L"for Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fonts, palettes and camera RAW.\n\n"
    L"Space preview: select a file and press Space. Arrows switch files, the mouse wheel zooms and dragging pans. "
    L"Z shows 100%, 0 fits, PgUp/PgDn change pages, Enter opens the file and Ctrl+C copies the image. "
    L"The bottom bar shows size, DPI, color, camera and the fonts used (missing ones in red).\n\n"
    L"Radial menu: select files and hold Alt. Convert to PNG, JPG, PDF, WEBP or TIFF, or compress to ZIP; use tools (resize, crop, rotate, grayscale, strip metadata), "
    L"PDF (merge in click order, split, extract pages, compress), extras (PSD layers, color sheet, HEX/CSS, ASE↔ACO, font specimen). "
    L"Scroll the mouse wheel or click the center to flip sides.\n\n"
    L"Color picker: in the preview, hover to see the HEX color and click to copy it (great with .ase/.aco palettes).\n\n"
    L"New › Vizu folder set creates the folders on your list, each with _Morto (edit it in Other › Vizu folder set).\n\n"
    L"Lightweight: it doesn't listen to the keyboard and only works when you ask.";

static const wchar_t* kAboutEs =
    L"Vizu enseña al Explorador a entender archivos de diseño y fotografía: miniaturas y panel de vista previa (Alt+P) "
    L"para Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fuentes, paletas y RAW de cámaras.\n\n"
    L"Vista previa con Espacio: selecciona un archivo y pulsa Espacio. Las flechas cambian de archivo, la rueda del ratón hace zoom y arrastrar mueve. "
    L"Z muestra al 100%, 0 ajusta, RePág/AvPág cambian de página, Enter abre el archivo y Ctrl+C copia la imagen. "
    L"Abajo aparecen tamaño, DPI, color, cámara y las fuentes usadas (las que faltan en rojo).\n\n"
    L"Menú circular: selecciona archivos y mantén Alt. Convierte a PNG, JPG, PDF, WEBP o TIFF, o comprime en ZIP; usa herramientas (redimensionar, recortar, girar, grises, sin metadatos), "
    L"PDF (unir en el orden de clic, dividir, extraer páginas, comprimir), extras (capas de PSD, hoja de colores, HEX/CSS, ASE↔ACO, muestra de fuente). "
    L"Gira la rueda del ratón o haz clic al centro para cambiar de lado.\n\n"
    L"Cuentagotas: en la vista previa, pasa el ratón para ver el color HEX y haz clic para copiarlo (ideal con paletas .ase/.aco).\n\n"
    L"Nuevo › Carpetas estándar Vizu crea las carpetas de tu lista, cada una con _Morto (edítala en Otros › Carpetas estándar Vizu).\n\n"
    L"Ligero: no escucha el teclado y solo trabaja cuando lo pides.";

static std::vector<std::pair<int, D2D1_RECT_F>> g_setHits;
static int g_setHot;
static float g_setScroll, g_setContentH;
enum { kSecConv, kSecTime, kSecClean, kSecOther, kSecSys, kSecAi, kSecCount }; // kAdv0..kAdv5: no máximo 6 seções // seções com "Avançado"
static bool g_advOpen[kSecCount]; // tudo começa recolhido
static int g_wSel = -1;           // página Widgets: qual está no painel de ajustes (ordem de kWOrder; -1 = o primeiro ligado)
static const int kWOrder[5] = {kWDisk, kWPerf, kWAi, kWBat, kWMusic};
static_assert(kSecCount <= 6, "cada seção com Avançado precisa de um botão kAdv0..kAdv5");
static ui::Anim g_setAnim;          // movimento das Configurações (chaves, seletores, Avançado, abrir/fechar)
static POINT g_setMouse = {-100000, -100000};
static bool g_setDown, g_setClosing;
enum { kSetOpenKey = 0x40000 };
static void CloseSettings();
static int g_setPage; // 0 = Configurações, 1 = Sobre o programa, 2 = Agradecimentos
// v20: 9 páginas na barra lateral (Geral, Visualizar, Converter, Relógio e Agenda, Widgets, Ilha, Ferramentas, Wall Engine, Teclado)
enum { kPgGeral, kPgVer, kPgConv, kPgRelogio, kPgWidgets, kPgIsle, kPgFerr, kPgWall, kPgTeclado, kPgCount };
static int g_setNav;                 // página aberta
static bool g_navMini;               // barra lateral recolhida (só ícones)
static std::wstring g_setQuery;      // texto da busca
static bool g_searchFocus;           // o campo de busca recebe as teclas
static double g_savedT = -1e9;       // quando o aviso "Salvo" caiu
static std::wstring g_savedText;
enum { kAskNone, kAskUninst, kAskReset, kAskClaude };
static int g_ask;                    // confirmação aberta: "Desinstalar o Vizu?", "Redefinir ajustes?" ou avisos do Claude Code
static int g_askFrom;                // controle que tinha o foco antes dela
struct SetHist { int nav, page; float scroll; };
static std::vector<SetHist> g_hist;  // páginas visitadas (voltar e avançar)
static size_t g_histAt;
static double g_pageT0 = -1e9;       // troca de página: as linhas entram subindo
static float g_lensFrom, g_lensTo; static double g_lensT0 = -1e9; // lente da seleção (mola)
static std::vector<int> g_searchHitPage; // página de cada resultado da busca
static std::vector<int> g_searchHitW;    // widget de cada resultado (-1 = nenhum)
static void SetToast(const std::wstring& t) { g_savedText = t; g_savedT = ui::NowMs(); }
static int g_capHot;  // capturando atalho: id da ação em kGlobalKeys (0 = não)
static bool g_capFail; // o último atalho escolhido não pôde ser usado (ficou o anterior)
static int g_capLast; // qual ação falhou
static DWORD g_capTry; // a combinação recusada
static int g_capClash; // ação do Vizu que já usa essa combinação (índice em kGlobalKeys; -1 = outro programa)
enum { kTip0 = 0x2000, kTipLast = kTip0 + 255 }; // botões "i" com dica: um por linha, na ordem do desenho
static std::vector<std::wstring> g_setTips;      // texto de cada dica do último quadro
static std::wstring g_tipText; static D2D1_RECT_F g_tipAt; static bool g_tipSide; // dica visível (esmaece ao sair)
struct SetFoc { int id; D2D1_RECT_F r; bool scroll; int grp; bool sel; }; // grp: opções de um mesmo seletor (uma parada só no Tab); sel: a escolhida
static std::vector<SetFoc> g_setFocs;            // controles na ordem do Tab, inclusive os que rolaram para fora
static int g_setFocus;                           // controle com o foco do teclado (0 = nenhum)
static int g_setPress;                           // controle em que o botão do mouse desceu
static int g_dragId, g_dragVal;                  // deslizante sendo arrastado e o valor ainda não gravado
static const float kSetMinW = 820, kSetMinH = 560; // menor tamanho da janela, em px a 100%
static bool SettingsNarrow(float w, float s) { return w < 720 * s; } // menu recolhe sozinho, cartões em menos colunas

// ---------- atalhos globais (OCR e Limpeza): DWORD = modificadores << 16 | tecla virtual ----------
static const DWORD kOcrHotkeyDefault = (MOD_CONTROL | MOD_ALT) << 16 | 'T';
static DWORD OcrHotkey() { return ReadDword(L"OcrHotkey", kOcrHotkeyDefault); }
static DWORD CleanHotkey() { return g_lite ? 0 : ReadDword(L"CleanHotkey", 0); }
// Ctrl+Alt+R: o Windows não usa (Win+Alt+R é o da Xbox Game Bar). Se outro programa já usar, o registro falha e a tela de atalhos avisa.
static const DWORD kRecHotkeyDefault = (MOD_CONTROL | MOD_ALT) << 16 | 'R';
static DWORD RecHotkey() { return g_lite ? 0 : ReadDword(L"RecHotkey", kRecHotkeyDefault); }
static DWORD AgendaHotkey() { return g_lite ? 0 : ReadDword(L"AgendaHotkey", 0); }
static DWORD FocusHotkey() { return g_lite ? 0 : ReadDword(L"FocusHotkey", 0); }
static DWORD PlayHotkey() { return g_lite ? 0 : ReadDword(L"PlayHotkey", 0); }
static DWORD ClipHotkey() { return g_lite ? 0 : ReadDword(L"ClipHotkey", 0); }
static DWORD SettingsHotkey() { return ReadDword(L"SettingsHotkey", 0); }
struct GlobalKey { int id, hot; const wchar_t* key; DWORD def; DWORD (*get)(); };
enum { kGkCount = 8 };
static const GlobalKey kGlobalKeys[kGkCount] = { // na ordem da página Teclado; atalho novo: acrescente aqui, em ResetSettings e em docs/AJUSTES-E-CHAVES.md
    {kHkClean, kHotClean, L"CleanHotkey", 0, CleanHotkey}, {kHkOcr, kHotOcr, L"OcrHotkey", kOcrHotkeyDefault, OcrHotkey}, {kHkRec, kHotRec, L"RecHotkey", kRecHotkeyDefault, RecHotkey},
    {kHkAgenda, kHotAgenda, L"AgendaHotkey", 0, AgendaHotkey}, {kHkFocus, kHotFocus, L"FocusHotkey", 0, FocusHotkey}, {kHkPlay, kHotPlay, L"PlayHotkey", 0, PlayHotkey},
    {kHkClip, kHotClip, L"ClipHotkey", 0, ClipHotkey}, {kHkSettings, kHotSettings, L"SettingsHotkey", 0, SettingsHotkey}};
static_assert(kHkRestLast - kHkRest0 + 1 == kGkCount, "cada atalho precisa do seu botão de restaurar");
static UINT g_hkBusy; // bit i: outro programa já usa a tecla de kGlobalKeys[i]
static int GlobalKeyIndex(int id) { for (int i = 0; i < kGkCount; ++i) if (kGlobalKeys[i].id == id) return i; return -1; }
static bool GlobalKeyInEdition(int i) { return !g_lite || kGlobalKeys[i].id == kHkOcr || kGlobalKeys[i].id == kHkSettings; }
static void UnregisterGlobalHotkeys() { for (const GlobalKey& k : kGlobalKeys) UnregisterHotKey(g_wnd, k.hot); }
static void RegisterGlobalHotkeys() {
    UnregisterGlobalHotkeys();
    g_hkBusy = 0;
    for (int i = 0; i < kGkCount; ++i) {
        const DWORD k = kGlobalKeys[i].get();
        if (!(k & 0xFFFF) || (kGlobalKeys[i].id == kHkOcr && !g_clock.ocr)) continue;
        if (!RegisterHotKey(g_wnd, kGlobalKeys[i].hot, (k >> 16) | MOD_NOREPEAT, k & 0xFFFF)) g_hkBusy |= 1u << i;
    }
}
// Troca a tecla de uma ação. Já usada (por outra ação ou por outro programa): fica a anterior e a linha mostra o conflito.
static bool SetGlobalHotkey(int i, DWORD now) {
    const GlobalKey& g = kGlobalKeys[i];
    const DWORD old = g.get();
    g_capLast = g.id; g_capTry = now; g_capClash = -1; g_capFail = false;
    for (int j = 0; j < kGkCount && (now & 0xFFFF); ++j) if (j != i && kGlobalKeys[j].get() == now) g_capClash = j;
    if (g_capClash >= 0) g_capFail = true;
    else {
        WriteDword(g.key, now); RegisterGlobalHotkeys();
        g_capFail = (g_hkBusy >> i & 1) != 0 && now != old;
        if (g_capFail) WriteDword(g.key, old);
    }
    if (g_capFail) RegisterGlobalHotkeys();
    return !g_capFail;
}
static void FocusShortcut() { PomoPauseResume(); ClockSync(); } // começa o foco; já contando, pausa ou continua (igual ao botão do relógio)
static void PlayShortcut() { // o player que o widget e a ilha mostram; com os dois desligados, a tecla de mídia do Windows
    const media::Snapshot snap = g_music.Get();
    if (const media::Player* pl = MusicPick(snap)) {
        if (pl->can.toggle) g_music.Toggle(pl->app); else if (pl->playing()) g_music.Pause(pl->app); else g_music.Play(pl->app);
    } else if (HWND bar = FindWindowW(L"Shell_TrayWnd", nullptr)) PostMessageW(bar, WM_APPCOMMAND, (WPARAM)g_wnd, MAKELPARAM(0, APPCOMMAND_MEDIA_PLAY_PAUSE));
}
static std::wstring HotkeyName(DWORD k) {
    UINT vk = k & 0xFFFF, mod = k >> 16;
    if (!vk) return L"";
    std::wstring n;
    if (mod & MOD_CONTROL) n += L"Ctrl+";
    if (mod & MOD_ALT) n += L"Alt+";
    if (mod & MOD_SHIFT) n += L"Shift+";
    if (mod & MOD_WIN) n += L"Win+";
    if ((vk >= 'A' && vk <= 'Z') || (vk >= '0' && vk <= '9')) return n + (wchar_t)vk;
    if (vk >= VK_F1 && vk <= VK_F24) return n + L"F" + std::to_wstring(vk - VK_F1 + 1);
    LONG sc = (LONG)MapVirtualKeyW(vk, MAPVK_VK_TO_VSC) << 16;
    if ((vk >= VK_PRIOR && vk <= VK_HELP) || vk == VK_DIVIDE || vk == VK_NUMLOCK) sc |= 1 << 24; // teclas estendidas
    wchar_t b[64] = {};
    if (!GetKeyNameTextW(sc, b, 64)) swprintf(b, 64, L"#%u", vk);
    return n + b;
}
static void CaptureHotkey(int id) { // entra (ou sai) do modo "aperte o atalho"
    g_capFail = false;
    g_capHot = g_capHot == id ? 0 : id;
    if (g_capHot) UnregisterGlobalHotkeys(); // o atalho atual também pode ser escolhido
    else RegisterGlobalHotkeys();
}
// Tecla durante a captura. Esc cancela; Backspace/Delete sem modificador volta ao padrão (OCR e Gravar) ou remove (as outras).
static bool CaptureKey(UINT vk) {
    if (!g_capHot) return false;
    const int at = GlobalKeyIndex(g_capHot);
    if (vk == VK_CONTROL || vk == VK_MENU || vk == VK_SHIFT || vk == VK_LWIN || vk == VK_RWIN || vk == VK_LCONTROL || vk == VK_RCONTROL ||
        vk == VK_LMENU || vk == VK_RMENU || vk == VK_LSHIFT || vk == VK_RSHIFT) return true; // espera a tecla principal
    UINT mod = (GetKeyState(VK_CONTROL) < 0 ? MOD_CONTROL : 0) | (GetKeyState(VK_MENU) < 0 ? MOD_ALT : 0) | (GetKeyState(VK_SHIFT) < 0 ? MOD_SHIFT : 0) |
               (GetKeyState(VK_LWIN) < 0 || GetKeyState(VK_RWIN) < 0 ? MOD_WIN : 0);
    if (vk == VK_ESCAPE && !mod) { CaptureHotkey(g_capHot); return true; }
    if ((vk == VK_BACK || vk == VK_DELETE) && !mod) {
        g_capHot = 0; SetGlobalHotkey(at, kGlobalKeys[at].def); return true;
    }
    bool fkey = vk >= VK_F1 && vk <= VK_F24;
    if (!(mod & (MOD_CONTROL | MOD_ALT | MOD_WIN)) && !fkey) return true; // letra sozinha atrapalharia a digitação: exige Ctrl, Alt ou Win
    g_capHot = 0;
    SetGlobalHotkey(at, mod << 16 | vk);
    return true;
}

// ---------- presets: Minimal, Design (padrão) e Custom ----------
enum { kPresetMinimal, kPresetDesign, kPresetCustom, kPresetPendingDesign = 100 };
static int g_preset = kPresetCustom;
static bool AutostartEnabled();
static void SetAutostart(bool on);
static void UpdateTrayIcon();
// Grava os valores do preset nas mesmas chaves que as opções já usam.
static void ApplyPreset(int pr) {
    if (pr == kPresetMinimal || pr == kPresetDesign) { // os atalhos do teclado são da pessoa: nenhum preset mexe neles
        g_wSel = -1;
        bool d = pr == kPresetDesign;
        g_cfg.space = true; g_cfg.picker = d; g_cfg.alt = d && !g_lite;
        g_cfg.altDelay = 500; g_cfg.dpi300 = false; g_cfg.pdfRaw = false; g_cfg.vectorTextPaths = false; g_cfg.quality = 75; g_cfg.webpQuality = 75; // conversão no padrão
        g_cfg.tempPermanent = false; g_cfg.tray = true; g_cfg.autoUpdate = true;
        SaveConfig(); UpdateHotkeys(); UpdateTrayIcon();
        if (!AutostartEnabled()) SetAutostart(true);
        bool full = d && !g_lite;
        if (!full && g_clock.theft) ToggleTheft();
        if (!full && g_clock.phase) PomoStop();
        g_clock.theftOn = full; g_clock.pomoOn = full; g_clock.agendaOn = full; g_clock.clean = full; g_clock.ocr = true; g_clock.ocrBtn = full; g_clock.chat = full; g_clock.recBtn = full;
        WriteDword(L"ClockTheft", full); WriteDword(L"ClockPomo", full); WriteDword(L"ClockAgenda", full); WriteDword(L"ClockClean", full);
        WriteDword(L"OcrOn", 1); WriteDword(L"ClockOcr", full); WriteDword(L"ClockChat", full); WriteDword(L"ClockRec", full);
        WriteDword(L"CleanRecycle", 0); // Lixeira fora da análise nos dois presets
        for (int k : {kWDisk, kWPerf, kWAi, kWBat, kWMusic}) if (WidgetOn(k)) { WriteDword(WKey(k), 0); WidgetEnable(k, false); }
        if (IslandOn()) { WriteDword(L"Island", 0); IslandSync(); }
        if (!g_lite && g_clock.time != full) { if (!full && g_clock.docked) ClockDock(false); ClockEnable(full); }
        RegisterGlobalHotkeys();
        ClockRender();
    }
    g_preset = pr == kPresetMinimal || pr == kPresetDesign ? pr : kPresetCustom;
    WriteDword(L"SettingsPreset", (DWORD)g_preset);
}
// Sem preset guardado (quem vem da 9.11): reconhece se as opções batem com um dos presets; senão, Custom.
static int DetectPreset() {
    bool base = g_cfg.space && g_clock.ocr && !g_cfg.tempPermanent && !ReadDword(L"CleanRecycle", 1) && !WidgetOn(kWDisk) && !WidgetOn(kWPerf);
    bool on = g_cfg.picker && g_cfg.alt && g_clock.time && g_clock.agendaOn && g_clock.theftOn && g_clock.pomoOn && g_clock.clean && g_clock.ocrBtn && g_clock.chat;
    bool off = !g_cfg.picker && !g_cfg.alt && !g_clock.time && !g_clock.agendaOn && !g_clock.theftOn && !g_clock.pomoOn && !g_clock.clean && !g_clock.ocrBtn && !g_clock.chat;
    return !base ? kPresetCustom : on ? kPresetDesign : off ? kPresetMinimal : kPresetCustom;
}
static void LoadPreset() {
    DWORD v = ReadDword(L"SettingsPreset", 0xFFFFFFFF);
    if (v == kPresetPendingDesign) ApplyPreset(kPresetDesign); // instalação nova: começa no Design
    else g_preset = v <= kPresetCustom ? (int)v : DetectPreset();
}
// Opções que os presets definem: mexer numa delas passa o seletor para Custom.
static bool PresetOption(int id) {
    switch (id) {
    case kTogSpace: case kTogPicker: case kTogAlt: case kDelayMinus: case kDelayPlus: case kDpi72: case kDpi300: case kPdfSmall: case kPdfRaw:
    case kVecText: case kVecCurves: case kQualMinus: case kQualPlus: case kWebpMinus: case kWebpPlus: case kClockOn: case kTheftOn: case kFocoOn:
    case kAgendaOn: case kTogClockClean: case kTogTempDel: case kTogCleanBin: case kTogDiskW: case kTogPerfW: case kTogAiW: case kTogBatW: case kTogMusicW: case kTogIsle: case kOcrOn: case kTogOcrBtn: case kTogChat: case kTogRecBtn:
    case kTogAuto: case kTogTray: case kTogUpdate: return true;
    default: return id >= kWAdd0 && id <= kWAddLast;
    }
}
static std::wstring ShortVersion() { // "9.12.0" -> "9.12"
    std::wstring v = upd::kVersion;
    if (v.size() > 2 && v.compare(v.size() - 2, 2, L".0") == 0 && std::count(v.begin(), v.end(), L'.') == 2) v.resize(v.size() - 2);
    return v;
}

// "Editar botão": caixinha com o endereço que o botão do ChatGPT abre (site ou programa).
static int g_chatEditResult;
static std::wstring g_chatEditText;
static LRESULT CALLBACK ChatEditProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_COMMAND && (LOWORD(wp) == IDOK || LOWORD(wp) == IDCANCEL)) {
        if (LOWORD(wp) == IDOK) { wchar_t b[2048] = {}; GetDlgItemTextW(h, 100, b, 2048); g_chatEditText = b; SecureZeroMemory(b, sizeof(b)); }
        g_chatEditResult = LOWORD(wp); DestroyWindow(h); return 0;
    }
    if (msg == WM_CLOSE) { g_chatEditResult = IDCANCEL; DestroyWindow(h); return 0; }
    return DefWindowProcW(h, msg, wp, lp);
}
// Endereço digitado: "chatgpt.com" vira https://chatgpt.com; caminho de programa ou outro esquema fica como está.
static std::wstring NormalizeChatTarget(std::wstring v) {
    v.erase(0, v.find_first_not_of(L" \t\"")); v.erase(v.find_last_not_of(L" \t\"") + 1);
    if (v.empty()) return L"https://chatgpt.com";
    bool path = v.find(L'\\') != std::wstring::npos || (v.size() > 1 && v[1] == L':');
    if (!path && v.find(L"://") == std::wstring::npos && v.rfind(L"mailto:", 0) != 0) v = L"https://" + v;
    return v;
}
// Caixinha com um campo de texto. true = salvou (o texto novo fica em g_chatEditText).
static bool AskText(HWND owner, const wchar_t* title, const wchar_t* label, const wchar_t* hintText, const wchar_t* text, bool secret = false) {
    static bool reg = false;
    if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = ChatEditProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuChatEdit"; wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
                wc.hbrBackground = GetSysColorBrush(COLOR_BTNFACE); wc.hIcon = LoadIcon(g_inst, MAKEINTRESOURCE(1)); RegisterClassW(&wc); reg = true; }
    UINT dpi = owner ? GetDpiForWindow(owner) : 96;
    auto S = [dpi](int v) { return MulDiv(v, (int)dpi, 96); };
    RECT orc = {0, 0, 800, 600}; if (owner) GetWindowRect(owner, &orc);
    RECT rc = {0, 0, S(460), S(150)};
    AdjustWindowRectExForDpi(&rc, WS_CAPTION | WS_SYSMENU, FALSE, WS_EX_DLGMODALFRAME, dpi);
    int w = rc.right - rc.left, hh = rc.bottom - rc.top;
    HWND d = CreateWindowExW(WS_EX_DLGMODALFRAME | WS_EX_TOPMOST, L"VizuChatEdit", title, WS_CAPTION | WS_SYSMENU | WS_POPUP,
                             (orc.left + orc.right - w) / 2, (orc.top + orc.bottom - hh) / 2, w, hh, owner, nullptr, g_inst, nullptr);
    if (!d) return false;
    NONCLIENTMETRICSW ncm = {sizeof(ncm)}; SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, sizeof(ncm), &ncm, 0, dpi);
    HFONT font = CreateFontIndirectW(&ncm.lfMessageFont);
    HWND lab = CreateWindowExW(0, L"STATIC", label,
                               WS_CHILD | WS_VISIBLE, S(16), S(14), S(428), S(20), d, nullptr, g_inst, nullptr);
    HWND ed = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", text, WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL | (secret ? ES_PASSWORD : 0), S(16), S(40), S(428), S(26), d, (HMENU)100, g_inst, nullptr);
    HWND hint = CreateWindowExW(0, L"STATIC", hintText,
                                WS_CHILD | WS_VISIBLE, S(16), S(72), S(428), S(20), d, nullptr, g_inst, nullptr);
    HWND ok = CreateWindowExW(0, L"BUTTON", T(L"Salvar", L"Save", L"Guardar"), WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON, S(248), S(106), S(96), S(30), d, (HMENU)IDOK, g_inst, nullptr);
    HWND ca = CreateWindowExW(0, L"BUTTON", T(L"Cancelar", L"Cancel", L"Cancelar"), WS_CHILD | WS_VISIBLE | WS_TABSTOP, S(348), S(106), S(96), S(30), d, (HMENU)IDCANCEL, g_inst, nullptr);
    for (HWND c : {lab, ed, hint, ok, ca}) SendMessageW(c, WM_SETFONT, (WPARAM)font, TRUE);
    SendMessageW(ed, EM_SETSEL, 0, -1);
    g_chatEditResult = 0;
    if (owner) EnableWindow(owner, FALSE);
    ShowWindow(d, SW_SHOW); SetForegroundWindow(d); SetFocus(ed);
    MSG m = {};
    bool quit = false;
    while (IsWindow(d)) {
        if (GetMessageW(&m, nullptr, 0, 0) <= 0) { quit = true; break; }
        if (m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE) { SendMessageW(d, WM_COMMAND, IDCANCEL, 0); continue; }
        if (!IsDialogMessageW(d, &m)) { TranslateMessage(&m); DispatchMessageW(&m); } // Enter = Salvar (botão padrão)
    }
    if (owner) { EnableWindow(owner, TRUE); SetForegroundWindow(owner); }
    DeleteObject(font);
    if (quit) { PostQuitMessage((int)m.wParam); return false; }
    return g_chatEditResult == IDOK;
}
static void EditChatButton(HWND owner) {
    if (!AskText(owner, T(L"Editar botão", L"Edit button", L"Editar botón"), T(L"Site (ou programa) que o botão do relógio abre:", L"Site (or program) the clock button opens:", L"Sitio (o programa) que abre el botón del reloj:"),
                 T(L"Em branco volta para o ChatGPT.", L"Leave blank to go back to ChatGPT.", L"En blanco vuelve a ChatGPT."), g_clock.app.c_str())) return;
    g_clock.app = NormalizeChatTarget(g_chatEditText); ClockSave(); ClockRender();
}
// Link iCal do Google Agenda: aparece coberto, como senha, e nunca é mostrado de volta.
static void EditGoogleLink(HWND owner) {
    const wchar_t* name = T(L"Google Agenda", L"Google Calendar", L"Google Calendar");
    if (!AskText(owner, name, T(L"Cole o endereço secreto no formato iCal (https://…/basic.ics):", L"Paste the secret address in iCal format (https://…/basic.ics):", L"Pega la dirección secreta en formato iCal (https://…/basic.ics):"),
                 T(L"No Google Agenda: Configurações › sua agenda › Integrar agenda.", L"In Google Calendar: Settings › your calendar › Integrate calendar.", L"En Google Calendar: Configuración › tu calendario › Integrar calendario."), L"", true)) return;
    std::string link;
    for (wchar_t c : g_chatEditText) link += c < 128 ? (char)c : '\x7F'; // fora do ASCII não faz parte de um link: o LinkPath recusa
    const std::string path = ical::LinkPath(link);
    if (!g_chatEditText.empty()) SecureZeroMemory(&g_chatEditText[0], g_chatEditText.size() * sizeof(wchar_t));
    if (!link.empty()) SecureZeroMemory(&link[0], link.size());
    g_chatEditText.clear();
    if (path.empty())
        MessageBoxW(owner, T(L"Este não é o endereço iCal do Google Agenda.\n\nEle começa com https://calendar.google.com/calendar/ical/ e termina com .ics.", L"This isn't a Google Calendar iCal address.\n\nIt starts with https://calendar.google.com/calendar/ical/ and ends with .ics.",
                             L"Esta no es la dirección iCal de Google Calendar.\n\nEmpieza con https://calendar.google.com/calendar/ical/ y termina con .ics."), name, MB_ICONINFORMATION);
    else if (!GcalConnect(path))
        MessageBoxW(owner, T(L"Não foi possível guardar o link cifrado neste PC. Nada foi salvo.", L"Couldn't store the encrypted link on this PC. Nothing was saved.", L"No se pudo guardar el enlace cifrado en este PC. No se guardó nada."), name, MB_ICONWARNING);
}
// Programas que a pessoa não quer no histórico, além dos quatro que ficam sempre de fora.
static void EditClipApps(HWND owner) {
    if (!AskText(owner, T(L"Programas ignorados", L"Ignored programs", L"Programas ignorados"), T(L"Outros programas, separados por ponto e vírgula (ex.: banco.exe):", L"Other programs, separated by semicolons (e.g. bank.exe):", L"Otros programas, separados por punto y coma (ej.: banco.exe):"),
                 T(L"KeePass, KeePassXC, 1Password e Bitwarden já ficam sempre de fora.", L"KeePass, KeePassXC, 1Password and Bitwarden are always left out.", L"KeePass, KeePassXC, 1Password y Bitwarden siempre quedan fuera."), ReadStr(L"ClipIgnore", L"").c_str())) return;
    std::wstring v;
    for (const std::wstring& a : clip::SplitApps(g_chatEditText)) { const std::wstring add = (v.empty() ? L"" : L"; ") + a; if (v.size() + add.size() < 250) v += add; }
    WriteStr(L"ClipIgnore", v);
}

static std::string RunSelfTest();
#include "Inspect.inc.h" // Configurações › Sistema › Avançado › Inspeção do Vizu

// Escolhe uma cor (0xRRGGBB) no seletor do Windows; true se mudou.
static bool PickRgb(DWORD& c) {
    static COLORREF custom[16];
    CHOOSECOLORW cc = {sizeof(cc)};
    cc.hwndOwner = g_settingsWnd; cc.lpCustColors = custom; cc.Flags = CC_FULLOPEN | CC_RGBINIT;
    cc.rgbResult = RGB(c >> 16 & 255, c >> 8 & 255, c & 255);
    if (!ChooseColorW(&cc)) return false;
    c = GetRValue(cc.rgbResult) << 16 | GetGValue(cc.rgbResult) << 8 | GetBValue(cc.rgbResult);
    return true;
}
// ---------- deslizantes: id = botão "menos" (id + 1 = "mais"); as setas do teclado andam um passo ----------
struct SliderDef { int id, lo, hi, step; };
static bool SliderFor(int id, SliderDef& d) {
    static const SliderDef k[] = {{kDelayMinus, 150, 3000, 50}, {kQualMinus, 50, 100, 1}, {kWebpMinus, 30, 100, 5}, {kDiskLimMinus, 5, 30, 5}, {kAiWarnMinus, 5, 90, 5},
        {kAiCritMinus, 10, 100, 5}, {kWcOpMinus, 10, 100, 10}, {kWcSizeMinus, 1, 100, 5}, {kCalOpMinus, 0, 90, 5}, {kEyeSizeMinus, 30, 100, 10},
        {kRainOpacityMinus, 5, 60, 5}, {kRainCycleMinus, 10, 40, 5}, {kRainHeadMinus, 0, 60, 5}, {kIsleSizeMinus, 80, 120, 5}};
    for (const SliderDef& e : k) if (id == e.id || id == e.id + 1) {
        d = e;
        return true;
    }
    return false;
}
static int SliderGet(int id) {
    switch (id) {
    case kDelayMinus: return (int)g_cfg.altDelay;
    case kQualMinus: return (int)g_cfg.quality;
    case kWebpMinus: return (int)g_cfg.webpQuality;
    case kDiskLimMinus: return (int)ReadDword(L"DiskLimit", 10);
    case kAiWarnMinus: return NotchWarn();
    case kAiCritMinus: return NotchCrit();
    case kWcOpMinus: return (int)g_cfg.wcOpacity;
    case kWcSizeMinus: return (int)g_cfg.wcSize;
    case kCalOpMinus: return (int)g_cfg.calOpacity;
    case kEyeSizeMinus: return (int)g_cfg.eyeSize;
    case kRainOpacityMinus: return (int)g_cfg.rainOpacity;
    case kRainCycleMinus: return (int)g_cfg.rainCycleMs / 1000;
    case kIsleSizeMinus: return IslandSize();
    default: return (int)g_cfg.rainHeadRatio;
    }
}
static int SliderSnap(const SliderDef& d, float v) {
    int lo = d.id == kAiCritMinus ? NotchWarn() + 5 : d.lo; // o crítico fica sempre acima do de atenção
    return max(lo, min(d.hi, (int)lroundf(v / d.step) * d.step));
}
static void SliderPut(int id, int v) { // grava nas mesmas chaves de antes e aplica na hora
    switch (id) {
    case kDelayMinus: g_cfg.altDelay = v; SaveConfig(); UpdateHotkeys(); return;
    case kQualMinus: g_cfg.quality = v; SaveConfig(); return;
    case kWebpMinus: g_cfg.webpQuality = v; SaveConfig(); return;
    case kDiskLimMinus: WriteDword(L"DiskLimit", (DWORD)v); WidgetsRenderAll(); return;
    case kAiWarnMinus: WriteDword(L"AiWarn", (DWORD)v); if (NotchCrit() < v + 5) WriteDword(L"AiCrit", (DWORD)(v + 5)); NotchApply(); return;
    case kAiCritMinus: WriteDword(L"AiCrit", (DWORD)v); NotchApply(); return;
    case kWcOpMinus: g_cfg.wcOpacity = v; SaveConfig(); WallApply(); return;
    case kWcSizeMinus: g_cfg.wcSize = v; SaveConfig(); WallApply(); return;
    case kCalOpMinus: g_cfg.calOpacity = v; SaveConfig(); WallCalRender(); return;
    case kEyeSizeMinus: g_cfg.eyeSize = v; SaveConfig(); WallApply(); return;
    case kIsleSizeMinus: WriteDword(L"IslandSize", (DWORD)v); IslandEach([] { if (IslandHides()) IslandPeek(2500); else IslandRender(true); }); NotchRender(); return;
    case kRainOpacityMinus: g_cfg.rainOpacity = v; break;
    case kRainCycleMinus: g_cfg.rainCycleMs = v * 1000; break;
    case kRainHeadMinus: g_cfg.rainHeadRatio = v; break;
    default: return;
    }
    rain::UpdateConfig(RainCfg()); SaveConfig(); ApplyTheme();
}
static void PresetTouched(int id) { // mexer numa opção do preset passa o "Estilo de uso" para Personalizado
    if (!g_lite && g_preset != kPresetCustom && PresetOption(id)) { g_preset = kPresetCustom; WriteDword(L"SettingsPreset", kPresetCustom); }
}
static void SliderCommit(int id, int v) { // soltou o deslizante
    if (v == SliderGet(id)) return;
    PresetTouched(id); SliderPut(id, v); SetToast(T(L"Salvo", L"Saved", L"Guardado"));
}
// ---------- voltar e avançar entre as páginas ----------
static void SettingsShow(const SetHist& e) {
    if (g_capHot) CaptureHotkey(g_capHot);
    g_setNav = e.nav; g_setPage = e.page; g_setScroll = e.scroll; g_setQuery.clear(); g_searchFocus = false; g_pageT0 = ui::AnimMs();
    // o foco do teclado acompanha a página (e fica no botão Voltar ou Avançar enquanto ele responder)
    if (g_setFocus && !(g_setFocus == kNavBack && g_histAt > 0) && !(g_setFocus == kNavFwd && g_histAt + 1 < g_hist.size())) g_setFocus = e.page ? (int)kBack : kNav0 + e.nav;
}
static void SettingsGo(int nav, int page) { // abre uma página nova; a rolagem da atual fica guardada
    if (g_hist.empty()) { g_hist.push_back({g_setNav, g_setPage, 0}); g_histAt = 0; }
    g_hist[g_histAt].scroll = g_setScroll;
    if (nav != g_setNav || page != g_setPage) {
        g_hist.resize(g_histAt + 1);
        g_hist.push_back({nav, page, 0}); g_histAt = g_hist.size() - 1;
    }
    SettingsShow({nav, page, 0});
}
static bool SettingsCanStep(int d) { return d < 0 ? g_histAt > 0 || !g_setQuery.empty() : g_histAt + 1 < g_hist.size() && g_setQuery.empty(); }
static void SettingsStep(int d) { // -1 = voltar, 1 = avançar
    if (!SettingsCanStep(d)) return;
    if (g_setQuery.empty()) { g_hist[g_histAt].scroll = g_setScroll; g_histAt += d; }
    SettingsShow(g_hist.empty() ? SetHist{g_setNav, g_setPage, 0} : g_hist[g_histAt]); // na busca, voltar só sai da busca
}
static void SettingsAsk(int what) { // confirmação em vidro; pelo teclado o foco vai para Cancelar e depois volta
    if (what) { g_askFrom = g_setFocus; if (g_setFocus) g_setFocus = kUninstNo; }
    else { if (g_setFocus) g_setFocus = g_askFrom; g_askFrom = 0; }
    g_ask = what;
}
static void RestartSelf(const wchar_t* args = L"");
static void SettingsActionImpl(int id) {
    if (g_searchFocus && id != kSearchBox) g_searchFocus = false; // clicar fora tira o foco da busca
    if (g_capHot && GlobalKeyIndex(id) < 0) CaptureHotkey(g_capHot); // clicar em outro lugar cancela a captura
    PresetTouched(id);
    SliderDef sd;
    if (id >= kHkRest0 && id <= kHkRestLast) { // restaurar um atalho; se a tecla padrão estiver em uso, a linha avisa
        if (SetGlobalHotkey(id - kHkRest0, kGlobalKeys[id - kHkRest0].def)) SetToast(T(L"Atalho restaurado", L"Shortcut restored", L"Atajo restaurado"));
        return;
    }
    if (id >= kWSel0 && id <= kWSelLast) { g_wSel = id - kWSel0; return; }
    if (id >= kWAdd0 && id <= kWAddLast) { // adicionar: liga e já mostra os ajustes dele
        static const int tog[5] = {kTogDiskW, kTogPerfW, kTogAiW, kTogBatW, kTogMusicW};
        g_wSel = id - kWAdd0;
        if (!WidgetOn(kWOrder[g_wSel])) SettingsActionImpl(tog[g_wSel]);
        return;
    }
    if (SliderFor(id, sd)) { SliderPut(sd.id, SliderSnap(sd, (float)(SliderGet(sd.id) + (id == sd.id ? -sd.step : sd.step)))); return; }
    switch (id) {
    case kPreset0: case kPreset1: case kPreset2: ApplyPreset(id - kPreset0); return;
    // v20: navegação, busca, Teclado e confirmação de desinstalar
    case kNavToggle: g_navMini = !g_navMini; g_searchFocus = false; return;
    case kSearchBox: g_navMini = false; g_searchFocus = true; g_setFocus = 0; return;
    case kKeysReset: // os atalhos globais voltam ao padrão do Vizu
        for (const GlobalKey& k : kGlobalKeys) WriteDword(k.key, k.def);
        g_capFail = false; RegisterGlobalHotkeys(); SetToast(T(L"Atalhos restaurados", L"Shortcuts restored", L"Atajos restaurados")); return;
    case kUninstNo: SettingsAsk(kAskNone); return;
    case kNavBack: SettingsStep(-1); return;
    case kNavFwd: SettingsStep(1); return;
    case kBtnMax: ShowWindow(g_settingsWnd, IsZoomed(g_settingsWnd) ? SW_RESTORE : SW_MAXIMIZE); return;
    case kAnim0: case kAnim1: case kAnim2: g_cfg.animSpeed = (DWORD)(id - kAnim0); ui::SetAnimSpeed(kAnimRate[g_cfg.animSpeed]); break;
    case kBtnReset: SettingsAsk(kAskReset); return;
    case kResetYes: // o Vizu reinicia: a instância nova apaga os ajustes (ResetSettings) e abre como recém-instalada
        g_ask = kAskNone;
        if (g_clock.docked) ClockDock(false); // devolve o relógio do Windows à barra
        RestartSelf(L"/reset-settings /settings");
        return;
    case kTogChat: g_clock.chat = !g_clock.chat; WriteDword(L"ClockChat", g_clock.chat); ClockSync(); return;
    case kChatEdit: EditChatButton(g_settingsWnd); return;
    case kTogOcrBtn: g_clock.ocrBtn = !g_clock.ocrBtn; WriteDword(L"ClockOcr", g_clock.ocrBtn); ClockSync(); return;
    case kHkOcr: case kHkClean: case kHkRec: case kHkAgenda: case kHkFocus: case kHkPlay: case kHkClip: case kHkSettings: CaptureHotkey(id); return;
    case kTogClip: WriteDword(L"ClipOn", !ClipOn()); ClipSync(); ClipRepaint(); return;
    case kClipOpen: OpenClipWindow(); return;
    case kClipApps: EditClipApps(g_settingsWnd); return;
    case kGcLink: EditGoogleLink(g_settingsWnd); return;
    case kGcNow: GcalRefresh(); return;
    case kGcOff: GcalForget(); return;
    case kTogRecBtn: g_clock.recBtn = !g_clock.recBtn; WriteDword(L"ClockRec", g_clock.recBtn); ClockSync(); return;
    case kRecOpen: OpenRecordBar(); return;
    case kAdv0: case kAdv1: case kAdv2: case kAdv3: case kAdv4: case kAdv5: g_advOpen[id - kAdv0] = !g_advOpen[id - kAdv0]; return;
    case kLinkAbout: case kLinkThanks: SettingsGo(g_setNav, id == kLinkAbout ? 1 : 2); return;
    case kLinkTerms: SettingsGo(g_setNav, 3); return;
    case kBack: // de volta à página de onde veio, na mesma altura
        if (g_histAt && g_histAt < g_hist.size() && g_hist[g_histAt - 1].nav == g_setNav && !g_hist[g_histAt - 1].page) SettingsStep(-1); else SettingsGo(g_setNav, 0);
        return;
    case kBtnUninstall: SettingsAsk(kAskUninst); return; // v20: primeiro a confirmação em vidro
    case kUninstYes: { // o desinstalador pergunta antes e fecha o Vizu
        g_ask = kAskNone;
        wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
        DestroyWindow(g_settingsWnd);
        ShellExecuteW(nullptr, L"open", exe, L"/uninstall", nullptr, SW_SHOWNORMAL);
        return;
    }
    case kBtnLiteUpgrade: ShellExecuteW(nullptr, L"open", L"https://github.com/thiagohcrispim-web/vizu/releases/latest", nullptr, nullptr, SW_SHOWNORMAL); return;
    case kTogSpace: g_cfg.space = !g_cfg.space; break;
    case kTogAlt: g_cfg.alt = !g_cfg.alt; break;
    case kDpi72: g_cfg.dpi300 = false; break;
    case kDpi300: g_cfg.dpi300 = true; break;
    case kPdfSmall: g_cfg.pdfRaw = false; break;
    case kPdfRaw: g_cfg.pdfRaw = true; break;
    case kVecText: g_cfg.vectorTextPaths = false; break;
    case kVecCurves: g_cfg.vectorTextPaths = true; break;
    case kTogAuto: SetAutostart(!AutostartEnabled()); break;
    case kBtnFolder: {
        wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
        PIDLIST_ABSOLUTE pidl = nullptr;
        if (SUCCEEDED(SHParseDisplayName(exe, nullptr, &pidl, 0, nullptr))) { SHOpenFolderAndSelectItems(pidl, 0, nullptr, 0); CoTaskMemFree(pidl); }
        return;
    }
    case kBtnQuit: DestroyWindow(g_settingsWnd); PostMessage(g_wnd, WM_CLOSE, 0, 0); return;
    case kTogPicker: g_cfg.picker = !g_cfg.picker; break;
    case kNeon0: case kNeon1: case kNeon2: case kNeon3: case kNeon4: case kNeon5:
        if (g_cfg.themeMode != ui::kThemeCrispy) { SetToast(T(L"Disponível no tema Crispy", L"Available in the Crispy theme", L"Disponible en el tema Crispy")); return; } // a escolha guardada continua
        g_cfg.neon = kNeonPresets[id - kNeon0]; ui::NeonColor() = g_cfg.neon; SaveConfig(); ApplyTheme(); return;
    case kNeonRgb: {
        if (g_cfg.themeMode != ui::kThemeCrispy) { SetToast(T(L"Disponível no tema Crispy", L"Available in the Crispy theme", L"Disponible en el tema Crispy")); return; }
        static COLORREF custom[16];
        for (int i = 0; i < 6; ++i) custom[i] = RGB(kNeonPresets[i] >> 16, kNeonPresets[i] >> 8 & 255, kNeonPresets[i] & 255);
        CHOOSECOLORW cc = {sizeof(cc)};
        cc.hwndOwner = g_settingsWnd; cc.lpCustColors = custom; cc.Flags = CC_FULLOPEN | CC_RGBINIT;
        cc.rgbResult = RGB(g_cfg.neon >> 16, g_cfg.neon >> 8 & 255, g_cfg.neon & 255);
        if (ChooseColorW(&cc)) {
            g_cfg.neon = GetRValue(cc.rgbResult) << 16 | GetGValue(cc.rgbResult) << 8 | GetBValue(cc.rgbResult);
            ui::NeonColor() = g_cfg.neon; SaveConfig(); ApplyTheme();
        }
        return;
    }
    case kClockOn: ClockEnable(!g_clock.time); break;
    case kClockFont: if (PickFont(g_settingsWnd, &g_clock.font, &g_clock.fontPx)) { ClockSave(); ClockRender(); } break;
    case kPomoT0: case kPomoT1: case kPomoT2: g_clock.pomoTimes = id - kPomoT0; ClockSave(); break;
    case kPomoC0: case kPomoC1: case kPomoC2: case kPomoC3: g_clock.pomoColors = id - kPomoC0; ClockSave(); ClockRender(); break;
    case kTheftHist: ShowTheftHistory(); return;
    case kClk100: case kClk90: case kClk70: { static const int pc[3] = {100, 90, 70}; g_clock.scalePct = pc[id - kClk100]; WriteDword(L"ClockScale", g_clock.scalePct); ClockRender(); break; }
    case kClockDock: ClockDock(!g_clock.docked); break;
    case kSte: StartHearts(g_settingsWnd); return;
    case kPrimao: StartGame(); return; // segredo: sem destaque nenhum
    case kOcrOn:
        g_clock.ocr = !g_clock.ocr; WriteDword(L"OcrOn", g_clock.ocr);
        RegisterGlobalHotkeys();
        ClockRender(); break;
    case kOcrKeep: case kOcrJoin: WriteDword(L"OcrJoin", id == kOcrJoin); break;
    case kOcrLang: ShellExecuteW(nullptr, L"open", L"ms-settings:regionlanguage", nullptr, nullptr, SW_SHOWNORMAL); return;
    case kUiFont: {
        std::wstring f = g_uiFont.empty() ? DefaultUiFont() : g_uiFont;
        if (PickFont(g_settingsWnd, &f, nullptr)) { g_uiFont = f == DefaultUiFont() ? L"" : f; WriteStr(L"UiFont", g_uiFont); ApplyTheme(); }
        return;
    }
    case kTogTempDel: g_cfg.tempPermanent = !g_cfg.tempPermanent; break;
    case kClOpen: OpenCleanWindow(); return;
    case kTogClockClean: g_clock.clean = !g_clock.clean; WriteDword(L"ClockClean", g_clock.clean); ClockSync(); return;
    case kAge1: case kAge7: case kAge30: WriteDword(L"CleanAgeDays", id == kAge1 ? 1 : id == kAge7 ? 7 : 30); return;
    case kTogCleanBin: WriteDword(L"CleanRecycle", !ReadDword(L"CleanRecycle", 1)); return;
    case kTogDiskW: WriteDword(L"DiskWidget", !WidgetOn(kWDisk)); WidgetEnable(kWDisk, WidgetOn(kWDisk)); return;
    case kTogPerfW: WriteDword(L"PerfWidget", !WidgetOn(kWPerf)); WidgetEnable(kWPerf, WidgetOn(kWPerf)); return;
    case kTogIsle: WriteDword(L"Island", !IslandOn()); IslandSync(); return;
    case kIsleForm0: case kIsleForm1: WriteDword(L"IslandForm", (DWORD)(id - kIsleForm0)); IslandEach([] { if (IslandHides()) IslandPeek(2500); else IslandRender(true); }); return; // a pílula aparece e depois se esconde
    case kIsleEdge0: case kIsleEdge1: case kIsleEdge2: case kIsleEdge3: IslandPlaceSave({id - kIsleEdge0, 500}); IslandEach([] { if (IslandHides()) IslandPeek(2500); else IslandRender(true); }); NotchRender(); return;
    case kTogIsleHide: WriteDword(L"IslandHide", !IslandHides()); IslandEach([] { if (IslandHides()) IslandPeek(2500); else IslandRender(true); }); return;
    case kIsleOpen0: case kIsleOpen1: WriteDword(L"IslandOpen", (DWORD)(id - kIsleOpen0)); return;
    case kTogIsleClaude: // ligar mostra antes o que muda no settings.json; desligar tira só o trecho do Vizu
        g_clh.at = 0;
        if (ClaudeOn()) SetToast(ClaudeUndo() ? T(L"Removido do Claude Code", L"Removed from Claude Code", L"Quitado de Claude Code") : T(L"Não foi possível alterar o settings.json", L"Couldn't change settings.json", L"No se pudo cambiar settings.json"));
        else if (ClaudePlan()) SettingsAsk(kAskClaude);
        else SetToast(T(L"O settings.json tem um erro. Nada foi alterado", L"settings.json has an error. Nothing was changed", L"settings.json tiene un error. No se cambió nada"));
        return;
    case kClaudeYes: {
        SettingsAsk(kAskNone);
        const int r = ClaudeApply();
        SetToast(r == kClOk ? T(L"Avisos do Claude Code ligados", L"Claude Code alerts on", L"Avisos de Claude Code activados")
               : r == kClChanged ? T(L"O arquivo mudou agora há pouco. Tente de novo", L"The file just changed. Try again", L"El archivo acaba de cambiar. Inténtalo de nuevo")
               : T(L"Não foi possível alterar o settings.json", L"Couldn't change settings.json", L"No se pudo cambiar settings.json"));
        return;
    }
    case kTogIsleDrop: WriteDword(L"IslandDrop", !IslandReceives()); return;
    case kTogIsleLive: WriteDword(L"IslandLive", !IslandLive()); IslandSync(); return;
    case kIsleMon0: case kIsleMon1: case kIsleMon2: case kIsleMon3: IslandMonToggle(id - kIsleMon0); IslandSync(); return;
    case kIsleSpeed0: case kIsleSpeed1: case kIsleSpeed2: WriteDword(L"IslandSpeed", (DWORD)(id - kIsleSpeed0)); IslandSetSpeed(); return;
    case kIsleTab0: case kIsleTab1: case kIsleTab2: case kIsleTab3: case kIsleTab4: IslandTabToggle(id - kIsleTab0); IslandRenderAll(); return;
    case kIsleBlk0: case kIsleBlk1: case kIsleBlk2: case kIsleBlk3: case kIsleBlk4: case kIsleBlk5: IslandBlockToggle(id - kIsleBlk0); IslandRenderAll(); return;
    case kTogAiW: WriteDword(L"AiWidget", !WidgetOn(kWAi)); WidgetEnable(kWAi, WidgetOn(kWAi)); return;
    case kTogBatW: WriteDword(L"BatWidget", !WidgetOn(kWBat)); WidgetEnable(kWBat, WidgetOn(kWBat)); return;
    case kAiInstall: ClaudeInstallAndLogin(); return;
    case kAiEdge0: case kAiEdge1: case kAiEdge2: case kAiEdge3: { int i = id - kAiEdge0; NotchSetEdge(i == 0 ? kEdgeLeft : i == 1 ? kEdgeRight : i == 2 ? kEdgeTop : kEdgeBottom); return; }
    case kAiRecenter: NotchRecenter(); return;
    case kAiShowLeft: WriteDword(L"AiShowLeft", !ReadDword(L"AiShowLeft", 0)); NotchApply(); return;
    case kAiLimReset: WriteDword(L"AiWarn", 75); WriteDword(L"AiCrit", 90); NotchApply(); return;
    case kAiWeek0: case kAiWeek1: case kAiWeek2: WriteDword(L"AiWeekRing", (DWORD)(id - kAiWeek0)); NotchApply(); return;
    case kAiShow0: case kAiShow1: case kAiShow2: WriteDword(L"AiShow", (DWORD)(id - kAiShow0)); NotchApply(); return;
    case kAiHideFull: WriteDword(L"AiHideFull", !ReadDword(L"AiHideFull", 1)); NotchApply(); return;
    case kAiNotify: WriteDword(L"AiResetNotify", !ReadDword(L"AiResetNotify", 1)); return;
    case kAiSound: WriteDword(L"AiResetSound", !ReadDword(L"AiResetSound", 1)); return;
    case kAiPreview: NotchToastShow(0, 0, true); return;
    case kAiSize0: case kAiSize1: case kAiSize2: WriteDword(L"AiSize", (DWORD)(id - kAiSize0)); NotchApply(); return;
    case kTogMusicW: WriteDword(L"MusicWidget", !WidgetOn(kWMusic)); WidgetEnable(kWMusic, WidgetOn(kWMusic)); return;
    case kTogMusicCompact: WriteDword(L"MusicCompact", !ReadDword(L"MusicCompact", 0)); WidgetsRenderAll(); return;
    case kTogMusicDock: if (!WidgetOn(kWMusic)) { WriteDword(L"MusicDocked", !ReadDword(L"MusicDocked", 0)); return; } WidgetDock(kWMusic, !g_wd[kWMusic].docked); return;
    case kTogBatDock: if (!WidgetOn(kWBat)) { WriteDword(L"BatDocked", !ReadDword(L"BatDocked", 0)); return; } WidgetDock(kWBat, !g_wd[kWBat].docked); return;
    case kTogDiskWarn: WriteDword(L"DiskWarn", !ReadDword(L"DiskWarn", 1)); WidgetsRenderAll(); return;
    case kDiskAll0: case kDiskAll1:
        WriteDword(L"DiskAll", id == kDiskAll1); WidgetsRenderAll();
        if (ReadDword(L"PerfWidgetX", 0x80000000) == 0x80000000 && WidgetOn(kWPerf)) { WidgetEnable(kWPerf, false); WidgetEnable(kWPerf, true); } // não arrastado: desce junto
        return;
    case kTheftOn: if (g_clock.theft) ToggleTheft(); g_clock.theftOn = !g_clock.theftOn; WriteDword(L"ClockTheft", g_clock.theftOn); ClockSync(); break;
    case kFocoOn: if (g_clock.phase) PomoStop(); g_clock.pomoOn = !g_clock.pomoOn; WriteDword(L"ClockPomo", g_clock.pomoOn); ClockSync(); break;
    case kAgendaOn: g_clock.agendaOn = !g_clock.agendaOn; WriteDword(L"ClockAgenda", g_clock.agendaOn); ClockRender(); if (g_clock.agendaOn) GcalNow(); break;
    case kTheme0: case kTheme1: case kTheme2: case kTheme3: case kTheme4:
        g_cfg.themeMode = id == kTheme4 ? ui::kThemeClassic : id - kTheme0; SaveConfig(); ApplyTheme();
        if (g_settingsWnd) ui::EnableGlass(g_settingsWnd, g_theme.dark);
        return;
    case kTogTray: g_cfg.tray = !g_cfg.tray; SaveConfig(); UpdateTrayIcon(); return;
    case kTogUpdate: g_cfg.autoUpdate = !g_cfg.autoUpdate; break;
    case kTogReports: diag::SetConsent(!diag::Consent()); diag::Log(diag::Consent() ? "envio de relatórios: aceito" : "envio de relatórios: recusado"); break;
    case kBtnUpdate: CheckForUpdates(true); return;
    case kBtnFolders: ShellExecuteW(nullptr, L"open", L"notepad.exe", (L"\"" + FolderListPath(true) + L"\"").c_str(), nullptr, SW_SHOWNORMAL); return;
    case kLangPt: case kLangEn: case kLangEs: {
        DWORD v = (DWORD)(id - kLangPt + 1);
        RegSetKeyValueW(HKEY_CURRENT_USER, L"Software\\DesignThumbs", L"Language", REG_DWORD, &v, sizeof(v));
        i18n::Load();
        return;
    }
    // WallEngine: WallClock e calendário no fundo
    case kTutOpen: OpenTutorial(); return;
    case kWcOn: g_cfg.wcOn = !g_cfg.wcOn; SaveConfig(); WallApply(); return;
    case kWcGlass: g_cfg.wcGlass = !g_cfg.wcGlass; SaveConfig(); WallApply(); return;
    case kWcFont: { std::wstring f = g_cfg.wcFont.empty() ? std::wstring(g_uiFont.empty() ? DefaultUiFont() : g_uiFont.c_str()) : g_cfg.wcFont;
        if (PickFont(g_settingsWnd, &f, nullptr, &g_cfg.wcFontWeight, &g_cfg.wcFontItalic)) { g_cfg.wcFont = f; SaveConfig(); WallApply(); } return; }
    case kWcCol0: case kWcCol1: case kWcCol2: if (PickRgb(g_cfg.wcColor[id - kWcCol0])) { SaveConfig(); WallApply(); } return;
    case kWcColMinus: if (g_cfg.wcCount > 1) { --g_cfg.wcCount; SaveConfig(); WallApply(); } return;
    case kWcColPlus: if (g_cfg.wcCount < 3) { ++g_cfg.wcCount; SaveConfig(); WallApply(); } return;
    case kCalOn: g_cfg.calOn = !g_cfg.calOn; SaveConfig(); WallApply(); return;
    case kCalBox: if (PickRgb(g_cfg.calBox)) { SaveConfig(); WallCalRender(); } return;
    case kCalNum: if (PickRgb(g_cfg.calNum)) { SaveConfig(); WallCalRender(); } return;
    case kCalReset: g_cfg.calBox = 0x000000; g_cfg.calOpacity = 40; g_cfg.calNum = 0xFFFFFF; g_cfg.calScale = 100; SaveConfig(); WallCalPlace(); return;
    // Chuva digital (tema Classic) - PLANO-CHUVA-DIGITAL
    case kLive0: case kLive1: case kLive2:
        g_cfg.rainEnabled = id == kLive1; g_cfg.eyeOn = id == kLive2;
        SaveConfig(); WallApply(); return;
    case kEyeGrid0: case kEyeGrid1: g_cfg.eyeGrid = id - kEyeGrid0; SaveConfig(); WallApply(); return;
    case kRainEnabled:
        g_cfg.rainEnabled = !g_cfg.rainEnabled;
        rain::UpdateConfig(RainCfg());
        SaveConfig(); ApplyTheme(); return;
    case kRainColor0: case kRainColor1: case kRainColor2: case kRainColor3: case kRainColor4: {
        static const UINT rainColors[5] = {0x0E1014, 0xFF6633, 0x00FF88, 0x00AAFF, 0xFF0066};
        g_cfg.rainColor = rainColors[id - kRainColor0];
        rain::UpdateConfig(RainCfg());
        SaveConfig(); ApplyTheme(); return;
    }
    case kRainColorCustom: {
        static COLORREF custom[16];
        for (int i = 0; i < 5; ++i) custom[i] = RGB(0x0E1014 >> 16, 0x0E1014 >> 8 & 255, 0x0E1014 & 255);
        CHOOSECOLORW cc = {sizeof(cc)};
        cc.hwndOwner = g_settingsWnd; cc.lpCustColors = custom; cc.Flags = CC_FULLOPEN | CC_RGBINIT;
        cc.rgbResult = RGB(g_cfg.rainColor >> 16, g_cfg.rainColor >> 8 & 255, g_cfg.rainColor & 255);
        if (ChooseColorW(&cc)) {
            g_cfg.rainColor = GetRValue(cc.rgbResult) << 16 | GetGValue(cc.rgbResult) << 8 | GetBValue(cc.rgbResult);
            rain::UpdateConfig(RainCfg());
            SaveConfig(); ApplyTheme();
        }
        return;
    }
    case kRainChar0: case kRainChar1: case kRainChar2:
        g_cfg.rainCharset = id - kRainChar0;
        rain::UpdateConfig(RainCfg());
        SaveConfig(); ApplyTheme(); return;
    case kRainFps0: case kRainFps1: case kRainFps2: {
        static const int fpsVals[3] = {20, 24, 30};
        g_cfg.rainFps = fpsVals[id - kRainFps0];
        rain::UpdateConfig(RainCfg());
        SaveConfig(); ApplyTheme(); return;
    }
    case kRainCustomChars: {
        wchar_t buf[101];
        swprintf(buf, 101, L"%ls", g_cfg.rainCustomChars.c_str());
        // Simple input dialog using MessageBox - could be improved
        // For now just show current value
        MessageBoxW(g_settingsWnd, (std::wstring(T(L"Clique em \"OK\" para manter os caracteres atuais ou \"Cancelar\" para limpar.\nCaracteres atuais: ", L"Click OK to keep current characters or Cancel to clear.\nCurrent: ", L"Haz clic en OK para mantener los caracteres actuales o Cancelar para borrar.\nActuales: ")) + g_cfg.rainCustomChars).c_str(), T(L"Caracteres personalizados", L"Custom characters", L"Caracteres personalizados"), MB_OKCANCEL);
        return;
    }
    case kBtnClose: CloseSettings(); return;
    case kInspect: StartInspection(); return;
    case kRingReset: { // apaga os 8 atalhos de programas do menu radial (pede confirmação)
        if (MessageBoxW(g_settingsWnd, T(L"Apagar os 8 atalhos de programas do menu radial?\nOs espaços voltam a mostrar \"Clique para definir o atalho\".",
                                         L"Delete the 8 program shortcuts of the radial menu?\nThe slots go back to \"Click to set the shortcut\".",
                                         L"¿Borrar los 8 accesos de programas del menú radial?\nLos espacios vuelven a mostrar \"Haz clic para definir el acceso\"."),
                        T(L"Resetar atalhos do menu radial", L"Reset radial menu shortcuts", L"Restablecer accesos del menú radial"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES) return;
        for (int i = 0; i < kRingApps; ++i) RegDeleteKeyValueW(HKEY_CURRENT_USER, kCfgKey, RingAppName(i).c_str());
        return;
    }
    default: return;
    }
    SaveConfig();
    UpdateHotkeys();
}
// Ações que só navegam ou abrem algo não mostram o aviso "Salvo".
static bool SilentAction(int id) {
    if ((id >= kNav0 && id <= kNav7) || (id >= kSearch0 && id <= kSearchLast) || (id >= kAdv0 && id <= kAdv5)) return true;
    if (id >= kTip0 && id <= kTipLast) return true; // dica: não faz nada
    if ((id >= kHkRest0 && id <= kHkRestLast) || (id >= kWSel0 && id <= kWSelLast) || GlobalKeyIndex(id) >= 0) return true; // restaurar tem o próprio aviso
    switch (id) {
    case kTogIsleClaude: case kClaudeYes: case kNavToggle: case kSearchBox: case kKeysReset: case kUninstYes: case kUninstNo: case kBtnUninstall: case kBtnReset: case kResetYes: case kNavBack: case kNavFwd: case kBtnMax: case kLinkAbout: case kLinkThanks: case kLinkTerms:
    case kBack: case kBtnClose: case kTutOpen: case kClOpen: case kRecOpen: case kClipOpen: case kClipApps: case kGcLink: case kGcNow: case kGcOff: case kBtnFolder: case kBtnFolders:
    case kBtnQuit: case kInspect: case kChatEdit: case kOcrLang: case kAiPreview: case kTheftHist: case kBtnUpdate: case kBtnLiteUpgrade: case kSte:
    case kPrimao: case kAiInstall: case kUiFont: case kClockFont: case kWcFont: case kWcCol0: case kWcCol1: case kWcCol2: case kCalBox: case kCalNum:
    case kNeonRgb: case kRainColorCustom: case kRainCustomChars: case kRingReset: case kAiRecenter: case kNeon0: case kNeon1: case kNeon2:
    case kNeon3: case kNeon4: case kNeon5: return true;
    default: return false;
    }
}
static void SettingsAction(int id) {
    if (id >= kSearch0 && id <= kSearchLast) { // resultado da busca: abre a página do ajuste
        size_t i = (size_t)(id - kSearch0);
        if (i >= g_searchHitPage.size()) return;
        if (g_searchHitW[i] >= 0) g_wSel = g_searchHitW[i]; // ajuste de um widget: abre com o painel dele, mesmo desligado
        id = kNav0 + g_searchHitPage[i];
    }
    if (id >= kNav0 && id <= kNav7) { // troca de página
        SettingsGo(id - kNav0, 0);
        return;
    }
    bool neonCrispy = id >= kNeon0 && id <= kNeon5 && g_cfg.themeMode == ui::kThemeCrispy;
    SettingsActionImpl(id);
    if (neonCrispy) SetToast(T(L"Cor de destaque alterada", L"Accent color changed", L"Color de acento cambiado"));
    else if (!SilentAction(id)) SetToast(T(L"Salvo", L"Saved", L"Guardado"));
}

// v20: nomes das páginas e índice da busca (título do ajuste, recurso pai e página)
static const wchar_t* PageName(int pg) {
    switch (pg) {
    case kPgGeral: return T(L"Geral", L"General", L"General");
    case kPgVer: return T(L"Visualizar", L"Preview", L"Visualizar");
    case kPgConv: return T(L"Converter", L"Convert", L"Convertir");
    case kPgRelogio: return T(L"Relógio e Agenda", L"Clock and Agenda", L"Reloj y Agenda");
    case kPgWidgets: return L"Widgets";
    case kPgIsle: return T(L"Ilha", L"Island", L"Isla");
    case kPgFerr: return T(L"Ferramentas", L"Tools", L"Herramientas");
    case kPgWall: return L"Wall Engine";
    default: return T(L"Teclado", L"Keyboard", L"Teclado");
    }
}
struct SIdx { int page; const wchar_t* title; const wchar_t* parent; int w = -1; }; // w: widget do ajuste (ordem de kWOrder)
static std::vector<SIdx> SearchIndex() {
    const wchar_t* atalho = T(L"Atalho", L"Shortcut", L"Atajo");
    const wchar_t* clipName = T(L"Área de transferência", L"Clipboard", L"Portapapeles");
    const wchar_t* limpeza = T(L"Ferramenta de Limpeza do PC", L"PC Cleanup tool", L"Herramienta de Limpieza del PC");
    const wchar_t* ocr = T(L"Ler texto da tela - OCR", L"Read screen text - OCR", L"Leer texto de la pantalla - OCR");
    const wchar_t* gravar = T(L"Gravar tela", L"Record screen", L"Grabar pantalla");
    const wchar_t* botao = T(L"Crie seu Botão de Atalho Personalizado", L"Create your Custom Shortcut Button", L"Crea tu Botón de Atajo Personalizado");
    return {
        {kPgGeral, T(L"Tutorial", L"Tutorial", L"Tutorial"), nullptr},
        {kPgGeral, T(L"Abrir com o Windows", L"Open with Windows", L"Abrir con Windows"), nullptr},
        {kPgGeral, T(L"Pasta do programa", L"Program folder", L"Carpeta del programa"), nullptr},
        {kPgGeral, T(L"Fechar o Vizu", L"Quit Vizu", L"Cerrar Vizu"), nullptr},
        {kPgGeral, T(L"Desinstalar o Vizu", L"Uninstall Vizu", L"Desinstalar Vizu"), nullptr},
        {kPgGeral, T(L"Tema", L"Theme", L"Tema"), nullptr},
        {kPgGeral, T(L"Cor de destaque", L"Accent color", L"Color de acento"), nullptr},
        {kPgGeral, T(L"Velocidade da animação", L"Animation speed", L"Velocidad de la animación"), nullptr},
        {kPgGeral, T(L"Redefinir ajustes", L"Reset settings", L"Restablecer ajustes"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Procurar atualizações", L"Check for updates", L"Buscar actualizaciones"), nullptr},
        {kPgGeral, T(L"Sobre o programa", L"About", L"Acerca del programa"), nullptr},
        {kPgGeral, T(L"Agradecimentos", L"Thanks", L"Agradecimientos"), nullptr},
        {kPgGeral, T(L"Fonte da interface", L"Interface font", L"Fuente de la interfaz"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Ícone na área de notificação", L"Notification area icon", L"Icono en el área de notificación"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Idioma", L"Language", L"Idioma"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Atualizar automaticamente", L"Update automatically", L"Actualizar automáticamente"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Enviar relatórios de erro anônimos", L"Send anonymous error reports", L"Enviar informes de error anónimos"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Inspeção do Vizu", L"Vizu inspection", L"Inspección de Vizu"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Resetar atalhos do menu radial", L"Reset radial menu shortcuts", L"Restablecer accesos del menú radial"), T(L"Sistema", L"System", L"Sistema")},
        {kPgGeral, T(L"Termos de uso e privacidade", L"Terms of use and privacy", L"Términos de uso y privacidad"), T(L"Sistema", L"System", L"Sistema")},
        {kPgVer, T(L"Pré-visualizar com Espaço", L"Preview with Space", L"Vista previa con Espacio"), nullptr},
        {kPgVer, T(L"Conta-gotas", L"Color picker", L"Cuentagotas"), nullptr},
        {kPgConv, T(L"Conversão rápida", L"Quick conversion", L"Conversión rápida"), T(L"Alt", L"Alt", L"Alt")},
        {kPgConv, T(L"Qualidade do JPG e do WEBP", L"JPG and WEBP quality", L"Calidad de JPG y WEBP"), T(L"Conversão rápida", L"Quick conversion", L"Conversión rápida")},
        {kPgRelogio, T(L"Mini-relógio", L"Mini clock", L"Mini reloj"), nullptr},
        {kPgRelogio, T(L"Agenda", L"Agenda", L"Agenda"), nullptr},
        {kPgRelogio, T(L"Google Agenda", L"Google Calendar", L"Google Calendar"), T(L"Agenda", L"Agenda", L"Agenda")},
        {kPgRelogio, T(L"Foco (Pomodoro)", L"Focus (Pomodoro)", L"Foco (Pomodoro)"), nullptr},
        {kPgIsle, T(L"Mostrar a ilha", L"Show the island", L"Mostrar la isla"), nullptr},
        {kPgIsle, T(L"Posição da ilha", L"Island position", L"Posición de la isla"), nullptr},
        {kPgIsle, T(L"Avisos do Claude Code", L"Claude Code alerts", L"Avisos de Claude Code"), nullptr},
        {kPgIsle, T(L"Ocultar a ilha sozinha", L"Auto-hide the island", L"Ocultar la isla automáticamente"), nullptr},
        {kPgIsle, T(L"Formato da ilha", L"Island shape", L"Forma de la isla"), nullptr},
        {kPgIsle, T(L"Abrir a ilha", L"Open the island", L"Abrir la isla"), nullptr},
        {kPgIsle, T(L"Tamanho da ilha", L"Island size", L"Tamaño de la isla"), nullptr},
        {kPgIsle, T(L"Velocidade da ilha", L"Island speed", L"Velocidad de la isla"), nullptr},
        {kPgIsle, T(L"Monitores da ilha", L"Island monitors", L"Monitores de la isla"), nullptr},
        {kPgIsle, T(L"Abas da ilha", L"Island tabs", L"Pestañas de la isla"), nullptr},
        {kPgIsle, T(L"Blocos do Início", L"Home blocks", L"Bloques de Inicio"), nullptr},
        {kPgIsle, T(L"Atividade ao vivo", L"Live activity", L"Actividad en vivo"), nullptr},
        {kPgIsle, T(L"Receber arquivos arrastados", L"Receive dragged files", L"Recibir archivos arrastrados"), nullptr},
        {kPgWidgets, T(L"Seus widgets", L"Your widgets", L"Tus widgets"), nullptr},
        {kPgWidgets, T(L"Adicionar widgets", L"Add widgets", L"Añadir widgets"), nullptr},
        {kPgWidgets, T(L"Espaço em disco", L"Disk space", L"Espacio en disco"), nullptr, 0},
        {kPgWidgets, T(L"Desempenho", L"Performance", L"Rendimiento"), nullptr, 1},
        {kPgWidgets, T(L"Uso de IA", L"AI usage", L"Uso de IA"), nullptr, 2},
        {kPgWidgets, T(L"Avisar com pouco espaço", L"Warn when space is low", L"Avisar con poco espacio"), T(L"Espaço em disco", L"Disk space", L"Espacio en disco"), 0},
        {kPgWidgets, T(L"Limite de atenção", L"Warning threshold", L"Límite de atención"), T(L"Uso de IA", L"AI usage", L"Uso de IA"), 2},
        {kPgWidgets, T(L"Limite crítico", L"Critical threshold", L"Límite crítico"), T(L"Uso de IA", L"AI usage", L"Uso de IA"), 2},
        {kPgWidgets, T(L"Bateria dos acessórios", L"Accessory battery", L"Batería de accesorios"), nullptr, 3},
        {kPgWidgets, T(L"Fixar na barra de tarefas", L"Pin to the taskbar", L"Fijar en la barra de tareas"), T(L"Bateria dos acessórios", L"Accessory battery", L"Batería de accesorios"), 3},
        {kPgWidgets, T(L"Música", L"Music", L"Música"), nullptr, 4},
        {kPgWidgets, T(L"Fixar na barra de tarefas", L"Pin to the taskbar", L"Fijar en la barra de tareas"), T(L"Música", L"Music", L"Música"), 4},
        {kPgFerr, limpeza, nullptr}, {kPgFerr, T(L"Mostrar no relógio", L"Show on the clock", L"Mostrar en el reloj"), limpeza}, {kPgFerr, atalho, limpeza},
        {kPgFerr, clipName, nullptr}, {kPgFerr, T(L"Histórico do que foi copiado", L"History of what was copied", L"Historial de lo copiado"), clipName}, {kPgFerr, T(L"Programas ignorados", L"Ignored programs", L"Programas ignorados"), clipName}, {kPgFerr, atalho, clipName},
        {kPgFerr, ocr, nullptr}, {kPgFerr, T(L"Mostrar no relógio", L"Show on the clock", L"Mostrar en el reloj"), ocr}, {kPgFerr, atalho, ocr},
        {kPgFerr, gravar, nullptr}, {kPgFerr, T(L"Mostrar no relógio", L"Show on the clock", L"Mostrar en el reloj"), gravar}, {kPgFerr, atalho, gravar},
        {kPgFerr, botao, nullptr}, {kPgFerr, T(L"Endereço", L"Address", L"Dirección"), botao},
        {kPgWall, T(L"Wallpaper animado", L"Animated wallpaper", L"Fondo animado"), nullptr},
        {kPgWall, L"Into_the_Matrix", T(L"Wallpaper animado", L"Animated wallpaper", L"Fondo animado")},
        {kPgWall, L"The_Eye", T(L"Wallpaper animado", L"Animated wallpaper", L"Fondo animado")},
        {kPgWall, L"WallClock", nullptr},
        {kPgWall, T(L"Modo vidro", L"Glass mode", L"Modo vidrio"), L"WallClock"},
        {kPgWall, T(L"Calendário no fundo", L"Calendar on the background", L"Calendario en el fondo"), nullptr},
        {kPgWidgets, T(L"Modo compacto", L"Compact mode", L"Modo compacto"), T(L"Música", L"Music", L"Música"), 4},
        {kPgTeclado, T(L"Seus atalhos", L"Your shortcuts", L"Tus atajos"), nullptr},
        {kPgTeclado, T(L"Abrir a Agenda", L"Open the Agenda", L"Abrir la Agenda"), atalho}, {kPgTeclado, T(L"Iniciar o Foco (Pomodoro)", L"Start Focus (Pomodoro)", L"Iniciar el Foco (Pomodoro)"), atalho},
        {kPgTeclado, T(L"Tocar ou pausar a música", L"Play or pause music", L"Reproducir o pausar la música"), atalho}, {kPgTeclado, T(L"Abrir as Configurações", L"Open Settings", L"Abrir la Configuración"), atalho},
        {kPgTeclado, T(L"Restaurar atalhos", L"Restore shortcuts", L"Restaurar atajos"), nullptr},
    };
}

static void PaintSettings(HWND h) {
    g_setSurf.hwnd = h;
    if (!g_setSurf.Begin(g_d2d)) return;
    float s = WndScale(h);
    ID2D1RenderTarget* rt = g_setSurf.rt;
    D2D1_SIZE_F sz = rt->GetSize();
    const ui::Theme& th = g_theme;
    g_setAnim.Frame();
    // abrir: fade + escala 0,98 -> 1 (~220 ms); fechar: o inverso, mais rápido (~150 ms)
    float openK = g_setAnim.Get(kSetOpenKey, g_setClosing ? 0.0f : 1.0f, g_setClosing ? 150.0f : 220.0f, g_setClosing);
    if (g_setClosing && openK <= 0.001f) { g_setSurf.End(); PostMessage(h, WM_CLOSE, 1, 0); return; }
    { D2D1_COLOR_F tint = th.tint; if (th.glass) tint.a *= openK; rt->Clear(tint); }
    float sc = g_setAnim.reduced ? 1.0f : 0.98f + 0.02f * openK;
    rt->SetTransform(D2D1::Matrix3x2F::Scale(sc, sc, D2D1::Point2F(sz.width / 2, sz.height / 2)));
    bool openLayer = openK < 0.999f;
    if (openLayer) rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), openK), nullptr);
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    p.an = &g_setAnim; p.mx = (float)g_setMouse.x; p.my = (float)g_setMouse.y; p.down = g_setDown;
    if (th.neon && !th.glass) ui::Backdrop(rt, th, sz.width, sz.height); // sem o vidro do DWM: #08080A com manchas desfocadas
    g_setHits.clear(); g_setFocs.clear(); g_setTips.clear();
    float clipTop = 0;     // conteúdo que rolou para baixo da barra do topo não recebe clique
    bool inScroll = false; // desenhando a parte rolável
    bool noHit = false;    // linha desativada: aparece esmaecida e não responde
    D2D1_RECT_F ringR = {}; float ringRad = 0; // contorno do controle com o foco do teclado
    int grp = 0, grpSel = 0; // seletor sendo desenhado e a opção escolhida nele
    auto hitR = [&](int id, D2D1_RECT_F r, D2D1_RECT_F ring, float rad) {
        if (noHit) return false;
        g_setFocs.push_back({id, r, inScroll, grp, grp && id == grpSel});
        if (id == g_setFocus) { ringR = ring; ringRad = rad; }
        if (r.bottom <= clipTop) return false;
        if (r.top < clipTop) r.top = clipTop;
        g_setHits.push_back({id, r}); return g_setHot == id;
    };
    auto hit = [&](int id, D2D1_RECT_F r) { return hitR(id, r, r, 10 * s); };
    auto drawRing = [&]() {
        if (ringRad <= 0) return;
        p.Stroke(D2D1::RectF(ringR.left - 4 * s, ringR.top - 4 * s, ringR.right + 4 * s, ringR.bottom + 4 * s), ringRad + 4 * s, th.text, 2 * s);
        ringRad = 0;
    };

    // ---------- cores da tela por tema ----------
    const D2D1_COLOR_F acc = th.accent;
    const bool claro = !th.dark && g_cfg.themeMode == ui::kThemeLight;
    const D2D1_COLOR_F line = th.classic ? ui::Rgba(0xFFFFFF, 0.10f) : claro ? ui::Rgba(0xDFE3E8) : th.stroke;
    const D2D1_COLOR_F sideBg = claro ? ui::Rgba(0xF7F8F9) : ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.035f);
    const D2D1_COLOR_F cardBg = claro ? ui::Rgba(0xF5F6F8) : th.dark ? ui::Rgba(0xFFFFFF, 0.055f) : ui::Rgba(0xFFFFFF, 0.62f);
    const D2D1_COLOR_F card2 = claro ? ui::Rgba(0xECEEF1) : th.dark ? ui::Rgba(0xFFFFFF, 0.09f) : ui::Rgba(0x000000, 0.06f);
    const D2D1_COLOR_F field = th.neon ? ui::Rgba(0x141416) : th.dark ? ui::Rgba(0x000000, 0.18f) : ui::Rgba(0xFFFFFF);
    const D2D1_COLOR_F rail = claro ? ui::Rgba(0xC3C9D2) : th.neon ? ui::Rgba(0x303036) : th.classic ? ui::Rgba(0x5C6472) : ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.20f);
    const D2D1_COLOR_F railLine = claro ? ui::Rgba(0x868E9A) : th.neon ? ui::Rgba(0x54545C) : th.classic ? ui::Rgba(0xFFFFFF, 0) : ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, th.dark ? 0.12f : 0.30f);
    const D2D1_COLOR_F danger = th.dark ? ui::Rgba(0xFF8A80) : ui::Rgba(0xB3261E);
    if (th.neon) { // grade de 56 px que some a partir do topo
        float gs = 56 * s;
        for (float gx = 0; gx < sz.width; gx += gs) for (float gy = 0; gy < sz.height * 0.6f; gy += gs) {
            float fade = 1 - gy / (sz.height * 0.6f);
            p.Fill(D2D1::RectF(gx, gy, gx + 1, gy + gs), 0, ui::Rgba(0xFFFFFF, 0.04f * fade));
            p.Fill(D2D1::RectF(gx, gy, gx + gs, gy + 1), 0, ui::Rgba(0xFFFFFF, 0.04f * fade));
        }
    }
    const bool narrow = SettingsNarrow(sz.width, s), zoomed = IsZoomed(h);
    const bool navMini = g_navMini || (narrow && !g_searchFocus && g_setQuery.empty()); // janela estreita: só ícones; a busca abre o menu
    const float navW = g_setAnim.Get(0x50000, navMini ? 64.0f : 232.0f, 260, true, true) * s;
    const float mini = (232 * s - navW) / (168 * s); // 0 aberta .. 1 recolhida
    const float topH = 60 * s, cl = navW;
    const float colW = min(700 * s, sz.width - cl - 64 * s), x0 = cl + (sz.width - cl - colW) / 2;

    auto card = [&](D2D1_RECT_F r, float rad, int key) { // cartão de um grupo
        if (th.neon) { p.Card(r, rad, key); return; }
        p.Fill(r, rad, cardBg);
        if (!th.dark) p.Stroke(r, rad, line, 1 * s);
    };
    // Botão de texto: a largura segue o texto (até maxW). kind 0 = comum, 1 = destaque, 2 = perigo. Alinhado pela direita.
    auto button = [&](float right, float cy, int id, const std::wstring& t, int kind, float maxW) {
        float w = min(maxW, p.Measure(t, 13, DWRITE_FONT_WEIGHT_MEDIUM) + 28 * s);
        D2D1_RECT_F b = D2D1::RectF(right - w, cy - 16 * s, right, cy + 16 * s);
        bool hh = hit(id, b);
        float k = p.A(id * 4 + 1, hh ? 1.0f : 0.0f, 140);
        D2D1_RECT_F q = p.Press(b, id, hh);
        if (kind == 1) { if (th.neon) p.Neon(q, 10 * s, 0.6f + 0.4f * k); p.Fill(q, 10 * s, acc); p.Fill(q, 10 * s, ui::Rgba(0xFFFFFF, 0.14f * k)); }
        else if (kind == 2) p.Fill(q, 10 * s, ui::Rgba(th.dark ? 0xFF6B5E : 0xB3261E, 0.14f + 0.10f * k));
        else { p.Fill(q, 10 * s, card2); p.Fill(q, 10 * s, ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.08f * k)); }
        p.Text(t, D2D1::RectF(q.left + 10 * s, q.top, q.right - 10 * s, q.bottom), 13, kind == 1 ? th.onAccent : kind == 2 ? danger : th.text, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
        return b.left;
    };
    // Seletor segmentado: cada parte tem a largura do próprio texto e a lente desliza.
    auto segWidth = [&](const std::vector<std::wstring>& l, std::vector<float>& w) {
        float sum = 6 * s;
        for (auto& t : l) { w.push_back(p.Measure(t, 12.5f, DWRITE_FONT_WEIGHT_MEDIUM) + (narrow ? 18 : 24) * s); sum += w.back(); }
        return sum;
    };
    auto segment = [&](float right, float cy, const std::vector<std::wstring>& l, int sel, int id0) {
        std::vector<float> w; float tot = segWidth(l, w), x = right - tot + 3 * s;
        D2D1_RECT_F b = D2D1::RectF(right - tot, cy - 16 * s, right, cy + 16 * s);
        p.Fill(b, 11 * s, field); p.Stroke(b, 11 * s, line, 1 * s);
        float off = 0; for (int i = 0; i < sel && i < (int)w.size(); ++i) off += w[i];
        if (sel >= 0 && sel < (int)w.size()) {
            float lx = x + p.A(id0 * 4 + 1, off / s, 260, false, true) * s, lw = p.A(id0 * 4 + 2, w[sel] / s, 260, false, true) * s;
            D2D1_RECT_F q = D2D1::RectF(lx, b.top + 3 * s, lx + lw, b.bottom - 3 * s);
            p.Fill(q, 8 * s, th.segFill);
            if (th.neon) { D2D1_COLOR_F c = acc; c.a = 0.5f; p.Stroke(q, 8 * s, c, 1 * s); }
            else if (!th.dark && !claro) p.Stroke(q, 8 * s, line, 1 * s);
        }
        grp = id0; grpSel = id0 + sel;
        for (size_t i = 0; i < l.size(); ++i) {
            D2D1_RECT_F q = D2D1::RectF(x, b.top + 3 * s, x + w[i], b.bottom - 3 * s);
            bool hh = hitR(id0 + (int)i, D2D1::RectF(q.left, b.top - 6 * s, q.right, b.bottom + 6 * s), q, 8 * s), cur = (int)i == sel;
            p.Text(l[i], q, 12.5f, cur ? th.segText : hh ? th.text : th.text2, cur ? DWRITE_FONT_WEIGHT_MEDIUM : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
            x += w[i];
        }
        grp = 0;
        return b.left;
    };
    // Chave 42 x 26. Só o preenchimento muda: sem OFF/ON.
    auto switchBox = [&](D2D1_RECT_F q, int id, bool on) {
        float k = p.A(id * 4 + 1, on ? 1.0f : 0.0f, 240, false, true), c = p.A(id * 4 + 2, on ? 1.0f : 0.0f, 200);
        if (th.neon) p.Neon(q, 13 * s, 0.6f * c);
        p.Fill(q, 13 * s, rail); p.Stroke(q, 13 * s, railLine, 1 * s);
        D2D1_COLOR_F a = acc; a.a *= c; p.Fill(q, 13 * s, a);
        float x = q.left + 3 * s + 16 * s * k;
        p.Fill(D2D1::RectF(x, q.top + 4 * s, x + 20 * s, q.top + 24 * s), 10 * s, ui::Rgba(0x000000, 0.22f));
        p.Fill(D2D1::RectF(x, q.top + 3 * s, x + 20 * s, q.top + 23 * s), 10 * s, ui::Mix(claro ? ui::Rgba(0xFFFFFF) : th.knob, th.knobOn, c));
    };
    auto keycaps = [&](float right, float cy, const std::vector<std::wstring>& ks) { // teclas; devolve a borda esquerda
        float x = right;
        for (size_t i = ks.size(); i-- > 0;) {
            float w = max(26 * s, p.Measure(ks[i], 12, DWRITE_FONT_WEIGHT_MEDIUM) + 16 * s);
            D2D1_RECT_F q = D2D1::RectF(x - w, cy - 13 * s, x, cy + 13 * s);
            p.Fill(q, 7 * s, line); p.Fill(D2D1::RectF(q.left, q.top, q.right, q.bottom - 2 * s), 7 * s, field); p.Stroke(q, 7 * s, line, 1 * s);
            p.Text(ks[i], D2D1::RectF(q.left, q.top, q.right, q.bottom - 2 * s), 12, th.text, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
            x = q.left - 4 * s;
        }
        return x + 4 * s;
    };

    // Ícones de linha das páginas (Feather), uma cor só
    static const char* kIco[kPgCount] = {
        "M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6",
        "M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
        "M17 1l4 4-4 4M3 11V9a4 4 0 0 1 4-4h14M7 23l-4-4 4-4M21 13v2a4 4 0 0 1-4 4H3",
        "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2",
        "M3 3h7v7H3zM14 3h7v7h-7zM14 14h7v7h-7zM3 14h7v7H3z",
        "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 3v2a2 2 0 0 0 2 2h4a2 2 0 0 0 2-2V3",
        "M13 2L3 14h9l-1 8 10-12h-9l1-8z",
        "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 21h8M12 17v4",
        "M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"};
    static const char* kSearchIco = "M19 11a8 8 0 1 1-16 0a8 8 0 1 1 16 0M21 21l-4.35-4.35";

    // ---------- menu lateral: 232 px, itens de 38 px; recolhido, 64 px ----------
    {
        p.Fill(D2D1::RectF(0, 0, navW, sz.height), 0, sideBg);
        p.Fill(D2D1::RectF(navW - 1 * s, 0, navW, sz.height), 0, line);
        const float ix = 12 * s, ir = navW - 12 * s;
        if (mini < 0.5f) {
            ui::Brand(rt, th, 20 * s, 21 * s, 22 * s);
            std::wstring v = L"v" + std::wstring(upd::kVersion).substr(0, std::wstring(upd::kVersion).find(L'.'));
            p.Text(v, D2D1::RectF(ir - 48 * s, 20 * s, ir - 8 * s, 44 * s), 11, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
        } else {
            p.Text(L"V", D2D1::RectF(0, 20 * s, navW - 6 * s, 44 * s), 18, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
            p.Fill(D2D1::RectF(navW / 2 + 5 * s, 33 * s, navW / 2 + 11 * s, 38 * s), 2.5f * s, ui::Rgba(0xFF6633));
        }
        D2D1_RECT_F sb = D2D1::RectF(ix, 62 * s, ir, 98 * s);
        bool sh = hitR(kSearchBox, sb, sb, 11 * s);
        if (mini < 0.5f) {
            p.Fill(sb, 11 * s, field); p.Stroke(sb, 11 * s, sh ? th.text2 : line, 1 * s);
            p.Feather(kSearchIco, D2D1::RectF(sb.left + 8 * s, sb.top, sb.left + 30 * s, sb.bottom), 16 * s, th.text2, 1.7f);
            D2D1_RECT_F tr = D2D1::RectF(sb.left + 36 * s, sb.top, sb.right - 10 * s, sb.bottom);
            if (g_setQuery.empty()) p.Text(T(L"Buscar ajuste", L"Search settings", L"Buscar ajuste"), tr, 13, th.text2);
            else p.Text(g_setQuery, tr, 13, th.text);
            if (g_searchFocus) { float cx = min(tr.right, tr.left + (g_setQuery.empty() ? 0 : p.Measure(g_setQuery, 13)) + 1 * s);
                p.Fill(D2D1::RectF(cx, sb.top + 10 * s, cx + 1.5f * s, sb.bottom - 10 * s), 0, th.text); }
        } else { if (sh) p.Fill(sb, 11 * s, card2); p.Feather(kSearchIco, sb, 17 * s, th.text2, 1.7f); }
        if (g_searchFocus) p.Stroke(D2D1::RectF(sb.left - 2 * s, sb.top - 2 * s, sb.right + 2 * s, sb.bottom + 2 * s), 13 * s, th.text, 2 * s); // foco visível
        const float yy = 112 * s;
        // lente da seleção: passa um pouco do alvo e volta (380 ms)
        auto lensAt = [&]() {
            float lk = g_setAnim.reduced ? 1.0f : min(1.0f, (float)((g_setAnim.now - g_lensT0) / 380));
            float back = 1 + 2.2f * powf(lk - 1, 3) + 1.2f * powf(lk - 1, 2);
            return g_lensFrom + (g_lensTo - g_lensFrom) * back;
        };
        float lensTo = yy + g_setNav * 40 * s;
        if (g_lensT0 < -1e8) { g_lensFrom = g_lensTo = lensTo; g_lensT0 = g_setAnim.now - 1000; }
        else if (lensTo != g_lensTo) { g_lensFrom = lensAt(); g_lensTo = lensTo; g_lensT0 = g_setAnim.now; }
        if (!g_setAnim.reduced && g_setAnim.now - g_lensT0 < 380) g_setAnim.busy = true;
        if (g_setQuery.empty()) {
            float ly = lensAt();
            D2D1_RECT_F lens = D2D1::RectF(ix, ly, ir, ly + 38 * s);
            if (th.neon) p.Neon(lens, 11 * s, 0.6f);
            p.Fill(lens, 11 * s, acc);
        }
        grp = kNav0; grpSel = kNav0 + g_setNav;
        for (int i = 0; i < kPgCount; ++i) {
            D2D1_RECT_F it = D2D1::RectF(ix, yy + i * 40 * s, ir, yy + i * 40 * s + 38 * s);
            bool cur = g_setQuery.empty() && i == g_setNav, hh = hitR(kNav0 + i, it, it, 11 * s);
            if (hh && !cur) p.Fill(it, 11 * s, card2);
            D2D1_COLOR_F fg = cur ? th.onAccent : th.text;
            D2D1_RECT_F ib = mini < 0.5f ? D2D1::RectF(it.left + 12 * s, it.top, it.left + 29 * s, it.bottom) : it;
            p.Feather(kIco[i], ib, 17 * s, fg, cur ? 2.0f : 1.7f);
            if (mini < 0.5f) p.Text(PageName(i), D2D1::RectF(it.left + 41 * s, it.top, it.right - 6 * s, it.bottom), 13.5f, fg, cur ? DWRITE_FONT_WEIGHT_MEDIUM : DWRITE_FONT_WEIGHT_NORMAL);
        }
        grp = 0;
        if (mini < 0.5f) { // rodapé
            p.Text(T(L"Tudo atualizado", L"All up to date", L"Todo actualizado"), D2D1::RectF(24 * s, sz.height - 44 * s, ir - 36 * s, sz.height - 28 * s), 12, th.text2);
            p.Text(L"by CrispyPixel", D2D1::RectF(24 * s, sz.height - 28 * s, ir - 36 * s, sz.height - 12 * s), 12, th.text2);
        }
        if (!narrow) { // recolher ou abrir (na janela estreita o menu já fica recolhido)
            float bx = mini < 0.5f ? ir - 32 * s : navW / 2 - 16 * s;
            D2D1_RECT_F cb = D2D1::RectF(bx, sz.height - 44 * s, bx + 32 * s, sz.height - 12 * s);
            bool chh = hitR(kNavToggle, cb, cb, 16 * s);
            if (chh) p.Fill(cb, 16 * s, card2);
            D2D1_MATRIX_3X2_F old; rt->GetTransform(&old);
            rt->SetTransform(D2D1::Matrix3x2F::Rotation(mini * 180, D2D1::Point2F((cb.left + cb.right) / 2, (cb.top + cb.bottom) / 2)) * old);
            p.Feather("M15 18l-6-6 6-6", cb, 16 * s, chh ? th.text : th.text2, 1.7f);
            rt->SetTransform(old);
        }
    }

    // ---------- barra do topo, fixa: voltar e avançar, "Estilo de uso", maximizar e fechar ----------
    {
        p.Fill(D2D1::RectF(cl, topH - 1 * s, sz.width, topH), 0, line);
        if (!g_lite) {
            const wchar_t* lab = T(L"Estilo de uso", L"Usage style", L"Estilo de uso");
            std::vector<std::wstring> names = {T(L"Essencial", L"Essential", L"Esencial"), T(L"Designer", L"Designer", L"Diseñador"), T(L"Personalizado", L"Custom", L"Personalizado")};
            std::vector<float> w; float segW = segWidth(names, w), lw = p.Measure(lab, 13, DWRITE_FONT_WEIGHT_MEDIUM) + 14 * s;
            const float left = cl + 92 * s, room = sz.width - 96 * s - left;
            if (lw + segW > room) lw = 0; // sem espaço: fica só o seletor
            float right = left + (room + lw + segW) / 2;
            if (lw > 0) p.Text(lab, D2D1::RectF(right - segW - lw, 0, right - segW, topH), 13, th.text2, DWRITE_FONT_WEIGHT_MEDIUM);
            segment(right, topH / 2, names, g_preset, kPreset0);
        }
        auto round = [&](int id, float x, const char* d, bool on) { // botão redondo de 32 px; desativado não responde
            const D2D1_RECT_F q = D2D1::RectF(x, 14 * s, x + 32 * s, 46 * s);
            const bool hh = on && hitR(id, q, q, 16 * s);
            if (hh) p.Fill(q, 16 * s, card2);
            D2D1_COLOR_F c = hh ? th.text : th.text2; if (!on) c.a *= 0.35f;
            p.Feather(d, q, 16 * s, c, 1.7f);
        };
        round(kNavBack, cl + 14 * s, "M15 18l-6-6 6-6", SettingsCanStep(-1));
        round(kNavFwd, cl + 50 * s, "M9 18l6-6-6-6", SettingsCanStep(1));
        round(kBtnMax, sz.width - 84 * s, zoomed ? "M8 8h12v12H8zM16 8V4H4v12h4" : "M5 5h14v14H5z", true);
        round(kBtnClose, sz.width - 48 * s, "M18 6L6 18M6 6l12 12", true);
    }
    drawRing();

    // ---------- conteúdo rolável ----------
    rt->PushAxisAlignedClip(D2D1::RectF(cl, topH, sz.width, sz.height), D2D1_ANTIALIAS_MODE_ALIASED);
    clipTop = topH; inScroll = true;
    float y = topH + 28 * s - g_setScroll;

    // Linhas: cada uma desenha a si mesma. level 2 = subitem (recua). k < 1: Avançado abrindo ou fechando. off = desativada.
    struct SRow { float h; int level; std::function<void(D2D1_RECT_F)> draw; float k = 1; bool off = false; };
    auto dep = [](bool on, SRow r) { r.off = !on; return r; }; // linha que depende de outra ligada
    // Nome da linha: guardado por rlabel e escrito depois do controle, no espaço que sobrar; ajuda vira o "i" com dica.
    struct { bool set; D2D1_RECT_F r; std::wstring title, tip, crumb; } lab = {};
    float ctlL = 0; // borda esquerda do controle da linha
    auto flushLabel = [&](bool off) {
        if (!lab.set) return;
        lab.set = false;
        float l = lab.r.left + 16 * s, room = max(0.0f, ctlL - 12 * s - l - (lab.tip.empty() ? 0 : 24 * s)), w = min(room, p.Measure(lab.title, 14) + 1 * s);
        D2D1_COLOR_F c = th.text; if (off) c.a *= 0.42f;
        p.Text(lab.title, D2D1::RectF(l, lab.r.top, l + w, lab.r.bottom), 14, c);
        if (!lab.crumb.empty()) p.Text(lab.crumb, D2D1::RectF(l + w + 10 * s, lab.r.top, ctlL - 12 * s, lab.r.bottom), 12.5f, th.text2);
        if (lab.tip.empty() || g_setTips.size() > 255) return;
        float cx = l + w + 15 * s, cy = (lab.r.top + lab.r.bottom) / 2;
        int id = kTip0 + (int)g_setTips.size(); g_setTips.push_back(lab.tip);
        D2D1_RECT_F q = D2D1::RectF(cx - 9 * s, cy - 9 * s, cx + 9 * s, cy + 9 * s);
        bool hh = hitR(id, D2D1::RectF(cx - 14 * s, cy - 16 * s, cx + 14 * s, cy + 16 * s), q, 9 * s);
        p.TipIcon(q, hh);
        if (hh || id == g_setFocus) { g_tipText = lab.tip; g_tipAt = q; g_tipSide = false; }
    };
    int secNo = 0;
    auto enter = [&](int order) { // entrada da página: 340 ms, 40 ms entre os grupos
        float ek = g_setAnim.reduced ? 1.0f : max(0.0f, min(1.0f, (float)((g_setAnim.now - g_pageT0 - order * 40) / 340)));
        if (ek < 1) g_setAnim.busy = true;
        return 1 - (1 - ek) * (1 - ek) * (1 - ek);
    };
    // Um grupo: título e cartão com as linhas. bare = sem cartão (grade de miniaturas).
    auto drawSection = [&](const wchar_t* title, std::vector<SRow>& rows, bool bare = false) {
        float ek = enter(++secNo);
        D2D1_MATRIX_3X2_F secOld; rt->GetTransform(&secOld);
        rt->SetTransform(D2D1::Matrix3x2F::Translation(0, (1 - ek) * 10 * s) * secOld);
        bool secLayer = ek < 0.999f;
        if (secLayer) rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), ek), nullptr);
        if (title && *title) {
            p.Text(title, D2D1::RectF(x0 + 16 * s, y, x0 + colW, y + 18 * s), 13, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            y += 26 * s;
        }
        size_t n = rows.size();
        std::vector<float> ys(n);
        float yy = y;
        for (size_t i = 0; i < n; ++i) { ys[i] = yy; yy += rows[i].h * rows[i].k; }
        if (n && !bare) card(D2D1::RectF(x0, y, x0 + colW, yy), 16 * s, 0x1000 + secNo);
        for (size_t i = 0; i < n; ++i) {
            const SRow& w = rows[i];
            if (w.k < 0.01f) continue;
            if (i) p.Fill(D2D1::RectF(x0 + 16 * s, ys[i], x0 + colW - 16 * s, ys[i] + 1 * s), 0, line);
            float l = x0 + (w.level == 2 ? 16 * s : 0), r = x0 + colW;
            bool part = w.k < 0.999f;
            if (part) { // Avançado: a altura abre e o conteúdo esmaece
                rt->PushAxisAlignedClip(D2D1::RectF(l, ys[i], r, ys[i] + w.h * w.k), D2D1_ANTIALIAS_MODE_ALIASED);
                rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), w.k), nullptr);
            }
            D2D1_RECT_F rr = D2D1::RectF(l, ys[i], r, ys[i] + w.h);
            lab.set = false; ctlL = r - 16 * s;
            if (w.off) { noHit = true; rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), 0.42f), nullptr); }
            w.draw(rr);
            if (w.off) { rt->PopLayer(); noHit = false; }
            flushLabel(w.off);
            if (part) { rt->PopLayer(); rt->PopAxisAlignedClip(); }
        }
        y = yy + 26 * s;
        if (secLayer) rt->PopLayer();
        rt->SetTransform(secOld);
    };
    auto rlabel = [&](D2D1_RECT_F r, const wchar_t* t, const wchar_t* sub) { lab.set = true; lab.r = r; lab.title = t; lab.tip = sub ? sub : L""; lab.crumb.clear(); };
    auto rbox = [&](D2D1_RECT_F r, float bw, float bh = 30) { float cy = (r.top + r.bottom) / 2; ctlL = r.right - 16 * s - bw; return D2D1::RectF(ctlL, cy - bh * s / 2, r.right - 16 * s, cy + bh * s / 2); };
    auto rtoggle = [&](int id, D2D1_RECT_F r, bool on) {
        D2D1_RECT_F q = rbox(r, 42 * s, 26);
        hitR(id, D2D1::RectF(q.left - 6 * s, q.top - 9 * s, q.right + 6 * s, q.bottom + 9 * s), q, 13 * s);
        switchBox(q, id, on);
    };
    // Deslizante com número; a unidade vem do texto do valor ("75%", "500 ms"). Só grava ao soltar.
    auto rstep = [&](D2D1_RECT_F r, int idMinus, int, const std::wstring& v) {
        SliderDef d; if (!SliderFor(idMinus, d)) return;
        std::wstring unit = v.substr(min(v.size(), v.find_last_of(L"0123456789") + 1));
        int cur = g_dragId == idMinus ? g_dragVal : SliderGet(idMinus);
        float numW = max(42 * s, p.Measure(std::to_wstring(d.hi) + unit, 13) + 4 * s), tw = (narrow ? 112 : 168) * s;
        D2D1_RECT_F q = rbox(r, tw + 12 * s + numW, 28);
        D2D1_RECT_F tr = D2D1::RectF(q.left, q.top, q.left + tw, q.bottom);
        bool hh = hitR(idMinus, tr, tr, 8 * s) || g_dragId == idMinus;
        p.Slider(tr, (float)(cur - d.lo) / (float)max(1, d.hi - d.lo), hh && g_setDown, rail, claro ? ui::Rgba(0xFFFFFF) : th.knob, idMinus);
        p.Text(std::to_wstring(cur) + unit, D2D1::RectF(tr.right + 12 * s, r.top, q.right, r.bottom), 13, th.text, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    };
    auto rseg = [&](D2D1_RECT_F r, float, const std::vector<std::wstring>& l, int sel, int id0) { ctlL = segment(r.right - 16 * s, (r.top + r.bottom) / 2, l, sel, id0); };
    auto rpill = [&](D2D1_RECT_F r, int id, const std::wstring& t, float, int kind = 0) { ctlL = button(r.right - 16 * s, (r.top + r.bottom) / 2, id, t, kind, (r.right - r.left) * 0.5f); };
    const float RH = 48 * s, SH = RH; // todas as linhas têm 48 px
    // "Avançado": recolhível; aberto, as linhas continuam no mesmo cartão
    auto advanced = [&](std::vector<SRow>& rows, int sec, std::vector<SRow> extra) {
        int count = (int)extra.size();
        rows.push_back({RH, 0, [&, sec, count](D2D1_RECT_F r) {
            D2D1_RECT_F q = D2D1::RectF(r.left + 6 * s, r.top + 6 * s, r.right - 6 * s, r.bottom - 6 * s);
            bool hh = hitR(kAdv0 + sec, D2D1::RectF(r.left, r.top, r.right, r.bottom), q, 10 * s);
            const wchar_t* adv = T(L"Avançado", L"Advanced", L"Avanzado");
            p.Text(adv, D2D1::RectF(r.left + 16 * s, r.top, r.right - 60 * s, r.bottom), 14, th.text, DWRITE_FONT_WEIGHT_MEDIUM);
            wchar_t n[48]; // quantos ajustes há dentro
            swprintf(n, 48, count == 1 ? T(L"%d ajuste", L"%d setting", L"%d ajuste") : T(L"%d ajustes", L"%d settings", L"%d ajustes"), count);
            float ax = r.left + 16 * s + p.Measure(adv, 14, DWRITE_FONT_WEIGHT_MEDIUM) + 8 * s;
            p.Text(n, D2D1::RectF(ax, r.top, r.right - 60 * s, r.bottom), 12.5f, th.text2);
            D2D1_RECT_F ar = D2D1::RectF(r.right - 32 * s, r.top, r.right - 16 * s, r.bottom);
            float rot = g_setAnim.m.count(kAdv0 + sec) ? g_setAnim.m[kAdv0 + sec].cur : (g_advOpen[sec] ? 1.0f : 0.0f);
            D2D1_MATRIX_3X2_F old; rt->GetTransform(&old);
            rt->SetTransform(D2D1::Matrix3x2F::Rotation(rot * 180, D2D1::Point2F((ar.left + ar.right) / 2, (ar.top + ar.bottom) / 2)) * old); // a seta gira 180°
            p.Feather("m6 9 6 6 6-6", ar, 16 * s, hh ? th.text : th.text2, 1.7f);
            rt->SetTransform(old);
        }});
        float k = g_setAnim.Get(kAdv0 + sec, g_advOpen[sec] ? 1.0f : 0.0f, 260, true, true);
        if (k > 0.001f) for (auto& e : extra) { e.k = k; rows.push_back(std::move(e)); }
    };
    // Teclas de um atalho, com clique para gravar outro. Sem tecla: "Definir". Devolve a borda esquerda.
    auto hotkeyBox = [&](int id, DWORD key, float right, float cy) {
        float ctl;
        if (g_capHot == id) ctl = button(right, cy, id, T(L"Aperte o atalho…", L"Press the shortcut…", L"Pulsa el atajo…"), 1, 240 * s);
        else if (!(key & 0xFFFF)) ctl = button(right, cy, id, T(L"Definir", L"Set", L"Definir"), 0, 160 * s);
        else {
            std::vector<std::wstring> ks;
            UINT mod = key >> 16;
            if (mod & MOD_CONTROL) ks.push_back(L"Ctrl");
            if (mod & MOD_ALT) ks.push_back(L"Alt");
            if (mod & MOD_SHIFT) ks.push_back(L"Shift");
            if (mod & MOD_WIN) ks.push_back(L"Win");
            ks.push_back(HotkeyName(key & 0xFFFF));
            float w = -4 * s; for (auto& t : ks) w += max(26 * s, p.Measure(t, 12, DWRITE_FONT_WEIGHT_MEDIUM) + 16 * s) + 4 * s;
            D2D1_RECT_F q = D2D1::RectF(right - w, cy - 13 * s, right, cy + 13 * s);
            bool hh = hitR(id, D2D1::RectF(q.left - 6 * s, cy - 20 * s, q.right + 6 * s, cy + 20 * s), q, 7 * s);
            if (hh) p.Fill(D2D1::RectF(q.left - 5 * s, q.top - 5 * s, q.right + 5 * s, q.bottom + 5 * s), 11 * s, card2);
            ctl = keycaps(right, cy, ks);
        }
        return ctl;
    };
    // Atalho global: as próprias teclas são o botão. Sem atalho: "Definir". Gravando: "Aperte o atalho…".
    auto hotkeyRow = [&](int id, DWORD key, const wchar_t* title) {
        return SRow{RH, 0, [&, id, key, title](D2D1_RECT_F r) {
            rlabel(r, title, id != kHkOcr && id != kHkRec ? T(L"Clique e aperte a combinação: Ctrl, Alt ou Win + tecla. Esc cancela e Backspace remove.", L"Click and press the combination: Ctrl, Alt or Win + key. Esc cancels and Backspace removes it.", L"Haz clic y pulsa la combinación: Ctrl, Alt o Win + tecla. Esc cancela y Retroceso la quita.")
                                            : T(L"Clique e aperte a combinação: Ctrl, Alt ou Win + tecla. Esc cancela e Backspace volta ao padrão.", L"Click and press the combination: Ctrl, Alt or Win + key. Esc cancels and Backspace restores the default.", L"Haz clic y pulsa la combinación: Ctrl, Alt o Win + tecla. Esc cancela y Retroceso restaura el estándar."));
            ctlL = hotkeyBox(id, key, r.right - 16 * s, (r.top + r.bottom) / 2);
            if (((g_capFail && g_capLast == id) || (g_hkBusy >> GlobalKeyIndex(id) & 1)) && g_capHot != id) {
                const wchar_t* e = T(L"Já está em uso", L"Already in use", L"Ya está en uso");
                float w = p.Measure(e, 12.5f) + 2 * s;
                p.Text(e, D2D1::RectF(ctlL - 10 * s - w, r.top, ctlL - 10 * s, r.bottom), 12.5f, danger); ctlL -= 10 * s + w;
            }
        }};
    };
    // Topo da página: ícone de linha de 56 px, título de 24 px e descrição
    auto pageHeader = [&](const char* ico, const wchar_t* title, const wchar_t* desc) {
        float ek = enter(0), tx = x0 + 74 * s, tw = x0 + colW - tx;
        D2D1_COLOR_F c2 = th.text2; c2.a *= ek; D2D1_COLOR_F c1 = th.text; c1.a *= ek;
        float dh = desc && *desc ? p.Paragraph(desc, tx, 0, tw, 14, c2, false, 1.43f) + 3 * s : 0, hh = max(56 * s, 30 * s + dh), ty = y + (hh - 30 * s - dh) / 2;
        p.Feather(ico, D2D1::RectF(x0, y, x0 + 56 * s, y + hh), 56 * s, c1, 0.8f);
        p.Text(title, D2D1::RectF(tx, ty, x0 + colW, ty + 30 * s), 24, c1, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        if (dh > 0) p.Paragraph(desc, tx, ty + 33 * s, tw, 14, c2, true, 1.43f);
        y += hh + 28 * s;
    };
    std::vector<SRow> rows;

    if (g_setPage) { // ---------- Sobre o programa / Agradecimentos: fora do corpo da página ----------
        const std::wstring bt = T(L"‹  Voltar", L"‹  Back", L"‹  Volver");
        button(x0 + p.Measure(bt, 13, DWRITE_FONT_WEIGHT_MEDIUM) + 28 * s, y + 16 * s, kBack, bt, 0, 160 * s);
        y += 52 * s;
        const wchar_t* title = g_setPage == 1 ? T(L"Sobre o programa", L"About", L"Acerca del programa") : g_setPage == 3 ? T(L"Termos de uso e privacidade", L"Terms of use and privacy", L"Términos de uso y privacidad") : T(L"Agradecimentos", L"Thanks", L"Agradecimientos");
        p.Text(title, D2D1::RectF(x0, y, x0 + colW, y + 30 * s), 24, th.text, DWRITE_FONT_WEIGHT_SEMI_BOLD);
        y += 46 * s;
        float tw = colW;
        if (g_setPage == 1 || g_setPage == 3) {
            const wchar_t* aboutText = g_setPage == 3 ? T(kTerms, kTermsEn, kTermsEn) : T(kAbout, kAboutEn, kAboutEs);
            float ph = p.Paragraph(aboutText, x0 + 20 * s, y + 18 * s, tw - 40 * s, 14, th.text2, false);
            D2D1_RECT_F about = D2D1::RectF(x0, y, x0 + tw, y + ph + 36 * s);
            card(about, 16 * s, 0x1000);
            p.Paragraph(aboutText, x0 + 20 * s, y + 18 * s, tw - 40 * s, 14, th.text2);
            y = about.bottom + 24 * s;
        } else {
            const std::wstring rest = L" por você ser o amor da minha vida!", line2 = L"Gustavo (Primão), Eliza e Thais",
                               line3 = L"Obrigado por me incentivarem e a darem ideias para melhorar nosso dia-a-dia!";
            float tx = x0, ty = y, lh = 22 * s, fs = 13.5f;
            D2D1_COLOR_F soft = th.text2, softer = th.text2; softer.a *= 0.75f;
            float stw = p.Measure(L"Ste", fs, DWRITE_FONT_WEIGHT_BOLD);
            D2D1_RECT_F ste = D2D1::RectF(tx, ty, tx + stw, ty + lh);
            bool hs = hit(kSte, D2D1::RectF(ste.left - 4 * s, ste.top - 2 * s, ste.right + 4 * s, ste.bottom + 2 * s));
            p.Text(L"Ste", ste, fs, ui::Rgba(hs ? 0xF0386B : 0xD0205F, 0.9f), DWRITE_FONT_WEIGHT_BOLD);
            if (hs) p.Fill(D2D1::RectF(ste.left, ste.bottom - 2 * s, ste.right, ste.bottom - 0.8f * s), 0, ui::Rgba(0xF0386B, 0.8f));
            p.Text(rest, D2D1::RectF(ste.right, ty, x0 + tw, ty + lh), fs, soft);
            p.Text(line2, D2D1::RectF(tx, ty + lh, x0 + tw, ty + 2 * lh), fs, soft);
            { // "Primão" abre o joguinho; nada indica isso (sem cor, sem sublinhado, sem cursor de mão)
                float px = tx + p.Measure(L"Gustavo (", fs), pw = p.Measure(L"Primão", fs);
                hit(kPrimao, D2D1::RectF(px, ty + lh, px + pw, ty + 2 * lh));
            }
            float h3 = p.Paragraph(line3, tx, ty + 2 * lh + 6 * s, tw, 12, softer);
            y = ty + 2 * lh + 6 * s + h3 + 26 * s;
        }
    } else if (!g_setQuery.empty()) { // ---------- busca: procura em todas as páginas ----------
        std::wstring q = g_setQuery; CharLowerBuffW(&q[0], (DWORD)q.size());
        g_searchHitPage.clear(); g_searchHitW.clear();
        static std::vector<std::wstring> crumbs, titles; crumbs.clear(); titles.clear();
        for (const SIdx& e : SearchIndex()) {
            std::wstring hay = std::wstring(e.title) + L" " + (e.parent ? e.parent : L"") + L" " + PageName(e.page);
            CharLowerBuffW(&hay[0], (DWORD)hay.size());
            if (hay.find(q) == std::wstring::npos || g_searchHitPage.size() > 63) continue;
            g_searchHitPage.push_back(e.page); g_searchHitW.push_back(e.w);
            crumbs.push_back(std::wstring(PageName(e.page)) + (e.parent ? std::wstring(L" \x203A ") + e.parent : L""));
            titles.push_back(e.title);
        }
        wchar_t cnt[80]; swprintf(cnt, 80, T(L"%d ajuste(s) encontrados", L"%d setting(s) found", L"%d ajuste(s) encontrados"), (int)titles.size());
        pageHeader(kSearchIco, T(L"Resultados", L"Results", L"Resultados"), titles.empty() ? nullptr : cnt);
        rows.clear();
        for (size_t i = 0; i < titles.size(); ++i)
            rows.push_back({RH, 0, [&, i](D2D1_RECT_F r) { rlabel(r, titles[i].c_str(), nullptr); lab.crumb = crumbs[i]; rpill(r, kSearch0 + (int)i, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }});
        if (rows.empty()) { // nada encontrado: ícone e frase no centro
            std::wstring none = std::wstring(T(L"Nenhum ajuste encontrado para \u201C", L"No setting found for \u201C", L"Ningún ajuste encontrado para \u201C")) + g_setQuery + L"\u201D";
            p.Feather(kSearchIco, D2D1::RectF(x0, y + 24 * s, x0 + colW, y + 52 * s), 28 * s, th.text2, 1.4f);
            p.Text(none, D2D1::RectF(x0, y + 64 * s, x0 + colW, y + 88 * s), 14, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER); y += 120 * s; }
        else drawSection(L"", rows);
    } else {
    const int pg = g_setNav;
    {
        const wchar_t* desc[kPgCount] = {
            T(L"Como o Vizu começa, como ele se parece e quem ele é.", L"How Vizu starts, how it looks and who it is.", L"Cómo empieza Vizu, cómo se ve y quién es."),
            T(L"Veja qualquer arquivo sem abrir o programa.", L"See any file without opening the program.", L"Mira cualquier archivo sin abrir el programa."),
            T(L"Troque o formato de um arquivo em um gesto.", L"Change a file's format in one gesture.", L"Cambia el formato de un archivo en un gesto."),
            T(L"Hora e compromissos sempre à mão.", L"Time and appointments always at hand.", L"Hora y citas siempre a mano."),
            T(L"Informações sempre à vista.", L"Information always in sight.", L"Información siempre a la vista."),
            T(L"Hora, música, agenda e arquivos na borda da tela.", L"Time, music, agenda and files at the screen edge.", L"Hora, música, agenda y archivos en el borde de la pantalla."),
            T(L"Atalhos para o trabalho do dia a dia.", L"Shortcuts for everyday work.", L"Atajos para el trabajo diario."),
            T(L"Wallpaper animado, relógio e calendário no fundo da sua área de trabalho.", L"Animated wallpaper, clock and calendar on your desktop background.", L"Fondo animado, reloj y calendario en el fondo de tu escritorio."),
            T(L"Todos os atalhos em um só lugar. Clique e aperte as teclas.", L"All shortcuts in one place. Click and press the keys.", L"Todos los atajos en un solo lugar. Haz clic y pulsa las teclas.")};
        pageHeader(kIco[pg], PageName(pg), desc[pg]);
    }
    int secBefore = secNo;
    const wchar_t* hkName = T(L"Atalho do teclado", L"Keyboard shortcut", L"Atajo de teclado");

    // GERAL (1): destaque Tutorial e Início
    if (pg == kPgGeral) {
    if (!g_lite) {
        rows = {{RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tutorial", L"Tutorial", L"Tutorial"), T(L"Veja em 1 minuto o que o Vizu faz.", L"See in 1 minute what Vizu does.", L"Mira en 1 minuto lo que hace Vizu."));
            rpill(r, kTutOpen, T(L"Ver tutorial", L"See tutorial", L"Ver tutorial"), 0, 1); }}};
        drawSection(L"", rows);
    }
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Abrir com o Windows", L"Open with Windows", L"Abrir con Windows"), T(L"O Vizu fica pronto quando o PC liga.", L"Vizu is ready when the PC starts.", L"Vizu queda listo cuando el PC enciende.")); rtoggle(kTogAuto, r, AutostartEnabled()); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Pasta do programa", L"Program folder", L"Carpeta del programa"), nullptr); rpill(r, kBtnFolder, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Fechar o Vizu", L"Quit Vizu", L"Cerrar Vizu"), T(L"Para tudo até você abrir de novo.", L"Stops everything until you open it again.", L"Detiene todo hasta que lo abras de nuevo.")); rpill(r, kBtnQuit, T(L"Fechar", L"Quit", L"Cerrar"), 90 * s); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Desinstalar o Vizu", L"Uninstall Vizu", L"Desinstalar Vizu"), T(L"Remove o programa e seus ajustes.", L"Removes the program and its settings.", L"Elimina el programa y sus ajustes."));
            rpill(r, kBtnUninstall, T(L"Desinstalar\x2026", L"Uninstall\x2026", L"Desinstalar\x2026"), 0, 2); }},
    };
    drawSection(T(L"Início", L"Startup", L"Inicio"), rows);
    } // Geral (1)

    if (pg == kPgVer) { // VISUALIZAR
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Visualizar pressionando a BARRA DE ESPAÇO", L"Preview by pressing the SPACE BAR", L"Ver pulsando la BARRA ESPACIADORA"), T(L"Selecione um arquivo e aperte Espaço", L"Select a file and press Space", L"Selecciona un archivo y pulsa Espacio")); rtoggle(kTogSpace, r, g_cfg.space); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar Conta-gotas", L"Enable color picker", L"Activar cuentagotas"), T(L"HEX, CMYK e PANTONE sugeridos; clique copia o HEX", L"HEX, CMYK and suggested PANTONE; click copies the HEX", L"HEX, CMYK y PANTONE sugeridos; clic copia el HEX")); rtoggle(kTogPicker, r, g_cfg.picker); }},
    };
    drawSection(L"", rows);
    } // Visualizar

    if (!g_lite) { // Lite: VER, OUTROS (OCR) e SISTEMA
    if (pg == kPgConv) { // CONVERTER
    rows = {{RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Pressione ALT para converter o arquivo", L"Press ALT to convert the file", L"Pulsa ALT para convertir el archivo"), T(L"Roda do mouse ou clique no centro troca de lado", L"Mouse wheel or center click flips sides", L"Rueda del ratón o clic al centro cambia de lado")); rtoggle(kTogAlt, r, g_cfg.alt); }}};
    {
        std::vector<SRow> adv = {
            {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tempo segurando", L"Hold time", L"Tiempo manteniendo"), T(L"Quanto tempo Alt precisa ficar pressionado", L"How long Alt must be held", L"Cuánto tiempo hay que mantener Alt")); rstep(r, kDelayMinus, kDelayPlus, std::to_wstring(g_cfg.altDelay) + L" ms"); }},
            {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Resolução", L"Resolution", L"Resolución"), T(L"Para os formatos de imagem", L"For image formats", L"Para los formatos de imagen")); rseg(r, 180 * s, {L"72 dpi", L"300 dpi"}, g_cfg.dpi300 ? 1 : 0, kDpi72); }},
            {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, L"PDF", T(L"Compacto ou sem compressão", L"Compressed or uncompressed", L"Comprimido o sin compresión")); rseg(r, 240 * s, {T(L"Compactado", L"Compressed", L"Comprimido"), T(L"Sem compressão", L"Uncompressed", L"Sin compresión")}, g_cfg.pdfRaw ? 1 : 0, kPdfSmall); }},
            {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Qualidade JPG e PDF", L"JPG and PDF quality", L"Calidad JPG y PDF"), nullptr); rstep(r, kQualMinus, kQualPlus, std::to_wstring(g_cfg.quality) + L"%"); }},
            {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Qualidade WEBP", L"WEBP quality", L"Calidad WEBP"), T(L"Menor = arquivo menor (75 é o ponto ideal)", L"Lower = smaller file (75 is the sweet spot)", L"Menor = archivo más pequeño (75 es lo ideal)")); rstep(r, kWebpMinus, kWebpPlus, std::to_wstring(g_cfg.webpQuality) + L"%"); }},
        };
        if (vec::Available()) adv.insert(adv.begin() + 3, {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Texto em SVG e EPS", L"Text in SVG and EPS", L"Texto en SVG y EPS"), T(L"Texto editável ou convertido em curvas", L"Editable text or converted to outlines", L"Texto editable o convertido en curvas")); rseg(r, 240 * s, {T(L"Editável", L"Editable", L"Editable"), T(L"Em curvas", L"As paths", L"En curvas")}, g_cfg.vectorTextPaths ? 1 : 0, kVecText); }});
        advanced(rows, kSecConv, std::move(adv));
    }
    drawSection(L"", rows);
    } // Converter

    if (pg == kPgRelogio) { // RELÓGIO E AGENDA (antes "Tempo"); o resto em Avançado
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar Mini-relógio flutuante", L"Enable floating mini clock", L"Activar mini reloj flotante"), T(L"Mostra hora e data no fundo do Windows", L"Shows time and date on the Windows desktop", L"Muestra hora y fecha en el escritorio de Windows")); rtoggle(kClockOn, r, g_clock.time); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar Agenda", L"Enable Agenda", L"Activar Agenda"), T(L"Mostra seus próximos compromissos", L"Shows your upcoming appointments", L"Muestra tus próximos compromisos")); rtoggle(kAgendaOn, r, g_clock.agendaOn); }},
    };
    const std::wstring gcSt = g_clock.agendaOn && !g_lite ? GcalStatus() : L"";
    if (g_clock.agendaOn && !g_lite)
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Google Agenda", L"Google Calendar", L"Google Calendar"),
            T(L"Mostra os compromissos do Google, só leitura, com aviso 10 e 5 minutos antes. O link vale como senha: fica cifrado neste PC.", L"Shows your Google events, read only, with reminders 10 and 5 minutes before. The link works like a password: it stays encrypted on this PC.", L"Muestra tus eventos de Google, solo lectura, con aviso 10 y 5 minutos antes. El enlace vale como contraseña: queda cifrado en este PC."));
            rpill(r, kGcLink, gcSt.empty() ? T(L"Conectar", L"Connect", L"Conectar") : T(L"Trocar link", L"Change link", L"Cambiar enlace"), 90 * s); }});
    if (!gcSt.empty()) {
        rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, gcSt.c_str(), T(L"Atualiza sozinho a cada 15 minutos. O Google pode levar algumas horas para pôr uma mudança neste link.", L"Updates by itself every 15 minutes. Google may take a few hours to put a change in this link.", L"Se actualiza solo cada 15 minutos. Google puede tardar unas horas en poner un cambio en este enlace.")); rpill(r, kGcNow, T(L"Atualizar", L"Update", L"Actualizar"), 90 * s); }});
        rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Desconectar do Google", L"Disconnect from Google", L"Desconectar de Google"), T(L"Apaga o link e a cópia deste PC. Nada muda no Google.", L"Deletes the link and the copy from this PC. Nothing changes in Google.", L"Borra el enlace y la copia de este PC. Nada cambia en Google.")); rpill(r, kGcOff, T(L"Desconectar", L"Disconnect", L"Desconectar"), 90 * s); }});
    }
    {
        std::vector<SRow> adv;
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tamanho do relógio", L"Clock size", L"Tamaño del reloj"), nullptr); rseg(r, 200 * s, {L"100%", L"90%", L"70%"}, g_clock.scalePct == 90 ? 1 : g_clock.scalePct == 70 ? 2 : 0, kClk100); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Fonte do relógio", L"Clock font", L"Fuente del reloj"), T(L"Qualquer fonte instalada no Windows", L"Any font installed in Windows", L"Cualquier fuente instalada en Windows")); wchar_t b[96]; swprintf(b, 96, L"%ls · %lu px", g_clock.font.c_str(), g_clock.fontPx); rpill(r, kClockFont, b, 170 * s); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Anexar à barra de tarefas", L"Attach to the taskbar", L"Anclar a la barra de tareas"), T(L"O relógio do Windows some enquanto estiver anexado", L"The Windows clock hides while attached", L"El reloj de Windows se oculta mientras esté anclado")); rtoggle(kClockDock, r, g_clock.docked); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar Roubo de tempo", L"Enable Time theft", L"Activar Robo de tiempo"), T(L"Caveira: conta quem te interrompeu", L"Skull: counts who interrupted you", L"Calavera: cuenta quién te interrumpió")); rtoggle(kTheftOn, r, g_clock.theftOn); }});
        if (g_clock.theftOn)
            adv.push_back({SH, 2, [&](D2D1_RECT_F r) { rlabel(r, T(L"Histórico", L"History", L"Historial"), T(L"Hoje e últimos 7 dias", L"Today and last 7 days", L"Hoy y últimos 7 días")); rpill(r, kTheftHist, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar Foco · Pomodoro", L"Enable Focus · Pomodoro", L"Activar Enfoque · Pomodoro"), T(L"Foco e pausa por cores", L"Focus and break by color", L"Enfoque y pausa por colores")); rtoggle(kFocoOn, r, g_clock.pomoOn); }});
        if (g_clock.pomoOn) {
            adv.push_back({SH, 2, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tempos", L"Times", L"Tiempos"), T(L"Foco · pausa · pausa longa, em minutos", L"Focus · break · long break, in minutes", L"Enfoque · pausa · pausa larga, en minutos")); rseg(r, 270 * s, {L"25 · 5 · 15", L"50 · 10 · 20", L"15 · 3 · 10"}, (int)g_clock.pomoTimes, kPomoT0); }});
            adv.push_back({SH, 2, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Cores do Pomodoro", L"Pomodoro colors", L"Colores del Pomodoro"), T(L"Foco / pausa", L"Focus / break", L"Enfoque / pausa"));
                D2D1_RECT_F box = rbox(r, 3 * 50 * s);
                float cy = (box.top + box.bottom) / 2;
                grp = kPomoC0; grpSel = kPomoC0 + (int)g_clock.pomoColors;
                for (int i = 0; i < 3; ++i) {
                    float px = box.left + i * 50 * s + 6 * s;
                    D2D1_RECT_F all = D2D1::RectF(px - 4 * s, cy - 15 * s, px + 42 * s, cy + 15 * s);
                    bool hh = hit(kPomoC0 + i, all), sel = (int)g_clock.pomoColors == i;
                    p.Fill(D2D1::RectF(px, cy - 11 * s, px + 38 * s, cy + 11 * s), 11 * s, ui::Rgba(kPomoPairs[i][1]));
                    p.Fill(D2D1::RectF(px, cy - 11 * s, px + 27 * s, cy + 11 * s), 11 * s, ui::Rgba(kPomoPairs[i][0]));
                    p.Fill(D2D1::RectF(px + 19 * s, cy - 11 * s, px + 27 * s, cy + 11 * s), 0, ui::Rgba(kPomoPairs[i][1]));
                    if (sel || hh) p.Stroke(all, 15 * s, sel ? th.text : th.text2, 1.4f * s);
                }
                grp = 0;
            }});
        }
        advanced(rows, kSecTime, std::move(adv));
    }
    drawSection(L"", rows);
    } // Relógio e Agenda

    if (pg == kPgFerr) { // FERRAMENTAS (1): Limpeza do PC
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Abrir a Limpeza", L"Open Cleanup", L"Abrir Limpieza"), T(L"Também no botão direito do fundo da pasta e na bandeja", L"Also from a folder's background right-click and the tray", L"También con clic derecho en el fondo de la carpeta y en la bandeja")); rpill(r, kClOpen, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar botão no box", L"Enable button in the box", L"Activar botón en la caja"), T(L"A vassoura antes do OCR abre a Limpeza", L"The broom before OCR opens Cleanup", L"La escoba antes del OCR abre Limpieza")); rtoggle(kTogClockClean, r, g_clock.clean); }},
        hotkeyRow(kHkClean, CleanHotkey(), hkName),
    };
    {
        std::vector<SRow> adv;
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Excluir direto", L"Delete directly", L"Eliminar directamente"), T(L"Revisar também sai de vez, sem passar pela Lixeira", L"Review items also skip the Recycle Bin", L"Revisar también se elimina sin pasar por la Papelera")); rtoggle(kTogTempDel, r, g_cfg.tempPermanent); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { DWORD a = ReadDword(L"CleanAgeDays", 1); rlabel(r, T(L"Idade dos temporários", L"Temp file age", L"Antigüedad de temporales"), T(L"Só sai o que não foi mexido há mais tempo que isso", L"Only files untouched for longer than this go", L"Solo sale lo que no se tocó en más tiempo que esto"));
            rseg(r, 230 * s, {T(L"1 dia", L"1 day", L"1 día"), T(L"7 dias", L"7 days", L"7 días"), T(L"30 dias", L"30 days", L"30 días")}, a == 7 ? 1 : a == 30 ? 2 : 0, kAge1); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Lixeira", L"Recycle Bin", L"Papelera"), T(L"Incluir a Lixeira na análise", L"Include the Recycle Bin in the scan", L"Incluir la Papelera en el análisis")); rtoggle(kTogCleanBin, r, ReadDword(L"CleanRecycle", 1) != 0); }});
        advanced(rows, kSecClean, std::move(adv));
    }
    drawSection(T(L"Limpeza do PC", L"PC cleanup", L"Limpieza del PC"), rows);
    const bool clipOn = ClipOn(); // Área de transferência
    const std::wstring ignored = ReadStr(L"ClipIgnore", L"");
    const std::wstring ignoredTip = std::wstring(T(L"Sempre de fora: KeePass, KeePassXC, 1Password e Bitwarden", L"Always left out: KeePass, KeePassXC, 1Password and Bitwarden", L"Siempre fuera: KeePass, KeePassXC, 1Password y Bitwarden")) + (ignored.empty() ? L"" : L"; " + ignored);
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Guardar o que eu copiar", L"Save what I copy", L"Guardar lo que copio"), T(L"Até 200 textos, links, cores, imagens e arquivos, cifrados e só neste PC. Senhas marcadas pelo programa de origem não entram. Desligar não apaga o que já foi guardado.", L"Up to 200 texts, links, colors, images and files, encrypted and only on this PC. Passwords flagged by the source program are skipped. Turning it off keeps what was already saved.", L"Hasta 200 textos, enlaces, colores, imágenes y archivos, cifrados y solo en este PC. Las contraseñas marcadas por el programa de origen no entran. Apagarlo no borra lo ya guardado.")); rtoggle(kTogClip, r, clipOn); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Abrir o histórico", L"Open the history", L"Abrir el historial"), T(L"Buscar, copiar de novo, fixar e apagar", L"Search, copy again, pin and delete", L"Buscar, copiar de nuevo, fijar y borrar")); rpill(r, kClipOpen, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }},
        hotkeyRow(kHkClip, ClipHotkey(), hkName),
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Programas ignorados", L"Ignored programs", L"Programas ignorados"), ignoredTip.c_str()); rpill(r, kClipApps, T(L"Editar", L"Edit", L"Editar"), 90 * s); }},
    };
    drawSection(T(L"Área de transferência", L"Clipboard", L"Portapapeles"), rows);
    } // Ferramentas (1)

    if (pg == kPgWidgets) { // WIDGETS: miniaturas dos ligados, ajustes do escolhido e os desligados para adicionar
    const bool wDisk = WidgetOn(kWDisk), wAi = WidgetOn(kWAi), wBat = WidgetOn(kWBat), wMusic = WidgetOn(kWMusic);
    if (g_wSel < 0) for (int i = 4; i >= 0; --i) if (WidgetOn(kWOrder[i])) g_wSel = i; // ainda sem escolha: o primeiro ligado
    struct WCard { int id, w; const wchar_t* name; const wchar_t* tip; };
    const WCard wc[5] = {
        {kTogDiskW, kWDisk, T(L"Espaço em disco", L"Disk space", L"Espacio en disco"), T(L"Espaço livre sempre visível na área de trabalho", L"Free space always visible on the desktop", L"Espacio libre siempre visible en el escritorio")},
        {kTogPerfW, kWPerf, T(L"Desempenho", L"Performance", L"Rendimiento"), T(L"Mostra se o PC está lento e o que está pesando", L"Shows whether your PC is slow and what's heavy", L"Muestra si el PC está lento y qué pesa")},
        {kTogAiW, kWAi, T(L"Uso de IA", L"AI usage", L"Uso de IA"), T(L"Limites do Claude e do ChatGPT, preso na borda da tela", L"Claude and ChatGPT limits, docked to the screen edge", L"Límites de Claude y ChatGPT, en el borde de la pantalla")},
        {kTogBatW, kWBat, T(L"Bateria", L"Battery", L"Batería"), T(L"Bateria dos fones, mouses e teclados sem fio", L"Battery of wireless headphones, mice and keyboards", L"Batería de auriculares, ratones y teclados inalámbricos")},
        {kTogMusicW, kWMusic, T(L"Música", L"Music", L"Música"), T(L"Mostra e controla o que está tocando no Spotify, YouTube e outros", L"Shows and controls what's playing on Spotify, YouTube and others", L"Muestra y controla lo que suena en Spotify, YouTube y otros")}};
    // Miniatura de um widget, desenhada com as cores do tema atual dentro de f.
    auto widgetThumb = [&](int i, D2D1_RECT_F f, bool on) {
        p.Fill(f, 10 * s, field); if (claro) p.Stroke(f, 10 * s, line, 1 * s);
        // miniatura: formas simples numa cor só; o detalhe acende com o destaque quando ligado
        auto ink = [&](float a) { D2D1_COLOR_F c = th.text; c.a *= a; return c; };
        const D2D1_COLOR_F lit = on ? acc : ink(0.6f);
        float ox = (f.left + f.right) / 2 - (i < 2 ? 100 : 66) * s, oy = f.top;
        if (i == 2) ox = f.left; // o trilho de IA fica junto da borda (à esquerda: o "i" ocupa o canto direito)
        auto box = [&](float x, float yy, float w, float h, float rad, D2D1_COLOR_F c) { p.Fill(D2D1::RectF(ox + x * s, oy + yy * s, ox + (x + w) * s, oy + (yy + h) * s), rad * s, c); };
        auto path = [&](const char* d, float x, float yy, D2D1_COLOR_F c, float st) { p.Feather(d, D2D1::RectF(ox + x * s, oy + yy * s, ox + (x + 24) * s, oy + (yy + 24) * s), 24 * s, c, st); };
        if (i == 0) { box(44, 20, 112, 44, 10, ink(0.10f)); box(56, 31, 40, 5, 2.5f, ink(0.75f)); box(56, 49, 88, 5, 2.5f, ink(0.30f)); box(56, 49, 58, 5, 2.5f, lit); }
        else if (i == 1) { box(44, 14, 112, 56, 10, ink(0.10f)); path("M56 50h16l7-22 11 30 8-18 6 10h40", 0, 0, lit, 2.5f); }
        else if (i == 2) {
            box(6, 8, 30, 68, 12, ink(0.10f));
            for (int k = 0; k < 2; ++k) {
                path("M20 12a8 8 0 1 1-16 0a8 8 0 1 1 16 0", 9, 17 + k * 25.0f, ink(0.18f), 3);
                path(k ? "M12 4A8 8 0 0 1 19.88 13.39" : "M12 4A8 8 0 1 1 6.65 17.95", 9, 17 + k * 25.0f, lit, 3);
            }
        } else if (i == 3) {
            box(26, 16, 80, 52, 10, ink(0.10f));
            for (int k = 0; k < 2; ++k) {
                float yy = 27 + k * 19.0f;
                p.Stroke(D2D1::RectF(ox + 36 * s, oy + (yy - 1) * s, ox + 60 * s, oy + (yy + 12) * s), 4 * s, ink(0.30f), 2 * s);
                box(40, yy + 3, k ? 7.0f : 13.0f, 5, 1.5f, lit); box(67, yy + 3, k ? 20.0f : 28.0f, 5, 2.5f, ink(0.30f));
            }
        } else { box(16, 22, 100, 40, 10, ink(0.10f)); box(23, 29, 26, 26, 6, ink(0.30f)); box(57, 32, 34, 4.5f, 2.2f, ink(0.75f)); box(57, 47, 50, 4, 2, ink(0.30f)); box(57, 47, 22, 4, 2, lit); }
    };
    // Grade de cartões (3 por linha; 2 na janela estreita). add: os desligados, com o botão de adicionar.
    auto widgetGrid = [&](const std::vector<int>& list, bool add) {
        const int cols = narrow ? 2 : 3, lines = ((int)list.size() + cols - 1) / cols;
        rows = {{(lines * 148 - 12) * s, 0, [&, cols, add](D2D1_RECT_F r) {
            const float gap = 12 * s, cw = (r.right - r.left - (cols - 1) * gap) / cols;
            if (!add) { grp = kWSel0; grpSel = kWSel0 + g_wSel; }
            for (size_t n = 0; n < list.size(); ++n) {
                const int i = list[n], id = (add ? kWAdd0 : kWSel0) + i;
                const float cx = r.left + (float)(n % cols) * (cw + gap), cy = r.top + (float)(n / cols) * 148 * s;
                const D2D1_RECT_F q = D2D1::RectF(cx, cy, cx + cw, cy + 136 * s);
                const bool sel = !add && i == g_wSel, hh = hitR(id, q, q, 16 * s);
                card(q, 16 * s, 0x1100 + i);
                if (hh) p.Fill(q, 16 * s, ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.035f));
                if (sel) { if (th.neon) p.Neon(q, 16 * s, 0.6f); p.Stroke(q, 16 * s, acc, 2 * s); }
                widgetThumb(i, D2D1::RectF(q.left + 6 * s, q.top + 6 * s, q.right - 6 * s, q.top + 90 * s), !add);
                const float my = q.bottom - 23 * s;
                p.Text(wc[i].name, D2D1::RectF(q.left + 14 * s, my - 13 * s, q.right - (add ? 44 : 14) * s, my + 13 * s), 13, th.text, sel ? DWRITE_FONT_WEIGHT_MEDIUM : DWRITE_FONT_WEIGHT_NORMAL);
                if (add) {
                    const D2D1_RECT_F b = D2D1::RectF(q.right - 38 * s, my - 13 * s, q.right - 12 * s, my + 13 * s);
                    p.Fill(b, 13 * s, hh ? acc : card2);
                    p.Feather("M12 5v14M5 12h14", b, 14 * s, hh ? th.onAccent : th.text, 2);
                }
            }
            grp = 0;
        }}};
    };
    std::vector<int> wOn, wOff;
    for (int i = 0; i < 5; ++i) (WidgetOn(wc[i].w) ? wOn : wOff).push_back(i);
    if (wOn.empty()) rows = {{72 * s, 0, [&](D2D1_RECT_F r) {
        const float cy = (r.top + r.bottom) / 2;
        p.Text(T(L"Nenhum widget ligado", L"No widgets on", L"Ningún widget activado"), D2D1::RectF(r.left, cy - 20 * s, r.right, cy), 14, th.text, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        p.Text(T(L"Escolha um em Adicionar widgets.", L"Pick one under Add widgets.", L"Elige uno en Añadir widgets."), D2D1::RectF(r.left, cy + 1 * s, r.right, cy + 19 * s), 12.5f, th.text2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    }}};
    else widgetGrid(wOn, false);
    drawSection(T(L"Seus widgets", L"Your widgets", L"Tus widgets"), rows, !wOn.empty());

    // ajustes do escolhido; desligado, o painel fica para religar e as linhas não respondem
    auto wShow = [&](int i) { return SRow{RH, 0, [&, i](D2D1_RECT_F r) { rlabel(r, T(L"Mostrar o widget", L"Show the widget", L"Mostrar el widget"), wc[i].tip); rtoggle(wc[i].id, r, WidgetOn(wc[i].w)); }}; };

    if (g_wSel == 0) {
    rows = {
        wShow(0),
        dep(wDisk, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Avisar com pouco espaço", L"Warn when space is low", L"Avisar con poco espacio"), T(L"Contorno de destaque quando o disco passa do limite", L"Highlighted outline when the disk crosses the limit", L"Contorno destacado cuando el disco pasa el límite")); rtoggle(kTogDiskWarn, r, ReadDword(L"DiskWarn", 1) != 0); }}),
        dep(wDisk && ReadDword(L"DiskWarn", 1) != 0, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Limite", L"Limit", L"Límite"), T(L"Espaço livre mínimo no disco", L"Minimum free space on the disk", L"Espacio libre mínimo en el disco")); rstep(r, kDiskLimMinus, kDiskLimPlus, std::to_wstring(ReadDword(L"DiskLimit", 10)) + L"%"); }}),
        dep(wDisk, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Discos", L"Disks", L"Discos"), T(L"Quais aparecem no widget", L"Which ones the widget shows", L"Cuáles aparecen en el widget")); rseg(r, 250 * s, {T(L"Só o do Windows", L"Windows only", L"Solo el de Windows"), T(L"Todos", L"All", L"Todos")}, ReadDword(L"DiskAll", 0) ? 1 : 0, kDiskAll0); }}),
    };
    drawSection(wc[0].name, rows);
    } else if (g_wSel == 1) {
    rows = {wShow(1)};
    drawSection(wc[1].name, rows);
    } else if (g_wSel == 2) {
    rows = {
        wShow(2),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Borda", L"Edge", L"Borde"), T(L"Ou arraste o widget até outra borda", L"Or drag the widget to another edge", L"O arrastra el widget a otro borde"));
            int e = (int)min(3ul, (unsigned long)ReadDword(L"AiEdge", 0)); int sel = e == 1 ? 0 : e == 0 ? 1 : e; // ordem na tela: esquerda, direita, topo, base
            rseg(r, 300 * s, {T(L"Esquerda", L"Left", L"Izquierda"), T(L"Direita", L"Right", L"Derecha"), T(L"Topo", L"Top", L"Arriba"), T(L"Base", L"Bottom", L"Abajo")}, sel, kAiEdge0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Exibição", L"Display", L"Visualización"), T(L"Recolhido, o trilho vira uma faixa fina na borda", L"Collapsed, the rail becomes a thin strip on the edge", L"Recogido, el riel queda como una franja fina en el borde"));
            rseg(r, 330 * s, {T(L"Sempre exibir", L"Always show", L"Mostrar siempre"), T(L"Ao passar o cursor", L"On hover", L"Al pasar el cursor"), T(L"Ocultar", L"Hide", L"Ocultar")}, NotchShowMode(), kAiShow0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Limite de atenção", L"Warning threshold", L"Límite de atención"), T(L"A partir daqui o anel fica amarelo", L"From here the ring turns yellow", L"Desde aquí el anillo se pone amarillo")); rstep(r, kAiWarnMinus, kAiWarnPlus, std::to_wstring(NotchWarn()) + L"%"); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Limite crítico", L"Critical threshold", L"Límite crítico"), T(L"A partir daqui o anel fica vermelho", L"From here the ring turns red", L"Desde aquí el anillo se pone rojo")); rstep(r, kAiCritMinus, kAiCritPlus, std::to_wstring(NotchCrit()) + L"%"); }}),
    };
    advanced(rows, kSecAi, {
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tamanho", L"Size", L"Tamaño"), T(L"Do trilho; o cartão continua no tamanho normal", L"Of the rail; the card keeps its normal size", L"Del riel; la tarjeta mantiene su tamaño normal"));
            rseg(r, 270 * s, {T(L"Pequeno", L"Small", L"Pequeño"), T(L"Médio", L"Medium", L"Mediano"), T(L"Grande", L"Large", L"Grande")}, (int)min(2ul, (unsigned long)ReadDword(L"AiSize", 1)), kAiSize0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Anel semanal", L"Weekly ring", L"Anillo semanal"), T(L"Um segundo anel, mais fino, com a cota da semana", L"A second, thinner ring with the weekly quota", L"Un segundo anillo, más fino, con la cuota semanal"));
            rseg(r, 270 * s, {T(L"Desativado", L"Off", L"Desactivado"), T(L"Dentro", L"Inside", L"Dentro"), T(L"Fora", L"Outside", L"Fuera")}, NotchWeekMode(), kAiWeek0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Mostrar o restante em vez do usado", L"Show what's left instead of used", L"Mostrar lo restante en lugar de lo usado"), T(L"O anel continua enchendo pelo uso", L"The ring still fills by usage", L"El anillo sigue llenándose por el uso")); rtoggle(kAiShowLeft, r, ReadDword(L"AiShowLeft", 0) != 0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Cores dos limites", L"Threshold colors", L"Colores de los límites"), T(L"75% e 90%", L"75% and 90%", L"75% y 90%")); rpill(r, kAiLimReset, T(L"Restaurar padrões", L"Restore defaults", L"Restaurar valores"), 170 * s); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Recolher em apps de tela cheia", L"Hide in full-screen apps", L"Ocultar en apps a pantalla completa"), T(L"Vídeos, jogos e apresentações", L"Videos, games and presentations", L"Videos, juegos y presentaciones")); rtoggle(kAiHideFull, r, ReadDword(L"AiHideFull", 1) != 0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Avisar quando um limite renovar", L"Notify when a limit renews", L"Avisar cuando un límite se renueve"), T(L"Um cartão perto do trilho, por 8 segundos", L"A card near the rail, for 8 seconds", L"Una tarjeta cerca del riel, por 8 segundos")); rtoggle(kAiNotify, r, ReadDword(L"AiResetNotify", 1) != 0); }}),
        dep(wAi && ReadDword(L"AiResetNotify", 1) != 0, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Som do aviso", L"Notification sound", L"Sonido del aviso"), nullptr); rtoggle(kAiSound, r, ReadDword(L"AiResetSound", 1) != 0); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Posição", L"Position", L"Posición"), T(L"Volta o trilho para o meio da borda", L"Moves the rail back to the middle of the edge", L"Devuelve el riel al centro del borde")); rpill(r, kAiRecenter, T(L"Recentralizar", L"Recenter", L"Recentrar"), 150 * s); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Aviso de limite renovado", L"Limit renewed notice", L"Aviso de límite renovado"), T(L"Mostra o cartão como ele vai aparecer", L"Shows the card as it will appear", L"Muestra la tarjeta como aparecerá")); rpill(r, kAiPreview, T(L"Ver prévia", L"Preview", L"Ver vista previa"), 150 * s); }}),
        dep(wAi, {SH, 0, [&](D2D1_RECT_F r) { bool inst = ClaudeExe().empty();
            rlabel(r, L"Claude Code", inst ? T(L"Necessário para ler o uso do Claude: instala e abre o login", L"Needed to read Claude usage: installs and opens sign-in", L"Necesario para leer el uso de Claude: instala y abre el inicio de sesión")
                                            : T(L"Instalado. Entre de novo se o login vencer", L"Installed. Sign in again if the session expires", L"Instalado. Vuelve a iniciar sesión si vence"));
            rpill(r, kAiInstall, inst ? T(L"Instalar e entrar", L"Install and sign in", L"Instalar y entrar") : T(L"Entrar", L"Sign in", L"Entrar"), 150 * s); }}),
    });
    drawSection(wc[2].name, rows);
    } else if (g_wSel == 3) {
    rows = {
        wShow(3),
        dep(wBat, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Fixar na barra de tarefas", L"Pin to the taskbar", L"Fijar en la barra de tareas"), T(L"Ícones e porcentagens ao lado da bandeja, como o relógio", L"Icons and percentages next to the tray, like the clock", L"Íconos y porcentajes junto a la bandeja, como el reloj")); rtoggle(kTogBatDock, r, ReadDword(L"BatDocked", 0) != 0); }}),
    };
    drawSection(T(L"Bateria dos acessórios", L"Accessory battery", L"Batería de accesorios"), rows);
    } else if (g_wSel == 4) {
    rows = {
        wShow(4),
        dep(wMusic, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Fixar na barra de tarefas", L"Pin to the taskbar", L"Fijar en la barra de tareas"), T(L"Só voltar, tocar/pausar e avançar, ao lado da bandeja", L"Just previous, play/pause and next, next to the tray", L"Solo anterior, reproducir/pausar y siguiente, junto a la bandeja")); rtoggle(kTogMusicDock, r, ReadDword(L"MusicDocked", 0) != 0); }}),
        dep(wMusic && !ReadDword(L"MusicDocked", 0), {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Modo compacto", L"Compact mode", L"Modo compacto"), T(L"Uma linha: capa, música e os três botões", L"One line: cover, song and the three buttons", L"Una línea: portada, canción y los tres botones")); rtoggle(kTogMusicCompact, r, ReadDword(L"MusicCompact", 0) != 0); }}),
    };
    drawSection(wc[4].name, rows);
    }
    if (!wOff.empty()) {
        widgetGrid(wOff, true);
        drawSection(T(L"Adicionar widgets", L"Add widgets", L"Añadir widgets"), rows, true);
    }

    } // Widgets

    if (pg == kPgIsle) { // ILHA
    const bool isle = IslandOn();
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Mostrar a ilha", L"Show the island", L"Mostrar la isla"), T(L"Hora, música, agenda, arquivos e uso de IA na borda da tela", L"Time, music, agenda, files and AI usage at the screen edge", L"Hora, música, agenda, archivos y uso de IA en el borde de la pantalla")); rtoggle(kTogIsle, r, isle); }},
        dep(isle, {150 * s, 0, [&](D2D1_RECT_F r) { // formato: dois cartões com miniatura
            const float gap = 12 * s, cw = (r.right - r.left - 32 * s - gap) / 2;
            const wchar_t* names[2] = {L"Notch", T(L"Pílula", L"Pill", L"Píldora")};
            grp = kIsleForm0; grpSel = kIsleForm0 + IslandPill();
            for (int i = 0; i < 2; ++i) {
                float cx = r.left + 16 * s + i * (cw + gap);
                D2D1_RECT_F q = D2D1::RectF(cx, r.top + 14 * s, cx + cw, r.bottom - 14 * s), f = D2D1::RectF(q.left + 5 * s, q.top + 5 * s, q.right - 5 * s, q.top + 89 * s);
                const bool sel = IslandPill() == (i == 1), hh = hitR(kIsleForm0 + i, q, q, 14 * s);
                p.ThumbCard(q, f.bottom, names[i], sel, hh, card2);
                p.Fill(f, 10 * s, field); if (claro) p.Stroke(f, 10 * s, line, 1 * s);
                auto ink = [&](float a) { D2D1_COLOR_F c = th.text; c.a *= a; return c; };
                float mx = (f.left + f.right) / 2;
                p.Fill(D2D1::RectF(mx - 80 * s, f.top + 46 * s, mx + 80 * s, f.bottom), 9 * s, ink(0.10f)); // janela embaixo
                const D2D1_COLOR_F lit = ui::Mix(ink(0.75f), acc, p.A((kIsleForm0 + i) * 4 + 3, sel ? 1.0f : 0.0f, 200));
                if (i) p.Fill(D2D1::RectF(mx - 44 * s, f.top + 9 * s, mx + 44 * s, f.top + 26 * s), 8.5f * s, lit);
                else if (ID2D1PathGeometry* g = IslandShape(rt, mx - 45 * s, f.top, mx + 45 * s, f.top + 19 * s, 9 * s, 7 * s)) {
                    ID2D1SolidColorBrush* b = nullptr;
                    if (SUCCEEDED(rt->CreateSolidColorBrush(lit, &b))) { rt->FillGeometry(g, b); b->Release(); }
                    g->Release();
                }
            }
            grp = 0;
        }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Posição", L"Position", L"Posición"), T(L"Arraste a ilha para qualquer ponto da borda. Escolher aqui põe no meio", L"Drag the island to any point of the edge. Choosing here centers it", L"Arrastra la isla a cualquier punto del borde. Elegir aquí la centra")); rseg(r, 0, {T(L"Topo", L"Top", L"Arriba"), T(L"Base", L"Bottom", L"Abajo"), T(L"Esquerda", L"Left", L"Izquierda"), T(L"Direita", L"Right", L"Derecha")}, IslandPlace().edge, kIsleEdge0); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ocultar sozinha", L"Auto-hide", L"Ocultar automáticamente"), T(L"Some e volta quando o cursor chega à borda", L"Hides and comes back when the cursor reaches the edge", L"Se oculta y vuelve cuando el cursor llega al borde")); rtoggle(kTogIsleHide, r, IslandHides()); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Abrir a ilha", L"Open the island", L"Abrir la isla"), nullptr); rseg(r, 0, {T(L"Ao clicar", L"On click", L"Al hacer clic"), T(L"Ao passar o cursor", L"On hover", L"Al pasar el cursor")}, IslandHover() ? 1 : 0, kIsleOpen0); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { // um botão por monitor, o principal primeiro; pode escolher mais de um
            const auto mons = IslandMonList();
            const int n = min(4, (int)mons.size());
            rlabel(r, T(L"Monitores", L"Monitors", L"Monitores"), n > 1 ? T(L"Uma ilha em cada monitor escolhido", L"One island on each chosen monitor", L"Una isla en cada monitor elegido") : T(L"Com mais de um monitor, você escolhe em quais ela aparece", L"With more than one monitor, you choose where it appears", L"Con más de un monitor, eliges en cuáles aparece"));
            float x = r.right - 16 * s;
            for (int i = n - 1; i >= 0; --i) {
                const std::wstring name = mons[i].primary ? T(L"Principal", L"Main", L"Principal") : L"Monitor " + std::to_wstring(i + 1);
                x = button(x, (r.top + r.bottom) / 2, kIsleMon0 + i, name, IslandMonOn(mons[i]) ? 1 : 0, 120 * s) - 8 * s;
            }
            ctlL = x + 8 * s;
        }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tamanho", L"Size", L"Tamaño"), T(L"Vale para a ilha fechada e para a aberta", L"Applies to the closed and the open island", L"Vale para la isla cerrada y para la abierta")); rstep(r, kIsleSizeMinus, kIsleSizePlus, std::to_wstring(IslandSize()) + L"%"); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Velocidade", L"Speed", L"Velocidad"), T(L"Só das animações da ilha", L"Only for the island's animations", L"Solo de las animaciones de la isla")); rseg(r, 0, {T(L"Lenta", L"Slow", L"Lenta"), L"Normal", T(L"Rápida", L"Fast", L"Rápida")}, (int)IslandSpeed(), kIsleSpeed0); }}),
    };
    drawSection(T(L"Aparência", L"Appearance", L"Apariencia"), rows);

    // cartões de ligar e desligar: ícone, nome e, nos blocos, a posição
    auto pick = [&](D2D1_RECT_F r, int n, int cols, int id0, const char* const* ic, auto name, auto pos, bool full) {
        const float gap = 10 * s, cw = (r.right - r.left - 32 * s - (cols - 1) * gap) / cols;
        for (int i = 0; i < n; ++i) {
            const float cx = r.left + 16 * s + (i % cols) * (cw + gap), cy = r.top + 14 * s + (i / cols) * 74 * s;
            const D2D1_RECT_F q = D2D1::RectF(cx, cy, cx + cw, cy + 64 * s);
            const int at = pos(i); // 0: desligado
            const bool hh = hitR(id0 + i, q, q, 14 * s);
            const float a = !at && full ? 0.45f : 1; // já há 3: tire um para pôr este
            auto fade = [&](D2D1_COLOR_F c) { c.a *= a; return c; };
            p.Fill(q, 14 * s, fade(hh ? ui::Mix(card2, th.text, 0.06f) : card2));
            if (at) { const float in = 1 * s; p.Stroke(D2D1::RectF(q.left + in, q.top + in, q.right - in, q.bottom - in), 13 * s, acc, 2 * s); }
            p.Feather(ic[i], D2D1::RectF(q.left, q.top + 10 * s, q.right, q.top + 30 * s), 18 * s, fade(at ? th.text : th.text2), 1.7f);
            p.Text(name(i), D2D1::RectF(q.left + 6 * s, q.top + 35 * s, q.right - 6 * s, q.top + 55 * s), 13, fade(at ? th.text : th.text2), at ? DWRITE_FONT_WEIGHT_MEDIUM : DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
            if (at && id0 == kIsleBlk0) p.Text(std::to_wstring(at), D2D1::RectF(q.right - 28 * s, q.top + 6 * s, q.right - 12 * s, q.top + 24 * s), 12, th.text2, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    };
    rows = {dep(isle, {92 * s, 0, [&](D2D1_RECT_F r) { pick(r, kIgCount, kIgCount, kIsleTab0, kIsIcon, IslandTabName, [](int i) { return (int)IslandTabOn(i); }, false); }})};
    drawSection(T(L"Abas", L"Tabs", L"Pestañas"), rows);

    const auto blocks = IslandBlocks();
    const int bCols = narrow ? 2 : 3, bLines = (kIbCount + bCols - 1) / bCols;
    rows = {dep(isle, {(bLines * 74 + 18) * s, 0, [&](D2D1_RECT_F r) {
        pick(r, kIbCount, bCols, kIsleBlk0, kIsBlockIcon, IslandBlockName, [&](int i) { const auto it = std::find(blocks.begin(), blocks.end(), i); return it == blocks.end() ? 0 : (int)(it - blocks.begin()) + 1; }, blocks.size() >= kIbMax);
    }})};
    wchar_t bt[64]; swprintf(bt, 64, T(L"Blocos do Início · %d de 3", L"Home blocks · %d of 3", L"Bloques de Inicio · %d de 3"), (int)blocks.size());
    drawSection(bt, rows);

    rows = {
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Atividade ao vivo", L"Live activity", L"Actividad en vivo"), T(L"Fechada, a ilha mostra gravação, conversão, foco, compromisso ou música, nessa ordem", L"When closed, the island shows recording, conversion, focus, appointment or music, in that order", L"Cerrada, la isla muestra grabación, conversión, foco, cita o música, en ese orden")); rtoggle(kTogIsleLive, r, IslandLive()); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Avisos do Claude Code", L"Claude Code alerts", L"Avisos de Claude Code"), T(L"Avisa quando ele termina ou precisa de resposta. Antes de ligar, mostra o que muda no Claude Code", L"Tells you when it finishes or needs an answer. Before turning on, shows what changes in Claude Code", L"Avisa cuando termina o necesita una respuesta. Antes de activar, muestra qué cambia en Claude Code")); rtoggle(kTogIsleClaude, r, ClaudeOn()); }}),
        dep(isle, {SH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Receber arquivos arrastados", L"Receive dragged files", L"Recibir archivos arrastrados"), T(L"Leve um arquivo até a ilha para guardar ou converter", L"Drag a file onto the island to save or convert it", L"Lleva un archivo hasta la isla para guardarlo o convertirlo")); rtoggle(kTogIsleDrop, r, IslandReceives()); }}),
    };
    drawSection(T(L"Comportamento", L"Behavior", L"Comportamiento"), rows);
    } // Ilha
    } // !g_lite

    if (pg == kPgFerr) { // FERRAMENTAS (2): OCR (também no Lite), Gravar tela e botão personalizado
    std::wstring ocrSub = std::wstring(T(L"Lê o texto de qualquer área da tela", L"Reads text from any area of the screen", L"Lee el texto de cualquier área de la pantalla"));
    if (!HotkeyName(OcrHotkey()).empty()) ocrSub += L" · " + HotkeyName(OcrHotkey());
    rows = {{RH, 0, [&](D2D1_RECT_F r) { rlabel(r, L"OCR", ocrSub.c_str()); rtoggle(kOcrOn, r, g_clock.ocr); }}};
    if (!g_lite) rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar botão no box", L"Enable button in the box", L"Activar botón en la caja"), T(L"O botão de ler texto no relógio abre o OCR", L"The read-text button on the clock opens OCR", L"El botón de leer texto en el reloj abre el OCR")); rtoggle(kTogOcrBtn, r, g_clock.ocrBtn); }});
    rows.push_back(hotkeyRow(kHkOcr, OcrHotkey(), hkName));
    if (!g_lite) { // Gravar tela
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Gravar tela", L"Record screen", L"Grabar pantalla"), T(L"Vídeo MP4 com som do computador e microfone, salvo na pasta Vídeos", L"MP4 video with computer sound and microphone, saved to Videos", L"Video MP4 con sonido del equipo y micrófono, guardado en Videos")); rpill(r, kRecOpen, T(L"Abrir", L"Open", L"Abrir"), 90 * s); }});
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ativar botão no box", L"Enable button in the box", L"Activar botón en la caja"), T(L"A bolinha vermelha no relógio abre a barra de gravação", L"The red dot on the clock opens the recording bar", L"El punto rojo del reloj abre la barra de grabación")); rtoggle(kTogRecBtn, r, g_clock.recBtn); }});
        rows.push_back(hotkeyRow(kHkRec, RecHotkey(), hkName));
    }
    std::wstring chatSub; // o que o botão abre hoje
    if (!g_lite) {
        chatSub = g_clock.app == L"https://chatgpt.com" ? std::wstring(T(L"Abre o ChatGPT no relógio", L"Opens ChatGPT from the clock", L"Abre ChatGPT desde el reloj"))
                                                        : std::wstring(T(L"Abre ", L"Opens ", L"Abre ")) + g_clock.app;
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Botão do ChatGPT", L"ChatGPT button", L"Botón de ChatGPT"), chatSub.c_str()); rtoggle(kTogChat, r, g_clock.chat); }});
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Endereço do botão", L"Button address", L"Dirección del botón"), T(L"Troque o ChatGPT por outro site ou programa", L"Swap ChatGPT for another site or program", L"Cambia ChatGPT por otro sitio o programa")); rpill(r, kChatEdit, T(L"Editar botão", L"Edit button", L"Editar botón"), 120 * s); }});
    }
    {
        std::vector<SRow> adv;
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Quebras de linha", L"Line breaks", L"Saltos de línea"), T(L"Ao copiar o texto lido", L"When copying the text", L"Al copiar el texto")); rseg(r, 200 * s, {T(L"Manter", L"Keep", L"Mantener"), T(L"Juntar", L"Join", L"Unir")}, ReadDword(L"OcrJoin", 1) ? 1 : 0, kOcrKeep); }});
        adv.push_back({SH, 1, [&](D2D1_RECT_F r) {
            static std::wstring langs; static bool got = false;
            if (!got) { got = true; for (auto& n : ocr::Languages()) langs += (langs.empty() ? L"" : L", ") + n; if (langs.empty()) langs = T(L"nenhum encontrado", L"none found", L"ninguno"); }
            std::wstring sub = std::wstring(T(L"Instalados: ", L"Installed: ", L"Instalados: ")) + langs;
            rlabel(r, T(L"Idiomas de leitura", L"Reading languages", L"Idiomas de lectura"), sub.c_str()); rpill(r, kOcrLang, T(L"Adicionar idioma…", L"Add language…", L"Añadir idioma…"), 150 * s); }});
        if (!g_lite) adv.push_back({SH, 1, [&](D2D1_RECT_F r) {
            std::wstring names;
            for (auto& n : FolderList()) names += (names.empty() ? L"" : L", ") + n;
            names += T(L" · cada uma com _Morto", L" · each with _Morto", L" · cada una con _Morto");
            rlabel(r, T(L"Pastas padrão Vizu", L"Vizu folder set", L"Carpetas estándar Vizu"), names.c_str()); rpill(r, kBtnFolders, T(L"Editar", L"Edit", L"Editar"), 90 * s); }});
        advanced(rows, kSecOther, std::move(adv));
    }
    drawSection(T(L"Ler texto, gravar e botão", L"Read text, record and button", L"Leer texto, grabar y botón"), rows);
    } // Ferramentas (2)

    if (pg == kPgWall) // WALL ENGINE
    // WALLENGINE: chuva, WallClock e calendário no papel de parede (cada um com o seu Avançado, só quando ligado)
    if (!g_lite) {
        rows.clear();
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) {
            rlabel(r, L"LiveWallpaper", T(L"Papel de parede animado, atrás dos ícones", L"Animated wallpaper, behind the icons", L"Fondo animado, detrás de los iconos"));
            rseg(r, 330 * s, {T(L"Desligado", L"Off", L"Apagado"), L"Into_the_Matrix", L"The_Eye"}, g_cfg.eyeOn ? 2 : g_cfg.rainEnabled ? 1 : 0, kLive0);
        }});
        if (g_cfg.eyeOn) {
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Grade de pontos", L"Dot grid", L"Rejilla de puntos"), T(L"O olho segue o cursor", L"The eye follows the cursor", L"El ojo sigue el cursor"));
                rseg(r, 200 * s, {T(L"Fina", L"Fine", L"Fina"), T(L"Grossa", L"Coarse", L"Gruesa")}, (int)g_cfg.eyeGrid, kEyeGrid0);
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Tamanho do olho", L"Eye size", L"Tamaño del ojo"), T(L"30% a 100%, sempre no centro", L"30% to 100%, always centered", L"30% a 100%, siempre en el centro"));
                rstep(r, kEyeSizeMinus, kEyeSizePlus, std::to_wstring(g_cfg.eyeSize) + L"%");
            }});
        }
        if (g_cfg.rainEnabled) {
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Cor da chuva", L"Rain color", L"Color de la lluvia"), T(L"Escolha a cor dos caracteres", L"Choose character color", L"Elige el color de los caracteres"));
                D2D1_RECT_F box = rbox(r, 6 * 30 * s);
                float d = 22 * s, cy = (box.top + box.bottom) / 2;
                UINT rainColors[5] = {0x0E1014, 0xFF6633, 0x00FF88, 0x00AAFF, 0xFF0066};
                grp = kRainColor0; grpSel = kRainColorCustom; for (int i = 0; i < 5; ++i) if (g_cfg.rainColor == rainColors[i]) grpSel = kRainColor0 + i;
                for (int i = 0; i < 5; ++i) {
                    float cx = box.left + 6 * s + i * 30 * s;
                    D2D1_RECT_F rr = D2D1::RectF(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                    bool hh = hit(kRainColor0 + i, D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s));
                    bool sel = g_cfg.rainColor == rainColors[i];
                    p.Fill(rr, d / 2, ui::Rgba(rainColors[i]));
                    if (sel || hh) p.Stroke(D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s), d / 2 + 4 * s, sel ? th.text : th.text2, 1.4f * s);
                }
                // RGB personalizado
                float cx = box.left + 6 * s + 5 * 30 * s;
                D2D1_RECT_F rr = D2D1::RectF(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                bool hh = hit(kRainColorCustom, D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s));
                grp = 0;
                bool sel = std::find(rainColors, rainColors + 5, (UINT)g_cfg.rainColor) == rainColors + 5;
                p.Fill(rr, d / 2, sel ? ui::Rgba(g_cfg.rainColor) : line);
                p.Text(L"RGB", D2D1::RectF(rr.left - 6 * s, rr.top, rr.right + 6 * s, rr.bottom), 8.5f, sel ? ui::Rgba(0x0E1014) : th.text, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
                if (sel || hh) p.Stroke(D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s), d / 2 + 4 * s, sel ? th.text : th.text2, 1.4f * s);
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Opacidade", L"Opacity", L"Opacidad"), T(L"5% a 60%", L"5% to 60%", L"5% a 60%"));
                rstep(r, kRainOpacityMinus, kRainOpacityPlus, std::to_wstring(g_cfg.rainOpacity) + L"%");
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Ciclo do loop", L"Loop cycle", L"Ciclo del bucle"), T(L"10s a 40s (passos de 5s)", L"10s to 40s (5s steps)", L"10s a 40s (pasos de 5s)"));
                rstep(r, kRainCycleMinus, kRainCyclePlus, std::to_wstring(g_cfg.rainCycleMs / 1000) + L"s");
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Cabeça", L"Head", L"Cabeza"), T(L"0% a 60% da coluna", L"0% to 60% of column", L"0% a 60% de la columna"));
                rstep(r, kRainHeadMinus, kRainHeadPlus, std::to_wstring(g_cfg.rainHeadRatio) + L"%");
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Caracteres", L"Characters", L"Caracteres"), T(L"Conjunto de caracteres da chuva", L"Character set for rain", L"Conjunto de caracteres de la lluvia"));
                rseg(r, 240 * s, {T(L"Katakana", L"Katakana", L"Katakana"), T(L"Latin", L"Latin", L"Latino"), T(L"Personalizado", L"Custom", L"Personalizado")}, (int)g_cfg.rainCharset, kRainChar0);
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"FPS", L"FPS", L"FPS"), T(L"Taxa de quadros da animação", L"Animation frame rate", L"Tasa de fotogramas de la animación"));
                rseg(r, 200 * s, {L"20", L"24", L"30"}, g_cfg.rainFps == 20 ? 0 : g_cfg.rainFps == 24 ? 1 : 2, kRainFps0);
            }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Caracteres personalizados", L"Custom characters", L"Caracteres personalizados"), T(L"Clique para editar (máx 100 caracteres)", L"Click to edit (max 100 chars)", L"Haz clic para editar (máx 100 caracteres)"));
                wchar_t b[128];
                swprintf(b, 128, L"%ls", g_cfg.rainCustomChars.empty() ? T(L"(vazio - usa Katakana)", L"(empty - uses Katakana)", L"(vacío - usa Katakana)") : g_cfg.rainCustomChars.c_str());
                rpill(r, kRainCustomChars, b, 300 * s);
            }});
        }
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) {
            rlabel(r, L"WallClock", T(L"Relógio grande no centro do papel de parede", L"Big clock in the middle of the wallpaper", L"Reloj grande en el centro del fondo"));
            rtoggle(kWcOn, r, g_cfg.wcOn); }});
        if (g_cfg.wcOn) {
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Fonte", L"Font", L"Fuente"), nullptr);
                std::wstring fl = g_cfg.wcFont.empty() ? std::wstring(g_uiFont.empty() ? DefaultUiFont() : g_uiFont.c_str()) : g_cfg.wcFont;
                if (g_cfg.wcFontWeight >= 700) fl += T(L" Negrito", L" Bold", L" Negrita");
                if (g_cfg.wcFontItalic) fl += T(L" Itálico", L" Italic", L" Cursiva");
                rpill(r, kWcFont, fl, 200 * s); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) {
                rlabel(r, T(L"Cores", L"Colors", L"Colores"), T(L"Até 3, em degradê de cima para baixo", L"Up to 3, as a top-to-bottom gradient", L"Hasta 3, en degradado de arriba abajo"));
                D2D1_RECT_F box = rbox(r, 3 * 30 * s + 64 * s);
                float d = 22 * s, cy = (box.top + box.bottom) / 2;
                for (int i = 0; i < (int)g_cfg.wcCount; ++i) {
                    float cx = box.left + 6 * s + i * 30 * s + d / 2;
                    D2D1_RECT_F rr = D2D1::RectF(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                    bool hh = hit(kWcCol0 + i, D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s));
                    p.Fill(rr, d / 2, ui::Rgba(g_cfg.wcColor[i]));
                    p.Stroke(D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s), d / 2 + 4 * s, ui::Rgba(0xFFFFFF, hh ? 0.6f : 0.2f), 1.4f * s);
                }
                for (int k = 0; k < 2; ++k) {
                    float bx = box.right - (2 - k) * 30 * s;
                    D2D1_RECT_F rr = D2D1::RectF(bx, cy - 13 * s, bx + 26 * s, cy + 13 * s);
                    bool can = k ? g_cfg.wcCount < 3 : g_cfg.wcCount > 1;
                    bool hh = can && hit(k ? kWcColPlus : kWcColMinus, rr);
                    p.Fill(rr, 13 * s, ui::Rgba(0xFFFFFF, hh ? 0.14f : 0.06f));
                    p.Text(k ? L"+" : L"\u2212", rr, 14, can ? th.text : th.text2, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
                } }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Opacidade", L"Opacity", L"Opacidad"), T(L"10% a 100%", L"10% to 100%", L"10% a 100%")); rstep(r, kWcOpMinus, kWcOpPlus, std::to_wstring(g_cfg.wcOpacity) + L"%"); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Tamanho", L"Size", L"Tamaño"), T(L"1% a 100% da largura, sempre centralizado", L"1% to 100% of the width, always centered", L"1% a 100% del ancho, siempre centrado")); rstep(r, kWcSizeMinus, kWcSizePlus, std::to_wstring(g_cfg.wcSize) + L"%"); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Modo vidro", L"Glass mode", L"Modo vidrio"), T(L"Os números mostram o papel de parede desfocado", L"The digits show the blurred wallpaper", L"Los números muestran el fondo desenfocado")); rtoggle(kWcGlass, r, g_cfg.wcGlass); }});
        }
        rows.push_back({RH, 0, [&](D2D1_RECT_F r) {
            rlabel(r, T(L"Calendário no fundo", L"Background calendar", L"Calendario en el fondo"), T(L"Arraste para mover, puxe os cantos para o tamanho, clique num dia para a Agenda", L"Drag to move, pull the corners to resize, click a day for the Agenda", L"Arrastra para mover, tira de las esquinas para el tamaño, clic en un día para la Agenda"));
            rtoggle(kCalOn, r, g_cfg.calOn); }});
        if (g_cfg.calOn) {
            auto dot = [&](D2D1_RECT_F r, int id, DWORD c) {
                D2D1_RECT_F b = rbox(r, 30 * s); float d = 22 * s, cx = (b.left + b.right) / 2, cy = (b.top + b.bottom) / 2;
                D2D1_RECT_F rr = D2D1::RectF(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                bool hh = hit(id, D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s));
                p.Fill(rr, d / 2, ui::Rgba(c));
                p.Stroke(D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s), d / 2 + 4 * s, ui::Rgba(0xFFFFFF, hh ? 0.6f : 0.25f), 1.4f * s);
            };
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Cor do box", L"Box color", L"Color de la caja"), nullptr); dot(r, kCalBox, g_cfg.calBox); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Opacidade do box", L"Box opacity", L"Opacidad de la caja"), T(L"0% a 90%", L"0% to 90%", L"0% a 90%")); rstep(r, kCalOpMinus, kCalOpPlus, std::to_wstring(g_cfg.calOpacity) + L"%"); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Cor dos números", L"Number color", L"Color de los números"), nullptr); dot(r, kCalNum, g_cfg.calNum); }});
            rows.push_back({SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Cores e tamanho originais", L"Original colors and size", L"Colores y tamaño originales"), T(L"Volta ao padrão Classic", L"Back to the Classic default", L"Vuelve al estándar Classic")); rpill(r, kCalReset, T(L"Restaurar", L"Restore", L"Restaurar"), 110 * s); }});
        }
        drawSection(L"", rows);
    }

    if (pg == kPgTeclado) { // TECLADO: uma linha por ação, com ícone, nome, descrição, tecla e restaurar
        struct KeyText { int id; const char* ico; const wchar_t* name; const wchar_t* desc; };
        const KeyText kt[kGkCount] = { // na mesma ordem de kGlobalKeys
            {kHkClean, "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6", T(L"Abrir a Limpeza do PC", L"Open PC Cleanup", L"Abrir la Limpieza del PC"), T(L"Acha temporários e caches para apagar", L"Finds temporary files and caches to delete", L"Encuentra temporales y cachés para borrar")},
            {kHkOcr, "M4 7V4h16v3M9 20h6M12 4v16", T(L"Ler texto da tela - OCR", L"Read screen text - OCR", L"Leer texto de la pantalla - OCR"), g_clock.ocr ? T(L"Arraste sobre a tela e o texto é copiado", L"Drag over the screen and the text is copied", L"Arrastra sobre la pantalla y el texto se copia") : T(L"O OCR está desligado em Ferramentas", L"OCR is turned off in Tools", L"El OCR está desactivado en Herramientas")},
            {kHkRec, "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0", T(L"Gravar tela", L"Record screen", L"Grabar pantalla"), T(L"Abre a barra de gravação", L"Opens the recording bar", L"Abre la barra de grabación")},
            {kHkAgenda, kIsIcon[kIgAgenda], T(L"Abrir a Agenda", L"Open the Agenda", L"Abrir la Agenda"), T(L"Seus compromissos e lembretes", L"Your appointments and reminders", L"Tus citas y recordatorios")},
            {kHkFocus, "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M12 6v6l4 2", T(L"Iniciar o Foco", L"Start Focus", L"Iniciar el Foco"), T(L"Começa o Pomodoro; de novo, pausa ou continua", L"Starts the Pomodoro; again, pauses or resumes", L"Empieza el Pomodoro; otra vez, pausa o continúa")},
            {kHkPlay, kIsIcon[kIgMusic], T(L"Tocar ou pausar", L"Play or pause", L"Reproducir o pausar"), T(L"A música do Spotify, YouTube e outros", L"Music from Spotify, YouTube and others", L"La música de Spotify, YouTube y otros")},
            {kHkClip, "M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1", T(L"Abrir a área de transferência", L"Open the clipboard", L"Abrir el portapapeles"), T(L"O histórico do que você copiou", L"The history of what you copied", L"El historial de lo que copiaste")},
            {kHkSettings, kIco[kPgGeral], T(L"Abrir as Configurações", L"Open Settings", L"Abrir la Configuración"), T(L"Esta janela", L"This window", L"Esta ventana")}};
        auto keyText = [&](D2D1_RECT_F r, const char* ico, const std::wstring& name, const std::wstring& desc, bool bad) { // o texto usa o espaço até ctlL
            const float cy = (r.top + r.bottom) / 2, tx = r.left + 52 * s;
            p.Feather(ico, D2D1::RectF(r.left + 16 * s, cy - 10 * s, r.left + 36 * s, cy + 10 * s), 20 * s, th.text, 1.6f);
            p.Text(name, D2D1::RectF(tx, cy - 20 * s, ctlL - 12 * s, cy), 14, th.text);
            p.Text(desc, D2D1::RectF(tx, cy + 1 * s, ctlL - 12 * s, cy + 19 * s), 12.5f, bad ? danger : th.text2);
        };
        rows.clear();
        for (int i = 0; i < kGkCount; ++i) if (GlobalKeyInEdition(i)) rows.push_back({60 * s, 0, [&, i](D2D1_RECT_F r) {
            const GlobalKey& g = kGlobalKeys[i];
            const DWORD key = g.get();
            const float cy = (r.top + r.bottom) / 2;
            const bool changed = key != g.def;
            const D2D1_RECT_F q = D2D1::RectF(r.right - 44 * s, cy - 16 * s, r.right - 12 * s, cy + 16 * s);
            const bool hh = changed && hitR(kHkRest0 + i, q, q, 16 * s);
            if (hh) p.Fill(q, 16 * s, card2);
            if (changed && (hh || g_setFocus == kHkRest0 + i)) {
                g_tipAt = q; g_tipSide = false;
                g_tipText = std::wstring(T(L"Restaurar: ", L"Restore: ", L"Restaurar: ")) + (g.def ? HotkeyName(g.def) : std::wstring(T(L"sem tecla", L"no key", L"sin tecla")));
            }
            D2D1_COLOR_F c = hh ? th.text : th.text2; if (!changed) c.a *= 0.35f;
            p.Feather("M1 4v6h6M3.51 15a9 9 0 1 0 2.13-9.36L1 10", q, 16 * s, c, 1.7f);
            ctlL = hotkeyBox(kt[i].id, key, q.left - 10 * s, cy);
            std::wstring desc = kt[i].desc; bool bad = false;
            if (g_capHot == g.id) desc = T(L"Ctrl, Alt ou Win + tecla. Nada mudou? Outro programa já usa.", L"Ctrl, Alt or Win + key. Nothing changed? Another program uses it.", L"Ctrl, Alt o Win + tecla. ¿Nada cambió? Otro programa ya la usa."); // o Windows entrega a tecla só ao dono dela
            else if (g_capFail && g_capLast == g.id) { // recusado agora: diz a combinação e quem já usa
                bad = true;
                desc = HotkeyName(g_capTry) + (g_capClash >= 0 ? std::wstring(T(L" já é de: ", L" is already used by: ", L" ya es de: ")) + kt[g_capClash].name
                                                               : std::wstring(T(L" já está em uso por outro programa", L" is already used by another program", L" ya lo usa otro programa")));
            } else if (g_hkBusy >> i & 1) { bad = true; desc = T(L"Outro programa já usa esta tecla. Escolha outra.", L"Another program already uses this key. Pick another one.", L"Otro programa ya usa esta tecla. Elige otra."); }
            keyText(r, kt[i].ico, kt[i].name, desc, bad);
        }});
        drawSection(T(L"Seus atalhos", L"Your shortcuts", L"Tus atajos"), rows);
        rows.clear(); // teclas que não mudam
        rows.push_back({60 * s, 0, [&](D2D1_RECT_F r) {
            ctlL = keycaps(r.right - 16 * s, (r.top + r.bottom) / 2, {T(L"Espaço", L"Space", L"Espacio")});
            keyText(r, kIco[kPgVer], T(L"Pré-visualizar o arquivo", L"Preview the file", L"Vista previa del archivo"), T(L"Selecione um arquivo e aperte Espaço", L"Select a file and press Space", L"Selecciona un archivo y pulsa Espacio"), false); }});
        if (!g_lite) rows.push_back({60 * s, 0, [&](D2D1_RECT_F r) {
            ctlL = keycaps(r.right - 16 * s, (r.top + r.bottom) / 2, {L"Alt"});
            keyText(r, kIco[kPgConv], T(L"Conversão rápida", L"Quick conversion", L"Conversión rápida"), T(L"Selecione arquivos e segure Alt", L"Select files and hold Alt", L"Selecciona archivos y mantén Alt"), false); }});
        drawSection(T(L"Fixos", L"Fixed", L"Fijos"), rows);
        rows = {{RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Restaurar atalhos", L"Restore shortcuts", L"Restaurar atajos"), T(L"Volta todos os atalhos ao padrão do Vizu. Esc cancela uma gravação.", L"Returns all shortcuts to Vizu's defaults. Esc cancels a recording.", L"Vuelve todos los atajos al estándar de Vizu. Esc cancela una grabación.")); rpill(r, kKeysReset, T(L"Restaurar", L"Restore", L"Restaurar"), 110 * s); }}};
        drawSection(T(L"Padrão", L"Default", L"Estándar"), rows);
    }
    if (secNo == secBefore) { // página sem nada nesta edição (Lite)
        p.Text(T(L"Disponível na edição completa do Vizu.", L"Available in the full edition of Vizu.", L"Disponible en la edición completa de Vizu."), D2D1::RectF(x0 + 8 * s, y, x0 + colW, y + 24 * s), 14, th.text2);
        y += 40 * s;
    }


    if (pg == kPgGeral) { // GERAL (2): Aparência, Sobre, Sistema
    // TEMAS: 5 cartões com miniatura
    rows.clear();
    const int themeCols = narrow ? 3 : 5;
    rows.push_back({narrow ? 250 * s : 134 * s, 0, [&, themeCols](D2D1_RECT_F r) {
        struct TC { const wchar_t* name; UINT bg, panel, acc; int mode; };
        TC tc[5] = {{T(L"Claro", L"Light", L"Claro"), 0xFFFFFF, 0xE4E7EB, 0xFF6633, ui::kThemeLight}, {T(L"Escuro", L"Dark", L"Oscuro"), 0x0B0B0C, 0x2A2A2E, 0xEDEDEF, ui::kThemeDark},
                    {L"Windows", 0xE4E9F1, 0xFFFFFF, ui::SystemAccent(), ui::kThemeWindows}, {L"Vizu Classic", 0x2E333B, 0x4A4F57, 0xFF6633, ui::kThemeClassic},
                    {L"Vizu Crispy", 0x070708, 0x1C1D22, ui::NeonColor(), ui::kThemeCrispy}};
        float gap = 12 * s, cw = (r.right - r.left - 32 * s - (themeCols - 1) * gap) / themeCols;
        grp = kTheme0; grpSel = g_cfg.themeMode == ui::kThemeClassic ? kTheme4 : kTheme0 + (int)g_cfg.themeMode;
        for (int i = 0; i < 5; ++i) {
            float cx = r.left + 16 * s + (i % themeCols) * (cw + gap), cy = r.top + 16 * s + (i / themeCols) * 116 * s;
            D2D1_RECT_F q = D2D1::RectF(cx, cy, cx + cw, cy + 102 * s), b = D2D1::RectF(cx + 4 * s, cy + 4 * s, cx + cw - 4 * s, cy + 66 * s);
            int id = tc[i].mode == ui::kThemeClassic ? kTheme4 : kTheme0 + tc[i].mode;
            bool sel = (int)g_cfg.themeMode == tc[i].mode, hh = hitR(id, q, q, 14 * s);
            p.ThumbCard(q, b.bottom, tc[i].name, sel, hh, card2);
            p.Fill(b, 10 * s, ui::Rgba(tc[i].bg));
            p.Stroke(b, 10 * s, line, 1 * s);
            float bw = b.right - b.left;
            p.Fill(D2D1::RectF(b.left + bw * 0.08f, b.top + 11 * s, b.left + bw * 0.57f, b.top + 18 * s), 3.5f * s, ui::Rgba(tc[i].panel));
            p.Fill(D2D1::RectF(b.left + bw * 0.08f, b.top + 24 * s, b.left + bw * 0.40f, b.top + 31 * s), 3.5f * s, ui::Rgba(tc[i].panel));
            p.Fill(D2D1::RectF(b.right - bw * 0.31f, b.bottom - 20 * s, b.right - bw * 0.08f, b.bottom - 9 * s), 5.5f * s, ui::Rgba(tc[i].acc));
        }
        grp = 0;
    }});
    rows.push_back(dep(g_cfg.themeMode == ui::kThemeCrispy, {RH, 0, [&](D2D1_RECT_F r) { // cor de destaque: amostras + RGB; só no Crispy
            rlabel(r, T(L"Cor de destaque", L"Accent color", L"Color de acento"), T(L"Muda o neon de toda a interface. Disponível no tema Crispy.", L"Changes the neon of the whole interface. Available in the Crispy theme.", L"Cambia el neón de toda la interfaz. Disponible en el tema Crispy."));
            D2D1_RECT_F box = rbox(r, 7 * 30 * s + 4 * s);
            float d = 22 * s, cy = (box.top + box.bottom) / 2;
            grp = kNeon0; grpSel = kNeonRgb; for (int i = 0; i < 6; ++i) if (g_cfg.neon == kNeonPresets[i]) grpSel = kNeon0 + i;
            for (int i = 0; i < 7; ++i) {
                float cx = box.left + 6 * s + i * 30 * s + d / 2;
                D2D1_RECT_F rr = D2D1::RectF(cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
                bool hh = hitR(i < 6 ? kNeon0 + i : kNeonRgb, D2D1::RectF(rr.left - 4 * s, rr.top - 9 * s, rr.right + 4 * s, rr.bottom + 9 * s), rr, d / 2);
                bool sel = i < 6 ? g_cfg.neon == kNeonPresets[i] : std::find(kNeonPresets, kNeonPresets + 6, (UINT)g_cfg.neon) == kNeonPresets + 6;
                if (i < 6) p.Fill(rr, d / 2, ui::Rgba(kNeonPresets[i]));
                else {
                    p.Fill(rr, d / 2, sel ? ui::Rgba(g_cfg.neon) : line);
                    p.Text(L"RGB", D2D1::RectF(rr.left - 6 * s, rr.top, rr.right + 6 * s, rr.bottom), 8.5f, sel ? ui::Rgba(0x0B0B0C) : th.text, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                if (sel || hh) p.Stroke(D2D1::RectF(rr.left - 4 * s, rr.top - 4 * s, rr.right + 4 * s, rr.bottom + 4 * s), d / 2 + 4 * s, sel ? th.text : th.text2, 1.4f * s);
            }
            grp = 0;
        }}));
    rows.push_back(dep(!g_setAnim.reduced, {RH, 0, [&](D2D1_RECT_F r) {
        rlabel(r, T(L"Velocidade da animação", L"Animation speed", L"Velocidad de la animación"),
               g_setAnim.reduced ? T(L"O Windows está com as animações desligadas, e o Vizu respeita.", L"Animations are off in Windows, and Vizu follows that.", L"Windows tiene las animaciones desactivadas, y Vizu lo respeta.")
                                 : T(L"Vale para as janelas, a ilha, os avisos e o menu do Alt.", L"Applies to windows, the island, notices and the Alt menu.", L"Vale para las ventanas, la isla, los avisos y el menú de Alt."));
        rseg(r, 0, {T(L"Lenta", L"Slow", L"Lenta"), T(L"Normal", L"Normal", L"Normal"), T(L"Rápida", L"Fast", L"Rápida")}, (int)g_cfg.animSpeed, kAnim0); }}));
    drawSection(T(L"Aparência", L"Appearance", L"Apariencia"), rows);
    // SOBRE: versão, Sobre o programa e Agradecimentos
    rows = {
        {RH, 0, [&](D2D1_RECT_F r) { std::wstring v = L"Vizu " + ShortVersion() + (g_lite ? L" Lite" : L"");
            rlabel(r, v.c_str(), T(L"Procura versões novas no GitHub.", L"Looks for new versions on GitHub.", L"Busca versiones nuevas en GitHub.")); rpill(r, kBtnUpdate, T(L"Procurar atualizações", L"Check for updates", L"Buscar actualizaciones"), 190 * s); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Sobre o programa", L"About", L"Acerca del programa"), nullptr); rpill(r, kLinkAbout, T(L"Ver", L"View", L"Ver"), 80 * s); }},
        {RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Agradecimentos", L"Thanks", L"Agradecimientos"), nullptr); rpill(r, kLinkThanks, T(L"Ver", L"View", L"Ver"), 80 * s); }},
    };
    drawSection(T(L"Sobre", L"About", L"Acerca de"), rows);
    // SISTEMA: Redefinir ajustes e Avançado
    rows = {{RH, 0, [&](D2D1_RECT_F r) { rlabel(r, T(L"Redefinir ajustes", L"Reset settings", L"Restablecer ajustes"),
        T(L"Volta tudo ao padrão do Vizu. Pede confirmação antes.", L"Returns everything to Vizu's defaults. Asks for confirmation first.", L"Vuelve todo al estándar de Vizu. Pide confirmación antes."));
        rpill(r, kBtnReset, T(L"Redefinir\x2026", L"Reset\x2026", L"Restablecer\x2026"), 0, 2); }}};
    advanced(rows, kSecSys, {
        {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Fonte da interface", L"Interface font", L"Fuente de la interfaz"), T(L"Qualquer fonte instalada no Windows", L"Any font installed in Windows", L"Cualquier fuente instalada en Windows")); rpill(r, kUiFont, g_uiFont.empty() ? std::wstring(DefaultUiFont()) : g_uiFont, 150 * s); }},
        {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Ícone na área de notificação", L"Notification area icon", L"Icono en el área de notificación"), T(L"Reiniciar ou encerrar com um clique", L"Restart or quit in one click", L"Reiniciar o salir con un clic")); rtoggle(kTogTray, r, g_cfg.tray); }},
        {SH, 1, [&](D2D1_RECT_F r) {
            int set = 0; for (int i = 0; i < kRingApps; ++i) if (!ReadStr(RingAppName(i).c_str(), L"").empty()) ++set;
            wchar_t sub[96]; swprintf(sub, 96, T(L"Programas do Alt sem nada selecionado · %d de %d definidos", L"Programs on Alt with nothing selected · %d of %d set", L"Programas del Alt sin nada seleccionado · %d de %d definidos"), set, kRingApps);
            rlabel(r, T(L"Resetar atalhos do menu radial", L"Reset radial menu shortcuts", L"Restablecer accesos del menú radial"), sub);
            rpill(r, kRingReset, T(L"Resetar", L"Reset", L"Restablecer"), 110 * s); }},
        {SH, 1, [&](D2D1_RECT_F r) {
            rlabel(r, T(L"Inspeção do Vizu", L"Vizu inspection", L"Inspección de Vizu"),
                   T(L"Testa o Espaço, o Alt e as miniaturas e prepara um relatório para o suporte", L"Tests Space, Alt and thumbnails and prepares a report for support", L"Prueba Espacio, Alt y miniaturas y prepara un informe para soporte"));
            rpill(r, kInspect, T(L"Rodar inspeção", L"Run inspection", L"Ejecutar inspección"), 150 * s); }},
        {SH, 1, [&](D2D1_RECT_F r) { rlabel(r, T(L"Idioma", L"Language", L"Idioma"), nullptr); rseg(r, 270 * s, {L"Português", L"English", L"Español"}, i18n::Current(), kLangPt); }},
        {SH, 1, [&](D2D1_RECT_F r) {
            std::wstring ver = std::wstring(T(L"Versão ", L"Version ", L"Versión ")) + upd::kVersion;
            rlabel(r, T(L"Atualizar automaticamente", L"Update automatically", L"Actualizar automáticamente"), ver.c_str()); rtoggle(kTogUpdate, r, g_cfg.autoUpdate); }},
        {SH, 1, [&](D2D1_RECT_F r) {
            rlabel(r, T(L"Enviar relatórios de erro anônimos", L"Send anonymous error reports", L"Enviar informes de error anónimos"),
                   T(L"Versão, Windows, tema e onde deu erro. Nunca arquivos, pastas ou nomes.", L"Version, Windows, theme and where it failed. Never files, folders or names.", L"Versión, Windows, tema y dónde falló. Nunca archivos, carpetas ni nombres."));
            rtoggle(kTogReports, r, diag::Consent()); }},
        {SH, 1, [&](D2D1_RECT_F r) {
            rlabel(r, T(L"Termos de uso e privacidade", L"Terms of use and privacy", L"Términos de uso y privacidad"),
                   T(L"O que você aceita ao instalar e o que o Vizu envia", L"What you accept when installing and what Vizu sends", L"Lo que aceptas al instalar y lo que envía Vizu"));
            rpill(r, kLinkTerms, T(L"Ler", L"Read", L"Leer"), 110 * s); }},
    });
    drawSection(T(L"Sistema", L"System", L"Sistema"), rows);

    if (g_lite) { // quadro do Lite: o que fica de fora e como conseguir
        const wchar_t* a = T(L"O Lite mostra prévias e miniaturas.", L"Lite shows previews and thumbnails.", L"Lite muestra vistas previas y miniaturas.");
        const wchar_t* b = T(L"Para converter, relógio, agenda e Limpeza, rode o instalador e escolha Vizu ou Ultra.", L"For converting, clock, agenda and Cleanup, run the installer and choose Vizu or Ultra.",
                             L"Para convertir, reloj, agenda y Limpieza, ejecuta el instalador y elige Vizu o Ultra.");
        float tw = colW - 200 * s, bh = p.Paragraph(b, 0, 0, tw, 12.5f, th.text2, false, 1.36f);
        D2D1_RECT_F box = D2D1::RectF(x0, y, x0 + colW, y + 54 * s + bh);
        card(box, 16 * s, 0x1FFF);
        p.Text(a, D2D1::RectF(x0 + 16 * s, y + 14 * s, x0 + 16 * s + tw, y + 34 * s), 14, th.text, DWRITE_FONT_WEIGHT_MEDIUM);
        p.Paragraph(b, x0 + 16 * s, y + 38 * s, tw, 12.5f, th.text2, true, 1.36f);
        button(box.right - 16 * s, (box.top + box.bottom) / 2, kBtnLiteUpgrade, T(L"Atualizar edição", L"Upgrade edition", L"Mejorar edición"), 1, 170 * s);
        y = box.bottom + 26 * s;
    }
    } // Geral (2)

    } // página principal

    drawRing();
    g_setContentH = y + 22 * s + g_setScroll;
    rt->PopAxisAlignedClip();
    clipTop = 0; inScroll = false;
    const float maxScroll = max(0.0f, g_setContentH - sz.height);
    if (g_setScroll > maxScroll + 0.5f) { g_setScroll = maxScroll; g_setAnim.busy = true; } // janela cresceu ou grupo recolheu
    if (maxScroll > 1) p.ScrollBar(D2D1::RectF(sz.width - 10 * s, topH + 8 * s, sz.width - 6 * s, sz.height - 24 * s), min(1.0f, g_setScroll / maxScroll), (sz.height - topH) / (g_setContentH - topH));
    for (int i = 0; i < 2 && !zoomed; ++i) // canto de redimensionar
        p.Feather(i ? "M23 14L14 23" : "M23 6L6 23", D2D1::RectF(sz.width - 16 * s, sz.height - 16 * s, sz.width - 4 * s, sz.height - 4 * s), 12 * s, th.text2, 2.6f);
    // ---------- dica: do "i" ou do nome da página com o menu recolhido ----------
    {
        int tipId = g_setHot >= kTip0 && g_setHot <= kTipLast ? g_setHot : g_setFocus >= kTip0 && g_setFocus <= kTipLast ? g_setFocus : 0;
        if (navMini && !tipId) for (auto& e : g_setHits) if (e.first >= kNav0 && e.first <= kNav7 && (e.first == g_setHot || (!g_setHot && e.first == g_setFocus))) {
            tipId = e.first; g_tipText = PageName(e.first - kNav0); g_tipAt = e.second; g_tipSide = true;
        }
        for (auto& e : g_setHits) if (!tipId && (e.first == kNavBack || e.first == kNavFwd || e.first == kBtnMax) && (e.first == g_setHot || (!g_setHot && e.first == g_setFocus))) { // nome dos botões do topo
            tipId = e.first; g_tipAt = e.second; g_tipSide = false;
            g_tipText = e.first == kNavBack ? T(L"Voltar", L"Back", L"Atrás") : e.first == kNavFwd ? T(L"Avançar", L"Forward", L"Adelante") : zoomed ? T(L"Restaurar", L"Restore", L"Restaurar") : T(L"Maximizar", L"Maximize", L"Maximizar");
        }
        for (auto& e : g_setHits) if (!tipId && e.first >= kHkRest0 && e.first <= kHkRestLast && (e.first == g_setHot || (!g_setHot && e.first == g_setFocus))) tipId = e.first; // texto posto pela linha
        float k = g_setAnim.Get(0x50010, tipId ? 1.0f : 0.0f, 120);
        if (k > 0.01f && !g_tipText.empty()) {
            p.TipBox(g_tipText, g_tipAt, g_tipSide, sz, th.neon ? 0x1C1D22 : claro ? 0x1E2126 : 0x14161A, k);
        }
    }
    // ---------- aviso "Salvo": sobe da base e some em ~2 s ----------
    {
        float age = (float)(ui::NowMs() - g_savedT); // tempo de verdade: a velocidade da animação não muda quanto o aviso fica
        if (age >= 0 && age < 1900 && !g_savedText.empty()) {
            g_setAnim.busy = true;
            float k = g_setAnim.reduced ? 1.0f : min(1.0f, age / 300), up = 1 - (1 - k) * (1 - k) * (1 - k);
            float fade = age > 1700 ? (1900 - age) / 200 : min(1.0f, age / 150);
            float tw = p.Measure(g_savedText, 13, DWRITE_FONT_WEIGHT_MEDIUM) + 53 * s, cx = cl + (sz.width - cl) / 2, ty = sz.height - 58 * s + (1 - up) * 14 * s;
            D2D1_RECT_F q = D2D1::RectF(cx - tw / 2, ty, cx + tw / 2, ty + 38 * s);
            rt->PushLayer(D2D1::LayerParameters(D2D1::InfiniteRect(), nullptr, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::IdentityMatrix(), max(0.0f, fade)), nullptr);
            p.Fill(q, 19 * s, ui::Rgba(th.neon ? 0x1C1D22 : claro ? 0x1E2126 : 0x14161A)); p.Stroke(q, 19 * s, ui::Rgba(0xFFFFFF, 0.14f), 1 * s);
            p.Feather("M20 6L9 17l-5-5", D2D1::RectF(q.left + 11 * s, q.top, q.left + 27 * s, q.bottom), 16 * s, th.dark ? acc : ui::Rgba(0xFF6633), 2.4f);
            p.Text(g_savedText, D2D1::RectF(q.left + 35 * s, q.top, q.right - 10 * s, q.bottom), 13, ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_MEDIUM);
            rt->PopLayer();
        }
    }
    // ---------- confirmação "Desinstalar o Vizu?" ou "Redefinir ajustes?" ----------
    if (g_ask) {
        const bool rst = g_ask == kAskReset, cla = g_ask == kAskClaude; const int kYes = cla ? kClaudeYes : rst ? kResetYes : kUninstYes;
        g_setHits.clear(); g_setFocs.clear(); // só os dois botões respondem
        p.Fill(D2D1::RectF(0, 0, sz.width, sz.height), 0, ui::Rgba(0x050608, 0.6f));
        float dw = min((cla ? 640 : 420) * s, sz.width - 32 * s), dh = (rst ? 226 : 200) * s;
        std::wstring intro, code; float introH = 0, codeH = 0;
        if (cla) { // o arquivo, o trecho exato e como desfazer
            intro = std::wstring(T(L"Este trecho entra em ", L"This goes into ", L"Este fragmento entra en ")) + ClaudeSettings() + T(L". O resto do arquivo não muda. Desligar aqui, redefinir os ajustes ou desinstalar o Vizu tira só ele.", L". The rest of the file stays the same. Turning this off, resetting settings or uninstalling Vizu removes only this.", L". El resto del archivo no cambia. Desactivarlo aquí, restablecer los ajustes o desinstalar Vizu quita solo esto.");
            code = ClaudeWide(g_clh.shown);
            introH = p.Paragraph(intro, 0, 0, dw - 64 * s, 14, ui::Rgba(0xBCC2CC), false);
            codeH = p.Paragraph(code, 0, 0, dw - 92 * s, 12, ui::Rgba(0xE6E8EC), false);
            dh = 70 * s + introH + 16 * s + codeH + 24 * s + 20 * s + 64 * s;
        }
        const float cx = sz.width / 2, cy = sz.height / 2;
        D2D1_RECT_F d = D2D1::RectF(cx - dw / 2, cy - dh / 2, cx + dw / 2, cy + dh / 2);
        p.Fill(d, 20 * s, ui::Rgba(0x202329)); p.Stroke(d, 20 * s, ui::Rgba(0xFFFFFF, 0.14f), 1 * s);
        p.Text(cla ? T(L"Ligar os avisos do Claude Code?", L"Turn on Claude Code alerts?", L"¿Activar los avisos de Claude Code?") : rst ? T(L"Redefinir ajustes?", L"Reset settings?", L"¿Restablecer ajustes?") : T(L"Desinstalar o Vizu?", L"Uninstall Vizu?", L"¿Desinstalar Vizu?"), D2D1::RectF(d.left + 32 * s, d.top + 32 * s, d.right - 32 * s, d.top + 60 * s), 22, ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_SEMI_BOLD);
        if (cla) {
            p.Paragraph(intro, d.left + 32 * s, d.top + 70 * s, dw - 64 * s, 14, ui::Rgba(0xBCC2CC));
            const float y = d.top + 70 * s + introH + 16 * s;
            p.Fill(D2D1::RectF(d.left + 32 * s, y, d.right - 32 * s, y + codeH + 24 * s), 12 * s, ui::Rgba(0x000000, 0.32f));
            p.Paragraph(code, d.left + 46 * s, y + 12 * s, dw - 92 * s, 12, ui::Rgba(0xE6E8EC));
        } else p.Paragraph(rst ? T(L"Tudo volta ao padrão e o Vizu reinicia. Sua agenda, os arquivos da ilha, o idioma e os programas do menu do Alt continuam.",
                            L"Everything returns to the defaults and Vizu restarts. Your agenda, island files, language and Alt menu programs stay.",
                            L"Todo vuelve al estándar y Vizu se reinicia. Tu agenda, los archivos de la isla, el idioma y los programas del menú de Alt se quedan.") :
                    T(L"Seus ajustes e atalhos serão apagados. Isso não pode ser desfeito.", L"Your settings and shortcuts will be erased. This can't be undone.", L"Tus ajustes y atajos se borrarán. Esto no se puede deshacer."),
                    d.left + 32 * s, d.top + 70 * s, dw - 64 * s, 14, ui::Rgba(0xBCC2CC));
        D2D1_RECT_F yes = D2D1::RectF(d.right - 32 * s - 124 * s, d.bottom - 24 * s - 40 * s, d.right - 32 * s, d.bottom - 24 * s);
        D2D1_RECT_F no = D2D1::RectF(yes.left - 10 * s - 110 * s, yes.top, yes.left - 10 * s, yes.bottom);
        bool hn = hit(kUninstNo, no), hy = hit(kYes, yes);
        p.Fill(no, 10 * s, ui::Rgba(0xFFFFFF, hn ? 0.18f : 0.12f));
        p.Text(T(L"Cancelar", L"Cancel", L"Cancelar"), no, 14, ui::Rgba(0xFFFFFF), DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
        p.Fill(yes, 10 * s, cla ? ui::Rgba(0xFFFFFF, hy ? 1.0f : 0.9f) : ui::Rgba(hy ? 0xFF8A80 : 0xFF6B5E));
        p.Text(cla ? T(L"Ligar", L"Turn on", L"Activar") : rst ? T(L"Redefinir", L"Reset", L"Restablecer") : T(L"Desinstalar", L"Uninstall", L"Desinstalar"), yes, 14, ui::Rgba(0x000000), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
        ringRad = 0;
        if (g_setFocus == kUninstNo || g_setFocus == kYes) { D2D1_RECT_F f = g_setFocus == kUninstNo ? no : yes;
            p.Stroke(D2D1::RectF(f.left - 4 * s, f.top - 4 * s, f.right + 4 * s, f.bottom + 4 * s), 14 * s, ui::Rgba(0xFFFFFF), 2 * s); }
    }
    p.WindowFrame(D2D1::RectF(0, 0, sz.width, sz.height), zoomed ? 0 : th.neon && !th.glass ? 20 * s : 8 * s);
    if (openLayer) rt->PopLayer();
    rt->SetTransform(D2D1::IdentityMatrix());
    g_setSurf.End();
    g_setAnim.Pump(h, ui::kAnimTick);
}

static int SettingsHitAt(POINT pt) { // o último desenhado fica por cima
    for (size_t i = g_setHits.size(); i-- > 0;) if (ui::Hit(g_setHits[i].second, pt)) return g_setHits[i].first;
    return 0;
}
static void SettingsDrag(HWND h, POINT pt) { // deslizante: o valor acompanha o cursor e só é gravado ao soltar
    SliderDef d; if (!SliderFor(g_dragId, d)) return;
    float s = WndScale(h);
    for (auto& e : g_setHits) if (e.first == g_dragId) {
        float k = ((float)pt.x - e.second.left - 10 * s) / (e.second.right - e.second.left - 20 * s);
        int v = SliderSnap(d, d.lo + max(0.0f, min(1.0f, k)) * (d.hi - d.lo));
        if (v != g_dragVal) { g_dragVal = v; InvalidateRect(h, nullptr, FALSE); }
        return;
    }
}
static void SettingsFocus(HWND h, SetFoc f) { // põe o foco no controle e rola até ele aparecer
    g_setFocus = f.id; g_searchFocus = f.id == kSearchBox;
    if (f.scroll) {
        RECT rc; GetClientRect(h, &rc); float s = WndScale(h);
        if (f.r.top < 76 * s) g_setScroll -= 76 * s - f.r.top;
        else if (f.r.bottom > rc.bottom - 24 * s) g_setScroll += f.r.bottom - rc.bottom + 24 * s;
        for (auto& e : g_setFocs) if (e.scroll) { if (e.id == f.id) g_setScroll = 0; break; } // o primeiro da página traz o título junto
        g_setScroll = max(0.0f, min(max(0.0f, g_setContentH - (float)rc.bottom), g_setScroll));
    }
    InvalidateRect(h, nullptr, FALSE);
}
static void SettingsTab(HWND h, bool back) { // próximo controle; um seletor inteiro é uma parada só, na opção escolhida
    int n = (int)g_setFocs.size(), at = -1;
    int from = g_searchFocus ? (int)kSearchBox : g_setFocus;
    for (int i = 0; i < n; ++i) if (g_setFocs[i].id == from) at = i;
    const int grp = at < 0 ? 0 : g_setFocs[at].grp;
    for (int k = 0; k < n; ++k) { at = at < 0 ? (back ? n - 1 : 0) : (at + (back ? n - 1 : 1)) % n; if (!grp || g_setFocs[at].grp != grp) break; }
    if (const int g = g_setFocs[at].grp) for (int i = 0, first = -1; i < n; ++i) if (g_setFocs[i].grp == g && (first < 0 || g_setFocs[i].sel)) first = at = i;
    SettingsFocus(h, g_setFocs[at]);
}
static bool SettingsIsNav(int id) { return id >= kNav0 && id <= kNav7; }
static void SettingsArrow(HWND h, WPARAM key) { // setas: o vizinho mais perto naquela direção
    const SetFoc* c = nullptr; const SetFoc* best = nullptr; float low = 1e9f;
    for (auto& f : g_setFocs) if (f.id == g_setFocus) c = &f;
    if (!c) return;
    const bool side = key == VK_LEFT || key == VK_RIGHT; const float dir = key == VK_LEFT || key == VK_UP ? -1.0f : 1.0f, s = WndScale(h);
    const float cx = (c->r.left + c->r.right) / 2, cy = (c->r.top + c->r.bottom) / 2;
    if (SettingsIsNav(c->id)) { if (key == VK_RIGHT) for (auto& f : g_setFocs) if (f.scroll) { SettingsFocus(h, f); return; } if (key == VK_RIGHT) return; } // do menu para a página
    for (auto& f : g_setFocs) {
        if (f.scroll != c->scroll || f.id == c->id || SettingsIsNav(f.id) != SettingsIsNav(c->id)) continue;
        const float dx = (f.r.left + f.r.right) / 2 - cx, dy = (f.r.top + f.r.bottom) / 2 - cy;
        const bool row = min(f.r.bottom, c->r.bottom) - max(f.r.top, c->r.top) > 0.5f * min(f.r.bottom - f.r.top, c->r.bottom - c->r.top); // na mesma linha
        if (row != side || (side ? dx : dy) * dir <= 1 * s) continue;
        const float cost = side ? fabsf(dx) : roundf(fabsf(dy) / (8 * s)) * 1e5f + fabsf(dx) + (f.id >= kTip0 ? 5e4f : 0); // na vertical, o controle vem antes do "i"
        if (cost < low) { low = cost; best = &f; }
    }
    if (best && best->grp && best->grp != c->grp && !side) for (auto& f : g_setFocs) if (f.grp == best->grp && f.sel) { best = &f; break; } // entra no seletor pela opção escolhida, como no Tab
    if (best) SettingsFocus(h, *best);
    else if (key == VK_LEFT && c->scroll) for (auto& f : g_setFocs) if (f.id == kNav0 + g_setNav) { SettingsFocus(h, f); return; } // da página para o menu
}
static LRESULT CALLBACK SettingsProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_NCHITTEST: { // bordas redimensionam; o topo arrasta
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(h, &pt);
        RECT rc; GetClientRect(h, &rc);
        float s = WndScale(h);
        if (IsZoomed(h)) return pt.y < 60 * s && !SettingsHitAt(pt) && !g_ask ? HTCAPTION : HTCLIENT; // maximizada: sem bordas
        int b = (int)(6 * s), c = (int)(20 * s);
        if (pt.x >= rc.right - c && pt.y >= rc.bottom - c) return HTBOTTOMRIGHT;
        int col = pt.x < b ? 0 : pt.x >= rc.right - b ? 2 : 1, row = pt.y < b ? 0 : pt.y >= rc.bottom - b ? 2 : 1;
        static const int edge[3][3] = {{HTTOPLEFT, HTTOP, HTTOPRIGHT}, {HTLEFT, HTCLIENT, HTRIGHT}, {HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT}};
        if (edge[row][col] != HTCLIENT) return edge[row][col];
        return pt.y < 60 * s && !SettingsHitAt(pt) && !g_ask ? HTCAPTION : HTCLIENT;
    }
    case WM_GETMINMAXINFO: {
        float s = WndScale(h);
        MINMAXINFO* mm = (MINMAXINFO*)lp;
        MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mi);
        const LONG ww = mi.rcWork.right - mi.rcWork.left, wh = mi.rcWork.bottom - mi.rcWork.top;
        mm->ptMinTrackSize = {min((LONG)(kSetMinW * s), ww - 40), min((LONG)(kSetMinH * s), wh - 40)}; // tela pequena ou escala alta: cabe na tela
        mm->ptMaxPosition = {mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top}; mm->ptMaxSize = {ww, wh}; // maximizada, a barra de tarefas continua visível
        return 0;
    }
    case WM_NCLBUTTONDBLCLK: if (wp == HTCAPTION) { SettingsAction(kBtnMax); return 0; } break; // duplo clique no topo
    case WM_NCXBUTTONUP: case WM_XBUTTONUP: if (!g_ask && !g_capHot && !g_dragId) { SettingsAction(GET_XBUTTON_WPARAM(wp) == XBUTTON1 ? kNavBack : kNavFwd); InvalidateRect(h, nullptr, FALSE); } return TRUE; // botões laterais do mouse
    case WM_APPCOMMAND: { const int c = GET_APPCOMMAND_LPARAM(lp); // teclas Voltar e Avançar do teclado
        if ((c != APPCOMMAND_BROWSER_BACKWARD && c != APPCOMMAND_BROWSER_FORWARD) || g_ask || g_capHot || g_dragId) break;
        SettingsAction(c == APPCOMMAND_BROWSER_BACKWARD ? kNavBack : kNavFwd); InvalidateRect(h, nullptr, FALSE); return TRUE; }
    case WM_EXITSIZEMOVE: { // guarda o tamanho, em px a 100%
        if (IsZoomed(h)) return 0;
        RECT rc; GetClientRect(h, &rc); float s = WndScale(h);
        WriteDword(L"SettingsW", (DWORD)lroundf(rc.right / s)); WriteDword(L"SettingsH", (DWORD)lroundf(rc.bottom / s));
        return 0;
    }
    case WM_DPICHANGED: { // foi para um monitor com outra escala
        const RECT* r = (const RECT*)lp;
        SetWindowPos(h, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
        InvalidateRect(h, nullptr, FALSE); return 0;
    }
    case WM_MOUSEMOVE: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        g_setMouse = pt;
        if (g_dragId) { SettingsDrag(h, pt); return 0; }
        int hot = SettingsHitAt(pt);
        if (hot != g_setHot || g_theme.neon) { g_setHot = hot; InvalidateRect(h, nullptr, FALSE); } // Crispy: a luz segue o cursor
        TRACKMOUSEEVENT tme = {sizeof(tme), TME_LEAVE, h, 0};
        TrackMouseEvent(&tme);
        return 0;
    }
    case WM_SETCURSOR: if (LOWORD(lp) == HTCLIENT) { SetCursor(LoadCursor(nullptr, g_setHot && g_setHot != kPrimao && g_setHot < kTip0 ? IDC_HAND : IDC_ARROW)); return TRUE; } break; // o segredo não muda o cursor
    case WM_MOUSELEAVE: g_setMouse = {-100000, -100000}; g_setDown = false; g_setHot = 0; InvalidateRect(h, nullptr, FALSE); return 0;
    case WM_TIMER: if (wp == ui::kAnimTick) { KillTimer(h, wp); InvalidateRect(h, nullptr, FALSE); return 0; } break;
    case WM_LBUTTONDOWN: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        g_setDown = true; g_setFocus = 0; g_setPress = SettingsHitAt(pt);
        SliderDef d;
        if (SliderFor(g_setPress, d)) { g_dragId = d.id; g_dragVal = SliderGet(d.id); SetCapture(h); SettingsDrag(h, pt); }
        InvalidateRect(h, nullptr, FALSE); return 0;
    }
    case WM_CAPTURECHANGED: if (g_dragId) { g_dragId = 0; g_setDown = false; InvalidateRect(h, nullptr, FALSE); } return 0; // interrompido: nada muda
    case WM_LBUTTONUP: {
        POINT pt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        int id = SettingsHitAt(pt), press = g_setPress;
        g_setDown = false; g_setPress = 0;
        if (g_dragId) { int drag = g_dragId; g_dragId = 0; ReleaseCapture(); SliderCommit(drag, g_dragVal); if (g_searchFocus) g_searchFocus = false; }
        else if (id && id == press) SettingsAction(id); // desceu e subiu no mesmo controle
        if (g_settingsWnd) InvalidateRect(h, nullptr, FALSE);
        return 0;
    }
    case WM_MOUSEWHEEL: {
        RECT rc; GetClientRect(h, &rc);
        float viewH = (float)rc.bottom;
        if (g_ask || g_dragId) return 0;
        g_setScroll = max(0.0f, min(max(0.0f, g_setContentH - viewH), g_setScroll - GET_WHEEL_DELTA_WPARAM(wp) * 0.6f));
        InvalidateRect(h, nullptr, FALSE);
        return 0;
    }
    case WM_KEYDOWN: case WM_SYSKEYDOWN: // capturando atalho: a tecla vira o atalho (Alt incluído)
        { int was = g_capHot;
          if (CaptureKey((UINT)wp)) {
              if (was && !g_capHot && !g_capFail && wp != VK_ESCAPE) SetToast(T(L"Atalho salvo", L"Shortcut saved", L"Atajo guardado"));
              InvalidateRect(h, nullptr, FALSE); return 0; } }
        if (msg == WM_KEYDOWN && wp == VK_TAB && !g_setFocs.empty()) { SettingsTab(h, GetKeyState(VK_SHIFT) < 0); return 0; }
        if (msg == WM_KEYDOWN && wp == VK_RETURN && g_searchFocus) { if (!g_setQuery.empty() && !g_searchHitPage.empty()) SettingsAction(kSearch0); InvalidateRect(h, nullptr, FALSE); return 0; }
        if (msg == WM_KEYDOWN && !(lp & 1 << 30) && (wp == VK_RETURN || wp == VK_SPACE) && g_setFocus && !g_searchFocus) { // aciona o controle com foco
            SliderDef d; bool live = false;
            for (auto& f : g_setFocs) if (f.id == g_setFocus) live = true; // sumiu da tela ou ficou desativado: nada
            if (live && !SliderFor(g_setFocus, d)) SettingsAction(g_setFocus);
            if (g_settingsWnd) InvalidateRect(h, nullptr, FALSE);
            return 0;
        }
        if (msg == WM_SYSKEYDOWN && (wp == VK_LEFT || wp == VK_RIGHT) && !g_ask) { SettingsAction(wp == VK_LEFT ? kNavBack : kNavFwd); InvalidateRect(h, nullptr, FALSE); return 0; } // Alt + setas
        if (msg == WM_KEYDOWN && (wp == VK_LEFT || wp == VK_RIGHT || ((wp == VK_UP || wp == VK_DOWN) && !SettingsIsNav(g_setFocus))) && g_setFocus && !g_searchFocus) {
            SliderDef d; bool live = false;
            for (auto& f : g_setFocs) if (f.id == g_setFocus) live = true;
            if (live && SliderFor(g_setFocus, d) && (wp == VK_LEFT || wp == VK_RIGHT)) { SettingsAction(d.id + (wp == VK_RIGHT)); InvalidateRect(h, nullptr, FALSE); return 0; }
            if (live) { SettingsArrow(h, wp); return 0; }
        }
        if (msg == WM_KEYDOWN && wp == VK_ESCAPE && g_ask) { SettingsAsk(kAskNone); InvalidateRect(h, nullptr, FALSE); return 0; }
        if (msg == WM_KEYDOWN && wp == VK_ESCAPE && (g_searchFocus || !g_setQuery.empty())) { g_setQuery.clear(); g_searchFocus = false; g_setScroll = 0; InvalidateRect(h, nullptr, FALSE); return 0; }
        if (msg == WM_KEYDOWN && wp == 'F' && GetKeyState(VK_CONTROL) < 0 && !g_ask) { g_navMini = false; g_searchFocus = true; g_setFocus = 0; InvalidateRect(h, nullptr, FALSE); return 0; }
        if (msg == WM_KEYDOWN && (wp == VK_UP || wp == VK_DOWN) && !g_searchFocus && !g_ask) { // sem foco ou no menu: troca de página
            int n = max(0, min((int)kPgCount - 1, g_setNav + (wp == VK_DOWN ? 1 : -1)));
            if (n != g_setNav) SettingsAction(kNav0 + n);
            if (g_setFocus) g_setFocus = kNav0 + n;
            InvalidateRect(h, nullptr, FALSE); return 0;
        }
        if (msg == WM_KEYDOWN && wp == VK_ESCAPE) { if (g_setPage) { SettingsAction(kBack); InvalidateRect(h, nullptr, FALSE); } else CloseSettings(); return 0; }
        break;
    case WM_SYSCHAR: if (g_capHot) return 0; break; // sem bipe com Alt+tecla durante a captura
    case WM_CHAR: // v20: digitação no campo de busca
        if (!g_searchFocus || g_capHot) break;
        if (wp == VK_BACK) { if (!g_setQuery.empty()) g_setQuery.pop_back(); }
        else if (wp >= 32 && g_setQuery.size() < 60) g_setQuery += (wchar_t)wp;
        else break;
        g_setScroll = 0; g_pageT0 = ui::AnimMs(); InvalidateRect(h, nullptr, FALSE); return 0;
    case WM_ACTIVATE: if (LOWORD(wp) == WA_INACTIVE && g_capHot) { CaptureHotkey(g_capHot); InvalidateRect(h, nullptr, FALSE); } break;
    case WM_SIZE: // minimizada: o fundo escuro some junto; restaurada: volta
        if (g_dimWnd) ShowWindow(g_dimWnd, wp == SIZE_MINIMIZED ? SW_HIDE : SW_SHOWNOACTIVATE);
        if (wp != SIZE_MINIMIZED) { g_setSurf.Resize(LOWORD(lp), HIWORD(lp)); InvalidateRect(h, nullptr, FALSE); }
        return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        BeginPaint(h, &ps);
        PaintSettings(h);
        EndPaint(h, &ps);
        return 0;
    }
    case WM_CLOSE: if (wp == 1 || !IsWindowVisible(h) || IsIconic(h)) DestroyWindow(h); else CloseSettings(); return 0; // wp = 1: fim da animação de fechar
    case WM_DESTROY: g_setClosing = false; g_setAnim.m.clear(); KillTimer(h, ui::kAnimTick); if (g_capHot) CaptureHotkey(g_capHot); g_setPage = 0; g_setQuery.clear(); g_searchFocus = false; g_ask = kAskNone; g_hist.clear(); g_histAt = 0; g_lensT0 = -1e9; g_setSurf.Release(); g_setHits.clear(); g_setFocs.clear(); g_setFocus = g_setPress = g_dragId = 0; g_tipText.clear(); g_settingsWnd = nullptr; if (g_dimWnd) { DestroyWindow(g_dimWnd); g_dimWnd = nullptr; } return 0;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// Fundo das Configurações: a tela esmaece para o preto (70%) com desfoque, destacando a janela.
static LRESULT CALLBACK DimProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_LBUTTONDOWN) { if (g_settingsWnd) CloseSettings(); return 0; } // clicar fora fecha
    if (msg == WM_ERASEBKGND) { RECT r; GetClientRect(h, &r); FillRect((HDC)wp, &r, (HBRUSH)GetStockObject(BLACK_BRUSH)); return 1; }
    return DefWindowProcW(h, msg, wp, lp);
}
static HWND ShowDim(HMONITOR mon) {
    static bool reg = false;
    if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = DimProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuDim"; wc.hCursor = LoadCursor(nullptr, IDC_ARROW); RegisterClassW(&wc); reg = true; }
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(mon, &mi);
    RECT r = mi.rcWork; // a barra de tarefas continua visível
    HWND h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, L"VizuDim", L"", WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, nullptr, nullptr, g_inst, nullptr);
    if (!h) return nullptr;
    // preto a 85%, sem desfoque, como no tutorial: o que está atrás continua visível. (O "acrylic" de antes
    // ficava preto chapado em vários PCs com janela layered.)
    SetLayeredWindowAttributes(h, 0, 217, LWA_ALPHA);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    return h;
}

static void OpenSettings() {
    if (g_settingsWnd) { if (IsIconic(g_settingsWnd)) ShowWindow(g_settingsWnd, SW_RESTORE); SetForegroundWindow(g_settingsWnd); return; }
    POINT pt; GetCursorPos(&pt);
    HMONITOR mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(mon, &mi);
    if (g_dimWnd) DestroyWindow(g_dimWnd);
    g_dimWnd = ShowDim(mon);
    const float s = g_dimWnd ? WndScale(g_dimWnd) : 1.0f; // escala do monitor em que a janela vai abrir
    float sw = max(kSetMinW, min(4000.0f, (float)ReadDword(L"SettingsW", 980))) * s, sh = max(kSetMinH, min(4000.0f, (float)ReadDword(L"SettingsH", 700))) * s; // último tamanho usado
    int w = min((int)sw, (int)(mi.rcWork.right - mi.rcWork.left - 40)), h = min((int)sh, (int)(mi.rcWork.bottom - mi.rcWork.top - 40));
    g_pageT0 = ui::AnimMs();
    g_setScroll = 0;
    g_setHot = 0;
    g_settingsWnd = CreateWindowExW(WS_EX_APPWINDOW, L"VizuSettings", T(L"Vizu — Configurações", L"Vizu — Settings", L"Vizu — Configuración"), WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
                                    mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2, mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2,
                                    w, h, g_dimWnd, nullptr, g_inst, nullptr); // o fundo escuro é o dono: a janela fica sempre por cima dele
    ui::EnableGlass(g_settingsWnd, g_theme.dark);
    g_setClosing = false; g_setAnim.m.clear();
    g_setAnim.Start(kSetOpenKey, 0, 1, 220); // entra com fade + escala 0,98 -> 1
    ShowWindow(g_settingsWnd, SW_SHOW);
    SetForegroundWindow(g_settingsWnd);
}
static void OpenSettingsIsland() { // pela ilha: direto na página dela
    if (g_settingsWnd) SettingsGo(kPgIsle, 0); else { g_setNav = kPgIsle; g_setPage = 0; }
    OpenSettings();
    InvalidateRect(g_settingsWnd, nullptr, FALSE);
}

// Fecha as Configurações com fade + escala (~150 ms); a janela some de verdade no fim (WM_CLOSE com wp = 1).
static void CloseSettings() {
    if (!g_settingsWnd || g_setClosing) return;
    if (!IsWindowVisible(g_settingsWnd) || IsIconic(g_settingsWnd)) { DestroyWindow(g_settingsWnd); return; }
    g_setClosing = true;
    InvalidateRect(g_settingsWnd, nullptr, FALSE);
}

// Atalho na pasta Inicializar (em vez de chave Run no registro).
static std::wstring StartupLink() {
    PWSTR startup = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_Startup, 0, nullptr, &startup))) return L"";
    std::wstring lnk = std::wstring(startup) + L"\\Vizu.lnk";
    CoTaskMemFree(startup);
    return lnk;
}
static HWND FindRunning() { // Vizu atual
    return FindWindowW(L"VizuWnd", nullptr);
}
static std::wstring OldLink(const std::wstring& lnk) { return lnk.substr(0, lnk.size() - 8) + L"DesignPeek.lnk"; } // atalho das versões antigas
static bool AutostartEnabled() {
    std::wstring l = StartupLink();
    return !l.empty() && GetFileAttributesW(l.c_str()) != INVALID_FILE_ATTRIBUTES;
}

static void CreateLink(const std::wstring& lnk, const wchar_t* args, const wchar_t* desc) {
    wchar_t exe[MAX_PATH];
    GetModuleFileNameW(nullptr, exe, MAX_PATH);
    IShellLinkW* sl = nullptr; IPersistFile* pf = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&sl)))) {
        sl->SetPath(exe);
        sl->SetArguments(args);
        sl->SetDescription(desc);
        if (SUCCEEDED(sl->QueryInterface(IID_PPV_ARGS(&pf)))) { pf->Save(lnk.c_str(), TRUE); pf->Release(); }
        sl->Release();
    }
}

static void SetAutostart(bool on) {
    std::wstring lnk = StartupLink();
    if (lnk.empty()) return;
    DeleteFileW(OldLink(lnk).c_str());
    if (on) CreateLink(lnk, L"", L"Vizu");
    else DeleteFileW(lnk.c_str());
}

// Atalho no menu Iniciar para abrir as configurações.
static void SetStartMenu(bool on) {
    PWSTR programs = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_Programs, 0, nullptr, &programs))) return;
    std::wstring lnk = std::wstring(programs) + L"\\Vizu.lnk";
    CoTaskMemFree(programs);
    DeleteFileW(OldLink(lnk).c_str());
    if (on) CreateLink(lnk, L"/settings", L"Vizu - configurações"); else DeleteFileW(lnk.c_str());
}

// ---------- ícone na área de notificação: Configurações, Reiniciar, Encerrar ----------

static void UpdateTrayIcon() {
    NOTIFYICONDATAW nid = {sizeof(nid)};
    nid.hWnd = g_wnd; nid.uID = kTrayId;
    if (!g_cfg.tray) { Shell_NotifyIconW(NIM_DELETE, &nid); return; }
    nid.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
    nid.uCallbackMessage = WM_TRAY;
    LoadIconMetric(g_inst, MAKEINTRESOURCEW(1), LIM_SMALL, &nid.hIcon);
    swprintf(nid.szTip, ARRAYSIZE(nid.szTip), L"Vizu %ls", upd::kVersion);
    if (!Shell_NotifyIconW(NIM_MODIFY, &nid)) Shell_NotifyIconW(NIM_ADD, &nid);
    nid.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &nid);
    if (nid.hIcon) DestroyIcon(nid.hIcon);
}

static void RemoveTrayIcon() {
    NOTIFYICONDATAW nid = {sizeof(nid)};
    nid.hWnd = g_wnd; nid.uID = kTrayId;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

// Reinicia: abre uma nova instância que espera esta terminar.
static void RestartSelf(const wchar_t* args) {
    wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
    std::wstring cmd = L"\"" + std::wstring(exe) + L"\" " + args + L" /waitpid " + std::to_wstring(GetCurrentProcessId()); // /waitpid por último: o resto da linha é apagado depois dele
    STARTUPINFOW si = {sizeof(si)}; PROCESS_INFORMATION pi;
    if (CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) { CloseHandle(pi.hProcess); CloseHandle(pi.hThread); }
    PostMessage(g_wnd, WM_CLOSE, 0, 0);
}

static void ShowTrayMenu() {
    HMENU m = CreatePopupMenu();
    std::wstring title = std::wstring(L"Vizu ") + upd::kVersion;
    AppendMenuW(m, MF_STRING | MF_GRAYED, 0, title.c_str());
    AppendMenuW(m, MF_SEPARATOR, 0, nullptr);
    if (!g_lite) AppendMenuW(m, MF_STRING, kMenuClean, T(L"Limpeza", L"Cleanup", L"Limpieza"));
    if (ClipOn()) AppendMenuW(m, MF_STRING, kMenuClip, T(L"Área de transferência", L"Clipboard", L"Portapapeles"));
    AppendMenuW(m, MF_STRING, kMenuSettings, T(L"Configurações", L"Settings", L"Configuración"));
    AppendMenuW(m, MF_STRING, kMenuUpdates, T(L"Atualizações", L"Updates", L"Actualizaciones"));
    AppendMenuW(m, MF_STRING, kMenuRestart, T(L"Reiniciar", L"Restart", L"Reiniciar"));
    AppendMenuW(m, MF_STRING, kMenuQuit, T(L"Encerrar", L"Quit", L"Salir"));
    POINT pt; GetCursorPos(&pt);
    SetForegroundWindow(g_wnd); // necessário para o menu fechar ao clicar fora
    int cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, g_wnd, nullptr);
    DestroyMenu(m);
    if (cmd == kMenuSettings) OpenSettings();
    else if (cmd == kMenuClean) OpenCleanWindow();
    else if (cmd == kMenuClip) OpenClipWindow();
    else if (cmd == kMenuUpdates) CheckForUpdates(true);
    else if (cmd == kMenuRestart) RestartSelf();
    else if (cmd == kMenuQuit) PostMessage(g_wnd, WM_CLOSE, 0, 0);
}

// ---------- Novo > Pasta Padrão Maker ----------

// Lista de pastas em %LOCALAPPDATA%\\DesignThumbs\\pastas.txt (uma por linha; "Links\\Fontes" cria subpasta).
static std::wstring FolderListPath(bool create = true) {
    wchar_t dir[MAX_PATH];
    if (!GetEnvironmentVariableW(L"LOCALAPPDATA", dir, MAX_PATH)) return L"";
    std::wstring d = std::wstring(dir) + L"\\DesignThumbs";
    CreateDirectoryW(d.c_str(), nullptr);
    std::wstring f = d + L"\\pastas.txt";
    if (create && GetFileAttributesW(f.c_str()) == INVALID_FILE_ATTRIBUTES) {
        const char def[] = "\xEF\xBB\xBF" "Edit\r\nLinks\r\nPreview\r\n"; // UTF-8 com BOM (o Bloco de Notas abre certo)
        HANDLE h = CreateFileW(f.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h != INVALID_HANDLE_VALUE) { DWORD w; WriteFile(h, def, sizeof(def) - 1, &w, nullptr); CloseHandle(h); }
    }
    return f;
}

static std::vector<std::wstring> FolderList() {
    std::vector<std::wstring> out;
    std::wstring f = FolderListPath();
    HANDLE h = CreateFileW(f.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h != INVALID_HANDLE_VALUE) {
        char buf[16384]; DWORD n = 0;
        ReadFile(h, buf, sizeof(buf) - 1, &n, nullptr);
        CloseHandle(h);
        std::string txt(buf, n);
        if (txt.compare(0, 3, "\xEF\xBB\xBF") == 0) txt.erase(0, 3);
        std::wstring w = fmt::Widen(txt), line;
        for (wchar_t c : w + L"\n") {
            if (c == L'\n' || c == L'\r') {
                line.erase(0, line.find_first_not_of(L" \t\\/"));
                line.erase(line.find_last_not_of(L" \t\\/") + 1);
                bool ok = !line.empty() && line.find_first_of(L":*?\"<>|") == std::wstring::npos && line.find(L"..") == std::wstring::npos;
                if (ok) out.push_back(line);
                line.clear();
            } else line += c;
        }
    }
    if (out.empty()) out = {L"Edit", L"Links", L"Preview"};
    return out;
}
// O Explorer ordena o menu Novo pela extensão: começar com "0" deixa o item logo depois de Pasta e Atalho.
static const wchar_t* kNewExt = L"Software\\Classes\\.0pastapadraomaker";
static const wchar_t* kNewExtOld = L"Software\\Classes\\.designpeekfolders"; // v6
static const wchar_t* kNewProgId = L"Software\\Classes\\DesignThumbs.PastaPadraoMaker";

// Entrada no menu Novo do Explorer (por usuário). O Explorer chama "Vizu.exe /newfolders <arquivo novo>".
static void SetNewMenu(bool on) {
    RegDeleteTreeW(HKEY_CURRENT_USER, kNewExt);
    RegDeleteTreeW(HKEY_CURRENT_USER, kNewExtOld);
    RegDeleteTreeW(HKEY_CURRENT_USER, kNewProgId);
    if (on) {
        wchar_t exe[MAX_PATH];
        GetModuleFileNameW(nullptr, exe, MAX_PATH);
        std::wstring cmd = L"\"" + std::wstring(exe) + L"\" /newfolders \"%1\"";
        auto set = [](const std::wstring& key, const wchar_t* name, const std::wstring& v) {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.c_str(), name, REG_SZ, v.c_str(), (DWORD)((v.size() + 1) * sizeof(wchar_t)));
        };
        set(kNewExt, nullptr, L"DesignThumbs.PastaPadraoMaker");
        set(std::wstring(kNewExt) + L"\\ShellNew", L"Command", cmd);
        set(kNewProgId, nullptr, T(L"Pastas Padrão Vizu", L"Vizu folder set", L"Carpetas estándar Vizu"));
        set(std::wstring(kNewProgId) + L"\\DefaultIcon", nullptr, L"%SystemRoot%\\System32\\imageres.dll,3");
    }
    // Botão direito no fundo de uma pasta / na área de trabalho: abre a Limpeza
    for (const wchar_t* bg : {L"Software\\Classes\\Directory\\Background\\shell\\DesignThumbs.LimparTemp", L"Software\\Classes\\DesktopBackground\\shell\\DesignThumbs.LimparTemp"}) {
        RegDeleteTreeW(HKEY_CURRENT_USER, bg);
        if (!on) continue;
        wchar_t exe[MAX_PATH];
        GetModuleFileNameW(nullptr, exe, MAX_PATH);
        std::wstring k = bg, verb = T(L"Limpeza do Vizu", L"Vizu Cleanup", L"Limpieza de Vizu"),
                     icon = L"%SystemRoot%\\System32\\imageres.dll,-54", cmd = L"\"" + std::wstring(exe) + L"\" /cleantemp";
        RegSetKeyValueW(HKEY_CURRENT_USER, k.c_str(), L"MUIVerb", REG_SZ, verb.c_str(), (DWORD)((verb.size() + 1) * 2));
        RegSetKeyValueW(HKEY_CURRENT_USER, k.c_str(), L"Icon", REG_EXPAND_SZ, icon.c_str(), (DWORD)((icon.size() + 1) * 2));
        RegSetKeyValueW(HKEY_CURRENT_USER, (k + L"\\command").c_str(), nullptr, REG_SZ, cmd.c_str(), (DWORD)((cmd.size() + 1) * 2));
    }
    // o Explorer guarda a lista do menu Novo em cache
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Discardable\\PostSetup\\ShellNew");
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, nullptr, nullptr);
}

// Cria Edit, Links e Preview na pasta onde o usuário clicou e deixa as três selecionadas.
static void CreateFolderSet(const std::wstring& newItemPath) {
    std::wstring dir = conv::DirOf(newItemPath);
    if (GetFileAttributesW(newItemPath.c_str()) != INVALID_FILE_ATTRIBUTES && !(GetFileAttributesW(newItemPath.c_str()) & FILE_ATTRIBUTE_DIRECTORY))
        DeleteFileW(newItemPath.c_str()); // caso o Explorer tenha criado o arquivo vazio
    std::vector<PIDLIST_ABSOLUTE> items;
    std::set<std::wstring> selected;
    for (auto& name : FolderList()) {
        std::wstring f = dir + L"\\" + name;
        for (auto& c : f) if (c == L'/') c = L'\\';
        int r = SHCreateDirectoryExW(nullptr, f.c_str(), nullptr); // cria subpastas também
        if (r != ERROR_SUCCESS && r != ERROR_ALREADY_EXISTS && r != ERROR_FILE_EXISTS) continue;
        if (Lower(f).size() < 6 || Lower(f).compare(Lower(f).size() - 6, 6, L"_morto")) CreateDirectoryW((f + L"\\_Morto").c_str(), nullptr); // v9.2: pasta "_Morto" em cada uma
        std::wstring top = dir + L"\\" + name.substr(0, name.find_first_of(L"\\/")); // seleciona a pasta de primeiro nível
        if (!selected.insert(Lower(top)).second) continue;
        SHChangeNotify(SHCNE_MKDIR, SHCNF_PATHW, top.c_str(), nullptr);
        PIDLIST_ABSOLUTE p = nullptr;
        if (SUCCEEDED(SHParseDisplayName(top.c_str(), nullptr, &p, 0, nullptr))) items.push_back(p);
    }
    PIDLIST_ABSOLUTE folder = nullptr;
    if (!items.empty() && SUCCEEDED(SHParseDisplayName(dir.c_str(), nullptr, &folder, 0, nullptr))) {
        std::vector<PCUITEMID_CHILD> children;
        for (auto p : items) children.push_back(ILFindLastID(p));
        SHOpenFolderAndSelectItems(folder, (UINT)children.size(), children.data(), 0);
        CoTaskMemFree(folder);
    }
    for (auto p : items) CoTaskMemFree(p);
}

// Diagnóstico: "Vizu.exe /diag arquivo" mostra, passo a passo, como o arquivo é lido.
static void Diagnose(const std::wstring& path) {
    std::wstring r;
    wchar_t t[512];
    auto line = [&](const wchar_t* fmtStr, ...) { va_list ap; va_start(ap, fmtStr); vswprintf(t, 512, fmtStr, ap); va_end(ap); r += t; r += L"\r\n"; };
    line(L"Vizu %ls  ·  %ls", upd::kVersion, path.c_str());
    std::wstring ext = conv::ExtOf(path);
    line(L"Extensão: %ls  ·  tratada pelo Vizu: %ls", ext.c_str(), fmt::Handles(ext) ? L"sim" : L"NÃO");
    IStream* s = nullptr;
    HRESULT hr = SHCreateStreamOnFileEx(path.c_str(), STGM_READ | STGM_SHARE_DENY_NONE, 0, FALSE, nullptr, &s);
    line(L"Abrir arquivo: 0x%08X", (unsigned)hr);
    if (s) {
        BYTE magic[8] = {};
        fmt::ReadAt(s, 0, magic, 8);
        line(L"Começo do arquivo: %.4hs", (const char*)magic);
        DWORD t0 = GetTickCount();
        pdfrt::Document doc;
        bool ok = doc.Open(s);
        line(L"Leitor de PDF do Windows: %ls (%u ms)  ·  páginas: %u", ok ? L"OK" : L"FALHOU", GetTickCount() - t0, ok ? doc.Pages() : 0);
        if (ok) {
            t0 = GetTickCount();
            IStream* png = doc.RenderPng(0, 512);
            line(L"Renderizar página 1: %ls (%u ms)", png ? L"OK" : L"FALHOU", GetTickCount() - t0);
            if (png) png->Release();
        }
        HBITMAP b = nullptr; bool a; int pages = 0;
        t0 = GetTickCount();
        hr = fmt::Render(s, ext, 512, 1, &b, &a, &pages, true);
        BITMAP bm = {}; if (b) GetObject(b, sizeof(bm), &bm);
        line(L"Render (página 2): 0x%08X  ·  %dx%d  ·  páginas: %d  (%u ms)", (unsigned)hr, bm.bmWidth, std::abs(bm.bmHeight), pages, GetTickCount() - t0);
        if (b && bm.bmBits && bm.bmBitsPixel == 32) { // imagem toda branca = o arquivo não trouxe imagem utilizável
            size_t n = (size_t)bm.bmWidth * std::abs(bm.bmHeight), white = 0;
            const BYTE* px = (const BYTE*)bm.bmBits;
            for (size_t i = 0; i < n; ++i) if (px[i * 4] > 250 && px[i * 4 + 1] > 250 && px[i * 4 + 2] > 250) ++white;
            line(L"Pixels brancos: %u%%", n ? (unsigned)(white * 100 / n) : 0);
        }
        if (b) DeleteObject(b);
        fmt::Info in;
        fmt::GetInfo(s, ext, &in);
        line(L"Informações: páginas %u  ·  %ls", in.pages, in.pageSize.c_str());
        fmt::PsdHeader ph;
        if (fmt::ReadPsdHeader(s, &ph)) {
            line(L"PSD: %ls  ·  %ux%u  ·  %u bits  ·  modo %u  ·  canais %u  ·  imagem pronta real: %ls", ph.psb ? L"PSB" : L"PSD", ph.w, ph.h, ph.depth, ph.mode, ph.channels,
                 fmt::PsdHasRealComposite(s) ? L"sim" : L"NÃO (Maximizar compatibilidade desligado)");
            HBITMAP lb = nullptr;
            HRESULT lh = fmt::PsdLayers(s, 256, &lb);
            line(L"Montagem pelas camadas: 0x%08X", (unsigned)lh);
            if (lb) DeleteObject(lb);
        }
        s->Release();
    }
    HBITMAP b = nullptr; bool a; int pages = 0;
    DWORD t0 = GetTickCount();
    bool ok = conv::RenderFile(path, 512, 0, &b, &a, &pages);
    line(L"RenderFile (usado pelo preview): %ls  ·  páginas: %d  (%u ms)", ok ? L"OK" : L"FALHOU", pages, GetTickCount() - t0);
    if (b) DeleteObject(b);
    wchar_t v[128] = {}; DWORD sz = sizeof(v);
    RegGetValueW(HKEY_CLASSES_ROOT, (ext + L"\\ShellEx\\{8895b1c6-b41f-4c1c-a562-0d564250836f}").c_str(), nullptr, RRF_RT_REG_SZ, nullptr, v, &sz);
    line(L"Painel Alt+P registrado para %ls: %ls", ext.c_str(), v[0] ? v : L"(nenhum)");
    wchar_t prog[128] = {}; sz = sizeof(prog);
    RegGetValueW(HKEY_CLASSES_ROOT, ext.c_str(), nullptr, RRF_RT_REG_SZ, nullptr, prog, &sz);
    v[0] = 0; sz = sizeof(v);
    if (prog[0]) RegGetValueW(HKEY_CLASSES_ROOT, (std::wstring(prog) + L"\\ShellEx\\{8895b1c6-b41f-4c1c-a562-0d564250836f}").c_str(), nullptr, RRF_RT_REG_SZ, nullptr, v, &sz);
    line(L"Programa padrão: %ls  ·  painel dele: %ls", prog[0] ? prog : L"(nenhum)", v[0] ? v : L"(nenhum)");
    { // qual gerador de miniaturas o Windows usa de fato para a extensão (outro programa pode ter tomado o lugar)
        const wchar_t* vizuThumb = L"{9E85547E-13C6-4C5E-95CC-990C74D9BB3F}";
        wchar_t eff[128] = {}; DWORD en = 128;
        HRESULT ah = AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, ext.c_str(), L"{e357fccd-a995-4576-b01f-234630154e96}", eff, &en);
        std::wstring who = FAILED(ah) || !eff[0] ? L"(nenhum)" : eff;
        if (SUCCEEDED(ah) && eff[0]) {
            wchar_t nm[256] = {}; DWORD nsz = sizeof(nm);
            RegGetValueW(HKEY_CLASSES_ROOT, (std::wstring(L"CLSID\\") + eff).c_str(), nullptr, RRF_RT_REG_SZ, nullptr, nm, &nsz);
            if (nm[0]) who += std::wstring(L" (") + nm + L")";
        }
        line(L"Miniatura usada pelo Windows para %ls: %ls  ·  é do Vizu: %ls", ext.c_str(), who.c_str(), _wcsicmp(eff, vizuThumb) == 0 ? L"sim" : L"NÃO");
    }
    line(L"");
    line(L"Ctrl+C copia este texto.");
    MessageBoxW(nullptr, r.c_str(), L"Vizu — diagnóstico", MB_OK | MB_ICONINFORMATION);
}

// "Vizu.exe /diag" sem arquivo: por que o Espaço ou o Alt não respondem. Mostra as opções, se o Vizu
// está rodando e as últimas linhas do registro do teclado (o que a instância em execução viu).
static void DiagnoseKeys() {
    std::wstring r;
    wchar_t t[512];
    auto line = [&](const wchar_t* fmtStr, ...) { va_list ap; va_start(ap, fmtStr); vswprintf(t, 512, fmtStr, ap); va_end(ap); r += t; r += L"\r\n"; };
    line(L"Vizu %ls  ·  edição: %ls", upd::kVersion, vec::Edition() == vec::kLite ? L"Lite" : L"Vizu/Ultra");
    HWND running = FindWindowW(L"VizuWnd", nullptr);
    line(L"Vizu rodando agora: %ls", running ? L"sim" : L"NÃO (abra o Vizu ou reinicie o computador)");
    line(L"Ver com a barra de espaço: %ls  ·  Menu do Alt: %ls", ReadDword(L"SpacePreview", 1) ? L"ligado" : L"DESLIGADO", ReadDword(L"AltButtons", 1) ? L"ligado" : L"DESLIGADO");
    line(L"Iniciar com o Windows: %ls", AutostartEnabled() ? L"sim" : L"não");
    HANDLE tok = nullptr; TOKEN_ELEVATION el = {}; DWORD n = 0;
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) { GetTokenInformation(tok, TokenElevation, &el, sizeof(el), &n); CloseHandle(tok); }
    line(L"Este processo como administrador: %ls", el.TokenIsElevated ? L"sim" : L"não");
    line(L"");
    line(L"Últimas linhas do registro do teclado (%ls):", KeyLogPath().c_str());
    HANDLE f = CreateFileW(KeyLogPath().c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    std::wstring w;
    if (f != INVALID_HANDLE_VALUE) {
        DWORD szHigh = 0, szLow = GetFileSize(f, &szHigh);
        ULONGLONG sz = ((ULONGLONG)szHigh << 32) | szLow;
        if (sz <= 0xFFFFFFF0u) {
            HANDLE map = CreateFileMappingW(f, nullptr, PAGE_READONLY, szHigh, szLow, nullptr);
            if (map) {
                const BYTE* view = (const BYTE*)MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
                if (view) {
                    int wn = MultiByteToWideChar(CP_UTF8, 0, (const char*)view, (int)sz, nullptr, 0);
                    w.assign(wn, 0);
                    MultiByteToWideChar(CP_UTF8, 0, (const char*)view, (int)sz, &w[0], wn);
                    UnmapViewOfFile(view);
                }
                CloseHandle(map);
            }
        }
        CloseHandle(f);
    }
    size_t cut = w.size(); for (int k = 0; k < 13 && cut != std::wstring::npos && cut > 0; ++k) cut = w.rfind(L'\n', cut - 1);
    r += w.empty() ? L"(vazio: o Vizu ainda não registrou nada)\r\n" : w.substr(cut == std::wstring::npos ? 0 : cut + 1);
    line(L"");
    line(L"Para testar: abra uma pasta, clique num arquivo, aperte Espaço e segure Alt; depois rode o diagnóstico de novo.");
    line(L"\"lista=SIM\" e \"espaço=ligado\" com o arquivo selecionado = o Vizu viu a lista. \"ERRO\" = outro programa usa o Espaço.");
    line(L"Ctrl+C copia este texto.");
    MessageBoxW(nullptr, r.c_str(), L"Vizu — diagnóstico do teclado", MB_OK | MB_ICONINFORMATION);
}

// ---------- instalação (o próprio Vizu.exe é o instalador; a DLL vai embutida) ----------
// Sem derrubar o Explorer: DLL/EXE em uso são renomeados para *.old e apagados depois.

static const wchar_t* kUninstKey = L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DesignThumbs";

static std::wstring InstallDir() {
    wchar_t d[MAX_PATH];
    GetEnvironmentVariableW(L"LOCALAPPDATA", d, MAX_PATH);
    return std::wstring(d) + L"\\Programs\\DesignThumbs";
}
static std::wstring SelfPath() { wchar_t p[MAX_PATH]; GetModuleFileNameW(nullptr, p, MAX_PATH); return p; }
static bool RunningInstalled() { return !_wcsicmp(conv::DirOf(SelfPath()).c_str(), InstallDir().c_str()); }

// Escreve `data` em `path`; se o arquivo estiver em uso (DLL no Explorer), renomeia o antigo antes.
static bool ReplaceFile(const std::wstring& path, const void* data, DWORD size, const std::wstring& copyFrom = L"") {
    // Escreve numa cópia ao lado e só depois troca: uma falha no meio nunca deixa o arquivo bom truncado.
    std::wstring fresh = path + L".new";
    DeleteFileW(fresh.c_str());
    bool written = false;
    if (!copyFrom.empty()) written = CopyFileW(copyFrom.c_str(), fresh.c_str(), FALSE) != 0;
    else {
        HANDLE h = CreateFileW(fresh.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (h != INVALID_HANDLE_VALUE) {
            DWORD w = 0;
            written = WriteFile(h, data, size, &w, nullptr) && w == size;
            written = FlushFileBuffers(h) && written;
            CloseHandle(h);
        }
    }
    if (!written) { DeleteFileW(fresh.c_str()); return false; }
    if (MoveFileExW(fresh.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) return true; // arquivo livre: troca direta
    // em uso (DLL no Explorer): aposenta o antigo e coloca o novo no lugar
    std::wstring old = path + L"." + std::to_wstring(GetTickCount()) + L".old";
    if (!MoveFileExW(path.c_str(), old.c_str(), MOVEFILE_REPLACE_EXISTING)) { DeleteFileW(fresh.c_str()); return false; }
    if (MoveFileExW(fresh.c_str(), path.c_str(), 0)) return true;
    MoveFileExW(old.c_str(), path.c_str(), 0); // restaura o antigo se não deu para colocar o novo
    DeleteFileW(fresh.c_str());
    return false;
}

static void CleanupOld(const std::wstring& dir) {
    WIN32_FIND_DATAW fd;
    HANDLE f = FindFirstFileW((dir + L"\\*.old").c_str(), &fd);
    if (f == INVALID_HANDLE_VALUE) return;
    do DeleteFileW((dir + L"\\" + fd.cFileName).c_str()); while (FindNextFileW(f, &fd));
    FindClose(f);
}

static bool CallDll(const std::wstring& dll, const char* fn) {
    HMODULE m = LoadLibraryW(dll.c_str());
    if (!m) return false;
    typedef HRESULT(STDAPICALLTYPE * Fn)();
    Fn f = (Fn)(void*)GetProcAddress(m, fn);
    bool ok = f && SUCCEEDED(f());
    FreeLibrary(m);
    return ok;
}

// Fecha o Vizu instalado que está aberto. Até a 20.3.0, com a ilha ou o widget de música, ele parava no meio da saída e
// continuava na memória: a versão nova não abria. Sem a janela principal, tudo já foi salvo, e o que sobrou pode ser encerrado.
static void QuitRunning() {
    if (HWND w = FindRunning()) {
        DWORD pid = 0; GetWindowThreadProcessId(w, &pid);
        HANDLE p = OpenProcess(SYNCHRONIZE, FALSE, pid);
        PostMessage(w, WM_CLOSE, 0, 0);
        if (p) {
            for (int i = 0; i < 300 && IsWindow(w) && WaitForSingleObject(p, 100) == WAIT_TIMEOUT; ++i) {} // até 30 s: pode estar salvando uma gravação
            WaitForSingleObject(p, 1500);
            CloseHandle(p);
        }
    }
    const std::wstring exe = InstallDir() + L"\\Vizu.exe";
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snap == INVALID_HANDLE_VALUE) return;
    PROCESSENTRY32W e = {sizeof(e)};
    for (BOOL more = Process32FirstW(snap, &e); more; more = Process32NextW(snap, &e)) {
        if (e.th32ProcessID == GetCurrentProcessId() || _wcsicmp(e.szExeFile, L"Vizu.exe")) continue;
        HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | SYNCHRONIZE, FALSE, e.th32ProcessID);
        if (!p) continue;
        wchar_t path[MAX_PATH]; DWORD n = MAX_PATH;
        if (QueryFullProcessImageNameW(p, 0, path, &n) && !_wcsicmp(path, exe.c_str())) { TerminateProcess(p, 0); WaitForSingleObject(p, 2000); }
        CloseHandle(p);
    }
    CloseHandle(snap);
}

static void SetAutostart(bool on);
static void SetStartMenu(bool on);
static void SetNewMenu(bool on);

static int Uninstall(bool silent, bool ask = true);

struct InstallLock {
    HANDLE handle = CreateMutexW(nullptr, FALSE, L"Local\\Vizu.Installer");
    bool owned = false;
    InstallLock() {
        if (handle) { DWORD wait = WaitForSingleObject(handle, 0); owned = wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED; }
    }
    ~InstallLock() { if (owned) ReleaseMutex(handle); if (handle) CloseHandle(handle); }
};

static bool InstallFiles(int edition, const installui::Progress& progress, std::wstring& error) {
    bool vectors = edition == vec::kUltra;
    std::wstring dir = InstallDir();
    if (SHCreateDirectoryExW(nullptr, dir.c_str(), nullptr) != ERROR_SUCCESS && GetFileAttributesW(dir.c_str()) == INVALID_FILE_ATTRIBUTES) {
        error = T(L"Não foi possível criar a pasta do Vizu.",L"Could not create the Vizu folder.",L"No se pudo crear la carpeta de Vizu."); return false;
    }
    QuitRunning();
    progress(5, vectors ? T(L"Preparando o motor vetorial…",L"Preparing the vector engine…",L"Preparando el motor vectorial…") : T(L"Preparando os arquivos do Vizu…",L"Preparing Vizu files…",L"Preparando los archivos de Vizu…"), {});
    vbundle::Cancel().store(false);
    bool engineReady = vbundle::Configure(dir, vectors, error, [&progress](unsigned long long got, unsigned long long total, double bps) {
        int pct = total ? 10 + (int)(50.0 * got / total) : 10; // 10 a 60: a conferência ocupa 60 e a instalação começa em 65
        progress(pct, T(L"Baixando o motor vetorial…", L"Downloading the vector engine…", L"Descargando el motor vectorial…"), {got, total, bps});
    });
    if (!engineReady) return false;
    // Etapa: Conferindo a integridade do motor vetorial (SHA-256 + verificação de inicialização)
    if (vectors) {
        progress(60, T(L"Conferindo a integridade…",L"Checking integrity…",L"Verificando la integridad…"), {});
    }
    { // instalação nova (sem Vizu registrado): começa no preset Design, aplicado na primeira vez que o Vizu abrir
        DWORD sz = 0;
        bool fresh = RegGetValueW(HKEY_CURRENT_USER, kUninstKey, L"DisplayVersion", RRF_RT_REG_SZ, nullptr, nullptr, &sz) != ERROR_SUCCESS;
        if (fresh && ReadDword(L"SettingsPreset", 0xFFFFFFFF) == 0xFFFFFFFF) WriteDword(L"SettingsPreset", 100);
    }
    WriteDword(L"Edition", (DWORD)edition); // antes do /autostart (menu Novo depende da edição)
    WriteDword(L"VectorConverterInstalled", vectors ? 1 : 0);
    progress(65, T(L"Instalando arquivos e miniaturas…",L"Installing files and thumbnails…",L"Instalando archivos y miniaturas…"), {});
    std::wstring exe = dir + L"\\Vizu.exe", dll = dir + L"\\DesignThumbs.dll";
    HRSRC r = FindResourceW(nullptr, MAKEINTRESOURCEW(2), RT_RCDATA);
    HGLOBAL g = r ? LoadResource(nullptr, r) : nullptr;
    bool ok = g && ReplaceFile(dll, LockResource(g), SizeofResource(nullptr, r)) && ReplaceFile(exe, nullptr, 0, SelfPath());
    DeleteFileW((dir + L"\\Uninstall.exe").c_str()); // sobra do instalador antigo
    ok = ok && CallDll(dll, "DllRegisterServer");
    if (!ok) {
        error = T(L"Não foi possível instalar os arquivos do Vizu.", L"Could not install Vizu files.", L"No se pudieron instalar los archivos de Vizu.");
        return false;
    }
    progress(85, T(L"Configurando atalhos e miniaturas…",L"Setting up shortcuts and thumbnails…",L"Configurando accesos y miniaturas…"), {});
    // atalhos (Inicializar, menu Iniciar) e menu Novo, apontando para o EXE instalado
    STARTUPINFOW si = {sizeof(si)}; PROCESS_INFORMATION pi;
    std::wstring cmd = L"\"" + exe + L"\" /autostart";
    if (CreateProcessW(nullptr, &cmd[0], nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 10000); CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
    auto sz = [](const std::wstring& v) { return (DWORD)((v.size() + 1) * sizeof(wchar_t)); };
    std::wstring un = L"\"" + exe + L"\" /uninstall", quiet = un + L" /S";
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"DisplayName", REG_SZ, L"Vizu", 10);
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"DisplayVersion", REG_SZ, upd::kVersion, sz(upd::kVersion));
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"Publisher", REG_SZ, L"Thiago Crispim", 30);
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"DisplayIcon", REG_SZ, exe.c_str(), sz(exe));
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"InstallLocation", REG_SZ, dir.c_str(), sz(dir));
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"UninstallString", REG_SZ, un.c_str(), sz(un));
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"QuietUninstallString", REG_SZ, quiet.c_str(), sz(quiet));
    DWORD one = 1, size = vectors ? 450000 : 4000; // KB; o Ultra inclui o motor vetorial extraído
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"NoModify", REG_DWORD, &one, 4);
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"NoRepair", REG_DWORD, &one, 4);
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstKey, L"EstimatedSize", REG_DWORD, &size, 4);

    progress(100, T(L"Instalação concluída.",L"Installation complete.",L"Instalación completada."), {});
    return true;
}

static void StartInstalledApp(bool settings) {
    std::wstring command = L"\"" + InstallDir() + L"\\Vizu.exe\"" + (settings ? L" /settings" : L"");
    STARTUPINFOW si = {sizeof(si)}; PROCESS_INFORMATION pi = {};
    if(CreateProcessW(nullptr, &command[0], nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {CloseHandle(pi.hProcess);CloseHandle(pi.hThread);}
}

static int Install(bool silent) {
    InstallLock lock;
    if(!lock.owned) {
        if(!silent) MessageBoxW(nullptr,T(L"Já há uma instalação em andamento.",L"An installation is already running.",L"Ya hay una instalación en curso."),L"Vizu",MB_ICONINFORMATION);
        return 1;
    }
    LoadConfig();
    if(silent) {
        std::wstring error;
        bool ok=InstallFiles((int)vec::Edition(), [](int,const std::wstring&,const installui::Download&){}, error);
        if(ok) StartInstalledApp(false);
        return ok?0:1;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    installui::Window ui;
    HKEY existing;
    if(RegOpenKeyExW(HKEY_CURRENT_USER,kUninstKey,0,KEY_READ,&existing)==ERROR_SUCCESS){ui.installed=true;RegCloseKey(existing);}
    ui.edition=(int)vec::Edition();
    ui.theme=ui::MakeTheme(ReadDword(L"Theme2",ui::kThemeClassic),false);
    ui.work=InstallFiles;
    ui.cancel=&vbundle::Cancel();
    int result=ui.Show(g_inst);
    if(result==3) return Uninstall(false,false);
    if(result==2) StartInstalledApp(true);
    return result==1?1:0;
}

static int Uninstall(bool silent, bool ask) {
    InstallLock lock;
    if (!lock.owned) {
        if (!silent) MessageBoxW(nullptr, T(L"Aguarde a instalação do Vizu terminar antes de remover o aplicativo.", L"Wait for the Vizu installation to finish before uninstalling.", L"Espera a que termine la instalación de Vizu antes de desinstalar."), L"Vizu", MB_ICONINFORMATION);
        return 1;
    }
    if (!silent && ask && MessageBoxW(nullptr, T(L"Desinstalar o Vizu?", L"Uninstall Vizu?", L"¿Desinstalar Vizu?"), L"Vizu",
                               MB_YESNO | MB_ICONQUESTION) != IDYES)
        return 0;
    std::wstring dir = InstallDir();
    QuitRunning();
    SetAutostart(false); SetStartMenu(false); SetNewMenu(false);
    CallDll(dir + L"\\DesignThumbs.dll", "DllUnregisterServer");
    vbundle::Cleanup(dir, true);
    RegDeleteTreeW(HKEY_CURRENT_USER, kUninstKey);
    ClaudeUndo(); // sem isto o Claude Code chamaria um programa que não existe mais
    // Arquivos em uso (a DLL no Explorer e este EXE) vão para a pasta temporária; a pasta do programa some.
    wchar_t tmp[MAX_PATH]; GetTempPathW(MAX_PATH, tmp);
    for (const wchar_t* f : {L"DesignThumbs.dll", L"Vizu.exe"}) {
        std::wstring src = dir + L"\\" + f;
        if (!DeleteFileW(src.c_str()))
            MoveFileExW(src.c_str(), (std::wstring(tmp) + L"DesignThumbs-" + std::to_wstring(GetTickCount()) + L"-" + f + L".old").c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED);
    }
    CleanupOld(dir);
    for (const wchar_t* f : {L"Vizu.ico", L"diagnostico.bat", L"README.md", L"Uninstall.exe"}) DeleteFileW((dir + L"\\" + f).c_str());
    RemoveDirectoryW(dir.c_str());
    // Motor de PDF extraído no primeiro uso do PDF -> PPT (%LOCALAPPDATA%\Vizu\pdfium-*): sempre sai.
    wchar_t local[MAX_PATH] = {};
    if (GetEnvironmentVariableW(L"LOCALAPPDATA", local, MAX_PATH)) {
        std::wstring data = std::wstring(local) + L"\\Vizu";
        WIN32_FIND_DATAW fd; HANDLE h = FindFirstFileW((data + L"\\pdfium-*").c_str(), &fd);
        if (h != INVALID_HANDLE_VALUE) {
            do {
                std::wstring sub = data + L"\\" + fd.cFileName;
                DeleteFileW((sub + L"\\pdfium.dll").c_str()); DeleteFileW((sub + L"\\pdfium.dll.tmp").c_str());
                RemoveDirectoryW(sub.c_str());
            } while (FindNextFileW(h, &fd));
            FindClose(h);
        }
        RemoveDirectoryW(data.c_str()); // só some se estiver vazia
    }
    // Configurações (tema, fontes, relógio, agenda, widgets): só saem se o usuário pedir; na remoção silenciosa ficam.
    if (!silent && MessageBoxW(nullptr, T(L"Apagar também as suas configurações do Vizu (tema, fontes, relógio, agenda e widgets), o histórico da área de transferência e o link do Google Agenda?\n\nSe for instalar o Vizu de novo e quiser manter tudo como está, escolha Não.",
                                          L"Also delete your Vizu settings (theme, fonts, clock, agenda and widgets), the clipboard history and the Google Calendar link?\n\nIf you plan to reinstall Vizu and keep everything as it is, choose No.",
                                          L"¿Borrar también tu configuración de Vizu (tema, fuentes, reloj, agenda y widgets), el historial del portapapeles y el enlace de Google Calendar?\n\nSi vas a instalar Vizu de nuevo y quieres conservar todo, elige No."),
                                L"Vizu", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES) {
        RegDeleteTreeW(HKEY_CURRENT_USER, kCfgKey);
        clip::Store s(DataPath(L"area-de-transferencia"));
        s.Load(); s.Clear(); s.Save(); s.Load(); // o segundo Load apaga imagens que sobraram fora da lista
        RemoveDirectoryW(DataPath(L"area-de-transferencia").c_str());
        DeleteFileW(GcalLinkFile().c_str()); DeleteFileW(GcalCopyFile().c_str()); RemoveDirectoryW(GcalDir().c_str());
    }
    if (!silent) MessageBoxW(nullptr, T(L"Vizu removido.", L"Vizu removed.", L"Vizu eliminado."), L"Vizu", MB_ICONINFORMATION);
    return 0;
}

// Se o Vizu fechar sozinho, grava o motivo em %LOCALAPPDATA%\DesignThumbs\crash.log (para diagnóstico):
// versão, código do erro e os endereços da pilha relativos ao início do programa.
static void WriteCrashLog(const char* kind, DWORD code, void* address) {
    wchar_t path[MAX_PATH];
    DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", path, MAX_PATH);
    if (!n || n > MAX_PATH - 40) return;
    wcscat_s(path, L"\\DesignThumbs");
    CreateDirectoryW(path, nullptr);
    wcscat_s(path, L"\\crash.log");
    HANDLE f = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE) return;
    ULONG_PTR base = (ULONG_PTR)GetModuleHandleW(nullptr);
    SYSTEMTIME t; GetLocalTime(&t);
    char line[256]; DWORD w;
    int len = wsprintfA(line, "Vizu %ls  %02d/%02d/%04d %02d:%02d:%02d\r\n%s code=0x%08X at=+0x%IX thread=%u main=%u\r\nstack:", upd::kVersion,
                        t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute, t.wSecond, kind, (unsigned)code, (ULONG_PTR)address - base, (unsigned)GetCurrentThreadId(), (unsigned)g_mainThread);
    WriteFile(f, line, len, &w, nullptr);
    void* frames[48];
    USHORT count = CaptureStackBackTrace(0, 48, frames, nullptr);
    for (USHORT i = 0; i < count; ++i) {
        ULONG_PTR a2 = (ULONG_PTR)frames[i];
        HMODULE mod = nullptr; char name[MAX_PATH] = "?";
        if (a2 >= base && a2 - base < 0x4000000) len = wsprintfA(line, " +0x%IX", a2 - base);
        else if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (LPCWSTR)a2, &mod) && mod) {
            GetModuleFileNameA(mod, name, MAX_PATH);
            len = wsprintfA(line, " %s!0x%IX", PathFindFileNameA(name), a2 - (ULONG_PTR)mod); // DLL do Windows e posição dentro dela
        } else len = wsprintfA(line, " ?0x%IX", a2);
        WriteFile(f, line, len, &w, nullptr);
    }
    WriteFile(f, "\r\n", 2, &w, nullptr);
    CloseHandle(f);
}
static LONG WINAPI CrashFilter(EXCEPTION_POINTERS* e) {
    WriteCrashLog("exception", e->ExceptionRecord->ExceptionCode, e->ExceptionRecord->ExceptionAddress);
    return EXCEPTION_EXECUTE_HANDLER;
}

// ---------- autoteste na abertura (≈ 50 ms, invisível) ----------
// Desenha fora da tela como o relógio e as Configurações desenham, em duas superfícies com fábricas diferentes
// (foi assim que a v19.5.2 ficou com as Configurações pretas), e confere registro e versão.
static std::wstring DiagContext() {
    static const wchar_t* themes[] = {L"Windows", L"Claro", L"Escuro", L"Crispy", L"Classic"};
    std::wstring c = L"tema=" + std::wstring(themes[min(4ul, (unsigned long)g_cfg.themeMode)]);
    c += L" escala=" + std::to_wstring(GetDpiForSystem() * 100 / 96) + L"%";
    DWORD ed = vec::Edition(); c += ed == vec::kLite ? L" edicao=Lite" : ed == vec::kUltra ? L" edicao=Ultra" : L" edicao=Vizu";
    c += std::wstring(L" idioma=") + (i18n::Current() == 0 ? L"pt" : i18n::Current() == 1 ? L"en" : L"es");
    c += L" recursos=";
    if (g_clock.time) c += L"relogio,"; if (g_clock.on) c += L"caixa,"; if (g_cfg.space) c += L"espaco,"; if (g_cfg.alt) c += L"alt,";
    for (int k = 0; k < kWCount; ++k) if (WidgetOn(k)) c += std::wstring(WKey(k)) + L",";
    if (g_cfg.rainEnabled) c += L"chuva,";
    return c;
}
static bool SelfTestDraw(const char* name, std::string& out) {
    fmt::Canvas cv(160, 120);
    if (!cv.rt) { out += std::string(name) + "=sem-superficie "; return false; }
    cv.rt->Clear(D2D1::ColorF(0, 0));
    ui::Tokens tk = ui::MakeTokens(g_theme);
    { ui::Painter p(cv.rt, g_dw, g_theme, tk, 1.0f);
      p.Fill(D2D1::RectF(10, 10, 150, 110), tk.r_card, ui::Rgba(0xFF6633));      // cartão (squircle)
      p.Fill(D2D1::RectF(20, 20, 60, 40), tk.r_chip * 0.5f, ui::Rgba(0x111111));   // canto pequeno
      p.Stroke(D2D1::RectF(70, 20, 140, 44), tk.r_control, ui::Rgba(0xFFFFFF), 2);
      p.Text(L"Vizu 123", D2D1::RectF(20, 60, 150, 100), 16, ui::Rgba(0xFFFFFF)); }
    HBITMAP bmp = nullptr;
    HRESULT hr = cv.Finish(&bmp);
    if (FAILED(hr) || !bmp) { char b[64]; sprintf(b, "%s=falhou(0x%08lX) ", name, (unsigned long)hr); out += b; return false; }
    DIBSECTION ds = {}; bool ok = GetObjectW(bmp, sizeof(ds), &ds) && ds.dsBm.bmBits;
    if (ok) { // o centro do cartão precisa ter cor (não pode sair transparente/preto)
        const BYTE* px = (const BYTE*)ds.dsBm.bmBits + (ds.dsBm.bmHeight > 0 ? (ds.dsBm.bmHeight - 1 - 100) : 100) * ds.dsBm.bmWidthBytes + 140 * 4;
        ok = px[3] > 0 && (px[0] + px[1] + px[2]) > 0;
    }
    DeleteObject(bmp);
    out += std::string(name) + (ok ? "=ok " : "=vazio ");
    return ok;
}
static std::string RunSelfTest() {
    std::string out; std::vector<const char*> failed;
    // 1-2) duas superfícies seguidas (fábricas diferentes), com formas do mesmo tamanho
    if (!SelfTestDraw("desenho1", out)) failed.push_back("desenho1");
    if (!SelfTestDraw("desenho2", out)) failed.push_back("desenho2");
    // 3) configurações: gravar e ler de volta
    { DWORD v = GetTickCount() | 1, r = 0, sz = sizeof(r);
      RegSetKeyValueW(HKEY_CURRENT_USER, kCfgKey, L"SelfTest", REG_DWORD, &v, sizeof(v));
      bool ok = RegGetValueW(HKEY_CURRENT_USER, kCfgKey, L"SelfTest", RRF_RT_REG_DWORD, nullptr, &r, &sz) == ERROR_SUCCESS && r == v;
      out += ok ? "registro=ok " : "registro=falhou "; if (!ok) failed.push_back("registro"); }
    // 4) a versão interna (usada pela atualização) é a mesma do arquivo? (v19.5.x dizia 9.14.5 e atualizava sem fim)
    { bool ok = false;
      if (HRSRC r = FindResourceW(nullptr, MAKEINTRESOURCEW(1), RT_VERSION)) if (HGLOBAL g = LoadResource(nullptr, r)) {
          const BYTE* d = (const BYTE*)LockResource(g); DWORD n = SizeofResource(nullptr, r);
          for (DWORD i = 0; d && i + sizeof(VS_FIXEDFILEINFO) <= n; i += 4) {
              auto* fi = (const VS_FIXEDFILEINFO*)(d + i);
              if (fi->dwSignature != 0xFEEF04BD) continue;
              wchar_t v[32]; swprintf(v, 32, L"%u.%u.%u", HIWORD(fi->dwFileVersionMS), LOWORD(fi->dwFileVersionMS), HIWORD(fi->dwFileVersionLS));
              ok = upd::Compare(v, upd::kVersion) == 0; break;
          } }
      out += ok ? "versao=ok " : "versao=diferente "; if (!ok) failed.push_back("versao"); }
    // 5) fontes da interface
    { IDWriteTextFormat* f = nullptr; bool ok = SUCCEEDED(g_dw->CreateTextFormat(L"Inter", nullptr, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 12, L"pt-br", &f));
      if (f) f->Release(); out += ok ? "fonte=ok" : "fonte=falhou"; if (!ok) failed.push_back("fonte"); }
    diag::Log("autoteste: " + out);
    for (const char* f : failed) {
        diag::Log(std::string("autoteste falhou: ") + f);
        if (diag::Consent() && diag::kReportHost[0] && diag::FirstToday(std::string("autoteste|") + f))
            diag::Send(diag::Report("autoteste", f, "", out));
    }
    return failed.empty() ? out : out + " (FALHOU)";
}

// "Redefinir ajustes": apaga só os ajustes. Ficam: agenda, arquivos da ilha e pastas (são arquivos), idioma, edição,
// aceite dos relatórios, programas do menu do Alt, tutorial já visto e recorde do jogo.
// Ajuste novo no programa: acrescente a chave aqui e em docs/AJUSTES-E-CHAVES.md (o pré-teste confere).
static void ResetSettings() {
    static const wchar_t* const keys[] = {
        L"SpacePreview", L"ColorPicker", L"AltButtons", L"AltDelay", L"JpgQuality", L"WebpQuality", L"ConvertDpi", L"PdfUncompressed", L"VectorTextPaths", L"TempPermanent",
        L"Theme2", L"NeonColor", L"AnimSpeed", L"UiFont", L"TrayIcon", L"AutoUpdate", L"SettingsW", L"SettingsH",
        L"RainEnabled", L"RainColor", L"RainOpacity", L"RainCycleMs", L"RainHeadRatio", L"RainCharset", L"RainFps", L"RainCustomChars", L"EyeOn", L"EyeGrid", L"EyeSize",
        L"WallClock", L"WallClockGlass", L"WallClockColors", L"WallClockColor1", L"WallClockColor2", L"WallClockColor3", L"WallClockOpacity", L"WallClockSize", L"WallClockFont", L"WallClockFontWeight", L"WallClockFontItalic",
        L"WallCalendar", L"WallCalBox", L"WallCalOpacity", L"WallCalNumbers", L"WallCalScale", L"WallCalX", L"WallCalY",
        L"ClockOn", L"ClockFont", L"ClockSize", L"ClockScale", L"ClockDocked", L"ClockX", L"ClockY", L"DockX", L"ClockApp", L"ClockChat", L"ClockOcr", L"ClockRec", L"ClockClean", L"ClockTheft", L"ClockPomo", L"ClockAgenda", L"PomoTimes", L"PomoColors",
        L"OcrOn", L"OcrJoin", L"OcrHotkey", L"CleanHotkey", L"RecHotkey", L"AgendaHotkey", L"FocusHotkey", L"PlayHotkey", L"SettingsHotkey", L"ClipOn", L"ClipIgnore", L"ClipHotkey", L"CleanAgeDays", L"CleanRecycle", L"RecHide", L"RecMic", L"RecSystemAudio",
        L"Island", L"IslandForm", L"IslandOpen", L"IslandSize", L"IslandLive", L"IslandDrop", L"IslandMonitors", L"IslandSpeed", L"IslandTabs", L"IslandBlocks", L"IslandEdge", L"IslandPos", L"IslandHide",
        L"DiskWidget", L"DiskWidgetX", L"DiskWidgetY", L"DiskLimit", L"DiskWarn", L"DiskAll", L"PerfWidget", L"PerfWidgetX", L"PerfWidgetY", L"PerfDocked", L"PerfDockX",
        L"BatWidget", L"BatWidgetX", L"BatWidgetY", L"BatDocked", L"BatDockX", L"MusicWidget", L"MusicWidgetX", L"MusicWidgetY", L"MusicDocked", L"MusicDockX", L"MusicCompact",
        L"AiWidget", L"AiEdge", L"AiPos", L"AiMonX", L"AiMonY", L"AiSize", L"AiShow", L"AiShowLeft", L"AiWarn", L"AiCrit", L"AiWeekRing", L"AiHideFull", L"AiResetNotify", L"AiResetSound"};
    ClaudeUndo();
    for (const wchar_t* k : keys) RegDeleteKeyValueW(HKEY_CURRENT_USER, kCfgKey, k);
    WriteDword(L"SettingsPreset", kPresetPendingDesign); // como numa instalação nova: LoadPreset aplica o estilo Designer
}

int WINAPI wWinMain(HINSTANCE inst, HINSTANCE, PWSTR cmd, int) {
    g_inst = inst;
    g_mainThread = GetCurrentThreadId();
    diag::g_version = upd::kVersion; // antes de qualquer registro no erros.log
    SetUnhandledExceptionFilter(CrashFilter);
    std::set_terminate([] { WriteCrashLog("terminate", 0, nullptr); TerminateProcess(GetCurrentProcess(), 3); });
    i18n::Load();
    std::wstring args = cmd ? cmd : L"";
    if (args == L"/claude-aviso") return ClaudeHookRun(); // hook do Claude Code (ClaudeUi.inc.h)
    if (args.find(L"/autostart") != std::wstring::npos || args.find(L"/noautostart") != std::wstring::npos) {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        bool on = args.find(L"/noautostart") == std::wstring::npos;
        SetAutostart(on);
        SetStartMenu(on);
        SetNewMenu(on && vec::Edition() != vec::kLite); // Lite: sem Pastas Padrão no menu Novo
        CoUninitialize();
        return 0;
    }
    if(args.find(L"/installer-preview") != std::wstring::npos) {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        installui::Window ui; ui.preview=true; ui.theme=ui::ClassicTheme();
        if(args.find(L"/installer-preview-progress")!=std::wstring::npos){ui.page=1;ui.percent=65;ui.phase=T(L"Instalando arquivos e miniaturas…",L"Installing files and thumbnails…",L"Instalando archivos y miniaturas…");}
        if(args.find(L"/installer-preview-download")!=std::wstring::npos){ui.page=1;ui.edition=2;ui.percent=42;ui.dl={42ull<<20,99ull<<20,3.1*1048576};}
        if(args.find(L"/installer-preview-done")!=std::wstring::npos){ui.page=2;ui.success=true;ui.focus=2;}
        ui.Show(g_inst); CoUninitialize(); return 0;
    }
    bool silent = args.find(L"/S") != std::wstring::npos;
    if (args.find(L"/uninstall") != std::wstring::npos) { CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED); return Uninstall(silent); }
    // Rodando de fora da pasta de instalação (o instalador baixado), sem comandos: instala.
    if (args.find(L"/install") != std::wstring::npos || (!RunningInstalled() && (args.empty() || args.find(L"/update") != std::wstring::npos))) {
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        return Install(silent);
    }
    if (RunningInstalled()) CleanupOld(InstallDir());
    size_t dg = args.find(L"/diag");
    if (dg != std::wstring::npos) {
        std::wstring f = args.substr(dg + 5);
        f.erase(0, f.find_first_not_of(L" \"")); f.erase(f.find_last_not_of(L" \"") + 1);
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        if (f.empty()) DiagnoseKeys(); else Diagnose(f);
        CoUninitialize();
        return 0;
    }
    bool openClean = args.find(L"/cleantemp") != std::wstring::npos || args.find(L"/clean") != std::wstring::npos;
    if (openClean) if (HWND w = FindRunning()) { AllowSetForegroundWindow(ASFW_ANY); PostMessage(w, WM_OPEN_CLEAN, 0, 0); return 0; }
    size_t nf = args.find(L"/newfolders");
    if (nf != std::wstring::npos) {
        std::wstring f = args.substr(nf + 11);
        f.erase(0, f.find_first_not_of(L" \"")); f.erase(f.find_last_not_of(L" \"") + 1);
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        CreateFolderSet(f);
        CoUninitialize();
        return 0;
    }
    if (args.find(L"/quit") != std::wstring::npos) { // encerra a instância em execução
        if (HWND w = FindRunning()) PostMessage(w, WM_CLOSE, 0, 0);
        return 0;
    }
    size_t wp = args.find(L"/waitpid ");
    if (wp != std::wstring::npos) { // reinício: espera a instância anterior fechar
        HANDLE old = OpenProcess(SYNCHRONIZE, FALSE, (DWORD)_wtoi(args.c_str() + wp + 9));
        if (old) { WaitForSingleObject(old, 8000); CloseHandle(old); }
        args.erase(wp);
    }
    CreateMutexW(nullptr, TRUE, L"Vizu.SingleInstance");
    if (GetLastError() == ERROR_ALREADY_EXISTS) { // já rodando: abrir de novo = abrir as configurações
        if (HWND w = FindRunning()) { AllowSetForegroundWindow(ASFW_ANY); PostMessage(w, WM_OPEN_SETTINGS, 0, 0); }
        return 0;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool wasReset = args.find(L"/reset-settings") != std::wstring::npos;
    if (wasReset) ResetSettings(); // antes de ler qualquer ajuste
    LoadConfig();
    i18n::Load();
    if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &g_d2d)) ||
        FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown**)&g_dw)))
        return 1;
    fonts::Init(g_dw); // Inter e Space Grotesk embutidas: a interface não depende de fonte instalada

    WNDCLASSW wc = {};
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = WndProc;
    wc.hInstance = inst;
    wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
    wc.lpszClassName = L"VizuWnd";
    RegisterClassW(&wc);
    wc.style = 0;
    wc.lpfnWndProc = AltProc; wc.lpszClassName = L"VizuAlt"; RegisterClassW(&wc);
    wc.lpfnWndProc = ToastProc; wc.lpszClassName = L"VizuToast"; RegisterClassW(&wc);
    wc.lpfnWndProc = DialogProc; wc.lpszClassName = L"VizuDialog"; RegisterClassW(&wc);
    wc.lpfnWndProc = CropProc; wc.lpszClassName = L"VizuCrop"; RegisterClassW(&wc);
    wc.lpfnWndProc = SettingsProc; wc.lpszClassName = L"VizuSettings";
    wc.hIcon = LoadIcon(inst, MAKEINTRESOURCE(1)); // ícone do programa
    RegisterClassW(&wc);

    DWORD exStyle = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    g_wnd = CreateWindowExW(exStyle, L"VizuWnd", L"Vizu", WS_POPUP, 0, 0, 100, 100, nullptr, nullptr, inst, nullptr);
    g_altWnd = CreateWindowExW(exStyle | WS_EX_LAYERED, L"VizuAlt", L"Vizu", WS_POPUP, 0, 0, 100, 100, nullptr, nullptr, inst, nullptr);
    g_toastWnd = CreateWindowExW(exStyle | WS_EX_LAYERED, L"VizuToast", L"Vizu", WS_POPUP, 0, 0, 100, 100, nullptr, nullptr, inst, nullptr);
    SetLayeredWindowAttributes(g_toastWnd, 0, 255, LWA_ALPHA);
    g_uiFont = ReadStr(L"UiFont", L"");
    ApplyTheme(); // vidro + tema

    // Inicializar chuva digital se tema Classic ativo - PLANO-CHUVA-DIGITAL
    rain::InitFactories(g_d2d, g_dw);
    rain::g_cfg = RainCfg(); // chuva e WallClock (WallEngine)
    if (rain::ShouldRun((int)g_cfg.themeMode)) {
        rain::Start();
    }

    ClockLoad();
    WallCalEnable(g_cfg.calOn && !g_lite); // calendário no fundo (WallEngine)
    TutorialAtStartup(); // 8 telas; só volta quando houver função nova
    LoadPreset();
    RegisterGlobalHotkeys(); // OCR funciona mesmo com o relógio desligado
    g_taskbarCreated = RegisterWindowMessageW(L"TaskbarCreated");
    UpdateTrayIcon();
    diag::g_version = upd::kVersion;
    diag::g_context = DiagContext;
    diag::SendPendingCrash();   // fechou sozinho da última vez? registra (e envia, com aceite)
    RunSelfTest();
    diag::StartWatchdog(g_wnd, g_mainThread);

    std::thread(WorkerLoop).detach();
    g_focusHook = SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, nullptr, FocusEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
    g_selHook = SetWinEventHook(EVENT_OBJECT_SELECTION, EVENT_OBJECT_SELECTIONWITHIN, nullptr, FocusEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
    g_fgHook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, FocusEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
    KeyLog(std::wstring(L"Vizu ") + upd::kVersion + L" iniciado · eventos de foco: " + (g_focusHook && g_fgHook ? L"OK" : L"FALHOU"));
    UpdateHotkeys();
    SetTimer(g_wnd, kFocusPoll, 300, nullptr); // checa o foco também por tempo (leve: só lê o estado da janela)
    if (args.find(L"/settings") != std::wstring::npos) OpenSettings();
    if (wasReset) SetToast(T(L"Ajustes redefinidos", L"Settings reset", L"Ajustes restablecidos"));
    WidgetsStart();
    ClipSync(); // histórico da área de transferência, se estiver ligado
    GcalStart(); // Google Agenda, se houver link
    if (openClean) OpenCleanWindow();
    SetTimer(g_wnd, kUpdateTimer, 60 * 1000, nullptr); // primeira verificação um minuto depois de iniciar
    // "/ring a b c" abre o menu circular para esses arquivos; "/resize", "/pages" e "/crop" abrem as ferramentas
    for (const wchar_t* cmdName : {L"/ring ", L"/resize ", L"/pages ", L"/crop "}) {
        size_t at = args.find(cmdName);
        if (at == std::wstring::npos) continue;
        int n = 0;
        LPWSTR* argv = CommandLineToArgvW(GetCommandLineW(), &n);
        g_convFiles.clear();
        for (int i = 1; i < n; ++i) if (argv[i][0] != L'/' && IsFile(argv[i])) g_convFiles.push_back(argv[i]);
        LocalFree(argv);
        if (g_convFiles.empty()) break;
        std::wstring c = cmdName;
        if (c == L"/ring ") {
            g_ringLaunch = false; BuildSides();
            POINT pt; GetCursorPos(&pt);
            g_ringScale = GetDpiForSystem() / 96.0f;
            int S = (int)RingS();
            g_ringAlpha = 255;
            SetWindowPos(g_altWnd, HWND_TOPMOST, pt.x - S / 2, pt.y - S / 2, S, S, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            RenderRing();
        } else if (c == L"/resize ") OpenResizeDialog();
        else if (c == L"/pages ") OpenPagesDialog();
        else OpenCropEditor();
        break;
    }
    size_t peek = args.find(L"/peek ");
    if (peek != std::wstring::npos) { // abre um arquivo direto (útil em "Abrir com")
        std::wstring f = args.substr(peek + 6);
        f.erase(0, f.find_first_not_of(L" \"")); f.erase(f.find_last_not_of(L" \"") + 1);
        OpenPath(f, {});
    }
    if (args.find(L"/theft-history") != std::wstring::npos) ShowTheftHistory(); // abre o histórico do roubo de tempo
    if (args.find(L"/agenda") != std::wstring::npos) OpenAgendaWindow();
    MSG m;
    while (GetMessageW(&m, nullptr, 0, 0) > 0) {
        if (g_dlgEdit && m.hwnd == g_dlgEdit && m.message == WM_KEYDOWN && (m.wParam == VK_RETURN || m.wParam == VK_ESCAPE)) {
            if (m.wParam == VK_RETURN) DialogAction(2); else CloseDialog();
            continue;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    UnhookWinEvent(g_focusHook);
    UnhookWinEvent(g_fgHook);
    UnhookWinEvent(g_selHook);
    DiscardDeviceResources();
    SafeRelease(g_dw); SafeRelease(g_d2d);
    // Tudo já foi salvo no WM_DESTROY. ExitProcess mataria as outras threads e depois rodaria os destrutores globais:
    // o do motor de música espera a thread dele, que já não existe, e o Vizu ficava travado na tela para sempre.
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
