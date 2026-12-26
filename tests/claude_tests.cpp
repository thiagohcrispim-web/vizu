// Avisos do Claude Code: o settings.json da pessoa volta igual, byte por byte, e o que não dá para ler não é tocado.
#include "../ClaudeHook.h"
#include <cstdio>
using namespace claude;
static int bad = 0, checks = 0;
static void Ok(bool ok, const char* what) { ++checks; if (!ok) { ++bad; std::printf("FALHOU %s\n", what); } }
static const std::string kExe = "C:\\Users\\José da Silva\\AppData\\Local\\Programs\\Vizu\\Vizu.exe";

static void Round(const std::string& before, const char* what) {
    std::string t = before, shown, again;
    Ok(Add(t, kExe, &shown) && Has(t, kExe) && t != before, what);
    Node n; Ok(Parser(t).Run(&n), "continua JSON");
    for (const Event& e : kEvents) Ok(t.find(Entry(e, kExe)) != std::string::npos && shown.find(Entry(e, kExe)) != std::string::npos, "o trecho mostrado é o que entrou");
    again = t; Ok(Add(again, kExe, &shown) && again == t, "ligar duas vezes não repete");
    again = t; Ok(Add(again, "D:\\outra\\Vizu.exe", &shown) && again.find("Silva") == std::string::npos && !Has(again, kExe), "mudou de pasta: troca o caminho");
    Ok(Remove(t) && t == before, what);
    if (t != before) std::printf("--- antes\n%s\n--- depois\n%s\n", before.c_str(), t.c_str());
}

int main() {
    Round("{}", "vazio com chaves");
    Round("{\n  \"model\": \"opus\"\n}\n", "um ajuste");
    Round("{\r\n\t\"model\": \"opus\",\r\n\t\"env\": {\"A\": \"1\"}\r\n}\r\n", "Windows com tab");
    Round("\xEF\xBB\xBF{\"model\":\"opus\"}", "BOM, numa linha");
    Round("{\n    \"hooks\": {\n        \"Stop\": [\n            {\"hooks\": [{\"type\": \"command\", \"command\": \"echo \\\"}]\\\" // oi\"}]}\n        ]\n    },\n    \"theme\": \"dark\"\n}", "já tinha Stop");
    Round("{\n  \"hooks\": {\n    \"SessionStart\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notch agent-hook\"}]}],\n    \"Notification\": [{\"matcher\": \"\", \"hooks\": []}]\n  }\n}\n", "hooks de outro programa");
    { std::string t, s; Ok(Add(t, kExe, &s) && Has(t, kExe) && Remove(t) && t == "{}\n", "sem arquivo"); }

    for (const char* x : {"{", "[]", "{\"a\": 1,}", "{ // comentário\n}", "{\"hooks\": []}", "{\"hooks\": {\"Stop\": {}}}", "{\"a\": 01x}", "{} {}", "{\"a\" 1}", "texto"}) {
        std::string t = x, s; Ok(!Add(t, kExe, &s) && t == x, x);
    }
    { std::string deep(5000, '['), s; Ok(!Add(deep, kExe, &s), "aninhado demais não derruba"); }
    { // o hook do Vizu dividindo o grupo com o de outro programa: só o do Vizu sai
        std::string t = "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"x\", \"args\": [\"/claude-aviso\"]}, {\"type\": \"command\", \"command\": \"meu\"}]}]}}";
        Ok(Remove(t) && t == "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"meu\"}]}]}}", "grupo dividido");
    }
    Notice n = Read("{\"cwd\": \"C:\\\\Users\\\\eu\\\\caf\\u00e9\\\\\", \"hook_event_name\": \"Stop\", \"last_assistant_message\": \"\\\"cwd\\\": \\\"falso\\\"\"}");
    Ok(n.what == 'S' && n.where == "café", "terminou, com a pasta");
    Ok(Read("{\"cwd\": \"/home/eu/site\", \"hook_event_name\": \"Notification\", \"notification_type\": \"permission_prompt\"}").where == "site", "precisa de resposta");
    Ok(Read("{\"hook_event_name\": \"Notification\"}").what == 'N', "sem pasta");
    Ok(!Read("{\"hook_event_name\": \"Stop\", \"background_tasks\": [{\"id\": \"1\"}]}").what, "tarefa em segundo plano");
    Ok(Read("{\"hook_event_name\": \"Stop\", \"background_tasks\": []}").what == 'S', "sem tarefa");
    Ok(!Read("{\"hook_event_name\": \"PreToolUse\"}").what && !Read("").what && !Read("{\"hook_event_name\"").what, "outro evento, vazio e cortado");
    std::printf("claude: %d verificações, %d falhas\n", checks, bad);
    return bad ? 1 : 0;
}
