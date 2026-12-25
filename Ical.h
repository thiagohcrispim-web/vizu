// Ical.h - lê um calendário iCal (RFC 5545) e devolve os compromissos na hora deste PC. Só leitura.
// Não usa Windows nem internet: o GoogleCal.inc.h baixa o arquivo, e tests/ical_tests.cpp testa as regras daqui.
// Horas são segundos desde 1970: "parede" = o que o relógio do lugar mostra; "utc" = o instante.
#pragma once
#include <algorithm>
#include <cstdint>
#include <cstdlib>
#include <functional>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ical {

typedef int64_t i64;
static const i64 kDay = 86400;
static const size_t kMaxFeed = 20u << 20;   // 20 MB de arquivo
static const size_t kMaxOut = 50000;        // compromissos na janela pedida

// ---------- link ----------

// Só o endereço iCal do Google Agenda, por https. Devolve o caminho (o que vem depois do servidor) ou vazio.
static const char kHost[] = "calendar.google.com";
inline std::string LinkPath(std::string link) {
    const char* ws = " \t\r\n\"<>";
    link.erase(0, link.find_first_not_of(ws));
    link.erase(link.find_last_not_of(ws) + 1);
    const std::string head = std::string("https://") + kHost;
    if (link.size() > 2000 || link.size() <= head.size()) return "";
    for (size_t i = 0; i < head.size(); ++i) if ((link[i] >= 'A' && link[i] <= 'Z' ? link[i] + 32 : link[i]) != head[i]) return "";
    const std::string path = link.substr(head.size());
    for (unsigned char c : path) if (c <= 32 || c >= 127 || c == '\\' || c == '#') return "";
    const size_t q = path.find('?');
    const std::string bare = path.substr(0, q);
    if (bare.rfind("/calendar/ical/", 0) != 0 || bare.size() < 5 || bare.compare(bare.size() - 4, 4, ".ics") != 0) return "";
    return path;
}

// ---------- datas ----------

inline i64 FloorDiv(i64 a, i64 b) { return a / b - (a % b < 0); }
inline i64 DayOf(i64 t) { return FloorDiv(t, kDay); }
inline i64 Civil(int y, int m, int d) { // dias desde 1970-01-01
    y -= m <= 2;
    const i64 era = FloorDiv(y, 400), yoe = y - era * 400, doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    return era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
}
inline void FromCivil(i64 z, int& y, int& m, int& d) {
    z += 719468;
    const i64 era = FloorDiv(z, 146097), doe = z - era * 146097, yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    const i64 doy = doe - (365 * yoe + yoe / 4 - yoe / 100), mp = (5 * doy + 2) / 153;
    d = (int)(doy - (153 * mp + 2) / 5 + 1); m = (int)(mp < 10 ? mp + 3 : mp - 9); y = (int)(yoe + era * 400 + (m <= 2));
}
inline int DaysIn(int y, int m) { return m == 2 ? 28 + ((y % 4 == 0 && y % 100 != 0) || y % 400 == 0) : 30 + ((m + m / 8) & 1); }
inline int Dow(i64 day) { return (int)(((day + 4) % 7 + 7) % 7); } // 0 = domingo

// ---------- repetição (RRULE) ----------

struct Rule {
    enum Freq { kNone, kDaily, kWeekly, kMonthly, kYearly } freq = kNone;
    int interval = 1, count = 0, wkst = 1;
    bool hasUntil = false, untilDate = false, untilUtc = false; i64 until = 0;
    std::vector<int> month, mday, setpos;
    std::vector<std::pair<int, int>> wday; // {ordem (0 = todas), dia da semana}
};

// ---------- fuso (VTIMEZONE) ----------

struct Zone {
    std::string id;
    struct Shift { i64 at; int from, to; };  // na hora de parede anterior à mudança
    std::vector<Shift> shifts;               // em ordem
    i64 ToUtc(i64 wall) const {
        if (shifts.empty()) return wall;
        int off = shifts[0].from;
        // Hora que não existe (o relógio pula) vale pelo fuso de antes; hora que se repete vale a primeira vez.
        for (const Shift& s : shifts) { if (wall < s.at + std::max(0, s.to - s.from)) break; off = s.to; }
        return wall - off;
    }
};

struct When {
    enum Kind { kDate, kFloating, kUtc, kZone } kind = kFloating;
    i64 t = 0; int zone = -1; bool ok = false;
};

struct Event {
    std::string uid, title;
    When start; i64 dur = 0;                 // segundos
    Rule rule; bool hasRule = false, cancelled = false;
    std::vector<When> extra, except;         // RDATE e EXDATE
    When recur;                              // RECURRENCE-ID: este compromisso troca um dia da série
    int seq = 0;
};

struct Feed { std::vector<Event> events; std::vector<Zone> zones; bool ok = false; };

// ---------- leitura ----------

struct Line { std::string name, value; std::vector<std::pair<std::string, std::string>> params;
    const std::string* Param(const char* k) const { for (auto& p : params) if (p.first == k) return &p.second; return nullptr; } };

inline std::string Upper(std::string s) { for (char& c : s) if (c >= 'a' && c <= 'z') c -= 32; return s; }
inline std::vector<std::string> Split(const std::string& s, char sep) {
    std::vector<std::string> r; size_t a = 0;
    for (;;) { const size_t b = s.find(sep, a); r.push_back(s.substr(a, b == std::string::npos ? b : b - a)); if (b == std::string::npos) return r; a = b + 1; }
}
inline bool ParseLine(const std::string& s, Line& l) { // NOME;PARAM="valor":conteúdo
    l = {}; size_t i = s.find_first_of(";:");
    if (i == std::string::npos || !i) return false;
    l.name = Upper(s.substr(0, i));
    while (i < s.size() && s[i] == ';') {
        const size_t eq = s.find('=', i);
        if (eq == std::string::npos) return false;
        const std::string key = Upper(s.substr(i + 1, eq - i - 1)); std::string val; bool quoted = false;
        for (i = eq + 1; i < s.size() && (quoted || (s[i] != ';' && s[i] != ':')); ++i) { if (s[i] == '"') quoted = !quoted; else val += s[i]; }
        l.params.push_back({key, val});
    }
    if (i >= s.size() || s[i] != ':') return false;
    l.value = s.substr(i + 1);
    return true;
}
inline std::string Plain(const std::string& v) { // tira os escapes e deixa numa linha só
    std::string r;
    for (size_t i = 0; i < v.size(); ++i) {
        char c = v[i];
        if (c == '\\' && i + 1 < v.size()) { c = v[++i]; if (c == 'n' || c == 'N') c = ' '; }
        if ((unsigned char)c < 32 || c == 127) c = ' ';
        if (c != ' ' || (!r.empty() && r.back() != ' ')) r += c;
    }
    while (!r.empty() && r.back() == ' ') r.pop_back();
    if (r.size() > 300) { size_t n = 300; while (n && ((unsigned char)r[n] & 0xC0) == 0x80) --n; r.resize(n); } // sem cortar letra no meio
    return r;
}
inline bool Digits(const std::string& s, size_t at, int n, int& out) {
    out = 0;
    if (at + n > s.size()) return false;
    for (int i = 0; i < n; ++i) { const char c = s[at + i]; if (c < '0' || c > '9') return false; out = out * 10 + (c - '0'); }
    return true;
}
inline When ParseWhen(const std::string& v, const std::string* tzid, const std::vector<Zone>& zones) {
    When w; int y, mo, d, h = 0, mi = 0, s = 0;
    if (!Digits(v, 0, 4, y) || !Digits(v, 4, 2, mo) || !Digits(v, 6, 2, d) || y < 1601 || y > 9998 || mo < 1 || mo > 12 || d < 1 || d > DaysIn(y, mo)) return w;
    w.t = Civil(y, mo, d) * kDay; w.kind = When::kDate; w.ok = true;
    if (v.size() == 8) return w;
    if (v[8] != 'T' || !Digits(v, 9, 2, h) || !Digits(v, 11, 2, mi) || !Digits(v, 13, 2, s) || h > 23 || mi > 59 || s > 60) { w.ok = false; return w; }
    w.t += h * 3600 + mi * 60 + std::min(s, 59); w.kind = When::kFloating;
    if (v.size() > 15 && (v[15] == 'Z' || v[15] == 'z')) w.kind = When::kUtc;
    else if (tzid) for (size_t i = 0; i < zones.size(); ++i) if (zones[i].id == *tzid) { w.kind = When::kZone; w.zone = (int)i; }
    return w; // fuso que o arquivo não descreve: vale a hora deste PC
}
inline void ParseWhens(const Line& l, const std::vector<Zone>& zones, std::vector<When>& out) {
    for (std::string v : Split(l.value, ',')) { v = v.substr(0, v.find('/')); const When w = ParseWhen(v, l.Param("TZID"), zones); if (w.ok) out.push_back(w); }
}
inline i64 ParseDuration(const std::string& v) { // P1DT2H30M, P2W
    i64 total = 0, n = 0; bool neg = false;
    for (char c : v) {
        if (c >= '0' && c <= '9') { n = std::min<i64>(n * 10 + (c - '0'), 100000000); continue; }
        if (c == '-') neg = true;
        total += n * (c == 'W' ? 7 * kDay : c == 'D' ? kDay : c == 'H' ? 3600 : c == 'M' ? 60 : c == 'S' ? 1 : 0); n = 0;
    }
    return neg ? 0 : total;
}
inline int ParseOffset(const std::string& v) { // -0300
    int h = 0, m = 0, s = 0;
    if (v.size() < 5 || !Digits(v, 1, 2, h) || !Digits(v, 3, 2, m)) return 0;
    Digits(v, 5, 2, s);
    return (v[0] == '-' ? -1 : 1) * (h * 3600 + m * 60 + s);
}
// false = usa algo que não sabemos repetir: fica só a primeira vez, em vez de dias inventados.
inline bool ParseRule(const std::string& v, Rule& r) {
    r = {};
    static const char* days[] = {"SU", "MO", "TU", "WE", "TH", "FR", "SA"};
    auto day = [](const std::string& s) { for (int i = 0; i < 7; ++i) if (s == days[i]) return i; return -1; };
    auto ints = [](const std::string& s, int lo, int hi, std::vector<int>& out) {
        for (const std::string& x : Split(s, ',')) { const int n = atoi(x.c_str()); if (!n || n < lo || n > hi) return false; out.push_back(n); }
        return true;
    };
    for (const std::string& part : Split(Upper(v), ';')) {
        const size_t eq = part.find('=');
        if (eq == std::string::npos) continue;
        const std::string k = part.substr(0, eq), x = part.substr(eq + 1);
        if (k == "FREQ") r.freq = x == "DAILY" ? Rule::kDaily : x == "WEEKLY" ? Rule::kWeekly : x == "MONTHLY" ? Rule::kMonthly : x == "YEARLY" ? Rule::kYearly : Rule::kNone;
        else if (k == "INTERVAL") { r.interval = atoi(x.c_str()); if (r.interval < 1 || r.interval > 10000) return false; }
        else if (k == "COUNT") { r.count = atoi(x.c_str()); if (r.count < 1) return false; }
        else if (k == "UNTIL") { const When w = ParseWhen(x, nullptr, {}); if (!w.ok) return false; r.hasUntil = true; r.until = w.t; r.untilDate = w.kind == When::kDate; r.untilUtc = w.kind == When::kUtc; }
        else if (k == "WKST") { r.wkst = day(x); if (r.wkst < 0) return false; }
        else if (k == "BYMONTH") { if (!ints(x, 1, 12, r.month)) return false; }
        else if (k == "BYMONTHDAY") { if (!ints(x, -31, 31, r.mday)) return false; }
        else if (k == "BYSETPOS") { if (!ints(x, -366, 366, r.setpos)) return false; }
        else if (k == "BYDAY") {
            for (const std::string& d : Split(x, ',')) {
                if (d.size() < 2) return false;
                const int w = day(d.substr(d.size() - 2)), n = atoi(d.c_str());
                if (w < 0 || n < -53 || n > 53) return false;
                r.wday.push_back({n, w});
            }
        }
        else if (k == "BYYEARDAY" || k == "BYWEEKNO" || ((k == "BYHOUR" || k == "BYMINUTE" || k == "BYSECOND") && x.find(',') != std::string::npos)) return false;
    }
    return r.freq != Rule::kNone;
}

// Chama f(hora de parede) para cada vez da série, em ordem, até f devolver false ou passar de lastDay.
// A primeira vez é sempre o próprio início. budget limita o trabalho com arquivos absurdos.
inline void Each(const Rule& r, i64 start, i64 lastDay, i64& budget, const std::function<bool(i64)>& f) {
    const i64 sd = DayOf(start), tod = start - sd * kDay;
    int sy, sm, sdd; FromCivil(sd, sy, sm, sdd);
    int count = 1;
    if (!f(start) || r.count == 1) return;
    auto has = [](const std::vector<int>& v, int x) { return v.empty() || std::find(v.begin(), v.end(), x) != v.end(); };
    auto weekday = [&](i64 d) { if (r.wday.empty()) return true; for (auto& w : r.wday) if (w.second == Dow(d)) return true; return false; };
    std::vector<i64> c;
    auto nth = [&](i64 a, i64 b) { // BYDAY com ordem ("2ª terça", "última sexta") dentro de [a, b]
        for (auto& w : r.wday) {
            const i64 first = a + (w.second - Dow(a) + 7) % 7, last = b - (Dow(b) - w.second + 7) % 7;
            if (!w.first) for (i64 d = first; d <= b; d += 7) c.push_back(d);
            else { const i64 d = w.first > 0 ? first + 7 * (w.first - 1) : last + 7 * (w.first + 1); if (d >= a && d <= b) c.push_back(d); }
        }
    };
    auto month = [&](int y, int m) {
        const int n = DaysIn(y, m); const i64 a = Civil(y, m, 1);
        if (!r.mday.empty()) { for (int x : r.mday) { const int d = x > 0 ? x : n + 1 + x; if (d >= 1 && d <= n && weekday(a + d - 1)) c.push_back(a + d - 1); } }
        else if (!r.wday.empty()) nth(a, a + n - 1);
        else if (sdd <= n) c.push_back(a + sdd - 1);
    };
    for (i64 n = 0; --budget > 0; ++n) {
        c.clear(); i64 base;
        if (r.freq == Rule::kDaily) {
            base = sd + n * r.interval;
            int y, m, d; FromCivil(base, y, m, d);
            if (has(r.month, m) && weekday(base) && (has(r.mday, d) || (!r.mday.empty() && has(r.mday, d - DaysIn(y, m) - 1)))) c.push_back(base);
        } else if (r.freq == Rule::kWeekly) {
            base = sd - (Dow(sd) - r.wkst + 7) % 7 + 7 * n * r.interval;
            for (i64 d = base; d < base + 7; ++d) {
                if (r.wday.empty() ? Dow(d) != Dow(sd) : !weekday(d)) continue;
                int y, m, dd; FromCivil(d, y, m, dd);
                if (has(r.month, m)) c.push_back(d);
            }
        } else if (r.freq == Rule::kMonthly) {
            const i64 k = sm - 1 + n * r.interval; const int y = (int)(sy + k / 12), m = (int)(k % 12) + 1;
            if (y > 9998) return;
            base = Civil(y, m, 1);
            if (has(r.month, m)) month(y, m);
        } else {
            const i64 y = sy + n * r.interval;
            if (y > 9998) return;
            base = Civil((int)y, 1, 1);
            if (!r.month.empty()) for (int m : r.month) month((int)y, m);
            else if (!r.mday.empty()) for (int m = 1; m <= 12; ++m) month((int)y, m);
            else if (!r.wday.empty()) nth(base, Civil((int)y, 12, 31));
            else month((int)y, sm);
        }
        if (base > lastDay) return;
        std::sort(c.begin(), c.end()); c.erase(std::unique(c.begin(), c.end()), c.end());
        if (!r.setpos.empty()) {
            std::vector<i64> pick;
            for (int p : r.setpos) { const i64 i = p > 0 ? p - 1 : (i64)c.size() + p; if (i >= 0 && i < (i64)c.size()) pick.push_back(c[(size_t)i]); }
            std::sort(pick.begin(), pick.end()); pick.erase(std::unique(pick.begin(), pick.end()), pick.end()); c.swap(pick);
        }
        for (i64 d : c) {
            if (d <= sd) continue;
            if (!f(d * kDay + tod) || (r.count && ++count >= r.count)) return;
        }
    }
}

inline Feed Parse(const std::string& raw) {
    Feed feed;
    if (raw.size() > kMaxFeed) return feed;
    // linhas dobradas: quebra seguida de espaço continua a anterior (pode cortar uma letra acentuada ao meio)
    std::vector<std::string> lines; size_t a = raw.compare(0, 3, "\xEF\xBB\xBF") == 0 ? 3 : 0;
    while (a < raw.size()) {
        size_t b = raw.find('\n', a); if (b == std::string::npos) b = raw.size();
        size_t e = b; if (e > a && raw[e - 1] == '\r') --e;
        if (e > a && (raw[a] == ' ' || raw[a] == '\t') && !lines.empty()) lines.back().append(raw, a + 1, e - a - 1);
        else if (e > a) lines.push_back(raw.substr(a, e - a));
        a = b + 1;
    }
    // Sem o começo e o fim não é um calendário inteiro (página de erro ou download cortado).
    if (lines.size() < 2 || Upper(lines.front()) != "BEGIN:VCALENDAR" || Upper(lines.back()) != "END:VCALENDAR") return feed;

    Line l; i64 budget = 2000000;
    { // fusos primeiro: os compromissos dependem deles
        Zone z; bool in = false, sub = false; When at; int from = 0, to = 0; Rule rule; bool hasRule = false; std::vector<When> more;
        for (const std::string& s : lines) {
            if (!ParseLine(s, l)) continue;
            const std::string v = Upper(l.value);
            if (l.name == "BEGIN" && v == "VTIMEZONE") { z = {}; in = true; }
            else if (!in) continue;
            else if (l.name == "END" && v == "VTIMEZONE") {
                std::sort(z.shifts.begin(), z.shifts.end(), [](const Zone::Shift& p, const Zone::Shift& q) { return p.at < q.at; });
                if (!z.id.empty()) feed.zones.push_back(z);
                in = false;
            }
            else if (l.name == "BEGIN") { sub = true; at = {}; from = to = 0; hasRule = false; more.clear(); }
            else if (l.name == "END") {
                sub = false;
                if (!at.ok) continue;
                auto add = [&](i64 t) { z.shifts.push_back({t, from, to}); };
                if (hasRule) Each(rule, at.t, Civil(2100, 1, 1), budget, [&](i64 t) {
                    if (rule.hasUntil && (rule.untilDate ? DayOf(t) > DayOf(rule.until) : t - (rule.untilUtc ? from : 0) > rule.until)) return false;
                    add(t); return true; });
                else add(at.t);
                for (const When& w : more) add(w.t);
            }
            else if (!sub) { if (l.name == "TZID") z.id = l.value; }
            else if (l.name == "DTSTART") at = ParseWhen(l.value, nullptr, {});
            else if (l.name == "TZOFFSETFROM") from = ParseOffset(l.value);
            else if (l.name == "TZOFFSETTO") to = ParseOffset(l.value);
            else if (l.name == "RRULE") hasRule = ParseRule(l.value, rule);
            else if (l.name == "RDATE") ParseWhens(l, {}, more);
        }
    }
    Event ev; When end; i64 dur = -1; bool in = false; int depth = 0;
    std::unordered_map<std::string, size_t> seen; // a mesma versão pode vir repetida: vale a de SEQUENCE maior
    auto utc = [&](const When& w) { return w.kind == When::kZone ? feed.zones[w.zone].ToUtc(w.t) : w.t; };
    for (const std::string& s : lines) {
        if (!ParseLine(s, l)) continue;
        if (l.name == "BEGIN") { if (!in && Upper(l.value) == "VEVENT") { ev = {}; end = {}; dur = -1; in = true; depth = 0; } else if (in) ++depth; continue; }
        if (!in) continue;
        if (l.name == "END") {
            if (depth) { --depth; continue; } // fim de um VALARM
            in = false;
            if (!ev.start.ok) continue;
            const bool date = ev.start.kind == When::kDate;
            ev.dur = dur >= 0 ? dur : end.ok ? utc(end) - utc(ev.start) : date ? kDay : 0;
            if (date) ev.dur = std::max<i64>(1, DayOf(ev.dur)) * kDay;
            ev.dur = std::max<i64>(0, ev.dur);
            if (!ev.uid.empty()) {
                const std::string key = ev.uid + "\n" + (ev.recur.ok ? std::to_string(utc(ev.recur)) : "");
                auto it = seen.find(key);
                if (it != seen.end()) { if (ev.seq >= feed.events[it->second].seq) feed.events[it->second] = ev; continue; }
                seen[key] = feed.events.size();
            }
            feed.events.push_back(ev);
            continue;
        }
        if (depth) continue;
        const std::string* tz = l.Param("TZID");
        if (l.name == "UID") ev.uid = l.value;
        else if (l.name == "SUMMARY") ev.title = Plain(l.value);
        else if (l.name == "DTSTART") ev.start = ParseWhen(l.value, tz, feed.zones);
        else if (l.name == "DTEND") end = ParseWhen(l.value, tz, feed.zones);
        else if (l.name == "DURATION") dur = ParseDuration(l.value);
        else if (l.name == "RRULE") ev.hasRule = ParseRule(l.value, ev.rule);
        else if (l.name == "RDATE") ParseWhens(l, feed.zones, ev.extra);
        else if (l.name == "EXDATE") ParseWhens(l, feed.zones, ev.except);
        else if (l.name == "RECURRENCE-ID") ev.recur = ParseWhen(l.value, tz, feed.zones);
        else if (l.name == "STATUS") ev.cancelled = Upper(l.value) == "CANCELLED";
        else if (l.name == "SEQUENCE") ev.seq = atoi(l.value.c_str());
    }
    feed.ok = true;
    return feed;
}

// ---------- compromissos na hora deste PC ----------

// Um pedaço por dia: quem atravessa a meia-noite aparece também nos dias seguintes (cont).
struct Piece { i64 start = 0; int mins = 0; bool allDay = false, cont = false; std::string title; };

// from/to: hora de parede deste PC, [from, to). toLocal converte um instante utc para a hora de parede deste PC.
inline std::vector<Piece> Expand(const Feed& feed, i64 from, i64 to, const std::function<i64(i64)>& toLocal) {
    std::vector<Piece> out;
    if (!feed.ok || to <= from) return out;
    auto utc = [&](const When& w) { return w.kind == When::kZone ? feed.zones[w.zone].ToUtc(w.t) : w.t; };
    std::unordered_map<std::string, std::vector<When>> swapped; std::unordered_set<std::string> dead;
    for (const Event& e : feed.events) if (!e.uid.empty()) { if (e.recur.ok) swapped[e.uid].push_back(e.recur); else if (e.cancelled) dead.insert(e.uid); }

    i64 budget = 20000000;
    for (const Event& e : feed.events) {
        if (e.cancelled || dead.count(e.uid)) continue;
        const bool date = e.start.kind == When::kDate;
        std::unordered_set<i64> noTime, noDay; // EXDATE e dias trocados por RECURRENCE-ID
        auto skip = [&](const When& w) { if (date || w.kind == When::kDate) noDay.insert(DayOf(w.t)); else noTime.insert(utc(w)); };
        if (!e.recur.ok) {
            for (const When& w : e.except) skip(w);
            auto it = swapped.find(e.uid);
            if (it != swapped.end()) for (const When& w : it->second) skip(w);
        }
        auto emit = [&](const When& w) {
            const i64 u = utc(w);
            if (noDay.count(DayOf(w.t)) || (!date && noTime.count(u))) return;
            const bool wall = date || w.kind == When::kFloating;
            const i64 s = wall ? w.t : toLocal(u), f = e.dur ? (wall ? s + e.dur : toLocal(u + e.dur)) : s;
            if (s >= to || (f <= from && s < from)) return;
            for (i64 d = std::max(DayOf(s), DayOf(from)); out.size() < kMaxOut; ++d) {
                const i64 a = std::max(s, d * kDay), b = std::min(f, (d + 1) * kDay);
                if (a >= to || (d > DayOf(s) && a >= f)) break;
                Piece p; p.start = a; p.title = e.title; p.cont = d > DayOf(s);
                p.allDay = date || b - a >= kDay;
                p.mins = p.allDay ? 1440 : (int)std::max<i64>(0, (b - a) / 60);
                out.push_back(std::move(p));
            }
        };
        if (e.hasRule && !e.recur.ok) {
            Each(e.rule, e.start.t, DayOf(to) + 1, budget, [&](i64 t) {
                When w = e.start; w.t = t;
                if (e.rule.hasUntil && t != e.start.t && (date || e.rule.untilDate ? DayOf(t) > DayOf(e.rule.until) : (e.rule.untilUtc ? utc(w) : t) > e.rule.until)) return false;
                emit(w); return true;
            });
        } else emit(e.start);
        for (const When& w : e.extra) {
            const bool same = date == (w.kind == When::kDate); // repetida na série não aparece duas vezes
            if (same && w.t != e.start.t) emit(w);
        }
    }
    std::stable_sort(out.begin(), out.end(), [](const Piece& a, const Piece& b) { return a.start != b.start ? a.start < b.start : a.allDay > b.allDay; });
    return out;
}

} // namespace ical
