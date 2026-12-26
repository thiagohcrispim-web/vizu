// Island.inc.h - ilha no topo da tela. Fechada: hora e data ou a atividade ao vivo (gravação, conversão, foco, compromisso ou música; a ordem está em IslandLive.h).
// Aberta (IslandOpen.inc.h): as abas Início, Música, Agenda, Arquivos e IA. Um arquivo arrastado até ela abre as áreas Guardar e Converter (IslandFiles.inc.h).
// Protótipo aprovado: docs/design/prototipo/Configuracoes-e-Ilha.html.
// Incluído no Widgets.inc.h depois do MusicUi.inc.h (usa MusicPick, MusicCover e WidgetPresent).
//
// Registro: Island (0/1), IslandForm (0 Notch, 1 Pílula), IslandSize (80 a 120), IslandLive (0/1), IslandOpen (0 ao clicar, 1 ao passar o cursor), IslandDrop (0/1),
// IslandSpeed (0 lenta, 1 normal, 2 rápida), IslandTabs e IslandBlocks (IslandOpen.inc.h), IslandMonitors ("principal" e nomes como \\.\DISPLAY2, separados por ponto e vírgula).
// Há uma ilha por monitor escolhido, com os mesmos dados. Cada uma são duas janelas: a de baixo só tem a sombra e deixa o clique passar; a de cima tem a ilha.
// A ilha nunca recebe o foco do teclado: quem está digitando em outro programa continua digitando.
// Escondida, no lugar dela sobra uma faixa invisível de 2 px, que percebe o cursor sem consultar a posição o tempo todo.
// Ocultar sozinha (IslandHide): some e volta quando o cursor chega à borda. Sem a chave, vale o costume: a Pílula se esconde, o Notch não.
// Lugar: IslandEdge (0 topo, 1 base, 2 esquerda, 3 direita) e IslandPos (0 a 1000 ao longo da borda). Arrastar a ilha muda os dois.
// Tempos: 1 = a cada segundo, 2 = animação, 3 = abrir ao passar o cursor, 4 = fechar ao sair, 5 = resposta do player, 6 = clique fora, 7 = esconder a pílula, 8 = menu.

#include "IslandLive.h"
using namespace isle;

// Valor que caminha até o alvo; mudar o alvo no meio continua de onde estava.
struct IsTween {
    enum { Linear, Out, Spring };
    float from = 0, to = 0, cur = 0, dur = 0, delay = 0; double t0 = 0; int curve = 0; bool set = false;
    float Get(float target, double now, float d, int c, float wait, bool* busy);
};
struct IsHit { D2D1_RECT_F r; int id; };
struct Island {
    HWND wnd = nullptr, shadow = nullptr;
    HMONITOR mon = nullptr; std::wstring dev; // o monitor desta ilha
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
    int hot = 0, press = 0;         // ids de IslandOpen.inc.h (0 = nada)
    std::vector<IsHit> hits;
    IsTween prog;                   // andamento da conversão
    IsTween w, h, rad, lensX, lensW, show; // show: pílula à vista (1) ou escondida (0)
    IsTween lay[3];                 // opacidade de cada camada: 0 fechada, 1 aberta, 2 recebendo arquivo
    POINT pressAt = {};
    IDropTarget* drop = nullptr;
    bool menu = false;
    bool near_ = false, arming = false; // escondida, foi chamada pelo cursor; prestes a abrir
    bool drag = false, still = false;   // sendo arrastada; acabou de ser solta: só abre depois que o cursor sair
    RECT body = {};                 // a ilha, sem as abas nem a sombra, na tela
    RECT keep = {};                 // ao trocar de aba a ilha muda de tamanho: onde ela estava ainda conta como dentro
};
// g_is é a ilha da vez: a janela que recebeu a mensagem ou a que está sendo desenhada (IslandUse). As ilhas desligadas ficam na lista, sem janela, para reuso.
static Island g_isNone, *g_isCur = &g_isNone;
static std::vector<std::unique_ptr<Island>> g_isles;
#define g_is (*g_isCur)
struct IslandUse {
    Island* was;
    explicit IslandUse(Island* i) : was(g_isCur) { g_isCur = i; }
    ~IslandUse() { g_isCur = was; }
    IslandUse(const IslandUse&) = delete;
};
template <class F> static void IslandEach(F f) { for (size_t i = 0; i < g_isles.size(); ++i) if (g_isles[i]->wnd) { IslandUse use(g_isles[i].get()); f(); } }

static bool IslandOn() { return !g_lite && ReadDword(L"Island", 0) != 0; }
static bool IslandLive() { return ReadDword(L"IslandLive", 1) != 0; }
static int IslandSize() { return (int)max(80ul, min(120ul, (unsigned long)ReadDword(L"IslandSize", 100))); }
static bool IslandPill() { return ReadDword(L"IslandForm", 0) == 1; }
static bool IslandHides() { return ReadDword(L"IslandHide", IslandPill() ? 1 : 0) != 0; }
static Place g_isDragAt = {-1, 0}; // enquanto arrasta, vale este lugar; ao soltar, grava
static Place IslandPlace() {
    if (g_isDragAt.edge >= 0) return g_isDragAt;
    return {(int)min(3ul, (unsigned long)ReadDword(L"IslandEdge", 0)), (int)min(1000ul, (unsigned long)ReadDword(L"IslandPos", 500))};
}
static void IslandPlaceSave(Place p) { WriteDword(L"IslandEdge", (DWORD)p.edge); WriteDword(L"IslandPos", (DWORD)p.pos); }
static bool IslandOnMonitor(HMONITOR m) { bool on = false; IslandEach([&] { on |= g_is.mon == m; }); return on; }

// Relógio das animações da ilha: o do programa vezes a velocidade dela. Mudar a velocidade não dá salto no que está em movimento.
static struct { double base = 0, at = 0; float speed = 1; } g_isTime;
static double IslandMs() { return g_isTime.base + (ui::AnimMs() - g_isTime.at) * g_isTime.speed; }
static float IslandRate() { return ui::AnimSpeed() * g_isTime.speed; }
static DWORD IslandSpeed() { return min(2ul, (unsigned long)ReadDword(L"IslandSpeed", 1)); }
static void IslandSetSpeed() {
    static const float rate[3] = {0.6f, 1.0f, 1.6f};
    const double now = IslandMs();
    g_isTime.base = now; g_isTime.at = ui::AnimMs(); g_isTime.speed = rate[IslandSpeed()];
}

// O motor de música serve ao widget e à ilha: fica ligado enquanto um dos dois precisar.
static void MusicSync() {
    bool isle = false; IslandEach([&] { isle |= g_is.open || IslandLive(); });
    if (g_wd[kWMusic].wnd || isle) g_music.Start();
    else g_music.Stop();
}

// Contorno do Notch: colado na borda `edge`, com as curvas de encontro (ear). A Pílula é um retângulo redondo solto.
static ID2D1PathGeometry* IslandShape(ID2D1RenderTarget* rt, float l, float t, float r, float b, float rad, float ear, int edge = kTop) {
    ID2D1Factory* f = nullptr; rt->GetFactory(&f);
    if (!f) return nullptr;
    ID2D1PathGeometry* g = nullptr; ID2D1GeometrySink* k = nullptr;
    // u corre ao longo da borda e v se afasta dela: a mesma forma serve às quatro bordas
    const bool side = edge == kLeft || edge == kRight;
    const float u0 = side ? t : l, u1 = side ? b : r, V = side ? r - l : b - t;
    auto at = [&](float u, float v) { return edge == kTop ? D2D1::Point2F(u, t + v) : edge == kBottom ? D2D1::Point2F(u, b - v) : edge == kLeft ? D2D1::Point2F(l + v, u) : D2D1::Point2F(r - v, u); };
    // Quarto de volta em Bézier: sai de `from` na direção de `via` (o canto) e chega em `to`.
    auto arc = [&](float fx, float fy, float vx, float vy, float x, float y) {
        const float K = 0.5523f;
        k->AddBezier(D2D1::BezierSegment(at(fx + (vx - fx) * K, fy + (vy - fy) * K), at(x + (vx - x) * K, y + (vy - y) * K), at(x, y)));
    };
    if (SUCCEEDED(f->CreatePathGeometry(&g)) && SUCCEEDED(g->Open(&k))) {
        k->BeginFigure(at(u0 - ear, 0), D2D1_FIGURE_BEGIN_FILLED);
        arc(u0 - ear, 0, u0, 0, u0, ear);
        k->AddLine(at(u0, V - rad)); arc(u0, V - rad, u0, V, u0 + rad, V);
        k->AddLine(at(u1 - rad, V)); arc(u1 - rad, V, u1, V, u1, V - rad);
        k->AddLine(at(u1, ear)); arc(u1, ear, u1, 0, u1 + ear, 0);
        k->EndFigure(D2D1_FIGURE_END_OPEN); // preenche fechado, mas o fio não passa pela borda da tela
        k->Close();
    }
    if (k) k->Release();
    f->Release();
    return g;
}

// Sombra direto nos pixels: distância até o contorno arredondado, desfoque de 22 px, 10 px para baixo. Uma forma para a ilha e outra para a pílula das abas.
struct IsBlob { float cx, w, h, top, rad, a; }; // a: opacidade
static void IslandShadow(LONG px, LONG py, UINT Wt, UINT Ht, const IsBlob (&shapes)[2], float s) {
    const bool strong = g_theme.neon;
    wchar_t sig[240]; swprintf(sig, 240, L"%ld %ld %u %u %d %.2f", px, py, Wt, Ht, (int)strong, s);
    std::wstring key = sig;
    for (const IsBlob& b : shapes) { swprintf(sig, 240, L"|%.1f %.1f %.1f %.1f %.1f %.2f", b.cx, b.w, b.h, b.top, b.rad, b.a); key += sig; }
    if (g_is.shadowDrawn == key) return;
    BYTE* bits = nullptr;
    HBITMAP bmp = fmt::CreateDib(Wt, Ht, &bits);
    if (!bmp) return;
    const float blur = 22 * s;
    for (const IsBlob& b : shapes) {
        if (b.a <= 0 || b.w <= 0) continue;
        const float cy = b.top + 10 * s + b.h / 2, peak = (strong ? 140.0f : 70.0f) * b.a;
        BYTE lut[257]; for (int i = 0; i <= 256; ++i) lut[i] = (BYTE)(peak * (0.5f + 0.5f * cosf(3.14159f * i / 256)) + 0.5f);
        for (UINT y = 0; y < Ht; ++y) {
            const float dy = fabsf(y + 0.5f - cy) - (b.h / 2 - b.rad);
            if (dy - b.rad >= blur) continue;
            BYTE* row = bits + (size_t)y * Wt * 4;
            const bool even = fabsf(b.cx * 2 - Wt) < 0.01f; // no meio da janela: calcula meia linha e espelha
            for (UINT x = 0; x < (even ? (Wt + 1) / 2 : Wt); ++x) {
                const float dx = b.w / 2 - fabsf(b.cx - x - 0.5f), ex = b.rad - dx; // ex > 0: na faixa do canto
                const float out = ex > 0 && dy > 0 ? sqrtf(ex * ex + dy * dy) - b.rad : max(ex, dy) - b.rad;
                if (out >= blur) continue;
                const BYTE a = max(row[x * 4 + 3], lut[(int)(max(0.0f, min(1.0f, (out + blur) / (2 * blur))) * 256)]);
                row[x * 4 + 3] = a; if (even) row[(Wt - 1 - x) * 4 + 3] = a;
            }
        }
    }
    Widget tmp; tmp.wnd = g_is.shadow;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
    g_is.shadowDrawn = key;
}

// O recorte do desenho é reto: enquanto a ilha muda de tamanho, o conteúdo passaria pelos cantos redondos. Apara nos pixels.
static void IslandCorners(HBITMAP bmp, float l, float t, float r, float b, float rad, int round) { // round: um bit por canto redondo
    BITMAP m = {};
    if (!GetObjectW(bmp, sizeof(m), &m) || !m.bmBits) return;
    GdiFlush();
    const int n = (int)ceilf(rad) + 1;
    for (int c = 0; c < 4; ++c) { // 0 e 1: em cima; 2 e 3: embaixo
        if (!(round >> c & 1)) continue;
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

// Pílula das abas, separada, embaixo da ilha (na base da tela, em cima: up). centre = centro, corrigido para caber entre lo e hi; y = topo dela, já com o vão. Devolve a largura.
static const float kIsTabsGap = 8, kIsTabsH = 44; // px a 100 %
static float IslandDrawTabs(IsDraw& d, float* centre, float lo, float hi, float y, bool up, bool names_, bool* busy, D2D1_COLOR_F edge) {
    Island& n = g_is;
    ui::Painter& p = d.p;
    const float s = d.s, all = d.a;
    const double now = n.an.now;
    float tx[kIgCount], tw[kIgCount], W = 5 * s; // tela estreita: só os ícones
    auto has = [&](int i) { return IslandTabOn(i) || i == n.tab; }; // a aba aberta por um arquivo solto ou por um bloco aparece mesmo desligada
    for (int i = 0; i < kIgCount; ++i) { tx[i] = W; tw[i] = !has(i) ? 0 : (names_ ? 49 : 44) * s + (names_ ? p.Measure(IslandTabName(i), 13, DWRITE_FONT_WEIGHT_MEDIUM) : 0); if (has(i)) W += tw[i] + 2 * s; }
    const float gx = W + 2 * s; W = gx + 39 * s; // engrenagem
    *centre = max(lo + W / 2, min(hi - W / 2, *centre));
    const float x = *centre - W / 2;
    const D2D1_RECT_F whole = D2D1::RectF(x, y, x + W, y + kIsTabsH * s);
    p.Fill(whole, 22 * s, D2D1::ColorF(0, n.open ? 1.0f / 255 : 0)); // recebendo um arquivo, as abas somem mas o lugar delas continua sendo da ilha
    if (all <= 0) return W;
    float k = (float)((now - n.openT0 - 120) / 380); if (k < 1) *busy = true; // ao abrir, desce 8 px logo depois da ilha
    k = n.an.reduced ? 1.0f : IsOut(k);
    y -= (up ? -8 : 8) * (1 - k) * s;
    d.a = all * k;
    const D2D1_RECT_F box = D2D1::RectF(x, y, x + W, y + kIsTabsH * s);
    p.Fill(box, 22 * s, d.k(d.c.bg)); p.Stroke(box, 22 * s, d.k(edge), 0.8f * s);
    const float ld = n.an.reduced || !n.open ? 0.0f : 380.0f;
    const float lx = n.lensX.Get(tx[n.tab] / s, now, ld, IsTween::Spring, 0, busy) * s + x, lw = n.lensW.Get(tw[n.tab] / s, now, ld, IsTween::Spring, 0, busy) * s;
    const D2D1_RECT_F lens = D2D1::RectF(lx, y + 5 * s, lx + lw, y + 39 * s);
    p.Neon(lens, 17 * s, 0.45f * d.a);
    p.Fill(lens, 17 * s, d.k(d.c.acc));
    for (int i = 0; i < kIgCount; ++i) {
        if (!has(i)) continue;
        const bool sel = i == n.tab;
        const D2D1_RECT_F r = D2D1::RectF(x + tx[i], y + 5 * s, x + tx[i] + tw[i], y + 39 * s);
        const float hv = d.hit(kIhTab0 + i, r), on = n.an.Get(900 + i, sel ? 1.0f : 0.0f, 140);
        if (!sel && hv > 0) p.Fill(r, 17 * s, d.k(d.c.card2, hv));
        const D2D1_COLOR_F col = ui::Mix(ui::Mix(d.c.text2, d.c.text, hv), d.c.onAcc, on);
        d.icon(kIsIcon[i], r.left + (names_ ? 13 : 14) * s, y + 14 * s, 16, col);
        if (names_) d.text(IslandTabName(i), r.left + 36 * s, y + 5 * s, tw[i] - 40 * s, 34, 13, col, sel);
    }
    const D2D1_RECT_F g = D2D1::RectF(x + gx, y + 5 * s, x + gx + 34 * s, y + 39 * s);
    const float hv = d.hit(kIhGear, g);
    if (hv > 0) p.Fill(g, 17 * s, d.k(d.c.card2, hv));
    d.icon("M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0M12 2v3M12 19v3M4.93 4.93l2.12 2.12M16.95 16.95l2.12 2.12M2 12h3M19 12h3M4.93 19.07l2.12-2.12M16.95 7.05l2.12-2.12", g.left + 8.5f * s, g.top + 8.5f * s, 17, ui::Mix(d.c.text2, d.c.text, hv));
    d.a = all;
    return W;
}

// Painel da aba, dentro da ilha: o antigo sai para um lado e o novo entra pelo outro, cada um com a sua largura.
static void IslandDrawOpen(IsDraw& d, float cx, float top, float maxW, const media::Player* pl, bool* busy) {
    Island& n = g_is;
    const float s = d.s, all = d.a;
    const double now = n.an.now;
    float k = (float)((now - n.openT0 - 90) / 380); if (k < 1) *busy = true;
    k = n.an.reduced ? 1.0f : IsOut(k);
    const float y = top + (16 - 8 * (1 - k)) * s, t = (float)(now - n.tabT0);
    const int dir = n.tab > n.tabFrom ? 1 : -1;
    const float slide = n.an.reduced ? 0 : 28 * s * dir;
    const float ko = min(1.0f, t / (n.an.reduced ? 100 : 160)), kn = n.an.reduced ? min(1.0f, t / 150) : IsOut((t - 60) / 360);
    if (t < 420) *busy = true;
    auto panel = [&](int tab, float dx) { const float w = (min(IslandPanelW(tab), maxW) - 32) * s; IslandPanel(d, tab, cx - w / 2 + dx, y, w, pl); };
    if (ko < 1 && n.tabFrom != n.tab) { const bool lv = d.live; d.live = false; d.a = all * k * (1 - ko); panel(n.tabFrom, -slide * ko); d.live = lv; }
    d.a = all * k * kn;
    panel(n.tab, slide * (1 - kn));
}

static void IslandRender(bool force) {
    Island& n = g_is;
    if (!n.wnd || n.hidden) return;
    n.an.Frame(); n.an.now = IslandMs();
    // ---------- o que mostrar (prioridade em IslandLive.h) ----------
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
        Activity act;
        act.rec = g_rec.state != 0; act.conv = g_converting; act.focus = g_clock.phase != 0;
        if (soon) act.event = mins;
        act.music = pl && n.playedAt && GetTickCount64() - n.playedAt < 60000; // pausada: fica mais 1 minuto
        kind = Pick(act);
        if (kind == kIsRec) {
            const bool off = g_rec.state == 1 && g_rec.rc && g_rec.rc->Paused();
            mid = g_rec.state == 2 ? T(L"Salvando o vídeo", L"Saving the video", L"Guardando el video") : off ? T(L"Gravação pausada", L"Recording paused", L"Grabación en pausa") : T(L"Gravando", L"Recording", L"Grabando");
            const LONGLONG e = g_rec.rc ? g_rec.rc->Elapsed() / 10000000 : 0;
            if (e >= 3600) swprintf(b, 64, L"%lld:%02lld:%02lld", e / 3600, e / 60 % 60, e % 60); else swprintf(b, 64, L"%lld:%02lld", e / 60, e % 60);
            right = b;
        } else if (kind == kIsJob) {
            mid = g_jobLabel;
            if (g_toastTotal > 1) { swprintf(b, 64, T(L"%u de %u", L"%u of %u", L"%u de %u"), g_toastDone, g_toastTotal); right = b; }
        } else if (kind == kIsFocus) {
            mid = g_clock.paused ? T(L"Foco em pausa", L"Focus paused", L"Foco en pausa") : g_clock.phase == 1 ? T(L"Foco", L"Focus", L"Foco") : T(L"Pausa", L"Break", L"Pausa");
            ULONGLONG left = (ClockLeft() + 999) / 1000;
            swprintf(b, 64, L"%llu:%02llu", left / 60, left % 60); right = b;
        } else if (kind == kIsEvent) {
            mid = ev.title;
            if (mins) { swprintf(b, 64, L"%lld min", mins); right = b; } else right = T(L"Agora", L"Now", L"Ahora");
        } else if (kind == kIsMusic) {
            mid = pl->title.empty() ? MusicAppName(pl->app) : pl->title;
        }
    }
    if (ClaudeNotice()) {
        kind = kIsClaude;
        mid = g_cln.needs ? T(L"Claude precisa de você", L"Claude needs you", L"Claude te necesita") : T(L"Claude terminou", L"Claude finished", L"Claude terminó");
        right = g_cln.where.size() > 16 ? g_cln.where.substr(0, 15) + L"…" : g_cln.where;
    }
    if (kind == kIsClock) {
        swprintf(b, 64, L"%02d:%02d", now.wHour, now.wMinute); mid = b;
        right = DayShort(now.wDayOfWeek) + L" " + std::to_wstring(now.wDay);
    }
    const bool playing = kind == kIsMusic && pl->playing();
    if (kind != n.kind) { n.kindT0 = n.kind == kIsNone ? -1e9 : n.an.now; n.kind = kind; }

    MONITORINFO mi = {sizeof(mi)};
    if (!GetMonitorInfoW(n.mon, &mi)) return; // monitor desligado: IslandSync cuida
    // ---------- medidas ----------
    const float s = GetDpiForWindow(n.wnd) / 96.0f * IslandSize() / 100.0f;
    const bool pill = IslandPill(), red = n.an.reduced;
    const float maxW = (mi.rcWork.right - mi.rcWork.left) / s - 40, openW = min(IslandPanelW(n.tab), maxW), openH = 32 + IslandPanelH(n.tab, pl != nullptr);
    bool moving = false;
    const int st = IslandReceiving() ? 2 : n.open ? 1 : 0; // o que está na tela
    const bool big = st != 0;
    const float dropW = n.open ? openW : min(g_isf.can == 2 ? 600.0f : 440.0f, maxW), dropH = n.open ? openH : 166.0f; // já aberta: não encolhe, senão o cursor ficaria de fora
    const float ds = red ? 0.0f : big ? 480.0f : 300.0f; const int cv_ = big ? IsTween::Spring : IsTween::Out;
    const float w = n.w.Get(st == 2 ? dropW : n.open ? openW : kind == kIsClock ? 184.0f : kind == kIsClaude ? 340.0f : 272.0f, n.an.now, ds, cv_, 0, &moving) * s;
    const float h = n.h.Get(st == 2 ? dropH : n.open ? openH : 34.0f, n.an.now, ds, cv_, 0, &moving) * s;
    const float rad = min(h / 2, n.rad.Get(big ? 30.0f : pill ? 17.0f : 15.0f, n.an.now, ds, IsTween::Out, 0, &moving) * s);
    float lay[3]; // a camada que sai esmaece em 120 ms; a que entra, em 240 ms, depois de 90
    for (int i = 0; i < 3; ++i) lay[i] = n.lay[i].Get(st == i ? 1.0f : 0.0f, n.an.now, red ? 150.0f : st == i ? 240.0f : 120.0f, IsTween::Linear, st == i && !red ? 90.0f : 0.0f, &moving);
    const float aLive = lay[0], aOpen = lay[1], aDrop = lay[2];
    const float in = aLive * (red ? min(1.0f, (float)((n.an.now - n.kindT0) / 150)) : max(0.0f, min(1.0f, (float)((n.an.now - n.kindT0 - 90) / 240))));
    if (!big && n.an.now - n.kindT0 < 330) moving = true;
    const bool hides = IslandHides(), shown = !hides || big || n.near_ || n.drag;
    const float show = n.show.Get(shown ? 1.0f : 0.0f, n.an.now, red ? 0.0f : shown ? 260.0f : 200.0f, IsTween::Out, 0, &moving);
    const bool many = kind == kIsJob && g_toastTotal > 1; // um arquivo só não tem andamento para mostrar
    const float prog = !many ? (n.prog.set = false, 0.0f) : n.prog.Get((float)g_toastDone / g_toastTotal, n.an.now, red ? 0.0f : 240.0f, IsTween::Out, 0, &moving);
    // ---------- lugar na borda, em pixels da área de trabalho ----------
    const Place at = IslandPlace();
    const bool side = at.edge == kLeft || at.edge == kRight, up = at.edge == kBottom; // up: as abas ficam em cima
    const float WW = (float)(mi.rcWork.right - mi.rcWork.left), WH = (float)(mi.rcWork.bottom - mi.rcWork.top);
    auto fit = [](float v, float lo, float hi) { return lo > hi ? (lo + hi) / 2 : max(lo, min(hi, v)); };
    const bool tabs = n.open || aOpen > 0, tabNames = maxW >= 520;
    const float tabsHalf = min(520.0f, maxW) / 2 * s, tabsRoom = (kIsTabsGap + kIsTabsH) * s;
    const float off = ((pill ? 10 : 0) - (1 - show) * (pill ? 44 : 36)) * s; // da borda até a ilha; negativo: saindo da tela
    float X = 0, Y = 0; // canto da ilha
    if (side) {
        X = at.edge == kLeft ? off : WW - off - w;
        Y = fit(WH * at.pos / 1000, h / 2 + 14 * s, WH - h / 2 - 14 * s - aOpen * tabsRoom) - h / 2;
    } else {
        const float half = max(w / 2 + 14 * s, aOpen * (tabsHalf + 8 * s));
        X = roundf(fit(WW * at.pos / 1000, half, WW - half)) - w / 2;
        Y = up ? WH - off - h : off;
    }
    // faixa que percebe o cursor na borda (menor que a ilha fechada)
    const float stripW = (side ? 120 : 240) * s, mid0 = fit((side ? WH : WW) * at.pos / 1000, stripW / 2, (side ? WH : WW) - stripW / 2) - stripW / 2;
    // Na borda do monitor o cursor para, e 2 px bastam. Na barra de tarefas ou ao lado de outro monitor ele passa direto: faixa mais grossa.
    const RECT &rw = mi.rcWork, &rm = mi.rcMonitor;
    const POINT beyond = at.edge == kLeft ? POINT{rm.left - 1, rw.top + (LONG)(mid0 + stripW / 2)} : at.edge == kRight ? POINT{rm.right, rw.top + (LONG)(mid0 + stripW / 2)}
                       : POINT{rw.left + (LONG)(mid0 + stripW / 2), up ? rm.bottom : rm.top - 1};
    const bool stops = (at.edge == kLeft ? rw.left == rm.left : at.edge == kRight ? rw.right == rm.right : up ? rw.bottom == rm.bottom : rw.top == rm.top) && !MonitorFromPoint(beyond, MONITOR_DEFAULTTONULL);
    const float thick = stops ? 2.0f : ceilf(8 * s);
    const D2D1_RECT_F strip = side ? D2D1::RectF(at.edge == kLeft ? 0 : WW - thick, floorf(mid0), at.edge == kLeft ? thick : WW, ceilf(mid0 + stripW))
                                   : D2D1::RectF(floorf(mid0), up ? WH - thick : 0, ceilf(mid0 + stripW), up ? WH : thick);
    const bool closed = !big && aOpen <= 0 && aDrop <= 0;
    const bool bars = !red && (closed ? playing : n.tab == kIgMusic && pl && pl->playing()); // as barrinhas andam
    std::wstring sig = std::to_wstring(kind) + L"|" + mid + L"|" + right + L"|" + std::to_wstring((int)pill) + std::to_wstring((int)hides) + std::to_wstring((int)playing) + std::to_wstring(at.edge) + L"," + std::to_wstring(at.pos) + L"|" + std::to_wstring(s)
        + L"|" + std::to_wstring(mi.rcWork.left + mi.rcWork.right) + L"," + std::to_wstring(mi.rcWork.top) + L"," + std::to_wstring(mi.rcWork.bottom) + L"|" + std::to_wstring((size_t)(pl ? pl->cover.get() : nullptr));
    if (!force && closed && !moving && !bars && sig == n.drawn) { KillTimer(n.wnd, 2); return; } // parada: só o relógio de 1 s
    n.drawn = moving || !closed ? L"" : sig;

    if (hides && show <= 0) { // escondida: só a faixa invisível, sem sombra
        KillTimer(n.wnd, 2);
        const UINT w0 = (UINT)(strip.right - strip.left), h0 = (UINT)(strip.bottom - strip.top);
        BYTE* bits = nullptr;
        HBITMAP bmp = fmt::CreateDib(w0, h0, &bits);
        if (!bmp) return;
        for (UINT i = 0; i < w0 * h0; ++i) bits[i * 4 + 3] = 1; // com 0 o cursor passaria direto
        n.hits.clear(); n.shadowDrawn.clear();
        const LONG hx = mi.rcWork.left + (LONG)strip.left, hy = mi.rcWork.top + (LONG)strip.top;
        n.body = {hx, hy, hx + (LONG)w0, hy + (LONG)h0};
        Widget tmp; tmp.wnd = n.shadow; // vazia em vez de escondida: esconder e mostrar de novo a deixaria por cima da ilha
        BYTE* none = nullptr;
        if (HBITMAP clear = fmt::CreateDib(2, 2, &none)) WidgetPresent(tmp, clear, hx, hy, 2, 2);
        tmp.wnd = n.wnd;
        WidgetPresent(tmp, bmp, hx, hy, w0, h0);
        return;
    }
    // ---------- desenho: a janela cobre a ilha, as abas e a sombra, sem passar da borda onde a ilha está ----------
    const float mx = 36 * s, mid1 = X + w / 2;
    float wl = X, wr = X + w, wt = Y, wb = Y + h;
    if (tabs) {
        const float c = fit(mid1, tabsHalf, WW - tabsHalf);
        wl = min(wl, c - tabsHalf); wr = max(wr, c + tabsHalf);
        if (up) wt -= tabsRoom; else wb += tabsRoom;
    }
    int x0w, x1w, y0w = max(0, (int)floorf(wt - 24 * s)), y1w = (int)ceilf(wb + 34 * s);
    if (side) { x0w = at.edge == kLeft ? 0 : (int)floorf(wl - mx); x1w = at.edge == kLeft ? (int)ceilf(wr + mx) : (int)WW; }
    else { // o centro da janela é o da ilha: não treme durante a animação
        const int c = (int)roundf(mid1), half = (int)ceilf(max(mid1 - wl, wr - mid1) + mx);
        x0w = c - half; x1w = c + half;
        if (up) { y1w = (int)WH; y0w = min(y0w, y1w - 4); } else { y0w = 0; y1w = max(4, y1w); }
    }
    const UINT Wt = (UINT)max(4, x1w - x0w), Ht = (UINT)max(4, y1w - y0w);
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
    const float l = X - x0w, r = l + w, top = Y - y0w, bot = top + h, cx = l + w / 2;
    const float tabsY = up ? top - tabsRoom : bot + kIsTabsGap * s;
    // o vão entre a pílula e a borda, e entre a ilha e as abas: quase transparente, para o cursor não "sair" no caminho
    const D2D1_COLOR_F veil = D2D1::ColorF(0, 1.0f / 255);
    if (hides) p.Fill(D2D1::RectF(strip.left - x0w, strip.top - y0w, strip.right - x0w, strip.bottom - y0w), 0, veil);
    if (off > 0) {
        if (at.edge == kTop) p.Fill(D2D1::RectF(floorf(l + rad), 0, ceilf(r - rad), ceilf(top + rad)), 0, veil);
        else if (up) p.Fill(D2D1::RectF(floorf(l + rad), floorf(bot - rad), ceilf(r - rad), (float)Ht), 0, veil);
        else p.Fill(at.edge == kLeft ? D2D1::RectF(0, floorf(top), ceilf(l + rad), ceilf(bot)) : D2D1::RectF(floorf(r - rad), floorf(top), (float)Wt, ceilf(bot)), 0, veil);
    }
    if (n.open) p.Fill(up ? D2D1::RectF(floorf(cx - 200 * s), floorf(top - (kIsTabsGap + 4) * s), ceilf(cx + 200 * s), ceilf(top + 1)) : D2D1::RectF(floorf(cx - 200 * s), floorf(bot - 1), ceilf(cx + 200 * s), ceilf(bot + (kIsTabsGap + 4) * s)), 0, veil);
    if (pill) { D2D1_RECT_F q = D2D1::RectF(l, top, r, bot); p.Fill(q, rad, bg); p.Stroke(q, rad, edge, 0.8f * s); }
    else if (ID2D1PathGeometry* g = IslandShape(rt, l, top, r, bot, rad, 12 * s, at.edge)) {
        ID2D1SolidColorBrush* br = nullptr;
        if (SUCCEEDED(rt->CreateSolidColorBrush(bg, &br))) { rt->FillGeometry(g, br); br->SetColor(edge); rt->DrawGeometry(g, br, 0.8f * s); br->Release(); }
        g->Release();
    }
    if (th.neon && (big || !many)) { // Crispy: fio de luz embaixo, que some nas pontas
        D2D1_COLOR_F c0 = th.accent, c1 = th.accent; c0.a = 0; c1.a = 0.75f;
        D2D1_GRADIENT_STOP st[3] = {{0, c0}, {0.5f, c1}, {1, c0}};
        ID2D1GradientStopCollection* sc = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
        if (SUCCEEDED(rt->CreateGradientStopCollection(st, 3, &sc))) {
            rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(D2D1::Point2F(l + w * 0.12f, 0), D2D1::Point2F(r - w * 0.12f, 0)), sc, &lb);
            sc->Release();
        }
        if (lb) { { const float y = up ? top : bot - 1 * s; p.FillBrush(D2D1::RectF(l + w * 0.12f, y, r - w * 0.12f, y + 1 * s), 0, lb); } lb->Release(); }
    }
    n.hits.clear();
    rt->PushAxisAlignedClip(D2D1::RectF(l, top, r, bot), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    if (aOpen > 0) { IsDraw d{p, col, s, aOpen, st == 1}; // o painel já nasce no lugar final: a ilha cresce em volta dele
        const float oh = openH * s, ow = openW * s;
        IslandDrawOpen(d, at.edge == kLeft ? l + ow / 2 : at.edge == kRight ? r - ow / 2 : cx, up ? bot - oh : side ? (top + bot - oh) / 2 : top, maxW, pl, &moving);
    }
    if (aDrop > 0) { IsDraw d{p, col, s, aDrop, false}; IslandDrawDrop(d, l, top, r, bot); }
    if (in > 0) {
    D2D1_COLOR_F text = th.text, text2 = th.text2, acc = th.accent, dot = ui::Rgba(0xFF6633);
    text.a *= in; text2.a *= in; acc.a *= in; dot.a *= in;
    const float bh = min(h, 34 * s), lt = up ? bot - bh : top, cy = lt + bh / 2, lb = lt + bh; // a linha fechada fica junto da borda enquanto a ilha cresce
    float x0 = l + 14 * s, x1 = r - 14 * s; // o texto do meio fica entre o que há dos dois lados
    if (kind == kIsClock) { p.Fill(D2D1::RectF(x0, cy - 3 * s, x0 + 7 * s, cy + 3 * s), 3 * s, dot); x0 += 7 * s; }
    else if (kind == kIsMusic) {
        D2D1_RECT_F q = D2D1::RectF(x0, cy - 11 * s, x0 + 22 * s, cy + 11 * s);
        MusicCover(p, *pl, q, 4.8f * s, ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.12f * in), text, in);
        x0 += 22 * s;
    } else if (kind == kIsClaude) {
        D2D1_COLOR_F brand = ui::Rgba(0xD97757); brand.a *= in;
        NotchLogo(rt, 0, D2D1::Point2F(x0 + 8.5f * s, cy), 16 * s, brand);
        x0 += 17 * s;
    } else if (kind == kIsRec) { // bolinha vermelha; pausada, só o contorno
        const D2D1_RECT_F q = D2D1::RectF(x0 + 2 * s, cy - 5 * s, x0 + 12 * s, cy + 5 * s);
        D2D1_COLOR_F red_ = ui::Rgba(0xE5372B); red_.a *= in;
        if (g_rec.state == 1 && g_rec.rc && !g_rec.rc->Paused()) p.Fill(q, 5 * s, red_); else p.Stroke(q, 5 * s, red_, 1.6f * s);
        x0 += 14 * s;
    } else {
        p.Feather(kind == kIsJob ? "M23 4v6h-6M1 20v-6h6M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15" : kind == kIsFocus ? "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0"
                                   : kIsIcon[kIgAgenda],
                  D2D1::RectF(x0, lt, x0 + 17 * s, lb), 16.5f * s, text, 1.8f);
        x0 += 17 * s;
    }
    if (kind == kIsMusic) { // barrinhas: só andam tocando e com as animações do Windows ligadas
        x1 -= 16 * s;
        IslandBars(p, x1, cy, s, playing, acc, text2);
    } else {
        const auto wt = kind == kIsClock ? DWRITE_FONT_WEIGHT_NORMAL : DWRITE_FONT_WEIGHT_MEDIUM;
        float rw = p.Measure(right, 12.5f, wt) + 1 * s;
        p.Text(right, D2D1::RectF(x1 - rw, lt, x1 + 1 * s, lb), 12.5f, kind == kIsClock ? text2 : text, wt, DWRITE_TEXT_ALIGNMENT_TRAILING);
        x1 -= rw;
    }
    p.Text(mid, D2D1::RectF(x0 + 10 * s, lt, x1 - 10 * s, lb), 12.5f, text, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    if (in > 0 && many) { // andamento, embaixo da linha
        D2D1_COLOR_F track = ui::Rgba(th.dark ? 0xFFFFFF : 0x000000, 0.14f * in), fill = th.accent; fill.a *= in;
        const float a = l + 18 * s, z = r - 18 * s, y0 = (up ? bot : top + min(h, 34 * s)) - 5 * s;
        p.Fill(D2D1::RectF(a, y0, z, y0 + 2 * s), 1 * s, track);
        if (prog > 0) p.Fill(D2D1::RectF(a, y0, a + max(2 * s, (z - a) * prog), y0 + 2 * s), 1 * s, fill);
    }
    rt->PopAxisAlignedClip();
    float tabsW = 0, tabsCx = cx;
    if (tabs) { IsDraw d{p, col, s, aOpen, st == 1}; tabsW = IslandDrawTabs(d, &tabsCx, 8 * s - x0w, WW - 8 * s - x0w, tabsY, up, tabNames, &moving, edge); }
    if (moving || n.an.busy || bars) SetTimer(n.wnd, 2, moving || n.an.busy ? 15 : closed ? 40 : 66, nullptr);
    else KillTimer(n.wnd, 2);
    HBITMAP bmp = nullptr;
    if (FAILED(cv.Finish(&bmp)) || !bmp) return;
    if (moving && !closed) IslandCorners(bmp, l, top, r, bot, rad, pill ? 15 : at.edge == kTop ? 12 : up ? 3 : at.edge == kLeft ? 10 : 5);
    const LONG px = mi.rcWork.left + x0w, py = mi.rcWork.top + y0w;
    n.body = {px + (LONG)l, py + (LONG)top, px + (LONG)r, py + (LONG)bot};
    const IsBlob blobs[2] = {{cx, w, h, top, rad, 1}, {tabsCx, tabsW, tabs ? kIsTabsH * s : 0, tabsY, 22 * s, aOpen}};
    IslandShadow(px, py, Wt, Ht, blobs, s);
    Widget tmp; tmp.wnd = n.wnd;
    WidgetPresent(tmp, bmp, px, py, Wt, Ht);
}

static void IslandTop() { for (HWND w : {g_is.shadow, g_is.wnd}) SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
static void IslandRenderAll() { IslandEach([] { IslandRender(true); }); }
// Enquanto grava a tela, a ilha fica fora do vídeo, como a barra da gravação.
static void IslandCapture(bool show) { IslandEach([&] { for (HWND w : {g_is.shadow, g_is.wnd}) SetWindowDisplayAffinity(w, show ? WDA_NONE : WDA_EXCLUDEFROMCAPTURE); }); }
static int IslandRoom(HMONITOR m) { // altura que a ilha fechada ocupa no topo do monitor (0: não há ilha nele)
    int h = 0;
    if (IslandPlace().edge != kTop) return 0;
    IslandEach([&] { if (g_is.mon == m) h = (int)((IslandPill() ? 44 : 34) * GetDpiForWindow(g_is.wnd) / 96.0f * IslandSize() / 100.0f); });
    return h;
}

// Some em tela cheia (vídeo, jogo, apresentação) no monitor dela e volta depois.
static void IslandVisible() {
    Island& n = g_is;
    bool hide = FullscreenOn(n.mon);
    if (hide == n.hidden) return;
    n.hidden = hide;
    if (hide) { n.open = n.near_ = false; n.w.set = n.h.set = n.rad.set = n.show.set = false; for (IsTween& a : n.lay) { a.set = false; a.cur = 0; } }
    if (hide) { for (UINT_PTR i : {2, 3, 4, 6, 7}) KillTimer(n.wnd, i); ShowWindow(n.wnd, SW_HIDE); ShowWindow(n.shadow, SW_HIDE); return; }
    IslandRender(true);
    for (HWND w : {n.shadow, n.wnd}) ShowWindow(w, SW_SHOWNOACTIVATE);
    IslandTop();
}

// ---------- abrir, fechar e trocar de aba ----------

static void OpenSettingsIsland(); // Vizu.cpp

static bool IslandOver(bool keep) { // o cursor está na ilha; keep: ou onde ela estava antes de trocar de aba
    POINT c; GetCursorPos(&c);
    return WindowFromPoint(c) == g_is.wnd || (keep && PtInRect(&g_is.keep, c));
}
// Arrastar: a ilha acompanha o cursor pela borda mais perto dele e fica onde for solta.
static void IslandDragTo() {
    Island& n = g_is;
    MONITORINFO mi = {sizeof(mi)};
    POINT c; GetCursorPos(&c);
    if (!GetMonitorInfoW(n.mon, &mi)) return;
    if (!n.drag) { if (n.open) IslandSetOpen(false); KillTimer(n.wnd, 3); n.drag = n.near_ = true; n.arming = false; }
    const Place p = Snap((float)(mi.rcWork.right - mi.rcWork.left), (float)(mi.rcWork.bottom - mi.rcWork.top), (float)(c.x - mi.rcWork.left), (float)(c.y - mi.rcWork.top), 24 * GetDpiForWindow(n.wnd) / 96.0f);
    if (p.edge == g_isDragAt.edge && p.pos == g_isDragAt.pos) return;
    g_isDragAt = p;
    IslandRender(true);
}
// O trilho de IA na mesma borda não cobre a ilha: vai para o lado mais perto em que cabe.
static bool IslandInWay(int edge, LONG lo, LONG hi, LONG rail, float s, LONG* c) {
    const Place p = IslandPlace();
    if (p.edge != edge) return false;
    const LONG half = (LONG)((edge < kLeft ? 160 : 45) * s * IslandSize() / 100), mid = max(lo + half, min(hi - half, lo + (hi - lo) * p.pos / 1000)), away = rail / 2 + half;
    if (labs(*c - mid) >= away) return false;
    const bool before = mid - away - rail / 2 >= lo, after = mid + away + rail / 2 <= hi;
    *c = (*c < mid && before) || !after ? mid - away : mid + away;
    return true;
}
static void IslandDragEnd(bool keep) {
    Island& n = g_is;
    if (!n.drag) return;
    n.drag = false;
    if (keep && g_isDragAt.edge >= 0) IslandPlaceSave(g_isDragAt);
    g_isDragAt = {-1, 0};
    IslandRenderAll();
    n.still = IslandOver(false);
    if (IslandHides()) SetTimer(n.wnd, 7, 900, nullptr);
    NotchRender(); // o trilho de IA abre espaço para ela
}
static void IslandPeek(int ms) { // mostra a ilha escondida por um instante
    g_is.near_ = true;
    IslandRender(true);
    SetTimer(g_is.wnd, 7, ms, nullptr);
}
static void IslandAlert(int ms) { IslandEach([&] { if (IslandHides()) IslandPeek(ms); else IslandRender(true); }); }
static void IslandSetOpen(bool open, int tab) { // tab: aba em que abre (-1: a última)
    Island& n = g_is;
    if (!n.wnd || n.hidden || n.open == open) return;
    for (UINT_PTR i : {3, 4, 6, 7}) KillTimer(n.wnd, i);
    n.open = open; n.near_ = n.arming = false; n.keep = {};
    n.hot = n.press = 0;
    if (open) {
        g_cln.until = 0; // o aviso foi visto
        if (tab >= 0) n.tab = tab; else if (!IslandTabOn(n.tab)) n.tab = IslandTabFirst();
        SYSTEMTIME t; GetLocalTime(&t);
        n.day = (DayOfWeek(t) + 6) % 7; // hoje
        n.openT0 = IslandMs(); n.tabT0 = -1e9; n.tabFrom = n.tab;
        n.lensX.set = n.lensW.set = false;
        IslandFilesLoad();
        if (n.tab == kIgFiles) IslandFilesPics(true);
        MusicSync();
        IslandRead(true);
        IslandTop();
        for (int k : {VK_LBUTTON, VK_RBUTTON, VK_MBUTTON}) GetAsyncKeyState(k); // esquece o clique que abriu
        SetTimer(n.wnd, 6, 50, nullptr); // sem o foco, o Windows não avisa do clique fora: só enquanto aberta
    } else g_isf.formats = false; // o motor de música para depois, no tempo 1
    IslandRender(true);
}
static void IslandTab(int tab) {
    Island& n = g_is;
    if (tab == n.tab || tab < 0 || tab >= kIgCount) return;
    n.tabFrom = n.tab; n.tab = tab; n.tabT0 = IslandMs();
    GetWindowRect(n.wnd, &n.keep);
    g_isf.formats = false;
    if (tab == kIgAi || tab == kIgHome) IslandRead(false);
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
    case kIhToAi: IslandTab(kIgAi); return;
    case kIhFocus: FocusShortcut(); IslandRender(true); return;
    case kIhGear: IslandSetOpen(false); OpenSettingsIsland(); return;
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
static void IslandSync();
static LRESULT CALLBACK IslandProc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    Island* me = nullptr;
    for (auto& i : g_isles) if (i->wnd == h) me = i.get();
    if (!me) { if (msg == WM_APP + 72) delete (IslandPic*)lp; return DefWindowProcW(h, msg, wp, lp); } // sombra, ou ainda sendo criada
    IslandUse use(me);
    switch (msg) {
    case WM_TIMER: {
        Island& n = g_is;
        if (wp == 1) {
            IslandVisible();
            if (n.open) {
                IslandRead(false);
                // o cursor pode sair sem avisar, ao soltar um arquivo: quem fecha é este tempo
                if (IslandHover() && !n.menu && !IslandReceiving() && IslandMs() - n.openT0 > 1500 * IslandRate() && !IslandOver(true)) IslandSetOpen(false);
            } else if (n.lay[1].cur <= 0) MusicSync();
        } else if (wp == 3) {
            KillTimer(h, 3); n.arming = false;
            if (!n.menu && IslandOver(false)) IslandSetOpen(true);
            return 0;
        } else if (wp == 4) {
            if (IslandOver(false) || n.menu || IslandReceiving()) KillTimer(h, 4);
            else if (!IslandOver(true)) IslandSetOpen(false); // no lugar antigo: espera e confere de novo
            return 0;
        } else if (wp == 6) { // clique fora fecha
            bool down = false;
            for (int k : {VK_LBUTTON, VK_RBUTTON, VK_MBUTTON}) down |= (GetAsyncKeyState(k) & 0x8001) != 0;
            if (down && !n.menu && !IslandReceiving() && !IslandOver(false)) IslandSetOpen(false);
            return 0;
        } else if (wp == 7) {
            KillTimer(h, 7);
            if (IslandOver(false) || n.menu) return 0; // ao sair, WM_MOUSELEAVE conta de novo
            n.near_ = false;
            IslandRender(true);
            return 0;
        } else if (wp == 8) { // o menu, sem o foco, não fecha sozinho ao clicar fora
            POINT c; GetCursorPos(&c);
            wchar_t cls[16] = {}; GetClassNameW(WindowFromPoint(c), cls, 16);
            if ((GetAsyncKeyState(VK_ESCAPE) & 0x8000) || (wcscmp(cls, L"#32768") && ((GetAsyncKeyState(VK_LBUTTON) | GetAsyncKeyState(VK_RBUTTON)) & 0x8000))) EndMenu();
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
        if (n.drag || ((wp & MK_LBUTTON) && n.press < 0 && (abs(GET_X_LPARAM(lp) - n.pressAt.x) > GetSystemMetrics(SM_CXDRAG) || abs(GET_Y_LPARAM(lp) - n.pressAt.y) > GetSystemMetrics(SM_CYDRAG)))) {
            IslandDragTo();
            return 0;
        }
        TRACKMOUSEEVENT te = {sizeof(te), TME_LEAVE, h, 0}; TrackMouseEvent(&te);
        KillTimer(h, 4);
        if (!n.open) {
            KillTimer(h, 7);
            if (IslandHides() && !n.near_) { n.near_ = true; IslandRender(true); }
            if (IslandHover() && !n.menu && !n.arming && !n.still && !n.press) { n.arming = true; SetTimer(h, 3, 150, nullptr); }
            return 0;
        }
        if (IslandMs() - n.tabT0 > 600 * IslandRate()) n.keep = {};
        const int hot = IslandHit({GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        if (hot != n.hot) { n.hot = hot; IslandRender(true); }
        return 0;
    }
    case WM_MOUSELEAVE:
        KillTimer(h, 3); g_is.arming = g_is.still = false;
        if (g_is.drag) return 0;
        if (g_is.open && IslandHover()) SetTimer(h, 4, 400, nullptr);
        else if (!g_is.open && g_is.near_) SetTimer(h, 7, 400, nullptr);
        if (g_is.hot) { g_is.hot = 0; IslandRender(true); }
        return 0;
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_LBUTTONDOWN: { // -1: a ilha fechada; -2: um espaço vazio da ilha aberta. Os dois servem para arrastar
        Island& n = g_is;
        n.pressAt = {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        const int hit = n.open ? IslandHit(n.pressAt) : 0;
        n.press = hit ? hit : n.open ? -2 : -1;
        if (n.press < 0) { KillTimer(h, 3); n.arming = false; SetCapture(h); }
        return 0;
    }
    case WM_CAPTURECHANGED: g_is.press = 0; IslandDragEnd(false); return 0; // outro programa tomou o mouse: volta ao lugar de antes
    case WM_LBUTTONUP: {
        Island& n = g_is;
        const int was = n.press; n.press = 0;
        const bool moved = n.drag;
        IslandDragEnd(true);
        if (GetCapture() == h) ReleaseCapture();
        if (moved) return 0;
        if (!n.open) { if (was == -1) IslandSetOpen(true); return 0; }
        const int id = IslandHit({GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        if (id && id == was) IslandAct(id, (float)GET_X_LPARAM(lp));
        return 0;
    }
    case WM_SETCURSOR: SetCursor(LoadCursor(nullptr, g_is.drag ? IDC_SIZEALL : !g_is.open || g_is.hot ? IDC_HAND : IDC_ARROW)); return TRUE;
    case WM_RBUTTONUP: {
        POINT pt; GetCursorPos(&pt);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, T(L"Configurações", L"Settings", L"Configuración"));
        AppendMenuW(m, MF_STRING, 2, T(L"Ocultar a ilha", L"Hide the island", L"Ocultar la isla"));
        g_is.menu = true;
        SetTimer(h, 8, 30, nullptr);
        int cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, nullptr);
        KillTimer(h, 8);
        g_is.menu = false;
        DestroyMenu(m);
        if (g_is.near_ && !g_is.open) SetTimer(h, 7, 400, nullptr);
        if (cmd == 1) { IslandSetOpen(false); OpenSettingsIsland(); }
        else if (cmd == 2) { WriteDword(L"Island", 0); PostMessageW(h, WM_APP + 70, 0, 0); } // fecha fora do laço do menu
        return 0;
    }
    case WM_APP + 70: IslandSync(); return 0;
    case WM_DISPLAYCHANGE: PostMessageW(h, WM_APP + 70, 0, 0); break; // monitor ligado, desligado ou trocado
    case WM_SETTINGCHANGE: case WM_DPICHANGED: IslandRender(true); break;
    }
    return DefWindowProcW(h, msg, wp, lp);
}

// ---------- monitores ----------
struct IslandMon { HMONITOR mon; std::wstring dev; bool primary; LONG x; };
static std::vector<IslandMon> IslandMonList() { // o principal primeiro, depois da esquerda para a direita
    std::vector<IslandMon> v;
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR m, HDC, LPRECT, LPARAM lp) -> BOOL {
        MONITORINFOEXW mi = {}; mi.cbSize = sizeof(mi);
        if (GetMonitorInfoW(m, &mi)) ((std::vector<IslandMon>*)lp)->push_back({m, mi.szDevice, (mi.dwFlags & MONITORINFOF_PRIMARY) != 0, mi.rcMonitor.left});
        return TRUE;
    }, (LPARAM)&v);
    std::sort(v.begin(), v.end(), [](const IslandMon& a, const IslandMon& b) { return a.primary != b.primary ? a.primary : a.x < b.x; });
    return v;
}
static std::wstring IslandMonKey(const IslandMon& m) { return m.primary ? L"principal" : m.dev; } // "principal" acompanha a troca do monitor principal
static bool IslandMonOn(const IslandMon& m) {
    const std::wstring all = L";" + ReadStr(L"IslandMonitors", L"principal") + L";";
    return all.find(L";" + IslandMonKey(m) + L";") != std::wstring::npos;
}
static void IslandMonToggle(int i) { // pelo menos um fica escolhido; os que estão desligados da tomada continuam na lista
    const auto v = IslandMonList();
    if (i < 0 || i >= (int)v.size()) return;
    const std::wstring key = IslandMonKey(v[i]);
    std::wstring all = L";" + ReadStr(L"IslandMonitors", L"principal") + L";";
    const size_t at = all.find(L";" + key + L";");
    if (at == std::wstring::npos) all += key + L";";
    else {
        if (std::count_if(v.begin(), v.end(), IslandMonOn) < 2) return;
        all.erase(at, key.size() + 1);
    }
    WriteStr(L"IslandMonitors", all.substr(1, all.size() - 2));
}

static void IslandClose() { // tira a ilha da vez
    Island& n = g_is;
    HWND w = n.wnd, sh = n.shadow;
    if (n.drop) { RevokeDragDrop(w); n.drop->Release(); OleUninitialize(); }
    if (g_isf.at == w) { g_isf.over.clear(); g_isf.zone = -1; g_isf.at = nullptr; }
    n = Island();
    DestroyWindow(w); DestroyWindow(sh);
}
static void IslandCreate(const IslandMon& m) {
    static bool reg = false;
    if (!reg) { WNDCLASSW wc = {}; wc.lpfnWndProc = IslandProc; wc.hInstance = g_inst; wc.lpszClassName = L"VizuIsland"; RegisterClassW(&wc); reg = true; }
    Island* free_ = nullptr;
    for (auto& i : g_isles) if (!i->wnd) free_ = i.get();
    if (!free_) { g_isles.push_back(std::make_unique<Island>()); free_ = g_isles.back().get(); }
    IslandUse use(free_);
    Island& n = g_is;
    MONITORINFO mi = {sizeof(mi)}; GetMonitorInfoW(m.mon, &mi);
    const LONG x = (mi.rcWork.left + mi.rcWork.right) / 2, y = mi.rcWork.top; // já nasce no monitor dela: a escala é a de lá
    const DWORD ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE;
    n = Island();
    n.mon = m.mon; n.dev = m.dev;
    n.shadow = CreateWindowExW(ex | WS_EX_TRANSPARENT, L"VizuIsland", L"", WS_POPUP, x, y, 10, 10, nullptr, nullptr, g_inst, nullptr);
    n.wnd = CreateWindowExW(ex, L"VizuIsland", L"Vizu", WS_POPUP, x, y, 10, 10, n.shadow, nullptr, g_inst, nullptr); // dona = sombra: a ilha fica sempre por cima dela
    if (SUCCEEDED(OleInitialize(nullptr))) {
        n.drop = new IslandDrop(&n);
        if (FAILED(RegisterDragDrop(n.wnd, n.drop))) { n.drop->Release(); n.drop = nullptr; OleUninitialize(); }
    }
    if (g_rec.state) IslandCapture(false);
    n.near_ = IslandHides();
    IslandRender(true);
    ShowWindow(n.shadow, SW_SHOWNOACTIVATE); ShowWindow(n.wnd, SW_SHOWNOACTIVATE);
    SetTimer(n.wnd, 1, 1000, nullptr);
    if (n.near_) SetTimer(n.wnd, 7, 2500, nullptr); // a pílula se apresenta e depois se esconde
}
// Deixa uma ilha em cada monitor escolhido. Se nenhum dos escolhidos está ligado, usa o principal.
static void IslandSync() {
    IslandSetSpeed();
    std::vector<IslandMon> want;
    if (IslandOn()) {
        const auto all = IslandMonList();
        for (const IslandMon& m : all) if (IslandMonOn(m)) want.push_back(m);
        if (want.empty() && !all.empty()) want.push_back(all[0]);
    }
    IslandEach([&] {
        auto it = std::find_if(want.begin(), want.end(), [](const IslandMon& m) { return m.dev == g_is.dev; });
        if (it == want.end()) { IslandClose(); return; }
        g_is.mon = it->mon; want.erase(it);
        IslandRender(true);
    });
    for (const IslandMon& m : want) IslandCreate(m);
    MusicSync();
    NotchRender(); // o trilho de IA no topo abre espaço para a ilha
}
