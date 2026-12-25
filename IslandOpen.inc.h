// IslandOpen.inc.h - ilha aberta: as abas Início, Música, Agenda, Arquivos (IslandFiles.inc.h) e IA.
// Incluído no Island.inc.h (usa g_is, media::Engine, LoadAgenda, AiProvider, BatDev, PerfSample e MusicCover).
// Cada aba é desenhada por IslandPanel e registra o que é clicável em g_is.hits; IslandAct executa.

enum { kIgHome, kIgMusic, kIgAgenda, kIgFiles, kIgAi, kIgCount };
enum { kIhTab0 = 1, kIhGear = 10, kIhToAgenda, kIhToMusic, kIhPrev, kIhPlay, kIhNext, kIhSeek, kIhEvent, kIhSign, kIhDay0 = 30,
       kIhFile0 = 50, kIhCut0 = 60, kIhConv = 70, kIhClear, kIhFmt0 };

static const char* const kIsIcon[kIgCount] = {
    "M3 10.5L12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1z",
    "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0a3 3 0 1 1 6 0M21 16a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
    "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM16 2v4M8 2v4M3 10h18",
    "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z",
    "M21 12a9 9 0 1 1-4.5-7.8M12 8l1.2 2.8L16 12l-2.8 1.2L12 16l-1.2-2.8L8 12l2.8-1.2z"};

static bool IslandHover() { return ReadDword(L"IslandOpen", 0) == 1; } // abre ao passar o cursor (0 = ao clicar)

// Curva de Bézier de animação (como a cubic-bezier do CSS): t em 0..1.
static float IsBezier(float x1, float y1, float x2, float y2, float t) {
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    auto at = [](float a, float b, float u) { float v = 1 - u; return 3 * v * v * u * a + 3 * v * u * u * b + u * u * u; };
    float lo = 0, hi = 1;
    for (int i = 0; i < 16; ++i) { float m = (lo + hi) / 2; (at(x1, x2, m) < t ? lo : hi) = m; }
    return at(y1, y2, (lo + hi) / 2);
}
static float IsOut(float t) { return IsBezier(0.23f, 1, 0.32f, 1, t); }

// O que a ilha aberta mostra. Lido ao abrir e a cada segundo; o desenho só consulta.
struct IslandData {
    std::vector<AgendaItem> items;
    ULONGLONG itemsAt = 0, batAt = 0, diskAt = 0;
    clean::Disk disk;
    AiProvider ai[2];
    std::wstring bat;
};
static IslandData g_isd;

static void IslandRead(bool opening) {
    IslandData& d = g_isd;
    const ULONGLONG t = GetTickCount64();
    if (opening || t - d.itemsAt > 10000) {
        SYSTEMTIME n; GetLocalTime(&n);
        d.items = AgendaAll(AddDays(n, -7), 15); d.itemsAt = t;
        std::sort(d.items.begin(), d.items.end(), [](const AgendaItem& a, const AgendaItem& b) { return Minutes(a.when) < Minutes(b.when); });
    }
    if (opening || t - d.diskAt > 30000) { d.disk = clean::SystemDisk(); d.diskAt = t; }
    if (!g_wd[kWPerf].wnd) PerfSample();
    if (!g_wd[kWBat].wnd && (!d.batAt || t - d.batAt > 60000)) { d.batAt = t; BatRefresh(g_is.wnd); }
    { std::lock_guard<std::mutex> lk(g_batMx); d.bat = g_bat.empty() ? L"" : g_bat[0].name + (g_bat[0].pct >= 0 ? L" " + std::to_wstring(g_bat[0].pct) + L"%" : L""); }
    if (g_is.tab == kIgAi) AiRefresh(g_nt.wnd ? g_nt.wnd : g_is.wnd, false); // no máximo uma consulta a cada 5 min
    { std::lock_guard<std::mutex> lk(g_aiMx); d.ai[0] = g_ai[0]; d.ai[1] = g_ai[1]; }
}

static std::vector<const AgendaItem*> IslandDay(const SYSTEMTIME& d) {
    std::vector<const AgendaItem*> r;
    for (const AgendaItem& a : g_isd.items) if (SameDay(a.when, d)) r.push_back(&a);
    return r;
}
static SYSTEMTIME IslandWeekDay(int i) { // i: 0 = segunda desta semana
    SYSTEMTIME n; GetLocalTime(&n);
    return AddDays(n, i - (DayOfWeek(n) + 6) % 7);
}
static std::wstring DayShort(int dow) { // "QUA" vira "Qua"
    std::wstring d = WeekName(dow, true);
    if (d.size() > 1) CharLowerBuffW(&d[1], (DWORD)d.size() - 1);
    return d;
}
static std::wstring IslandDur(int m) {
    wchar_t b[32];
    if (m < 60) swprintf(b, 32, L"%d min", m); else if (m % 60) swprintf(b, 32, L"%d h %02d", m / 60, m % 60); else swprintf(b, 32, L"%d h", m / 60);
    return b;
}
static std::wstring IslandHM(const SYSTEMTIME& t) { wchar_t b[16]; swprintf(b, 16, L"%02d:%02d", t.wHour, t.wMinute); return b; }

static bool IslandAiEmpty() { return g_isd.ai[0].w5h.pct < 0 && g_isd.ai[1].w5h.pct < 0; }
static float IslandFilesH(); // IslandFiles.inc.h
static float IslandPanelH(int tab, bool music) { // altura do conteúdo, em px a 100 %
    switch (tab) {
    case kIgHome: return 146;
    case kIgMusic: return music ? 124.0f : 132.0f;
    case kIgAgenda: return 100 + 40.0f * max(1, min(4, (int)IslandDay(IslandWeekDay(g_is.day)).size()));
    case kIgAi: return IslandAiEmpty() ? 160.0f : 108.0f;
    default: return IslandFilesH();
    }
}

struct IsColors { D2D1_COLOR_F bg, text, text2, acc, onAcc, card, card2, line, track; bool light; };
static IsColors IslandColors(const ui::Theme& th) {
    IsColors c;
    c.light = !th.dark;
    c.bg = ui::Rgba(th.neon ? 0x0E0F12 : th.classic ? 0x1B1E23 : th.dark ? 0x17171A : 0xFFFFFF);
    c.text = th.text; c.text2 = th.text2; c.acc = th.accent; c.onAcc = th.onAccent; c.track = th.track;
    c.card = th.dark ? ui::Rgba(0xFFFFFF, th.neon ? 0.045f : 0.055f) : ui::Rgba(0xF5F6F8);
    c.card2 = th.dark ? ui::Rgba(0xFFFFFF, 0.09f) : ui::Rgba(0xECEEF1);
    c.line = th.dark ? ui::Rgba(0xFFFFFF, 0.10f) : ui::Rgba(0xDFE3E8);
    return c;
}

// Um quadro do desenho: tamanhos em px a 100 % (multiplicados por s aqui dentro), opacidade geral e registro de cliques.
struct IsDraw {
    ui::Painter& p; const IsColors& c; float s, a; bool live;
    D2D1_COLOR_F k(D2D1_COLOR_F q, float m = 1) const { q.a *= a * m; return q; }
    D2D1_RECT_F box(float x, float y, float w, float h) const { return D2D1::RectF(x, y, x + w * s, y + h * s); }
    // Registra a área e devolve o quanto o cursor está sobre ela (0 a 1, com transição).
    float hit(int id, const D2D1_RECT_F& r) {
        if (!live) return 0;
        g_is.hits.push_back({r, id});
        return g_is.an.Get(1000 + id, g_is.hot == id ? 1.0f : 0.0f, 140);
    }
    void ring(int id, const D2D1_RECT_F& r, float rad, float off = 2) { // foco do teclado
        if (!live || g_is.focus != id) return;
        off *= s; p.Stroke(D2D1::RectF(r.left - off, r.top - off, r.right + off, r.bottom + off), rad + off, k(c.acc), 2 * s);
    }
    void card(const D2D1_RECT_F& r, float rad, float hot = 0) {
        p.Fill(r, rad, k(ui::Mix(c.card, c.card2, hot)));
        if (c.light) p.Stroke(r, rad, k(c.line), 1 * s);
    }
    void text(const std::wstring& t, float x, float y, float w, float h, float size, D2D1_COLOR_F q, bool medium = false, DWRITE_TEXT_ALIGNMENT al = DWRITE_TEXT_ALIGNMENT_LEADING) {
        p.Text(t, D2D1::RectF(x, y, x + w, y + h * s), size, k(q), medium ? DWRITE_FONT_WEIGHT_MEDIUM : DWRITE_FONT_WEIGHT_NORMAL, al);
    }
    void icon(const char* d, float x, float y, float size, D2D1_COLOR_F q, float stroke = 1.8f) { p.Feather(d, box(x, y, size, size), size * s, k(q), stroke); }
    void bar(float x, float y, float w, double f, D2D1_COLOR_F q) {
        p.Fill(D2D1::RectF(x, y, x + w, y + 4 * s), 2 * s, k(c.track));
        float v = (float)(w * max(0.0, min(1.0, f)));
        if (v > 0) p.Fill(D2D1::RectF(x, y, x + max(v, 4 * s), y + 4 * s), 2 * s, k(q));
    }
    float button(int id, const std::wstring& t, float right, float y, const char* ic = nullptr, bool center = false) { // devolve a largura
        float w = p.Measure(t, 13, DWRITE_FONT_WEIGHT_MEDIUM) + (28 + (ic ? 21 : 0)) * s;
        float x = center ? right - w / 2 : right - w;
        D2D1_RECT_F r = D2D1::RectF(x, y, x + w, y + 32 * s);
        const float keep = a; if (!id) a *= 0.42f; // sem id: desativado
        float hv = id ? hit(id, r) : 0;
        D2D1_COLOR_F on = c.text; on.a *= 0.17f;
        p.Fill(r, 10 * s, k(ui::Mix(c.card2, on, hv)));
        if (ic) icon(ic, x + 14 * s, y + 9 * s, 14, c.text, 2);
        text(t, x + (14 + (ic ? 21 : 0)) * s, y, w - (28 + (ic ? 21 : 0)) * s + 2 * s, 32, 13, c.text, true);
        if (id) ring(id, r, 10 * s);
        a = keep;
        return w;
    }
    void dashed(const D2D1_RECT_F& r, float rad, D2D1_COLOR_F q) { // contorno tracejado de 1,5 px
        ID2D1Factory* f = nullptr; p.rt->GetFactory(&f);
        ID2D1StrokeStyle* st = nullptr; ID2D1SolidColorBrush* b = nullptr;
        const float dash[2] = {3, 3};
        if (f) f->CreateStrokeStyle(D2D1::StrokeStyleProperties(D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_FLAT, D2D1_LINE_JOIN_ROUND, 10, D2D1_DASH_STYLE_CUSTOM), dash, 2, &st);
        if (SUCCEEDED(p.rt->CreateSolidColorBrush(q, &b))) {
            float i = 0.75f * s;
            p.rt->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left + i, r.top + i, r.right - i, r.bottom - i), rad - i, rad - i), b, 1.5f * s, st);
            b->Release();
        }
        if (st) st->Release();
        if (f) f->Release();
    }
    // Estado vazio: contorno tracejado, ícone, título e uma linha de explicação.
    void empty(float x, float y, float w, float h, const char* ic, const std::wstring& t, const std::wstring& sub, bool extra = false) {
        dashed(D2D1::RectF(x, y, x + w, y + h * s), 16 * s, k(c.line));
        float yy = y + (h - (extra ? 114 : 74)) / 2 * s;
        icon(ic, x + w / 2 - 13 * s, yy, 26, c.text2, 1.4f);
        text(t, x + 16 * s, yy + 34 * s, w - 32 * s, 20, 14, c.text, true, DWRITE_TEXT_ALIGNMENT_CENTER);
        text(sub, x + 16 * s, yy + 56 * s, w - 32 * s, 18, 12, c.text2, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
};

// Barrinhas do som: x = esquerda, cy = centro.
static void IslandBars(ui::Painter& p, float x, float cy, float s, bool playing, D2D1_COLOR_F on, D2D1_COLOR_F off) {
    for (int i = 0; i < 4; ++i) {
        static const float ph[4] = {0, 500, 250, 700};
        double k = fmod(g_is.an.now + ph[i], 1800.0) / 900.0; if (k > 1) k = 2 - k;
        float hh = 14 * s * (playing ? g_is.an.reduced ? 0.65f : 0.3f + 0.7f * (float)(k * k * (3 - 2 * k)) : 0.3f), bx = x + i * 4.5f * s;
        p.Fill(D2D1::RectF(bx, cy - hh / 2, bx + 2.5f * s, cy + hh / 2), 1.2f * s, playing ? on : off);
    }
}

#include "IslandFiles.inc.h"

static void IslandPanel(IsDraw& d, int tab, float x, float y, float w, const media::Player* pl) {
    const float s = d.s, R = x + w;
    const IsColors& c = d.c;
    ui::Painter& p = d.p;
    SYSTEMTIME now; GetLocalTime(&now);
    const std::wstring title = !pl ? L"" : pl->title.empty() ? T(L"Sem título", L"Untitled", L"Sin título") : pl->title;
    const D2D1_COLOR_F hole = ui::Rgba(c.light ? 0x000000 : 0xFFFFFF, 0.12f);

    if (tab == kIgHome) {
        const float g = 10 * s, u = (w - 2 * g) / 3.45f, w0 = u * 1.05f, w1 = u * 1.2f;
        // hora
        D2D1_RECT_F r = D2D1::RectF(x, y, x + w0, y + 92 * s);
        d.card(r, 16 * s);
        d.text(IslandHM(now), x + 13 * s, y + 10 * s, w0 - 20 * s, 48, 42, c.text, true);
        std::wstring dn = WeekName(now.wDayOfWeek, false), date;
        dn = dn.substr(0, dn.find(L'-')); // "Quarta-feira" vira "Quarta"
        date = i18n::Current() == 1 ? dn + L", " + MonthName(now.wMonth) + L" " + std::to_wstring(now.wDay) : dn + L", " + std::to_wstring(now.wDay) + L" de " + MonthName(now.wMonth);
        d.text(date, x + 14 * s, y + 64 * s, w0 - 20 * s, 16, 12, c.text2);
        // agenda: o próximo de hoje
        const AgendaItem* ev = nullptr; LONGLONG m = 0;
        for (const AgendaItem* a : IslandDay(now)) if (!a->allDay && !a->cont && (m = Minutes(a->when) - Minutes(now)) >= 0) { ev = a; break; }
        float x1 = x + w0 + g;
        r = D2D1::RectF(x1, y, x1 + w1, y + 92 * s);
        d.card(r, 16 * s, d.hit(kIhToAgenda, r)); d.ring(kIhToAgenda, r, 16 * s);
        wchar_t b[64];
        std::wstring top = T(L"Agenda", L"Agenda", L"Agenda");
        if (ev && m == 0) top = T(L"Agora", L"Now", L"Ahora");
        else if (ev && m <= 60) { swprintf(b, 64, T(L"Em %lld min", L"In %lld min", L"En %lld min"), m); top = b; }
        else if (ev) top = T(L"Hoje", L"Today", L"Hoy");
        d.text(top, x1 + 14 * s, y + 12 * s, w1 - 28 * s, 16, 12, c.text2);
        d.text(ev ? ev->title : T(L"Nenhum evento hoje", L"No events today", L"Ningún evento hoy"), x1 + 14 * s, y + 44 * s, w1 - 28 * s, 20, 14, c.text, true);
        d.text(ev ? IslandHM(ev->when) + L" · " + IslandDur(ev->dur) : T(L"Dia livre", L"Free day", L"Día libre"), x1 + 14 * s, y + 64 * s, w1 - 28 * s, 16, 12, c.text2);
        // música
        float x2 = x1 + w1 + g;
        r = D2D1::RectF(x2, y, R, y + 92 * s);
        d.card(r, 16 * s, d.hit(kIhToMusic, r)); d.ring(kIhToMusic, r, 16 * s);
        d.text(!pl ? T(L"Música", L"Music", L"Música") : pl->playing() ? T(L"Tocando", L"Playing", L"Sonando") : T(L"Pausada", L"Paused", L"En pausa"), x2 + 14 * s, y + 12 * s, w1 - 28 * s, 16, 12, c.text2);
        float tx = x2 + 14 * s;
        if (pl) { MusicCover(p, *pl, d.box(tx, y + 42 * s, 38, 38), 8.4f * s, d.k(hole), d.k(c.text), d.a); tx += 50 * s; }
        else { d.icon(kIsIcon[kIgMusic], tx, y + 48 * s, 26, c.text2, 1.4f); tx += 38 * s; }
        d.text(pl ? title : T(L"Nada tocando", L"Nothing playing", L"Nada sonando"), tx, y + 43 * s, R - 12 * s - tx, 20, 14, c.text, true);
        d.text(pl ? (pl->artist.empty() ? MusicAppName(pl->app) : pl->artist) : T(L"Abra um player", L"Open a player", L"Abre un reproductor"), tx, y + 63 * s, R - 12 * s - tx, 16, 12, c.text2);
        // disco, desempenho e bateria
        r = D2D1::RectF(x, y + 102 * s, R, y + 146 * s);
        d.card(r, 16 * s);
        struct { const char* ic; std::wstring t; } low[3] = {
            {"M22 12H2M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01",
             g_isd.disk.total ? CleanSize(g_isd.disk.free) + T(L" livres", L" free", L" libres") : L"—"},
            {"M22 12h-4l-3 9L9 3l-3 9H2", g_perf.slow ? T(L"PC lento", L"PC is slow", L"PC lento") : T(L"PC leve", L"PC running fine", L"PC ligero")},
            {"M3 7h14a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2zM23 11v2M5 11v2M9 11v2", g_isd.bat.empty() ? T(L"Sem acessórios", L"No accessories", L"Sin accesorios") : g_isd.bat}};
        const float cw = (w - 28 * s) / 3;
        for (int i = 0; i < 3; ++i) {
            float cx = x + 14 * s + i * cw;
            d.icon(low[i].ic, cx, y + 116 * s, 16, c.text2);
            d.text(low[i].t, cx + 25 * s, y + 102 * s, cw - 33 * s, 44, 13, c.text);
        }
    } else if (tab == kIgMusic) {
        if (!pl) { d.empty(x, y, w, 132, kIsIcon[kIgMusic], T(L"Nada tocando", L"Nothing playing", L"Nada sonando"), T(L"Abra o Spotify, o YouTube ou outro player.", L"Open Spotify, YouTube or another player.", L"Abre Spotify, YouTube u otro reproductor.")); return; }
        MusicCover(p, *pl, d.box(x, y + 6 * s, 112, 112), 20 * s, d.k(hole), d.k(c.text), d.a);
        const float tx = x + 130 * s, tw = R - tx;
        d.text(title, tx, y, tw - 36 * s, 24, 18, c.text, true);
        d.text(pl->artist.empty() ? MusicAppName(pl->app) : pl->artist + L" · " + MusicAppName(pl->app), tx, y + 24 * s, tw - 36 * s, 18, 13, c.text2);
        IslandBars(p, R - 16 * s, y + 21 * s, s, pl->playing(), d.k(c.acc), d.k(c.text2));
        const bool dur = pl->duration > 0;
        d.bar(tx, y + 56 * s, tw, dur ? (double)pl->position / pl->duration : 0, c.text);
        if (dur && pl->can.seek) { D2D1_RECT_F r = D2D1::RectF(tx, y + 48 * s, R, y + 68 * s); d.hit(kIhSeek, r); }
        d.text(MusicTime(pl->position), tx, y + 63 * s, tw / 2, 18, 12, c.text2);
        d.text(dur ? MusicTime(pl->duration) : std::wstring(T(L"Ao vivo", L"Live", L"En vivo")), tx + tw / 2, y + 63 * s, tw / 2, 18, 12, c.text2, false, DWRITE_TEXT_ALIGNMENT_TRAILING);
        for (int i = 0; i < 3; ++i) {
            const bool ok = i == 0 ? pl->can.prev : i == 2 ? pl->can.next : true;
            D2D1_RECT_F r = d.box(tx + i * 46 * s, y + 84 * s, 40, 40);
            float hv = ok ? d.hit(kIhPrev + i, r) : 0;
            if (i == 1) p.Fill(r, 20 * s, d.k(c.text, 1 - 0.12f * hv)); else if (hv > 0) p.Fill(r, 20 * s, d.k(c.card2, hv));
            MusicGlyph(p, i == 0 ? 0 : i == 2 ? 3 : pl->playing() ? 2 : 1, (r.left + r.right) / 2, (r.top + r.bottom) / 2, 15 * s, i == 1 ? d.k(c.bg) : d.k(c.text, ok ? 1 : 0.42f));
            if (ok) d.ring(kIhPrev + i, r, 20 * s);
        }
    } else if (tab == kIgAgenda) {
        const float g = 4 * s, dw = (w - 6 * g) / 7;
        for (int i = 0; i < 7; ++i) {
            SYSTEMTIME t = IslandWeekDay(i);
            const bool sel = i == g_is.day;
            D2D1_RECT_F r = D2D1::RectF(x + i * (dw + g), y, x + i * (dw + g) + dw, y + 48 * s);
            float hv = d.hit(kIhDay0 + i, r);
            if (sel) { p.Fill(r, 13 * s, d.k(c.card2)); float in = 0.75f * s; p.Stroke(D2D1::RectF(r.left + in, r.top + in, r.right - in, r.bottom - in), 13 * s - in, d.k(c.acc), 1.5f * s); }
            else if (hv > 0) p.Fill(r, 13 * s, d.k(c.card, hv));
            d.text(DayShort(DayOfWeek(t)), r.left, y + 6 * s, dw, 16, 12, c.text2, false, DWRITE_TEXT_ALIGNMENT_CENTER);
            d.text(std::to_wstring(t.wDay), r.left, y + 22 * s, dw, 19, 15, c.text, true, DWRITE_TEXT_ALIGNMENT_CENTER);
            if (!IslandDay(t).empty()) { float cx = (r.left + r.right) / 2 + 15 * s; p.Fill(d.box(cx, y + 26 * s, 4, 4), 2 * s, d.k(c.text2)); }
            d.ring(kIhDay0 + i, r, 13 * s);
        }
        const SYSTEMTIME day = IslandWeekDay(g_is.day);
        const auto ev = IslandDay(day);
        const int n = max(1, min(4, (int)ev.size()));
        float yy = y + 58 * s;
        d.card(D2D1::RectF(x, yy, R, yy + n * 40 * s), 16 * s);
        if (ev.empty()) d.text(T(L"Nenhum evento neste dia.", L"No events on this day.", L"Ningún evento este día."), x, yy, w, 40, 14, c.text2, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        for (int i = 0; i < n && !ev.empty(); ++i, yy += 40 * s) {
            if (i) p.Fill(D2D1::RectF(x, yy, R, yy + 1 * s), 0, d.k(c.line));
            if (i == 3 && ev.size() > 4) { // não cabe tudo: o resto fica na janela da Agenda
                wchar_t b[64]; swprintf(b, 64, T(L"Mais %d na Agenda", L"%d more in the Agenda", L"%d más en la Agenda"), (int)ev.size() - 3);
                d.text(b, x + 14 * s, yy, w - 28 * s, 40, 13, c.text2);
                break;
            }
            d.text(ev[i]->allDay ? T(L"Dia", L"Day", L"Día") : IslandHM(ev[i]->when), x + 14 * s, yy, 52 * s, 40, 14, c.text, true);
            d.text(ev[i]->title, x + 76 * s, yy, w - 170 * s, 40, 14, c.text);
            if (ev[i]->dur && !ev[i]->allDay) d.text(IslandDur(ev[i]->dur), R - 84 * s, yy, 70 * s, 40, 12, c.text2, false, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
        yy = y + (68 + n * 40) * s;
        std::wstring mn = MonthName(day.wMonth); CharUpperBuffW(&mn[0], 1);
        d.text(mn, x, yy, w / 2, 32, 12, c.text2);
        d.button(kIhEvent, T(L"Novo evento", L"New event", L"Nuevo evento"), R, yy, "M12 5v14M5 12h14");
    } else if (tab == kIgFiles) {
        IslandFilesPanel(d, x, y, w);
    } else {
        const std::wstring sign = ClaudeExe().empty() ? T(L"Instalar o Claude Code e entrar", L"Install Claude Code and sign in", L"Instalar Claude Code e iniciar sesión")
                                                      : T(L"Entrar no Claude Code", L"Sign in to Claude Code", L"Iniciar sesión en Claude Code");
        const int st = g_isd.ai[0].state;
        const bool needs = st == 2 || st == 3;
        if (IslandAiEmpty()) {
            d.empty(x, y, w, 160, kIsIcon[kIgAi], st == 0 ? T(L"Lendo o uso…", L"Reading usage…", L"Leyendo el uso…") : T(L"Sem dados de uso", L"No usage data", L"Sin datos de uso"),
                    needs ? T(L"Entre no Claude Code para ver os limites.", L"Sign in to Claude Code to see the limits.", L"Inicia sesión en Claude Code para ver los límites.") : st == 0 ? L"" : AiStateText(st, 0), needs);
            if (needs) d.button(kIhSign, sign, x + w / 2, y + 105 * s, nullptr, true);
            return;
        }
        const bool left = ReadDword(L"AiShowLeft", 0) != 0;
        const float g = 10 * s, cw = (w - g) / 2;
        for (int i = 0; i < 2; ++i) {
            const AiProvider& a = g_isd.ai[i];
            const float cx = x + i * (cw + g), tx = cx + 102 * s, tw = cw - 116 * s;
            const bool ok = a.fetchedMs && a.w5h.pct >= 0;
            const double u5 = a.w5h.pct, uw = a.week.pct;
            D2D1_RECT_F r = D2D1::RectF(cx, y, cx + cw, y + 108 * s);
            const bool click = i == 0 && !ok && needs;
            d.card(r, 16 * s, click ? d.hit(kIhSign, r) : 0);
            auto level = [&](double v) { return v >= NotchCrit() ? ui::Rgba(c.light ? 0xD93A2E : 0xFF5A52) : v >= NotchWarn() ? ui::Rgba(c.light ? 0xB97A00 : 0xF2B824) : c.acc; };
            NotchRing(p.rt, D2D1::Point2F(cx + 52 * s, y + 54 * s), 33 * s, 6 * s, ok ? u5 : 0, d.k(c.track), d.k(ok ? level(u5) : c.track));
            wchar_t b[96];
            if (ok) swprintf(b, 96, L"%.0f%%", left ? max(0.0, 100 - u5) : u5); else wcscpy(b, L"—");
            d.text(b, cx + 14 * s, y + 16 * s, 76 * s, 76, 17, ok ? c.text : c.text2, true, DWRITE_TEXT_ALIGNMENT_CENTER);
            d.text(a.name, tx, y + 10 * s, tw, 20, 14, c.text, true);
            if (!ok) { p.Paragraph(click ? sign : std::wstring(AiStateText(a.state, i)), tx, y + 34 * s, tw, 12, d.k(click ? c.text : c.text2)); if (click) d.ring(kIhSign, r, 16 * s); continue; }
            d.text(left ? T(L"Limite de 5 h · restante", L"5-hour limit · left", L"Límite de 5 h · restante") : T(L"Limite de 5 h · usado", L"5-hour limit · used", L"Límite de 5 h · usado"), tx, y + 31 * s, tw, 16, 12, c.text2);
            std::wstring back = AiResetText(a.w5h.resetMs);
            if (!back.empty()) CharUpperBuffW(&back[0], 1);
            d.text(back, tx, y + 47 * s, tw, 16, 12, c.text2);
            if (uw >= 0) {
                d.bar(tx, y + 70 * s, tw, uw / 100, level(uw));
                swprintf(b, 96, T(L"Semanal %.0f%%", L"Weekly %.0f%%", L"Semanal %.0f%%"), left ? max(0.0, 100 - uw) : uw);
                d.text(b, tx, y + 79 * s, tw, 16, 12, c.text2);
            }
        }
    }
}
