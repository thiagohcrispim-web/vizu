// Testes do Ical.h: link, fuso, dia inteiro, repetição, exceções e cancelados. Sem internet.
#include <cstdio>
#include "../Ical.h"
using namespace ical;

static int g_ok, g_bad;
static void Check(bool ok, const char* what) { if (ok) ++g_ok; else { ++g_bad; printf("FALHOU: %s\n", what); } }
static i64 At(int y, int m, int d, int h = 0, int mi = 0) { return Civil(y, m, d) * kDay + h * 3600 + mi * 60; }
static i64 Brt(i64 u) { return u - 3 * 3600; } // PC em São Paulo
static const char kTz[] =
    "BEGIN:VTIMEZONE\r\nTZID:America/Sao_Paulo\r\nBEGIN:STANDARD\r\nTZOFFSETFROM:-0300\r\nTZOFFSETTO:-0300\r\nDTSTART:19700101T000000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n"
    "BEGIN:VTIMEZONE\r\nTZID:America/New_York\r\n"
    "BEGIN:DAYLIGHT\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nDTSTART:19700308T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\n"
    "BEGIN:STANDARD\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nDTSTART:19701101T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
static std::string Cal(const std::string& body) { return std::string("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") + kTz + body + "END:VCALENDAR\r\n"; }
static std::string Ev(const std::string& props, const char* uid = "a") { return std::string("BEGIN:VEVENT\r\nUID:") + uid + "\r\n" + props + "END:VEVENT\r\n"; }
static std::vector<Piece> Run(const std::string& body, i64 from, i64 to) { return Expand(Parse(Cal(body)), from, to, Brt); }
static std::string Days(const std::vector<Piece>& v) { // "2/3 9:00, ..."
    std::string r;
    for (auto& p : v) { int y, m, d; FromCivil(DayOf(p.start), y, m, d); const i64 t = p.start - DayOf(p.start) * kDay; char b[64]; snprintf(b, 64, "%s%d/%d", r.empty() ? "" : " ", d, m); r += b; if (!p.allDay) { snprintf(b, 64, "@%d:%02d", (int)(t / 3600), (int)(t / 60 % 60)); r += b; } }
    return r;
}
static void Same(const std::vector<Piece>& v, const char* want, const char* what) { const std::string got = Days(v); if (got != want) printf("  veio: %s\n", got.c_str()); Check(got == want, what); }

int main() {
    // link
    const char* good = "https://calendar.google.com/calendar/ical/eu%40gmail.com/private-0123abc/basic.ics";
    Check(LinkPath(good) == "/calendar/ical/eu%40gmail.com/private-0123abc/basic.ics", "link secreto do Google");
    Check(!LinkPath(std::string("  ") + good + "\r\n").empty(), "espaços em volta não atrapalham");
    Check(LinkPath("http://calendar.google.com/calendar/ical/a/private-1/basic.ics").empty(), "http não entra");
    Check(LinkPath("webcal://calendar.google.com/calendar/ical/a/private-1/basic.ics").empty(), "webcal não entra");
    Check(LinkPath("https://calendar.google.com.exemplo.com/calendar/ical/a/basic.ics").empty() && LinkPath("https://calendar.google.com@exemplo.com/calendar/ical/a/basic.ics").empty()
          && LinkPath("https://calendar.google.com:8080/calendar/ical/a/basic.ics").empty(), "servidor parecido não entra");
    Check(LinkPath("https://calendar.google.com/calendar/u/0/r").empty() && LinkPath("").empty() && LinkPath("https://calendar.google.com/calendar/ical/a b/basic.ics").empty(), "página comum da agenda não entra");

    // datas
    Check(Civil(1970, 1, 1) == 0 && Civil(2000, 3, 1) == 11017 && Dow(Civil(2026, 12, 25)) == 5, "calendário");
    { bool ok = true; for (i64 z = -140000; z < 150000; ++z) { int y, m, d; FromCivil(z, y, m, d); ok = ok && Civil(y, m, d) == z && d >= 1 && d <= DaysIn(y, m); } Check(ok, "ida e volta de datas"); }

    // arquivo
    Check(!Parse("").ok && !Parse("<html>entre na sua conta</html>").ok, "página de erro não é calendário");
    { std::string s = Cal(Ev("DTSTART:20260302T120000Z\r\n")); Check(Parse(s).ok && !Parse(s.substr(0, s.size() - 20)).ok, "download cortado não vale"); }
    { auto f = Parse(Cal(Ev("DTSTART:20260302T120000Z\r\nSUMMARY:Reuni\xC3\r\n \xA3o\\, sala 2\\; pauta\\nlonga\r\nBEGIN:VALARM\r\nSUMMARY:errado\r\nEND:VALARM\r\n")));
      Check(f.events.size() == 1 && f.events[0].title == "Reuni\xC3\xA3o, sala 2; pauta longa", "linha dobrada, escapes e VALARM"); }
    Check(Run(Ev("DTSTART:20261340T120000Z\r\n") + Ev("SUMMARY:sem data\r\n", "b"), At(2026, 1, 1), At(2027, 1, 1)).empty(), "data inválida é ignorada");

    // fuso
    const i64 y0 = At(2026, 1, 1), y1 = At(2027, 1, 1);
    Same(Run(Ev("DTSTART:20260302T120000Z\r\nDTEND:20260302T130000Z\r\n"), y0, y1), "2/3@9:00", "UTC vira a hora daqui");
    Same(Run(Ev("DTSTART;TZID=America/Sao_Paulo:20260302T140000\r\nDTEND;TZID=America/Sao_Paulo:20260302T150000\r\n"), y0, y1), "2/3@14:00", "mesmo fuso");
    Same(Run(Ev("DTSTART;TZID=\"America/New_York\":20260302T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n"), y0, y1), "2/3@12:00 9/3@11:00 16/3@11:00", "horário de verão de lá muda a hora daqui");
    Same(Run(Ev("DTSTART;TZID=America/New_York:20261026T100000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\n"), y0, y1), "26/10@11:00 2/11@12:00", "fim do horário de verão");
    Same(Run(Ev("DTSTART;TZID=America/New_York:20260308T023000\r\n") + Ev("DTSTART;TZID=America/New_York:20261101T013000\r\n", "b"), y0, y1), "8/3@4:30 1/11@2:30", "hora que não existe e hora repetida");
    Same(Run(Ev("DTSTART:20260302T140000\r\n") + Ev("DTSTART;TZID=Lugar/Nenhum:20260303T140000\r\n", "b"), y0, y1), "2/3@14:00 3/3@14:00", "sem fuso conhecido vale a hora daqui");
    Same(Run(Ev("DTSTART:20260303T010000Z\r\nDTEND:20260303T020000Z\r\n"), y0, y1), "2/3@22:00", "o fuso pode mudar o dia");

    // dia inteiro
    { auto v = Run(Ev("DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260303\r\n"), y0, y1); Same(v, "2/3", "dia inteiro não anda com o fuso"); Check(v.size() == 1 && v[0].allDay, "marcado como dia inteiro"); }
    Same(Run(Ev("DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260305\r\n"), y0, y1), "2/3 3/3 4/3", "o último dia (DTEND) não conta");
    Same(Run(Ev("DTSTART;VALUE=DATE:20260302\r\n"), y0, y1), "2/3", "sem fim: um dia");
    Same(Run(Ev("DTSTART;VALUE=DATE:20260228\r\nDTEND;VALUE=DATE:20260310\r\n"), At(2026, 3, 3), At(2026, 3, 5)), "3/3 4/3", "só os dias da janela");
    { auto v = Run(Ev("DTSTART;TZID=America/Sao_Paulo:20260302T220000\r\nDTEND;TZID=America/Sao_Paulo:20260304T020000\r\n"), y0, y1);
      Check(v.size() == 3 && v[0].mins == 120 && !v[0].cont && v[1].allDay && v[1].cont && v[2].mins == 120 && v[2].cont && !v[2].allDay, "atravessa a meia-noite: um pedaço por dia"); }
    { auto v = Run(Ev("DTSTART:20260302T120000Z\r\nDURATION:PT1H30M\r\n"), y0, y1); Check(v.size() == 1 && v[0].mins == 90, "DURATION"); }

    // repetição
    auto rule = [&](const char* start, const char* r, const char* more = "") { return Run(Ev(std::string("DTSTART;VALUE=DATE:") + start + "\r\nRRULE:" + r + "\r\n" + more), y0, y1); };
    Same(rule("20260301", "FREQ=DAILY;INTERVAL=2;COUNT=3"), "1/3 3/3 5/3", "dia sim, dia não");
    Same(rule("20260302", "FREQ=DAILY;UNTIL=20260304"), "2/3 3/3 4/3", "UNTIL inclui o último dia");
    Same(rule("20260302", "FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=5"), "2/3 4/3 6/3 9/3 11/3", "dias da semana");
    Same(rule("20260303", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO"), "3/3 8/3 17/3 22/3", "semana começa na segunda");
    Same(rule("20260303", "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU"), "3/3 15/3 17/3 29/3", "semana começa no domingo");
    Same(rule("20260131", "FREQ=MONTHLY;COUNT=4"), "31/1 31/3 31/5 31/7", "dia 31 pula meses curtos");
    Same(rule("20260113", "FREQ=MONTHLY;BYDAY=2TU;COUNT=3"), "13/1 10/2 10/3", "segunda terça do mês");
    Same(rule("20260130", "FREQ=MONTHLY;BYDAY=-1FR;COUNT=3"), "30/1 27/2 27/3", "última sexta do mês");
    Same(rule("20260131", "FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3"), "31/1 28/2 31/3", "último dia do mês");
    Same(rule("20260130", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3"), "30/1 27/2 31/3", "último dia útil");
    Same(rule("20240229", "FREQ=YEARLY"), "", "29/2 só em ano bissexto");
    Same(rule("20101225", "FREQ=YEARLY"), "25/12", "aniversário antigo aparece este ano");
    Same(rule("20260510", "FREQ=YEARLY;BYMONTH=5;BYDAY=2SU"), "10/5", "segundo domingo de maio");
    Same(rule("20260302", "FREQ=YEARLY;BYWEEKNO=20"), "2/3", "regra não suportada: só a primeira vez");
    Same(Run(Ev("DTSTART;TZID=America/Sao_Paulo:20260302T220000\r\nRRULE:FREQ=DAILY;UNTIL=20260305T005959Z\r\n"), y0, y1), "2/3@22:00 3/3@22:00", "UNTIL em UTC respeita o fuso");
    Check(rule("20200101", "FREQ=DAILY").size() == 365, "série sem fim cabe na janela");
    Check(Run(Ev("DTSTART;VALUE=DATE:16010101\r\nRRULE:FREQ=MONTHLY;BYMONTH=2;BYMONTHDAY=31\r\n"), y0, y1).empty(), "regra impossível termina");

    // exceções
    Same(rule("20260302", "FREQ=DAILY;COUNT=4", "EXDATE;VALUE=DATE:20260303,20260305\r\n"), "2/3 4/3", "EXDATE tira o dia e COUNT conta com ele");
    const std::string serie = "DTSTART;TZID=America/New_York:20260302T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:serie\r\n";
    Same(Run(Ev(serie + "EXDATE;TZID=America/New_York:20260309T100000\r\n"), y0, y1), "2/3@12:00 16/3@11:00", "EXDATE com fuso");
    Same(Run(Ev(serie + "EXDATE:20260309T140000Z\r\n"), y0, y1), "2/3@12:00 16/3@11:00", "EXDATE em UTC");
    Same(Run(Ev(serie + "RDATE;TZID=America/New_York:20260304T100000\r\n"), y0, y1), "2/3@12:00 4/3@12:00 9/3@11:00 16/3@11:00", "RDATE soma um dia");
    { auto v = Run(Ev(serie) + Ev("RECURRENCE-ID;TZID=America/New_York:20260309T100000\r\nDTSTART;TZID=America/New_York:20260310T150000\r\nSUMMARY:mudou\r\n"), y0, y1);
      Same(v, "2/3@12:00 10/3@16:00 16/3@11:00", "um dia da série mudou de hora"); Check(v.size() == 3 && v[1].title == "mudou", "com o título novo"); }
    Same(Run(Ev(serie) + Ev("RECURRENCE-ID:20260309T140000Z\r\nDTSTART:20260309T140000Z\r\nSTATUS:CANCELLED\r\n"), y0, y1), "2/3@12:00 16/3@11:00", "um dia da série cancelado");
    Check(Run(Ev(serie + "STATUS:CANCELLED\r\n") + Ev("RECURRENCE-ID:20260309T140000Z\r\nDTSTART:20260309T140000Z\r\n"), y0, y1).empty(), "série cancelada some inteira");
    Same(Run(Ev("SEQUENCE:2\r\nDTSTART:20260303T120000Z\r\n") + Ev("SEQUENCE:1\r\nDTSTART:20260302T120000Z\r\n"), y0, y1), "3/3@9:00", "vale a versão mais nova");

    printf("ical: %d testes OK\n", g_ok);
    return g_bad ? 1 : 0;
}
