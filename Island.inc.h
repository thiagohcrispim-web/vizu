// Island.inc.h - ilha no topo da tela. Fechada: hora e data ou a atividade ao vivo (foco, compromisso ou música).
// Aberta (IslandOpen.inc.h): as abas Início, Música, Agenda, Arquivos e IA. Um arquivo arrastado até ela abre as áreas Guardar e Converter (IslandFiles.inc.h).
// Protótipo aprovado: docs/design/prototipo/Configuracoes-e-Ilha.html.
// Incluído no Widgets.inc.h depois do MusicUi.inc.h (usa MusicPick, MusicCover e WidgetPresent).
//
// Registro: Island (0/1), IslandForm (0 Notch, 1 Pílula), IslandSize (80 a 120), IslandLive (0/1), IslandOpen (0 ao clicar, 1 ao passar o cursor), IslandDrop (0/1).
// São duas janelas: a de baixo só tem a sombra e deixa o clique passar; a de cima tem a ilha.
// Tempos: 1 = a cada segundo, 2 = animação, 3 = abrir ao passar o cursor, 4 = fechar ao sair, 5 = resposta do player.

enum { kIsNone, kIsClock, kIsFocus, kIsEvent, kIsMusic };
// Valor que caminha até o alvo; mudar o alvo no meio continua de onde estava.
struct IsTween {
    enum { Linear, Out, Spring };
    float from = 0, to = 0, cur = 0, dur = 0, delay = 0; double t0 = 0; int curve = 0; bool set = false;
    float Get(float target, double now, float d, int c, float wait, bool* busy);
};
struct IsHit { D2D1_RECT_F r; int id; };
struct Island {
    HWND wnd = nullptr, shadow = nullptr;
    ui::Anim an;
    int kind = kIsNone;             // o que está na tela
    double kindT0 = 0;              // quando trocou (o conteúdo novo entra esmaecendo)
    std::wstring drawn;             // assinatura do último desenho: igual = não redesenha
    std::wstring shadowDrawn;
    ULONGLONG playedAt = 0;         // última vez que a música estava tocando
    bool hidden = false;            // programa em tela cheia
    // aberta
    bool open = false;
    double openT0 = 0, tabT0 = -1e9;
    int tab = 0, tabFrom = 0, day = 0; // day: 0 = segunda desta semana
    int hot = 0, press = 0, focus = 0; // ids de IslandOpen.inc.h (0 = nada); focus só pelo teclado
    std::vector<IsHit> hits;
    IsTween w, h, rad, lensX, lensW;
    IsTween lay[3];                 // opacidade de cada camada: 0 fechada, 1 aberta, 2 recebendo arquivo
    POINT pressAt = {};
    IDropTarget* drop = nullptr;
    HWND before = nullptr;          // janela que estava na frente ao abrir
    bool menu = false;
};
static Island g_is;

static bool IslandOn() { return !g_lite && ReadDword(L"Island", 0) != 0; }
static bool IslandLive() { return ReadDword(L"IslandLive", 1) != 0; }
static int IslandSize() { return (int)max(80ul, min(120ul, (unsigned long)ReadDword(L"IslandSize", 100))); }
static bool IslandPill() { return ReadDword(L"IslandForm", 0) == 1; }
static bool IslandOnMonitor(HMONITOR m) { return g_is.wnd && m == MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY); }

// O motor de música serve ao widget e à ilha: fica ligado enquanto um dos dois precisar.
static void MusicSync() {
    if (g_wd[kWMusic].wnd || (g_is.wnd && (g_is.open || IslandLive()))) g_music.Start();
    else g_music.Stop();
}

// Contorno da ilha. Notch: colado na borda, com as curvas de encontro de 12 px. Pílula: solto da borda.
static ID2D1PathGeometry* IslandShape(ID2D1RenderTarget* rt, float l, float t, float r, float b, float rad, float ear) {
    ID2D1Factory* f = nullptr; rt->GetFactory(&f);
    if (!f) return nullptr;
    ID2D1PathGeometry* g = nullptr; ID2D1GeometrySink* k = nullptr;
    // Quarto de volta em Bézier: sai de `from` na direção de `via` (o canto) e chega em `to`.
    auto arc = [&](float fx, float fy, float vx, float vy, float x, float y) {
        const float K = 0.5523f;
        k->AddBezier(D2D1::BezierSegment(D2D1::Point2F(fx + (vx - fx) * K, fy + (vy - fy) * K), D2D1::Point2F(x + (vx - x) * K, y + (vy - y) * K), D2D1::Point2F(x, y)));
    };
    if (SUCCEEDED(f->CreatePathGeometry(&g)) && SUCCEEDED(g->Open(&k))) {
        k->BeginFigure(D2D1::Point2F(l - ear, t), D2D1_FIGURE_BEGIN_FILLED);
        arc(l - ear, t, l, t, l, t + ear);
        k->AddLine(D2D1::Point2F(l, b - rad)); arc(l, b - rad, l, b, l + rad, b);
        k->AddLine(D2D1::Point2F(r - rad, b)); arc(r - rad, b, r, b, r, b - rad);
        k->AddLine(D2D1::Point2F(r, t + ear)); arc(r, t + ear, r, t, r + ear, t);
        k->EndFigure(D2D1_FIGURE_END_OPEN); // preenche fechado, mas o fio não passa pela borda da tela
        k->Close();
    }
    if (k) k->Release();
    f->Release();
    return g;
}

// Sombra direto nos pixels: distância até o contorno arredondado, desfoque de 22 px, 10 px para baixo.
static void IslandShadow(LONG px, LONG py, UINT Wt, UINT Ht, float w, float h, float top, float rad, float s) {
    const bool strong = g_theme.neon;
    wchar_t sig[140]; swprintf(sig, 140, L"%ld %ld %u %u %.1f %.1f %.1f %.1f %d", px, py, Wt, Ht, w, h, top, rad, (int)strong);
    if (g_is.shadowDrawn == sig) return;
    BYTE* bits = nullptr;
    HBITMAP bmp = fmt::CreateDib(Wt, Ht, &bits);
    if (!bmp) return;
    const float blur = 22 * s, cy = top + 10 * s + h / 2, peak = strong ? 140.0f : 70.0f;
    BYTE lut[257]; for (int i = 0; i <= 256; ++i) lut[i] = (BYTE)(peak * (0.5f + 0.5f * cosf(3.14159f * i / 256)) + 0.5f);
    for (UINT y = 0; y < Ht; ++y) {
        const float dy = fabsf(y + 0.5f - cy) - (h / 2 - rad);
        BYTE* row = bits + (size_t)y * Wt * 4;
        for (UINT x = 0; x < (Wt + 1) / 2; ++x) { // simétrica: calcula meia linha
            const float dx = w / 2 - (Wt / 2.0f - x - 0.5f), ex = rad - dx; // ex > 0: na faixa do canto
            const float out = ex > 0 && dy > 0 ? sqrtf(ex * ex + dy * dy) - rad : max(ex, dy) - rad;
            if (out >= blur) continue;
            const BYTE a = lut[(int)(max(0.0f, min(1.0f, (out + blur) / (2 * blur))) * 256)];
            row[x * 4 + 3] = a; row[(Wt - 1 - x) * 4 + 3] = a;
        }
    }
    Widget tmp; tmp.wnd = g_is.shadow;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
    g_is.shadowDrawn = sig;
}

// O recorte do desenho é reto: enquanto a ilha muda de tamanho, o conteúdo passaria pelos cantos redondos. Apara nos pixels.
static void IslandCorners(HBITMAP bmp, float l, float t, float r, float b, float rad, bool upper) {
    BITMAP m = {};
    if (!GetObjectW(bmp, sizeof(m), &m) || !m.bmBits) return;
    GdiFlush();
    const int n = (int)ceilf(rad) + 1;
    for (int c = upper ? 0 : 2; c < 4; ++c) { // 0 e 1: em cima; 2 e 3: embaixo
        const bool right = c & 1, low = c >= 2;
        const float ox = right ? r - rad : l + rad, oy = low ? b - rad : t + rad;
        const int x0 = (int)floorf(right ? ox : l), y0 = (int)floorf(low ? oy : t);
        for (int y = max(0, y0); y < min((int)m.bmHeight, y0 + n); ++y)
            for (int x = max(0, x0); x < min((int)m.bmWidth, x0 + n); ++x) {
                const float dx = right ? x + 0.5f - ox : ox - x - 0.5f, dy = low ? y + 0.5f - oy : oy - y - 0.5f;
                if (dx <= 0 || dy <= 0) continue;
                const float k = rad + 0.5f - sqrtf(dx * dx + dy * dy);
                if (k >= 1) continue;
                BYTE* p = (BYTE*)m.bmBits + (size_t)y * m.bmWidthBytes + x * 4;
                for (int i = 0; i < 4; ++i) p[i] = (BYTE)(p[i] * max(0.0f, k));
            }
    }
}

#include "IslandOpen.inc.h"

float IsTween::Get(float target, double now, float d, int c, float wait, bool* busy) {
    if (!set) { set = true; from = to = cur = target; dur = 0; return cur; }
    if (to != target) { from = cur; to = target; t0 = now; dur = d; curve = c; delay = wait; }
    const float k = dur > 0 ? (float)((now - t0 - delay) / dur) : 1;
    if (k >= 1) return cur = to;
    *busy = true;
    const float e = k <= 0 ? 0 : curve == Out ? IsOut(k) : curve == Spring ? IsBezier(0.3f, 1.25f, 0.4f, 1, k) : k;
    return cur = from + (to - from) * e;
}

// Abas, painel e engrenagem. cx = centro da ilha, W = largura aberta (px a 100 %).
static void IslandDrawOpen(IsDraw& d, float cx, float top, float W, const media::Player* pl, bool* busy) {
    Island& n = g_is;
    ui::Painter& p = d.p;
    const float s = d.s, x = cx - (W / 2 - 16) * s, R = cx + (W / 2 - 16) * s, all = d.a;
    const double now = n.an.now;
    const wchar_t* names[kIgCount] = {T(L"Início", L"Home", L"Inicio"), T(L"Música", L"Music", L"Música"), T(L"Agenda", L"Agenda", L"Agenda"), T(L"Arquivos", L"Files", L"Archivos"), T(L"IA", L"AI", L"IA")};
    // ao abrir, as abas e o painel descem 8 px, um depois do outro
    auto enter = [&](float wait) { float k = (float)((now - n.openT0 - wait) / 380); if (k < 1) *busy = true; return n.an.reduced ? 1.0f : IsOut(k); };
    float k = enter(90), y = top + (12 - 8 * (1 - k)) * s;
    d.a = all * k;
    // abas
    const bool names_ = W >= 600; // tela estreita: só os ícones
    float tx[kIgCount], tw[kIgCount], q = x;
    for (int i = 0; i < kIgCount; ++i) { tx[i] = q; tw[i] = (names_ ? 49 : 44) * s + (names_ ? p.Measure(names[i], 13, DWRITE_FONT_WEIGHT_MEDIUM) : 0); q += tw[i] + 2 * s; }
    const float ld = n.an.reduced || !n.open ? 0.0f : 380.0f;
    const float lx = n.lensX.Get((tx[n.tab] - x) / s, now, ld, IsTween::Spring, 0, busy) * s + x, lw = n.lensW.Get(tw[n.tab] / s, now, ld, IsTween::Spring, 0, busy) * s;
    D2D1_RECT_F lens = D2D1::RectF(lx, y + 2 * s, lx + lw, y + 36 * s);
    p.Neon(lens, 17 * s, 0.45f * d.a);
    p.Fill(lens, 17 * s, d.k(d.c.acc));
    for (int i = 0; i < kIgCount; ++i) {
        const bool sel = i == n.tab;
        D2D1_RECT_F r = D2D1::RectF(tx[i], y + 2 * s, tx[i] + tw[i], y + 36 * s);
        const float hv = d.hit(kIhTab0 + i, r), on = n.an.Get(900 + i, sel ? 1.0f : 0.0f, 140);
        if (!sel && hv > 0) p.Fill(r, 17 * s, d.k(d.c.card, hv));
        const D2D1_COLOR_F col = ui::Mix(ui::Mix(d.c.text2, d.c.text, hv), d.c.onAcc, on);
        d.icon(kIsIcon[i], r.left + (names_ ? 13 : 14) * s, y + 11 * s, 16, col);
        if (names_) d.text(names[i], r.left + 36 * s, y + 2 * s, tw[i] - 40 * s, 34, 13, col, sel);
        d.ring(kIhTab0 + i, r, 17 * s, 3.5f); // com folga: a aba escolhida já tem a cor do anel
    }
    D2D1_RECT_F g = D2D1::RectF(R - 32 * s, y + 3 * s, R, y + 35 * s);
    const float hv = d.hit(kIhGear, g);
    if (hv > 0) p.Fill(g, 16 * s, d.k(d.c.card2, hv));
    d.icon("M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0M12 2v3M12 19v3M4.93 4.93l2.12 2.12M16.95 16.95l2.12 2.12M2 12h3M19 12h3M4.93 19.07l2.12-2.12M16.95 7.05l2.12-2.12", g.left + 7.5f * s, g.top + 7.5f * s, 17, ui::Mix(d.c.text2, d.c.text, hv));
    d.ring(kIhGear, g, 16 * s);
    // painel: o antigo sai para um lado e o novo entra pelo outro
    k = enter(160); y = top + (62 - 8 * (1 - k)) * s;
    const float pw = R - x, t = (float)(now - n.tabT0);
    const int dir = n.tab > n.tabFrom ? 1 : -1;
    const float slide = n.an.reduced ? 0 : 28 * s * dir;
    const float ko = min(1.0f, t / (n.an.reduced ? 100 : 160)), kn = n.an.reduced ? min(1.0f, t / 150) : IsOut((t - 60) / 360);
    if (t < 420) *busy = true;
    if (ko < 1 && n.tabFrom != n.tab) { const bool lv = d.live; d.live = false; d.a = all * k * (1 - ko); IslandPanel(d, n.tabFrom, x - slide * ko, y, pw, pl); d.live = lv; }
    d.a = all * k * kn;
    IslandPanel(d, n.tab, x + slide * (1 - kn), y, pw, pl);
}

static void IslandRender(bool force) {
    Island& n = g_is;
    if (!n.wnd || n.hidden) return;
    n.an.Frame();
    // ---------- o que mostrar: foco, compromisso em até 15 min, música, compromisso na próxima hora, relógio ----------
    int kind = kIsClock;
    std::wstring mid, right;
    media::Snapshot snap;
    const media::Player* pl = nullptr;
    SYSTEMTIME now; GetLocalTime(&now);
    wchar_t b[64];
    if (IslandLive() || n.open || n.lay[1].cur > 0) { snap = g_music.Get(); pl = MusicPick(snap); }
    if (IslandLive()) {
        AgendaItem ev; LONGLONG mins = 0;
        const bool soon = g_clock.agendaOn && AgendaNext(&ev, &mins);
        if (pl && pl->playing()) n.playedAt = GetTickCount64();
        const bool music = pl && n.playedAt && GetTickCount64() - n.playedAt < 60000; // pausada: fica mais 1 minuto
        if (g_clock.on && g_clock.phase) {
            kind = kIsFocus;
            mid = g_clock.phase == 1 ? T(L"Foco", L"Focus", L"Foco") : T(L"Pausa", L"Break", L"Pausa");
            ULONGLONG left = (ClockLeft() + 999) / 1000;
            swprintf(b, 64, L"%llu:%02llu", left / 60, left % 60); right = b;
        } else if (soon && (mins <= 15 || !music)) {
            kind = kIsEvent; mid = ev.title;
            if (mins) { swprintf(b, 64, L"%lld min", mins); right = b; } else right = T(L"Agora", L"Now", L"Ahora");
        } else if (music) {
            kind = kIsMusic;
            mid = pl->title.empty() ? MusicAppName(pl->app) : pl->title;
        }
    }
    if (kind == kIsClock) {
        swprintf(b, 64, L"%02d:%02d", now.wHour, now.wMinute); mid = b;
        right = DayShort(now.wDayOfWeek) + L" " + std::to_wstring(now.wDay);
    }
    const bool playing = kind == kIsMusic && pl->playing();
    if (kind != n.kind) { n.kindT0 = n.kind == kIsNone ? -1e9 : n.an.now; n.kind = kind; }

    MONITORINFO mi = {sizeof(mi)};
    GetMonitorInfoW(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY), &mi);
    // ---------- medidas ----------
    const float s = GetDpiForWindow(n.wnd) / 96.0f * IslandSize() / 100.0f;
    const bool pill = IslandPill(), red = n.an.reduced;
    const float openW = min(640.0f, (mi.rcWork.right - mi.rcWork.left) / s - 40);
    bool moving = false;
    const int st = !g_isf.over.empty() ? 2 : n.open ? 1 : 0; // o que está na tela
    const bool big = st != 0;
    const float dropW = n.open ? openW : min(440.0f, openW), dropH = n.open ? 78 + IslandPanelH(n.tab, pl != nullptr) : 166.0f; // já aberta: não encolhe, senão o cursor ficaria de fora
    const float ds = red ? 0.0f : big ? 480.0f : 300.0f; const int cv_ = big ? IsTween::Spring : IsTween::Out;
    const float w = n.w.Get(st == 2 ? dropW : n.open ? openW : kind == kIsClock ? 184.0f : 272.0f, n.an.now, ds, cv_, 0, &moving) * s;
    const float h = n.h.Get(st == 2 ? dropH : n.open ? 78 + IslandPanelH(n.tab, pl != nullptr) : 34.0f, n.an.now, ds, cv_, 0, &moving) * s;
    const float rad = min(h / 2, n.rad.Get(big ? 30.0f : pill ? 17.0f : 15.0f, n.an.now, ds, IsTween::Out, 0, &moving) * s);
    float lay[3]; // a camada que sai esmaece em 120 ms; a que entra, em 240 ms, depois de 90
    for (int i = 0; i < 3; ++i) lay[i] = n.lay[i].Get(st == i ? 1.0f : 0.0f, n.an.now, red ? 150.0f : st == i ? 240.0f : 120.0f, IsTween::Linear, st == i && !red ? 90.0f : 0.0f, &moving);
    const float aLive = lay[0], aOpen = lay[1], aDrop = lay[2];
    const float in = aLive * (red ? min(1.0f, (float)((n.an.now - n.kindT0) / 150)) : max(0.0f, min(1.0f, (float)((n.an.now - n.kindT0 - 90) / 240))));
    if (!big && n.an.now - n.kindT0 < 330) moving = true;
    const bool closed = !big && aOpen <= 0 && aDrop <= 0;
    const bool bars = !red && (closed ? playing : n.tab == kIgMusic && pl && pl->playing()); // as barrinhas andam
    std::wstring sig = std::to_wstring(kind) + L"|" + mid + L"|" + right + L"|" + std::to_wstring((int)pill) + std::to_wstring((int)playing) + L"|" + std::to_wstring(s)
        + L"|" + std::to_wstring(mi.rcWork.left + mi.rcWork.right) + L"," + std::to_wstring(mi.rcWork.top) + L"|" + std::to_wstring((size_t)(pl ? pl->cover.get() : nullptr));
    if (!force && closed && !moving && !bars && sig == n.drawn) { KillTimer(n.wnd, 2); return; } // parada: só o relógio de 1 s
    n.drawn = moving || !closed ? L"" : sig;

    // ---------- desenho (a largura da janela é sempre par: o centro não treme durante a animação) ----------
    const float mx = 36 * s, top = pill ? 10 * s : 0;
    const UINT Wt = ((UINT)ceilf(w + 2 * mx) + 1) & ~1u, Ht = (UINT)ceilf(top + h + 34 * s);
    fmt::Canvas cv(Wt, Ht);
    if (!cv.rt) return;
    ID2D1RenderTarget* rt = cv.rt;
    rt->Clear(D2D1::ColorF(0, 0));
    rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    ui::Theme th = g_theme;
    ui::Tokens tk = ui::MakeTokens(th);
    ui::g_tokens = tk;
    ui::Painter p(rt, g_dw, th, tk, s);
    const IsColors col = IslandColors(th);
    const D2D1_COLOR_F bg = col.bg;
    const D2D1_COLOR_F edge = th.neon ? ui::Rgba(0xFFFFFF, 0.55f) : th.dark ? ui::Rgba(0xFFFFFF, 0.28f) : ui::Rgba(0x000000, 0.40f);
    const float l = (Wt - w) / 2, r = l + w, bot = top + h;
    if (pill) { D2D1_RECT_F q = D2D1::RectF(l, top, r, bot); p.Fill(q, rad, bg); p.Stroke(q, rad, edge, 0.8f * s); }
    else if (ID2D1PathGeometry* g = IslandShape(rt, l, 0, r, bot, rad, 12 * s)) {
        ID2D1SolidColorBrush* br = nullptr;
        if (SUCCEEDED(rt->CreateSolidColorBrush(bg, &br))) { rt->FillGeometry(g, br); br->SetColor(edge); rt->DrawGeometry(g, br, 0.8f * s); br->Release(); }
        g->Release();
    }
    if (th.neon) { // Crispy: fio de luz embaixo, que some nas pontas
        D2D1_COLOR_F c0 = th.accent, c1 = th.accent; c0.a = 0; c1.a = 0.75f;
        D2D1_GRADIENT_STOP st[3] = {{0, c0}, {0.5f, c1}, {1, c0}};
        ID2D1GradientStopCollection* sc = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(st, 3, &sc))) {
            rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(D2D1::Point2F(l + w * 0.12f, 0), D2D1::Point2F(r - w * 0.12f, 0)), sc, &lb);
            sc->Release();
        }
        if (lb) { p.FillBrush(D2D1::RectF(l + w * 0.12f, bot - 1 * s, r - w * 0.12f, bot), 0, lb); lb->Release(); }
    }
    n.hits.clear();
    rt->PushAxisAlignedClip(D2D1::RectF(l, top, r, bot), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    if (aOpen > 0) { IsDraw d{p, col, s, aOpen, st == 1}; IslandDrawOpen(d, Wt / 2.0f, top, openW, pl, &moving); }
    if (aDrop > 0) { IsDraw d{p, col, s, aDrop, false}; IslandDrawDrop(d, l, top, r, bot); }
    if (in > 0) {
    D2D1_COLOR_F text = th.text, text2 = th.text2, acc = th.accent, dot = ui::Rgba(0xFF6633);
    text.a *= in; text2.a *= in; acc.a *= in; dot.a *= in;
    const float bh = min(h, 34 * s), cy = top + bh / 2, lb = top + bh; // a linha fechada fica no alto enquanto a ilha cresce
    float x0 = l + 14 * s, x1 = r - 14 * s; // o texto do meio fica entre o que há dos dois lados
    if (kind == kIsClock) { p.Fill(D2D1::RectF(x0, cy - 3 * s, x0 + 7 * s, cy + 3 * s), 3 * s, dot); x0 += 7 * s; }
    else if (kind == kIsMusic) {
        D2D1_RECT_F q = D2D1::RectF(x0, cy - 11 * s, x0 + 22 * s, cy + 11 * s);
        MusicCover(p, *pl, q, 4.8f * s, ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.12f * in), text, in);
        x0 += 22 * s;
    } else {
        p.Feather(kind == kIsFocus ? "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0"
                                   : kIsIcon[kIgAgenda],
                  D2D1::RectF(x0, top, x0 + 17 * s, lb), 16.5f * s, text, 1.8f);
        x0 += 17 * s;
    }
    if (kind == kIsMusic) { // barrinhas: só andam tocando e com as animações do Windows ligadas
        x1 -= 16 * s;
        IslandBars(p, x1, cy, s, playing, acc, text2);
    } else {
        const auto wt = kind == kIsClock ? DWRITE_FONT_WEIGHT_NORMAL : DWRITE_FONT_WEIGHT_MEDIUM;
        float rw = p.Measure(right, 12.5f, wt) + 1 * s;
        p.Text(right, D2D1::RectF(x1 - rw, top, x1 + 1 * s, lb), 12.5f, kind == kIsClock ? text2 : text, wt, DWRITE_TEXT_ALIGNMENT_TRAILING);
        x1 -= rw;
    }
    p.Text(mid, D2D1::RectF(x0 + 10 * s, top, x1 - 10 * s, lb), 12.5f, text, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    rt->PopAxisAlignedClip();
    if (moving || n.an.busy || bars) SetTimer(n.wnd, 2, moving || n.an.busy ? 15 : closed ? 40 : 66, nullptr);
    else KillTimer(n.wnd, 2);
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    if (moving && !closed) IslandCorners(bmp, l, top, r, bot, rad, pill);
    const LONG px = (mi.rcWork.left + mi.rcWork.right) / 2 - (LONG)Wt / 2, py = mi.rcWork.top;
    IslandShadow(px, py, Wt, Ht, w, h, top, rad, s);
    Widget tmp; tmp.wnd = n.wnd;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
}

// Some em tela cheia (vídeo, jogo, apresentação) e volta depois.
static void IslandVisible() {
    Island& n = g_is;
    bool hide = FullscreenOn(MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY));
    if (hide == n.hidden) return;
    n.hidden = hide;
    if (hide) { n.open = false; n.w.set = n.h.set = n.rad.set = false; for (IsTween& a : n.lay) { a.set = false; a.cur = 0; } }
    if (hide) { KillTimer(n.wnd, 2); ShowWindow(n.wnd, SW_HIDE); ShowWindow(n.shadow, SW_HIDE); return; }
    IslandRender(true);
    for (HWND w : {n.shadow, n.wnd}) SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

// ---------- abrir, fechar e trocar de aba ----------

static void OpenSettingsWidgets(); // Vizu.cpp

// front: traz para a frente (abriu com clique), para o teclado funcionar e um clique fora fechar.
static void IslandSetOpen(bool open, bool front) {
    Island& n = g_is;
    if (!n.wnd || n.hidden || n.open == open) return;
    KillTimer(n.wnd, 3); KillTimer(n.wnd, 4);
    n.open = open; n.hot = n.press = n.focus = 0;
    if (open) {
        SYSTEMTIME t; GetLocalTime(&t);
        n.day = (DayOfWeek(t) + 6) % 7; // hoje
        n.openT0 = ui::AnimMs(); n.tabT0 = -1e9; n.tabFrom = n.tab;
        n.lensX.set = n.lensW.set = false;
        IslandFilesLoad();
        if (n.tab == kIgFiles) IslandFilesPics(true);
        n.before = GetForegroundWindow();
        MusicSync();
        IslandRead(true);
        for (HWND w : {n.shadow, n.wnd}) SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        if (front) SetForegroundWindow(n.wnd);
    } else g_isf.formats = false;
    if (!open && GetForegroundWindow() == n.wnd && IsWindow(n.before)) SetForegroundWindow(n.before); // devolve o foco (o motor de música para depois, no tempo 1)
    IslandRender(true);
}
static void IslandTab(int tab) {
    Island& n = g_is;
    if (tab == n.tab || tab < 0 || tab >= kIgCount) return;
    n.tabFrom = n.tab; n.tab = tab; n.tabT0 = ui::AnimMs();
    g_isf.formats = false;
    if (tab == kIgAi) IslandRead(false);
    if (tab == kIgFiles) IslandFilesPics(true);
    IslandRender(true);
}
static void IslandAct(int id, float x) { // x: onde clicou (só a barra de posição usa)
    Island& n = g_is;
    if (id >= kIhTab0 && id < kIhTab0 + kIgCount) { IslandTab(id - kIhTab0); return; }
    if (id >= kIhDay0 && id < kIhDay0 + 7) { n.day = id - kIhDay0; IslandRender(true); return; }
    if (IslandFilesAct(id)) return;
    switch (id) {
    case kIhToAgenda: IslandTab(kIgAgenda); return;
    case kIhToMusic: IslandTab(kIgMusic); return;
    case kIhGear: IslandSetOpen(false); OpenSettingsWidgets(); return;
    case kIhEvent: { // abre no dia escolhido aqui
        const SYSTEMTIME d = IslandWeekDay(n.day);
        IslandSetOpen(false); OpenAgendaWindow();
        g_ag.day = d;
        if (g_ag.editIdx < 0) { wchar_t b[16]; swprintf(b, 16, L"%02d/%02d", d.wDay, d.wMonth); g_ag.f[1] = b; }
        InvalidateRect(g_ag.wnd, nullptr, FALSE);
        return;
    }
    case kIhSign: IslandSetOpen(false); ClaudeInstallAndLogin(); return;
    }
    media::Snapshot snap = g_music.Get();
    const media::Player* pl = MusicPick(snap);
    if (!pl) return;
    if (id == kIhPrev) g_music.Prev(pl->app);
    else if (id == kIhNext) g_music.Next(pl->app);
    else if (id == kIhPlay) { if (pl->can.toggle) g_music.Toggle(pl->app); else if (pl->playing()) g_music.Pause(pl->app); else g_music.Play(pl->app); }
    else if (id == kIhSeek) for (const IsHit& h : n.hits) if (h.id == id) g_music.Seek((INT64)(max(0.0f, min(1.0f, (x - h.r.left) / max(1.0f, h.r.right - h.r.left))) * pl->duration), pl->app);
    SetTimer(n.wnd, 5, 400, nullptr); // redesenha logo que o player responder
}
static int IslandHit(POINT pt) {
    for (const IsHit& h : g_is.hits) if (ui::Hit(h.r, pt)) return h.id;
    return 0;
}
static void IslandKey(WPARAM k) {
    Island& n = g_is;
    const bool onTab = !n.focus || (n.focus >= kIhTab0 && n.focus < kIhTab0 + kIgCount), onDay = n.focus >= kIhDay0 && n.focus < kIhDay0 + 7;
    const int step = k == VK_LEFT ? -1 : 1;
    if (k == VK_ESCAPE) { IslandSetOpen(false); return; }
    if (k == VK_TAB) { // só a aba escolhida entra na ordem; as setas trocam de aba
        std::vector<int> ids;
        for (const IsHit& h : n.hits) if (h.id != kIhSeek && (h.id >= kIhTab0 + kIgCount || h.id == kIhTab0 + n.tab)) ids.push_back(h.id);
        if (ids.empty()) return;
        const int c = (int)ids.size(), back = GetKeyState(VK_SHIFT) < 0;
        int i = (int)(std::find(ids.begin(), ids.end(), n.focus) - ids.begin());
        n.focus = ids[i == c ? (back ? c - 1 : 0) : (i + (back ? c - 1 : 1)) % c];
    } else if (k == VK_LEFT || k == VK_RIGHT) {
        if (onTab) { const int to = (n.tab + step + kIgCount) % kIgCount; n.focus = kIhTab0 + to; IslandTab(to); }
        else if (onDay) { n.day = (n.focus - kIhDay0 + step + 7) % 7; n.focus = kIhDay0 + n.day; }
    } else if ((k == VK_RETURN || k == VK_SPACE) && n.focus) { IslandAct(n.focus, 0); return; }
    else return;
    IslandRender(true);
}

static void IslandEnable(bool on);
static LRESULT CALLBACK IslandProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (h != g_is.wnd) return DefWindowProcW(h, msg, wp, lp);
    switch (msg) {
    case WM_TIMER: {
        Island& n = g_is;
        if (wp == 1) {
            IslandVisible();
            if (n.open) {
                IslandRead(false);
                // o Windows pode negar a frente ao abrir (ou o cursor sair sem avisar, ao soltar um arquivo): quem fecha é este tempo
                POINT c; GetCursorPos(&c);
                if (!n.menu && g_isf.over.empty() && (IslandHover() || GetForegroundWindow() != h) && WindowFromPoint(c) != h && ui::AnimMs() - n.openT0 > 1500 * ui::AnimSpeed()) IslandSetOpen(false);
            } else if (n.lay[1].cur <= 0) MusicSync();
        } else if (wp == 3 || wp == 4) {
            KillTimer(h, wp);
            POINT c; GetCursorPos(&c);
            const bool over = WindowFromPoint(c) == h;
            if (wp == 3 ? over : !over && !n.menu) IslandSetOpen(wp == 3);
            return 0;
        } else if (wp == 5) KillTimer(h, 5);
        IslandRender(wp == 5);
        return 0;
    }
    case WM_APP + 71: IslandRead(false); IslandRender(false); return 0; // bateria ou uso de IA lidos
    case WM_APP + 72: IslandPicArrived((IslandPic*)lp); IslandRender(true); return 0; // miniatura lida
    case WM_MOUSEWHEEL:
        if (g_is.open && g_is.tab == kIgFiles) { g_isf.skip += GET_WHEEL_DELTA_WPARAM(wp) > 0 ? 1 : -1; IslandFilesPics(false); IslandRender(true); }
        return 0;
    case WM_MOUSEMOVE: {
        Island& n = g_is;
        if ((wp & MK_LBUTTON) && n.open && n.press >= kIhFile0 && n.press < kIhFile0 + kIsFilesShown &&
            (abs(GET_X_LPARAM(lp) - n.pressAt.x) > GetSystemMetrics(SM_CXDRAG) || abs(GET_Y_LPARAM(lp) - n.pressAt.y) > GetSystemMetrics(SM_CYDRAG))) {
            const int i = IslandFilesFirst() + n.press - kIhFile0; n.press = 0;
            IslandDragOut(i);
            return 0;
        }
        TRACKMOUSEEVENT te = {sizeof(te), TME_LEAVE, h, 0}; TrackMouseEvent(&te);
        KillTimer(h, 4);
        if (!n.open) { if (IslandHover() && !n.menu) SetTimer(h, 3, 150, nullptr); return 0; }
        const int hot = IslandHit({GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        if (hot != n.hot) { n.hot = hot; IslandRender(true); }
        return 0;
    }
    case WM_MOUSELEAVE:
        KillTimer(h, 3);
        if (g_is.open && IslandHover()) SetTimer(h, 4, 400, nullptr);
        if (g_is.hot) { g_is.hot = 0; IslandRender(true); }
        return 0;
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE; // quem decide a frente é IslandSetOpen
    case WM_LBUTTONDOWN: g_is.press = g_is.open ? IslandHit({GET_X_LPARAM(lp), GET_Y_LPARAM(lp)}) : -1; g_is.pressAt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)}; return 0; // -1: a ilha fechada
    case WM_LBUTTONUP: {
        Island& n = g_is;
        const int was = n.press; n.press = 0;
        if (!n.open) { if (was == -1) IslandSetOpen(true, true); return 0; }
        const int id = IslandHit({GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        if (n.focus) { n.focus = 0; IslandRender(true); }
        if (id && id == was) IslandAct(id, (float)GET_X_LPARAM(lp));
        return 0;
    }
    case WM_KEYDOWN: if (g_is.open) { IslandKey(wp); return 0; } break;
    case WM_ACTIVATE: if (LOWORD(wp) == WA_INACTIVE && !g_is.menu) IslandSetOpen(false); return 0;
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, !g_is.open || g_is.hot ? IDC_HAND : IDC_ARROW)); return TRUE;
    case WM_RBUTTONUP: {
        POINT pt; GetCursorPos(&pt);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, T(L"Configurações", L"Settings", L"Configuración"));
        AppendMenuW(m, MF_STRING, 2, T(L"Ocultar a ilha", L"Hide the island", L"Ocultar la isla"));
        g_is.menu = true;
        SetForegroundWindow(h);
        int cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, nullptr);
        g_is.menu = false;
        DestroyMenu(m);
        if (cmd == 1) { IslandSetOpen(false); OpenSettingsWidgets(); }
        else if (cmd == 2) { WriteDword(L"Island", 0); PostMessageW(h, WM_APP + 70, 0, 0); } // fecha fora do laço do menu
        return 0;
    }
    case WM_APP + 70: IslandEnable(false); return 0;
    case WM_DISPLAYCHANGE: case WM_SETTINGCHANGE: case WM_DPICHANGED: IslandRender(true); break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

static void IslandEnable(bool on) {
    Island& n = g_is;
    if (on == (n.wnd != nullptr)) { MusicSync(); IslandRender(true); return; }
    if (!on) {
        HWND w = n.wnd, sh = n.shadow;
        if (n.drop) { RevokeDragDrop(w); n.drop->Release(); OleUninitialize(); }
        g_isf.over.clear(); g_isf.zone = 0;
        n = Island();
        DestroyWindow(w); DestroyWindow(sh);
    } else {
        static bool reg = false;
        if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = IslandProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuIsland"; RegisterClassW(&wc); reg = true; }
        const DWORD ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE;
        n = Island();
        n.shadow = CreateWindowExW(ex | WS_EX_TRANSPARENT, L"VizuIsland", L"", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, g_inst, nullptr);
        n.wnd = CreateWindowExW(ex, L"VizuIsland", L"Vizu", WS_POPUP, 0, 0, 10, 10, n.shadow, nullptr, g_inst, nullptr); // dona = sombra: a ilha fica sempre por cima dela
        if (SUCCEEDED(OleInitialize(nullptr))) {
            n.drop = new IslandDrop;
            if (FAILED(RegisterDragDrop(n.wnd, n.drop))) { n.drop->Release(); n.drop = nullptr; OleUninitialize(); }
        }
        IslandRender(true);
        ShowWindow(n.shadow, SW_SHOWNOACTIVATE); ShowWindow(n.wnd, SW_SHOWNOACTIVATE);
        SetTimer(n.wnd, 1, 1000, nullptr);
    }
    MusicSync();
    NotchRender(); // o trilho de IA no topo abre espaço para a ilha
}
