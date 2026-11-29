// Rain.inc.h - Chuva digital para o tema Vizu Classic
// WorkerW layer entre papel de parede e ícones, loop perfeito, hash determinístico
#pragma once
#include <windows.h>
#include <d2d1_1.h>
#include <dwrite.h>
#include <vector>
#include <string>
#include <random>
#include <algorithm>
#include <wincodec.h>
#include <dwmapi.h>
#include "Ui.h"

namespace rain {

// Configurações da chuva (seção Classic do GUIA-DESIGN)
struct Config {
    bool enabled = false;           // Toggle: chuva no fundo
    UINT color = 0x0E1014;          // Cor (5 prontas + HEX livre), padrão grafite
    float opacity = 0.22f;          // Opacidade 5-60%, padrão 22%
    int cycleMs = 20000;            // Ciclo do loop 10-40s (passos 5), padrão 20s
    float headRatio = 0.15f;        // Cabeça 0-60%, padrão 15%
    int charset = 0;                // Conjunto de caracteres (0=Katakana espelhado, 1=Latin, 2=Custom)
    int fps = 24;                   // FPS 20/24/30, padrão 24
    std::wstring customChars;       // Caracteres personalizados se charset=2
    // WallClock (WallEngine, v19.8): relógio gigante na mesma camada, por baixo da chuva.
    bool clock = false;
    UINT clockColors[3] = {0xFF6633, 0xFFFFFF, 0x4A4F57};
    int clockCount = 1;              // 1 a 3 cores (degradê de cima para baixo)
    float clockOpacity = 0.6f;
    int clockSize = 60;              // % da largura do monitor principal (1 a 100)
    bool clockGlass = false;         // vidro: o papel de parede desfocado dentro dos números
    std::wstring clockFont = L"Segoe UI";
    int clockWeight = 600;           // peso escolhido no seletor (FW_*)
    bool clockItalic = false;
    // LiveWallpaper The_Eye: olho em chamas em pontos (dithering) que segue o cursor.
    bool eye = false;
    bool eyeCoarse = false;          // grade grossa (pontos maiores, de tamanho variável)
    int eyeSize = 100;               // 30% a 100% do tamanho padrão
    bool eyeScene = false;           // cenário em cinza (torre, chifres, nuvens, horizonte) iluminado pelo olho
};

inline Config g_cfg;
inline bool g_running = false;
inline HWND g_workerW = nullptr;
inline HWND g_rainWnd = nullptr;
inline ID2D1Factory* g_d2d = nullptr;
inline IDWriteFactory* g_dw = nullptr;
inline ID2D1HwndRenderTarget* g_rt = nullptr;
inline IDWriteTextFormat* g_font = nullptr;
inline std::vector<UINT> g_chars;   // Caracteres como codepoints
inline std::vector<float> g_colSpeeds;
inline std::vector<float> g_colOffsets;
inline std::vector<int> g_colLengths;
inline int g_cols = 0;
inline int g_rows = 0;
inline float g_charW = 0, g_charH = 0;
inline LARGE_INTEGER g_freq = {};
inline LARGE_INTEGER g_startTime = {};
inline UINT_PTR g_timerId = 0;

// Hash determinístico (sem RNG com estado) - xorshift32
inline uint32_t g_seed = 0xC0FFEE;
inline uint32_t Rand() {
    g_seed ^= g_seed << 13;
    g_seed ^= g_seed >> 17;
    g_seed ^= g_seed << 5;
    return g_seed;
}

// Inicializa conjunto de caracteres
inline void InitCharset() {
    g_chars.clear();
    if (g_cfg.charset == 0) { // Katakana espelhado (0x30A0-0x30FF)
        for (uint32_t c = 0x30A0; c <= 0x30FF; ++c) g_chars.push_back(c);
    } else if (g_cfg.charset == 1) { // Latin alfanumérico
        for (uint32_t c = '0'; c <= '9'; ++c) g_chars.push_back(c);
        for (uint32_t c = 'A'; c <= 'Z'; ++c) g_chars.push_back(c);
        for (uint32_t c = 'a'; c <= 'z'; ++c) g_chars.push_back(c);
    } else if (g_cfg.charset == 2 && !g_cfg.customChars.empty()) {
        for (wchar_t c : g_cfg.customChars) g_chars.push_back((UINT)c);
    }
    if (g_chars.empty()) { // fallback
        for (uint32_t c = 0x30A0; c <= 0x30FF; ++c) g_chars.push_back(c);
    }
}

inline ID2D1Bitmap* g_wall = nullptr;   // papel de parede desenhado por baixo da chuva
inline ID2D1Bitmap* g_blur = nullptr;
inline ID2D1Bitmap* g_eyeBmp = nullptr;  // quadro do The_Eye (CPU -> bitmap)   // o mesmo papel de parede em 1/16, desfocado (vidro do WallClock)
inline void ReleaseWall() {
    if (g_wall) { g_wall->Release(); g_wall = nullptr; }
    if (g_blur) { g_blur->Release(); g_blur = nullptr; }
    if (g_eyeBmp) { g_eyeBmp->Release(); g_eyeBmp = nullptr; }
}
inline HWND g_insertAfter = nullptr;    // 24H2: fica logo abaixo dos ícones (SHELLDLL_DefView)
inline RECT g_area = {};                // área da janela (coordenadas da tela)

// Onde fica a camada do papel de parede (atrás dos ícones):
//  - Windows 11 24H2+: Progman tem como filhas SHELLDLL_DefView (ícones) e WorkerW (papel de parede).
//    A chuva vira filha do Progman, logo abaixo dos ícones.
//  - Windows 10 / 11 até 23H2: a WorkerW de nível superior com SHELLDLL_DefView guarda os ícones e a
//    WorkerW seguinte (na ordem das janelas) é a do papel de parede. A chuva vira filha dela.
inline HWND FindWallpaperParent(HWND* insertAfter) {
    *insertAfter = nullptr;
    HWND progman = FindWindowW(L"Progman", nullptr);
    if (!progman) return nullptr;
    // pede ao Explorer para criar a WorkerW (mensagem não documentada usada por papéis de parede animados)
    SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, nullptr);
    SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, nullptr);
    HWND defView = FindWindowExW(progman, nullptr, L"SHELLDLL_DefView", nullptr);
    if (defView && FindWindowExW(progman, nullptr, L"WorkerW", nullptr)) { *insertAfter = defView; return progman; } // 24H2+
    HWND iconsWorker = nullptr;
    for (HWND w = FindWindowExW(nullptr, nullptr, L"WorkerW", nullptr); w; w = FindWindowExW(nullptr, w, L"WorkerW", nullptr))
        if (FindWindowExW(w, nullptr, L"SHELLDLL_DefView", nullptr)) { iconsWorker = w; break; }
    if (iconsWorker) {
        if (HWND wall = FindWindowExW(nullptr, iconsWorker, L"WorkerW", nullptr)) return wall;
    }
    if (defView) { *insertAfter = defView; return progman; } // sem WorkerW: desenha no Progman, abaixo dos ícones
    return nullptr;
}

// Carrega o papel de parede atual como bitmap do Direct2D (nulo se não houver imagem).
inline void LoadWallpaper() {
    ReleaseWall();
    wchar_t path[MAX_PATH] = {};
    if (!SystemParametersInfoW(SPI_GETDESKWALLPAPER, MAX_PATH, path, 0) || !path[0] || !g_rt) return;
    IWICImagingFactory* wic = nullptr; IWICBitmapDecoder* dec = nullptr; IWICBitmapFrameDecode* fr = nullptr; IWICFormatConverter* cv = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&wic))) &&
        SUCCEEDED(wic->CreateDecoderFromFilename(path, nullptr, GENERIC_READ, WICDecodeMetadataCacheOnLoad, &dec)) &&
        SUCCEEDED(dec->GetFrame(0, &fr)) && SUCCEEDED(wic->CreateFormatConverter(&cv)) &&
        SUCCEEDED(cv->Initialize(fr, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0, WICBitmapPaletteTypeMedianCut)))
        g_rt->CreateBitmapFromWicBitmap(cv, nullptr, &g_wall);
    if (cv) cv->Release(); if (fr) fr->Release(); if (dec) dec->Release(); if (wic) wic->Release();
}

// Pausar só quando não dá para ver a chuva: TODOS os monitores cobertos por janelas maximizadas/tela cheia,
// tela bloqueada, ou na bateria fraca. (Na 19.5.9 uma janela maximizada em QUALQUER monitor, ou "Mostrar animações"
// desligado no Windows, congelava a chuva inteira.)
inline const char* g_pauseReason = "";
inline unsigned long long g_frames = 0;
inline bool MonitorCovered(HMONITOR mon) {
    MONITORINFO mi = {sizeof(mi)}; if (!GetMonitorInfoW(mon, &mi)) return false;
    struct Ctx { RECT work; bool covered; } c = {mi.rcWork, false};
    EnumWindows([](HWND w, LPARAM lp) -> BOOL {
        auto* c = (Ctx*)lp;
        if (!IsWindowVisible(w) || IsIconic(w)) return TRUE;
        BOOL cloaked = FALSE; DwmGetWindowAttribute(w, DWMWA_CLOAKED, &cloaked, sizeof(cloaked));
        if (cloaked) return TRUE;
        LONG ex = GetWindowLongW(w, GWL_EXSTYLE);
        if (ex & (WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)) return TRUE; // relógio, widgets, sobreposições
        wchar_t cls[64] = {}; GetClassNameW(w, cls, 64);
        if (!wcscmp(cls, L"Progman") || !wcscmp(cls, L"WorkerW") || !wcscmp(cls, L"Shell_TrayWnd") || !wcscmp(cls, L"Shell_SecondaryTrayWnd")) return TRUE;
        RECT r; if (!GetWindowRect(w, &r)) return TRUE;
        if (r.left <= c->work.left + 8 && r.top <= c->work.top + 8 && r.right >= c->work.right - 8 && r.bottom >= c->work.bottom - 8) { c->covered = true; return FALSE; }
        return TRUE;
    }, (LPARAM)&c);
    return c.covered;
}
inline bool ShouldPause() {
    const char* why = "";
    if (!GetForegroundWindow()) why = "tela bloqueada";
    else {
        SYSTEM_POWER_STATUS ps;
        if (GetSystemPowerStatus(&ps) && ps.ACLineStatus == 0 && (ps.BatteryFlag & (2 | 4))) why = "bateria fraca";
        else {
            bool all = true;
            EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR m, HDC, LPRECT, LPARAM lp) -> BOOL { if (!MonitorCovered(m)) { *(bool*)lp = false; return FALSE; } return TRUE; }, (LPARAM)&all);
            if (all) why = "todos os monitores cobertos por janelas";
        }
    }
    if (strcmp(why, g_pauseReason)) { // registra só quando muda
        diag::Log(std::string("chuva: ") + (why[0] ? std::string("pausada (") + why + ")" : std::string("andando")));
        g_pauseReason = why;
    }
    return why[0] != 0;
}

// Papel de parede reduzido a 1/16 com filtro cúbico: ampliado de volta com filtro linear, vira um desfoque suave.
inline void MakeBlur() {
    if (g_blur || !g_wall || !g_rt) return;
    D2D1_SIZE_F full = g_rt->GetSize();
    ID2D1BitmapRenderTarget* brt = nullptr;
    if (FAILED(g_rt->CreateCompatibleRenderTarget(D2D1::SizeF(std::max(1.0f, full.width / 16), std::max(1.0f, full.height / 16)), &brt))) return;
    ID2D1DeviceContext* dc = nullptr;
    brt->QueryInterface(IID_PPV_ARGS(&dc));
    brt->BeginDraw();
    brt->Clear(D2D1::ColorF(0, 0, 0));
    struct Ctx { ID2D1BitmapRenderTarget* brt; ID2D1DeviceContext* dc; } ctx = {brt, dc};
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR, HDC, LPRECT m, LPARAM lp) -> BOOL {
        auto* c = (Ctx*)lp;
        D2D1_SIZE_F ws = g_wall->GetSize();
        float mw = (float)(m->right - m->left), mh = (float)(m->bottom - m->top);
        float k = std::max(mw / ws.width, mh / ws.height), w = ws.width * k, h = ws.height * k;
        float x = m->left - g_area.left + (mw - w) / 2, y = m->top - g_area.top + (mh - h) / 2;
        D2D1_RECT_F clip = D2D1::RectF((m->left - g_area.left) / 16.0f, (m->top - g_area.top) / 16.0f, (m->right - g_area.left) / 16.0f, (m->bottom - g_area.top) / 16.0f);
        D2D1_RECT_F dst = D2D1::RectF(x / 16, y / 16, (x + w) / 16, (y + h) / 16);
        c->brt->PushAxisAlignedClip(clip, D2D1_ANTIALIAS_MODE_ALIASED);
        if (c->dc) c->dc->DrawBitmap(g_wall, &dst, 1.0f, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, nullptr, nullptr);
        else c->brt->DrawBitmap(g_wall, dst, 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        c->brt->PopAxisAlignedClip();
        return TRUE;
    }, (LPARAM)&ctx);
    if (SUCCEEDED(brt->EndDraw())) brt->GetBitmap(&g_blur);
    if (dc) dc->Release();
    brt->Release();
}

// WallClock: HH:MM centralizado no monitor principal, com a largura escolhida (1% a 100% do monitor).
inline void DrawClock() {
    SYSTEMTIME t; GetLocalTime(&t);
    wchar_t txt[8]; swprintf(txt, 8, L"%02d:%02d", t.wHour, t.wMinute);
    MONITORINFO mi = {sizeof(mi)};
    if (!GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &mi)) return;
    float mx = (float)(mi.rcMonitor.left - g_area.left), my = (float)(mi.rcMonitor.top - g_area.top);
    float mw = (float)(mi.rcMonitor.right - mi.rcMonitor.left), mh = (float)(mi.rcMonitor.bottom - mi.rcMonitor.top);
    const std::wstring fam = g_cfg.clockFont.empty() ? std::wstring(L"Segoe UI") : g_cfg.clockFont; // cópia: referência a temporário
    // Contorno dos números pela fonte do GDI, a mesma lista do seletor: funciona com qualquer fonte que ele mostre
    // (itálicos, pesos como "Arial Black", fontes do Adobe Fonts que o DirectWrite não enxerga). Guardado até mudar a hora ou a fonte.
    static ID2D1PathGeometry* geo = nullptr; static std::wstring geoKey; static D2D1_RECT_F gb{};
    std::wstring key = fam + L"|" + std::to_wstring(g_cfg.clockWeight) + (g_cfg.clockItalic ? L"i|" : L"|") + txt;
    if (!geo || key != geoKey) {
        if (geo) { geo->Release(); geo = nullptr; }
        geoKey = key;
        LOGFONTW lf = {}; lf.lfHeight = -100; lf.lfWeight = g_cfg.clockWeight; lf.lfItalic = g_cfg.clockItalic; lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfQuality = ANTIALIASED_QUALITY; wcsncpy(lf.lfFaceName, fam.c_str(), LF_FACESIZE - 1);
        HFONT hf = CreateFontIndirectW(&lf);
        HDC dc = CreateCompatibleDC(nullptr);
        HGDIOBJ old = SelectObject(dc, hf);
        IDWriteGdiInterop* gi = nullptr; IDWriteFontFace* face = nullptr;
        if (IDWriteFontCollection* bc = fonts::Has(fam.c_str()) ? fonts::Collection() : nullptr) { // fontes que vêm no .exe (Inter): o GDI não as conhece
            UINT32 fi = 0; BOOL ex = FALSE; IDWriteFontFamily* ff = nullptr; IDWriteFont* f = nullptr;
            if (SUCCEEDED(bc->FindFamilyName(fam.c_str(), &fi, &ex)) && ex && SUCCEEDED(bc->GetFontFamily(fi, &ff)) &&
                SUCCEEDED(ff->GetFirstMatchingFont((DWRITE_FONT_WEIGHT)g_cfg.clockWeight, DWRITE_FONT_STRETCH_NORMAL, g_cfg.clockItalic ? DWRITE_FONT_STYLE_ITALIC : DWRITE_FONT_STYLE_NORMAL, &f)))
                f->CreateFontFace(&face);
            if (f) f->Release(); if (ff) ff->Release();
        }
        if (face || (SUCCEEDED(g_dw->GetGdiInterop(&gi)) && SUCCEEDED(gi->CreateFontFaceFromHdc(dc, &face)))) {
            UINT32 n = (UINT32)wcslen(txt); UINT32 cps[8]; UINT16 idx[8]; FLOAT adv[8]; DWRITE_GLYPH_METRICS gm[8];
            for (UINT32 i = 0; i < n; ++i) cps[i] = txt[i];
            DWRITE_FONT_METRICS fm; face->GetMetrics(&fm);
            ID2D1GeometrySink* sk = nullptr;
            if (SUCCEEDED(face->GetGlyphIndices(cps, n, idx)) && SUCCEEDED(face->GetDesignGlyphMetrics(idx, n, gm, FALSE)) &&
                SUCCEEDED(g_d2d->CreatePathGeometry(&geo)) && SUCCEEDED(geo->Open(&sk))) {
                for (UINT32 i = 0; i < n; ++i) adv[i] = gm[i].advanceWidth * 100.0f / fm.designUnitsPerEm;
                face->GetGlyphRunOutline(100, idx, adv, nullptr, n, FALSE, FALSE, sk);
                sk->Close();
            }
            if (sk) sk->Release();
        }
        if (face) face->Release(); if (gi) gi->Release();
        SelectObject(dc, old); DeleteDC(dc); DeleteObject(hf);
        if (geo && FAILED(geo->GetBounds(nullptr, &gb))) { geo->Release(); geo = nullptr; }
    }
    if (!geo || gb.right - gb.left < 1) return;
    float bw = gb.right - gb.left, bh = gb.bottom - gb.top;
    float target = mw * std::max(1, std::min(100, g_cfg.clockSize)) / 100.0f;
    float k = std::min(target / bw, mh * 0.9f / bh);
    float tx = mx + mw / 2 - (gb.left + gb.right) / 2 * k, ty = my + mh / 2 - (gb.top + gb.bottom) / 2 * k;
    ID2D1TransformedGeometry* lay = nullptr;
    if (FAILED(g_d2d->CreateTransformedGeometry(geo, D2D1::Matrix3x2F::Scale(k, k) * D2D1::Matrix3x2F::Translation(tx, ty), &lay))) return;
    struct { float top, height; } m = {0, bh * k};
    float y = ty + gb.top * k;
    float op = std::max(0.05f, std::min(1.0f, g_cfg.clockOpacity));
    if (g_cfg.clockGlass) { // vidro: o papel de parede desfocado preenche os números, com um véu claro por cima
        MakeBlur();
        if (g_blur) {
            ID2D1BitmapBrush* bb = nullptr;
            if (SUCCEEDED(g_rt->CreateBitmapBrush(g_blur, D2D1::BitmapBrushProperties(D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_CLAMP, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR), &bb))) {
                bb->SetTransform(D2D1::Matrix3x2F::Scale(16, 16));
                g_rt->FillGeometry(lay, bb);
                bb->Release();
            }
        }
        ID2D1SolidColorBrush* veil = nullptr;
        if (SUCCEEDED(g_rt->CreateSolidColorBrush(D2D1::ColorF(1, 1, 1, 0.18f * op + 0.04f), &veil))) { g_rt->FillGeometry(lay, veil); veil->Release(); }
    } else {
        int n = std::max(1, std::min(3, g_cfg.clockCount));
        auto col = [&](int i) { UINT c = g_cfg.clockColors[i]; return D2D1::ColorF(((c >> 16) & 255) / 255.0f, ((c >> 8) & 255) / 255.0f, (c & 255) / 255.0f, op); };
        if (n == 1) {
            ID2D1SolidColorBrush* b = nullptr;
            if (SUCCEEDED(g_rt->CreateSolidColorBrush(col(0), &b))) { g_rt->FillGeometry(lay, b); b->Release(); }
        } else { // degradê sempre de cima para baixo (90°)
            D2D1_GRADIENT_STOP st[3];
            for (int i = 0; i < n; ++i) st[i] = {(float)i / (n - 1), col(i)};
            ID2D1GradientStopCollection* sc = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
            float top = y + m.top, bottom = y + m.top + m.height;
            if (SUCCEEDED(g_rt->CreateGradientStopCollection(st, (UINT32)n, &sc)) &&
                SUCCEEDED(g_rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(D2D1::Point2F(0, top), D2D1::Point2F(0, bottom)), sc, &lb)))
                g_rt->FillGeometry(lay, lb);
            if (lb) lb->Release(); if (sc) sc->Release();
        }
    }
    lay->Release();
}

// ---------- The_Eye ----------
// Campo procedural (núcleo oval, fenda vertical, coroa de chamas com ruído subindo) amostrado numa grade
// e desenhado em pontos com dithering ordenado (Bayer 4x4) em tons de fogo. A íris e a fenda seguem o cursor.
inline std::vector<uint32_t> g_eyePix;
inline int g_eyeSize = 0;
inline float g_lookX = 0, g_lookY = 0, g_lastEyeT = 0;
inline float EyeHash(int x, int y) {
    uint32_t h = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u;
    h = (h ^ (h >> 13)) * 1274126177u; h ^= h >> 16;
    return (h & 0xFFFF) / 65535.0f;
}
inline float EyeNoise(float x, float y) {
    int ix = (int)floorf(x), iy = (int)floorf(y); float fx = x - ix, fy = y - iy;
    fx = fx * fx * (3 - 2 * fx); fy = fy * fy * (3 - 2 * fy);
    float a = EyeHash(ix, iy), b = EyeHash(ix + 1, iy), c = EyeHash(ix, iy + 1), d = EyeHash(ix + 1, iy + 1);
    return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
}
inline float EyeFbm(float x, float y) { return EyeNoise(x, y) * 0.55f + EyeNoise(x * 2.1f, y * 2.1f) * 0.3f + EyeNoise(x * 4.3f, y * 4.3f) * 0.15f; }
// brilho (0..1) do olho no ponto (x, y), em unidades do raio do núcleo; (lx, ly) = olhar (-1..1)
inline float EyeField(float x, float y, float t, float lx, float ly, float ang, float ft) {
    float r = sqrtf(x * x + y * y), cs = r > 0 ? x / r : 1, sn = r > 0 ? y / r : 0; // ângulo sem emenda (cos, sen)
    float v = 0;
    if (r < 1.0f) {
        // íris: veios escuros girando devagar, deslocados na direção do olhar
        float ix = x - lx * 0.18f, iy = y - ly * 0.14f, ir = sqrtf(ix * ix + iy * iy) + 1e-4f;
        float streak = EyeFbm(ix / ir * 3.0f + ir * 1.5f + t * 0.15f, iy / ir * 3.0f - ir * 2.5f + 7);
        v = 0.22f + 0.15f * ang + 0.5f * streak + 0.45f * powf(r, 4.0f); // centro vermelho, borda amarela; bravo = mais quente
        // fenda: largura afina até a ponta, acompanha o olhar
        float sx = (x - lx * 0.32f) / (0.085f * (1.0f - 0.5f * ang)), sy = (y - ly * 0.22f) / 0.8f;
        float w = 1.0f - fabsf(sy) * fabsf(sy);
        if (w > 0 && fabsf(sx) < w) v = 0.0f;
        else if (w > -0.1f && fabsf(sx) < w + 1.4f) v = std::max(v, 0.97f - (fabsf(sx) - w) * 0.35f); // brilho na beira
    }
    if (r > 0.85f) { // chamas: línguas pontudas, comprimento por ângulo, ruído subindo para fora
        float lenN = EyeFbm(cs * 2.2f + 5 + ft * 0.35f, sn * 2.2f + 5);
        float spike = EyeFbm(cs * 7.0f + 11, sn * 7.0f - ft * 0.9f);
        float len = (0.18f + 0.75f * lenN * lenN + 0.35f * spike * spike) * (1.0f + 0.7f * ang);
        float d = (r - 0.92f) / len;
        float n = EyeFbm(cs * 5.0f + r * 3.0f - ft * 1.6f, sn * 5.0f + r * 3.0f - ft * 1.6f + 31);
        float f = (1.0f - d) * (0.45f + 0.85f * n);
        f = f > 0 ? powf(f, 0.8f) : 0;
        v = r < 1.0f ? std::max(v, f) : f;
    }
    return std::min(1.0f, std::max(0.0f, v));
}
inline uint32_t EyeColor(float v) { // vermelho escuro -> laranja -> amarelo -> quase branco
    struct S { float p; float r, g, b; } k[] = {{0, 0.45f, 0.03f, 0.0f}, {0.35f, 0.85f, 0.18f, 0.02f}, {0.65f, 1.0f, 0.55f, 0.05f}, {0.88f, 1.0f, 0.85f, 0.3f}, {1.0f, 1.0f, 0.97f, 0.8f}};
    int i = 0; while (i < 3 && v > k[i + 1].p) ++i;
    float u = std::min(1.0f, std::max(0.0f, (v - k[i].p) / (k[i + 1].p - k[i].p)));
    auto c = [&](float a, float b) { return (uint32_t)((a + (b - a) * u) * 255); };
    return 0xFF000000u | c(k[i].r, k[i + 1].r) << 16 | c(k[i].g, k[i + 1].g) << 8 | c(k[i].b, k[i + 1].b);
}
// Cenário do The_Eye, em unidades do raio do olho (x, y; y para baixo; olho em 0,0). Devolve o brilho (0..~0.35)
// e quanto o ponto é iluminado pelo olho (lit 0..1), que puxa a cor para o laranja.
inline float EyeScene(float x, float y, float sy, float ang, float* lit) { // sy: altura na tela (-1 topo, 1 base)
    float d2 = x * x + y * y;
    float glow = 1.0f / (1.0f + d2 * 0.18f) * (0.85f + 0.3f * ang); // luz do olho caindo com a distância
    *lit = 0;
    auto inEll = [](float x, float y, float cy, float rx, float ry) { float a = x / rx, b = (y - cy) / ry; return a * a + b * b < 1; };
    // chifres em meia-lua: dentro da elipse de fora e fora da de dentro, pontas afinando para cima
    if (y > -1.95f && inEll(x, y, -0.1f, 1.62f, 2.0f) && !inEll(x, y, -0.62f, 1.2f, 2.0f)) {
        float face = std::max(0.0f, -(x * x + y * y) / 9.0f + 1.0f); // mais perto do olho, mais luz na face
        *lit = std::min(1.0f, 0.25f + 0.75f * face * glow);
        return 0.03f + 0.22f * face * glow;
    }
    // torre: começa embaixo do berço dos chifres e alarga até o chão, com nervuras verticais
    if (y > 1.55f) {
        float hw = 0.78f + 0.10f * (y - 1.55f);
        // ameias e pontas no topo
        float spikes = 0;
        for (float sx : {-1.45f, -1.15f, 1.15f, 1.45f}) { float dx = fabsf(x - sx); if (dx < 0.07f && y > 1.55f - (0.07f - dx) * 4.5f) spikes = 1; }
        if (fabsf(x) < hw || (spikes > 0 && fabsf(x) < 1.6f)) {
            float rib = 0.5f + 0.5f * cosf(x * 22.0f);
            *lit = 0.5f * glow;
            return 0.004f + 0.01f * rib + 0.05f * glow * std::max(0.0f, 1.0f - (y - 1.55f) * 0.6f);
        }
        if (fabsf(x) < 1.75f && y < 1.9f) { *lit = 0.6f * glow; return 0.01f + 0.06f * glow; } // plataforma
    }
    // horizonte com montanhas, chão escuro, céu de nuvens com halo vermelho perto do olho
    float hz = 0.42f + 0.08f * EyeFbm(x * 0.9f + 40, 3.0f) - 0.07f * EyeFbm(x * 2.5f + 9, 1.0f);
    if (sy > hz) {
        float g = 0.008f + 0.02f * EyeFbm(x * 1.6f + 3, sy * 9.0f);
        if (sy < hz + 0.035f) g += 0.03f;                       // borda clara do horizonte
        *lit = 0.15f * glow;
        return g;
    }
    float cloud = EyeFbm(x * 0.55f + 100, y * 1.1f + 50);
    *lit = std::min(1.0f, glow * 0.5f);
    return 0.01f + 0.06f * cloud * cloud + 0.02f * glow * cloud;
}
// Humor do olho: de vez em quando fica bravo (treme); raramente dá um susto (cresce, treme, olha os cantos,
// encara o meio e volta). Tempos em segundos desde que a camada ligou.
inline int g_eyeMode = 0;               // 0 calmo, 1 bravo, 2 susto
inline float g_eyeEvt = 0, g_eyeNext = -1, g_eyeFt = 0;
inline float EyeSmooth(float a, float b, float x) { x = std::min(1.0f, std::max(0.0f, (x - a) / (b - a))); return x * x * (3 - 2 * x); }
inline void DrawEye(float elapsedMs) {
    POINT pt = {}; MONITORINFO mi = {sizeof(mi)};
    if (!GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mi)) return;
    RECT m = mi.rcMonitor;
    int W = (m.right - m.left) & ~1, H = (m.bottom - m.top) & ~1;
    if (W < 64 || H < 64) return;
    float mw = (float)W, mh = (float)H;
    ID2D1SolidColorBrush* bk = nullptr; // fundo preto no monitor principal (os outros mantêm o papel de parede)
    if (SUCCEEDED(g_rt->CreateSolidColorBrush(D2D1::ColorF(0x0A / 255.f, 0x05 / 255.f, 0x05 / 255.f), &bk))) {
        g_rt->FillRectangle(D2D1::RectF((float)(m.left - g_area.left), (float)(m.top - g_area.top), (float)(m.right - g_area.left), (float)(m.bottom - g_area.top)), bk);
        bk->Release();
    }
    float t = elapsedMs / 1000.0f;
    float dt = std::min(0.2f, std::max(0.0f, t - g_lastEyeT)); g_lastEyeT = t;
    auto rnd = [] { return (Rand() % 10000) / 10000.0f; };
    if (g_eyeNext < 0) g_eyeNext = t + 20 + rnd() * 40;
    if (g_eyeMode == 0 && t >= g_eyeNext) { g_eyeMode = rnd() < 0.15f ? 2 : 1; g_eyeEvt = t; }
    float u = t - g_eyeEvt, ang = 0, scale = 1, shake = 0, lookK = 4.0f;
    bool lookOverride = false; float ox = 0, oy = 0;
    if (g_eyeMode == 1) {
        ang = EyeSmooth(0, 0.3f, u) * (1 - EyeSmooth(2.0f, 2.6f, u)); shake = ang * 0.012f;
        if (u > 2.6f) g_eyeMode = 0;
    } else if (g_eyeMode == 2) {
        float grow = EyeSmooth(0, 0.35f, u) * (1 - EyeSmooth(4.6f, 5.6f, u));
        scale = 1 + 1.2f * grow;
        ang = std::max(EyeSmooth(0, 0.2f, u) * (1 - EyeSmooth(1.2f, 3.0f, u)), 0.4f * grow);
        shake = EyeSmooth(0, 0.2f, u) * (1 - EyeSmooth(0.9f, 1.6f, u)) * 0.03f;
        if (u > 0.5f && u < 3.0f) { // olha os quatro cantos, rápido
            static const float cx4[4] = {-1, 1, 1, -1}, cy4[4] = {-1, -1, 1, 1};
            int i = (int)((u - 0.5f) / 0.62f) & 3; ox = cx4[i]; oy = cy4[i]; lookOverride = true; lookK = 14;
        } else if (u >= 3.0f && u < 4.8f) { lookOverride = true; lookK = 8; } // encara o meio
        if (u > 5.6f) g_eyeMode = 0;
    }
    if (g_eyeMode == 0 && u > 0 && g_eyeNext <= t) g_eyeNext = t + 45 + rnd() * 105; // próximo evento: 45 s a 2,5 min
    g_eyeFt += dt * (1 + 1.8f * ang); // o fogo acelera quando está bravo
    float sx = shake * mw * (rnd() * 2 - 1), sy = shake * mh * (rnd() * 2 - 1);
    float cx = m.left + mw / 2 + sinf(t * 0.37f) * mw * 0.006f + sx, cy = m.top + mh / 2 + sinf(t * 0.29f + 1) * mh * 0.008f + sy; // oscila sem sair do centro
    // olhar: segue o cursor com suavização; o mouse longe satura em 1
    GetCursorPos(&pt);
    float tx = (pt.x - cx) / (mw * 0.45f), ty = (pt.y - cy) / (mh * 0.45f), tl = sqrtf(tx * tx + ty * ty);
    if (tl > 1) { tx /= tl; ty /= tl; }
    if (lookOverride) { tx = ox; ty = oy; }
    float k = 1.0f - expf(-dt * lookK);
    g_lookX += (tx - g_lookX) * k; g_lookY += (ty - g_lookY) * k;
    // o quadro cobre o monitor inteiro: o olho pode crescer no susto sem cortar as chamas
    if (W * H != g_eyeSize || !g_eyeBmp) {
        if (g_eyeBmp) { g_eyeBmp->Release(); g_eyeBmp = nullptr; }
        g_eyeSize = W * H; g_eyePix.assign((size_t)W * H, 0);
        if (FAILED(g_rt->CreateBitmap(D2D1::SizeU(W, H), D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE)), &g_eyeBmp))) return;
    }
    std::fill(g_eyePix.begin(), g_eyePix.end(), 0xFF0A0505u);
    static const float bayer[16] = {0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5};
    int cell = g_cfg.eyeCoarse ? 10 : 5;
    float R = std::min(mw, mh) * 0.92f * 0.27f * (g_cfg.eyeSize / 100.0f) * scale * (1.0f + 0.015f * sinf(t * 1.3f)); // raio do núcleo
    float reach = R * 1.95f;  // além disso não há chama
    float R0 = std::min(mw, mh) * 0.92f * 0.27f * (g_cfg.eyeSize / 100.0f); // o cenário não cresce com o susto
    bool scene = g_cfg.eyeScene;
    int nx = W / cell, ny = H / cell;
    for (int gy = 0; gy < ny; ++gy) {
        float py = (gy + 0.5f) * cell - mh / 2;
        if (!scene && fabsf(py) > reach) continue;
        for (int gx = 0; gx < nx; ++gx) {
            float px = (gx + 0.5f) * cell - mw / 2;
            bool inEye = px * px + py * py <= reach * reach;
            if (!scene && !inEye) continue;
            float v = inEye ? EyeField(px / R, py / R, t, g_lookX, g_lookY, ang, g_eyeFt) : 0;
            uint32_t col;
            if (v >= 0.03f) col = EyeColor(v);
            else if (scene) { // cenário em cinza; a luz do olho puxa para o laranja
                float lit, U = R0 * 1.35f; v = EyeScene(px / U, py / U, py / (mh / 2), ang, &lit);
                float gr = 0.14f + v, rr = gr + (0.55f - gr) * lit * 0.8f, gg = gr + (0.22f - gr) * lit * 0.8f, bb = gr * (1 - lit * 0.85f);
                col = 0xFF000000u | (uint32_t)(std::min(1.0f, rr) * 255) << 16 | (uint32_t)(std::min(1.0f, gg) * 255) << 8 | (uint32_t)(std::max(0.0f, bb) * 255);
                if (v < 0.03f) continue;
            } else continue;
            float rad;
            if (g_cfg.eyeCoarse) { // halftone: o tamanho do ponto acompanha o brilho
                rad = cell * 0.5f * sqrtf(v);
                if (rad < 1.0f) continue;
            } else {               // dithering ordenado: ponto aceso ou apagado
                if (v * 1.15f <= (bayer[(gy & 3) * 4 + (gx & 3)] + 0.5f) / 16.0f) continue;
                rad = cell * 0.38f;
            }
            int ox0 = gx * cell, oy0 = gy * cell; float c0 = cell / 2.0f, r2 = rad * rad;
            for (int yy = 0; yy < cell; ++yy)
                for (int xx = 0; xx < cell; ++xx) {
                    float dx = xx + 0.5f - c0, dy = yy + 0.5f - c0;
                    if (dx * dx + dy * dy <= r2) g_eyePix[(size_t)(oy0 + yy) * W + ox0 + xx] = col;
                }
        }
    }
    g_eyeBmp->CopyFromMemory(nullptr, g_eyePix.data(), W * 4);
    float x = cx - mw / 2 - g_area.left, y = cy - mh / 2 - g_area.top;
    g_rt->PushAxisAlignedClip(D2D1::RectF((float)(m.left - g_area.left), (float)(m.top - g_area.top), (float)(m.right - g_area.left), (float)(m.bottom - g_area.top)), D2D1_ANTIALIAS_MODE_ALIASED);
    g_rt->DrawBitmap(g_eyeBmp, D2D1::RectF(x, y, x + mw, y + mh), 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
    g_rt->PopAxisAlignedClip();
}

// Desenha um quadro: papel de parede (em cada monitor, preenchendo) e a chuva por cima.
inline void DrawFrame() {
    if (!g_running || !g_rainWnd) return;
    if (!g_rt) {
        RECT rc; GetClientRect(g_rainWnd, &rc);
        D2D1_RENDER_TARGET_PROPERTIES props = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), 96, 96);
        if (FAILED(g_d2d->CreateHwndRenderTarget(props, D2D1::HwndRenderTargetProperties(g_rainWnd, D2D1::SizeU(rc.right, rc.bottom)), &g_rt))) return;
        g_rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        LoadWallpaper();
    }
    LARGE_INTEGER now; QueryPerformanceCounter(&now);
    float elapsedMs = (float)((now.QuadPart - g_startTime.QuadPart) * 1000.0 / g_freq.QuadPart);
    float cycleProgress = fmodf(elapsedMs, (float)g_cfg.cycleMs) / g_cfg.cycleMs; // loop perfeito

    ++g_frames;
    g_rt->BeginDraw();
    COLORREF bg = GetSysColor(COLOR_DESKTOP);
    g_rt->Clear(D2D1::ColorF(GetRValue(bg) / 255.f, GetGValue(bg) / 255.f, GetBValue(bg) / 255.f));
    if (g_wall) { // "preencher" em cada monitor, como o Windows faz por padrão
        D2D1_SIZE_F ws = g_wall->GetSize();
        EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR, HDC, LPRECT m, LPARAM lp) -> BOOL {
            D2D1_SIZE_F ws = *(D2D1_SIZE_F*)lp;
            float mw = (float)(m->right - m->left), mh = (float)(m->bottom - m->top);
            float k = std::max(mw / ws.width, mh / ws.height), w = ws.width * k, h = ws.height * k;
            float x = m->left - g_area.left + (mw - w) / 2, y = m->top - g_area.top + (mh - h) / 2;
            g_rt->PushAxisAlignedClip(D2D1::RectF((float)(m->left - g_area.left), (float)(m->top - g_area.top), (float)(m->right - g_area.left), (float)(m->bottom - g_area.top)), D2D1_ANTIALIAS_MODE_ALIASED);
            g_rt->DrawBitmap(g_wall, D2D1::RectF(x, y, x + w, y + h), 1.0f, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            g_rt->PopAxisAlignedClip();
            return TRUE;
        }, (LPARAM)&ws);
    }
    if (g_cfg.eye) DrawEye(elapsedMs); // LiveWallpaper The_Eye: por baixo do relógio
    if (g_cfg.clock) DrawClock(); // WallClock: camada de baixo
    float r = ((g_cfg.color >> 16) & 0xFF) / 255.0f, g = ((g_cfg.color >> 8) & 0xFF) / 255.0f, b = (g_cfg.color & 0xFF) / 255.0f;
    ID2D1SolidColorBrush* brush = nullptr; ID2D1SolidColorBrush* head = nullptr;
    if (g_cfg.enabled) { // chuva: camada do meio
    g_rt->CreateSolidColorBrush(D2D1::ColorF(r, g, b), &brush);
    g_rt->CreateSolidColorBrush(D2D1::ColorF(r + (1 - r) * 0.85f, g + (1 - g) * 0.85f, b + (1 - b) * 0.85f), &head); // cabeça quase branca: aparece até com a cor grafite
    int frame = (int)(elapsedMs / (1000.0f / std::max(1, g_cfg.fps)));
    for (int col = 0; brush && head && col < g_cols; ++col) {
        float x = col * g_charW;
        int length = g_colLengths[col];
        float headPos = fmodf(cycleProgress * (g_rows + length) * g_colSpeeds[col] * 2 + g_colOffsets[col], (float)g_rows + length);
        int headRow = (int)headPos;
        int headN = std::max(1, (int)(length * g_cfg.headRatio));
        for (int i = 0; i < length; ++i) {
            int row = headRow - i;
            if (row < 0 || row >= g_rows) continue;
            float alpha = i < headN ? std::min(1.0f, g_cfg.opacity * 3.0f) : (1.0f - (float)i / length) * g_cfg.opacity;
            if (alpha < 0.004f) continue;
            uint32_t cs = (col * 73856093u) ^ (row * 19349663u) ^ ((uint32_t)(frame / 6) * 83492791u);
            cs ^= cs << 13; cs ^= cs >> 17; cs ^= cs << 5;
            wchar_t wc = (wchar_t)g_chars[cs % g_chars.size()];
            ID2D1SolidColorBrush* br = i < headN ? head : brush;
            br->SetOpacity(alpha);
            g_rt->DrawTextW(&wc, 1, g_font, D2D1::RectF(x, row * g_charH, x + g_charW, (row + 1) * g_charH), br);
        }
    }
    }
    if (brush) brush->Release(); if (head) head->Release();
    HRESULT hr = g_rt->EndDraw();
    if (hr == D2DERR_RECREATE_TARGET) { ReleaseWall(); g_rt->Release(); g_rt = nullptr; }
    else if (FAILED(hr)) DIAG_HR("chuva: desenho falhou", hr);
}

// Cria a janela da chuva na camada do papel de parede (atrás dos ícones).
inline bool CreateRainWindow() {
    g_workerW = FindWallpaperParent(&g_insertAfter);
    if (!g_workerW) { diag::Note("chuva", "camada do papel de parede não encontrada"); return false; }
    RECT rc; GetClientRect(g_workerW, &rc);
    g_area = {GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), 0, 0};
    int w = rc.right - rc.left, h = rc.bottom - rc.top;
    if (w <= 0 || h <= 0) { w = GetSystemMetrics(SM_CXVIRTUALSCREEN); h = GetSystemMetrics(SM_CYVIRTUALSCREEN); }

    static bool registered = false;
    if (!registered) {
        WNDCLASSEXW wc = {sizeof(wc)};
        wc.lpfnWndProc = [](HWND hw, UINT msg, WPARAM wp, LPARAM lp) -> LRESULT {
            switch (msg) {
            case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(hw, &ps); EndPaint(hw, &ps); DrawFrame(); return 0; }
            case WM_ERASEBKGND: return 1;
            case WM_TIMER: if (!ShouldPause()) DrawFrame(); return 0;
            case WM_SETTINGCHANGE: if (wp == SPI_SETDESKWALLPAPER && g_rt) LoadWallpaper(); DrawFrame(); return 0; // LoadWallpaper também descarta o desfoque
            case WM_DISPLAYCHANGE: case WM_SIZE:
                ReleaseWall();
                if (g_rt) { g_rt->Release(); g_rt = nullptr; }
                return 0;
            }
            return DefWindowProcW(hw, msg, wp, lp);
        };
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"VizuRain";
        RegisterClassExW(&wc);
        registered = true;
    }
    // Filha comum (sem camadas): desenhamos o papel de parede e a chuva por cima, opaco.
    // No 24H2 o Progman é composto pelo DWM sem bitmap próprio: uma filha comum fica invisível ali.
    // Filha "em camadas" com opacidade total (Windows 8+, o manifesto declara Windows 10) aparece e o Direct2D desenha nela.
    DWORD ex = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | (g_insertAfter ? WS_EX_LAYERED : 0);
    g_rainWnd = CreateWindowExW(ex, L"VizuRain", L"", WS_CHILD | WS_VISIBLE | WS_DISABLED,
                                0, 0, w, h, g_workerW, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!g_rainWnd) { diag::Note("chuva", "CreateWindow", HRESULT_FROM_WIN32(GetLastError())); return false; }
    if (ex & WS_EX_LAYERED) SetLayeredWindowAttributes(g_rainWnd, 0, 255, LWA_ALPHA);
    if (g_insertAfter) SetWindowPos(g_rainWnd, g_insertAfter, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // logo abaixo dos ícones

    if (!g_font && FAILED(g_dw->CreateTextFormat(L"Consolas", nullptr, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                                                 DWRITE_FONT_STRETCH_NORMAL, 16.0f, L"en-us", &g_font))) return false;
    g_font->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    g_font->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    g_charW = 12; g_charH = 18;
    IDWriteTextLayout* layout = nullptr; DWRITE_TEXT_METRICS tm;
    if (SUCCEEDED(g_dw->CreateTextLayout(L"\x30A2", 1, g_font, 100, 100, &layout))) {
        if (SUCCEEDED(layout->GetMetrics(&tm)) && tm.width > 2 && tm.height > 2) { g_charW = tm.width + 2; g_charH = tm.height; }
        layout->Release();
    }
    g_cols = (int)(w / g_charW) + 1;
    g_rows = (int)(h / g_charH) + 1;
    g_colSpeeds.assign(g_cols, 0); g_colOffsets.assign(g_cols, 0); g_colLengths.assign(g_cols, 0);
    g_seed = 0xC0FFEE ^ (w * 31) ^ (h * 17) ^ (g_cfg.cycleMs / 1000);
    for (int i = 0; i < g_cols; ++i) {
        g_colSpeeds[i] = 0.5f + (Rand() % 1000) / 2000.0f;
        g_colOffsets[i] = (float)(Rand() % (unsigned)(g_rows + 1));
        g_colLengths[i] = 5 + (int)(Rand() % (unsigned)std::max(1, g_rows / 3));
    }
    QueryPerformanceFrequency(&g_freq);
    QueryPerformanceCounter(&g_startTime);
    g_eyeMode = 0; g_eyeNext = -1; g_lastEyeT = 0; // o relógio recomeça: o humor do olho também
    g_running = true;
    g_timerId = SetTimer(g_rainWnd, 1, g_cfg.enabled ? 1000 / std::max(1, g_cfg.fps) : g_cfg.eye ? 1000 / 24 : 1000, nullptr); // só o relógio: 1 quadro por segundo
    DrawFrame();
    diag::Log("chuva: ligada (" + std::string(g_insertAfter ? "Progman/24H2" : "WorkerW") + ")");
    return true;
}

// Timer callback - chamado pelo WM_TIMER
inline void OnTimer() {
    if (ShouldPause()) return;
    DrawFrame();
}

// Inicializa factories D2D/DWrite (chamado uma vez no wWinMain)
inline void InitFactories(ID2D1Factory* d2d, IDWriteFactory* dw) {
    g_d2d = d2d;
    g_dw = dw;
}

// Inicia chuva
inline bool Start() {
    if (g_running) return true;
    if (!g_d2d || !g_dw) return false;

    InitCharset();
    return CreateRainWindow();
}

// Para chuva
inline void Stop() {
    if (!g_running) return;
    g_running = false;
    if (g_timerId) { KillTimer(g_rainWnd, g_timerId); g_timerId = 0; }
    if (g_rainWnd) { DestroyWindow(g_rainWnd); g_rainWnd = nullptr; }
    ReleaseWall();
    if (g_rt) { g_rt->Release(); g_rt = nullptr; }
    if (g_font) { g_font->Release(); g_font = nullptr; }
    g_workerW = nullptr;
}

// Atualiza configuração (chamado quando usuário muda settings)
inline void UpdateConfig(const Config& cfg) {
    bool wasRunning = g_running;
    g_cfg = cfg;
    if (wasRunning) {
        Stop();
        Start();
    }
}

// Roda com a chuva ou o WallClock ligado, em qualquer tema (WallEngine, v19.8).
inline bool ShouldRun(int currentTheme) {
    return g_cfg.enabled || g_cfg.clock || g_cfg.eye;
}

} // namespace rain