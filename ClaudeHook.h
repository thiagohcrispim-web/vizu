// ClaudeHook.h - os avisos do Claude Code: põe e tira os dois hooks do Vizu no settings.json, e lê o que o Claude Code manda.
// Sem Windows: testado em tests/claude_tests.cpp. Formato: https://code.claude.com/docs/en/hooks
//
// O arquivo é da pessoa. Só entra e só sai o trecho do Vizu; todo o resto fica igual, byte por byte.
// O que não dá para ler com certeza (comentário, vírgula sobrando, arquivo cortado) não é alterado.
#pragma once
#include <cstdlib>
#include <string>
#include <utility>
#include <vector>

namespace claude {

constexpr const char* kMark = "/claude-aviso"; // o argumento que diz que o hook é do Vizu

struct Node {
    char type = 0;           // 'o' objeto, 'a' lista, 's' texto, 'v' número, true, false ou null
    size_t b = 0, e = 0;     // onde o valor começa e termina no texto
    size_t from = 0;         // onde o membro começa: a chave, em objeto; o próprio valor, em lista
    std::string key, str;    // str: o texto já sem as barras de escape
    std::vector<Node> kids;
    const Node* Get(const char* k) const { // chave repetida: vale a última, como no Claude Code
        if (type == 'o') for (size_t i = kids.size(); i--;) if (kids[i].key == k) return &kids[i];
        return nullptr;
    }
};

class Parser {
    const std::string& t_;
    size_t i_ = 0;
    void ws() { while (i_ < t_.size() && (t_[i_] == ' ' || t_[i_] == '\t' || t_[i_] == '\r' || t_[i_] == '\n')) ++i_; }
    bool hex4(unsigned* v) {
        if (t_.size() - i_ < 4) return false;
        *v = 0;
        for (int k = 0; k < 4; ++k) {
            const char c = t_[i_++];
            const int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
            if (d < 0) return false;
            *v = *v * 16 + (unsigned)d;
        }
        return true;
    }
    static void put(std::string& s, unsigned c) {
        if (c < 0x80) s += (char)c;
        else if (c < 0x800) { s += (char)(0xC0 | c >> 6); s += (char)(0x80 | (c & 63)); }
        else if (c < 0x10000) { s += (char)(0xE0 | c >> 12); s += (char)(0x80 | (c >> 6 & 63)); s += (char)(0x80 | (c & 63)); }
        else { s += (char)(0xF0 | c >> 18); s += (char)(0x80 | (c >> 12 & 63)); s += (char)(0x80 | (c >> 6 & 63)); s += (char)(0x80 | (c & 63)); }
    }
    bool text(std::string* out) {
        if (i_ >= t_.size() || t_[i_] != '"') return false;
        for (++i_; i_ < t_.size();) {
            const char c = t_[i_++];
            if (c == '"') return true;
            if ((unsigned char)c < 0x20) return false;
            if (c != '\\') { *out += c; continue; }
            if (i_ >= t_.size()) return false;
            const char q = t_[i_++];
            if (q == 'u') {
                unsigned v = 0, lo = 0;
                if (!hex4(&v)) return false;
                if (v >= 0xD800 && v < 0xDC00 && t_.compare(i_, 2, "\\u") == 0) {
                    const size_t back = i_; i_ += 2;
                    if (!hex4(&lo)) return false;
                    if (lo >= 0xDC00 && lo < 0xE000) v = 0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00); else i_ = back;
                }
                put(*out, v >= 0xD800 && v < 0xE000 ? 0xFFFD : v);
                continue;
            }
            const char* from = "\"\\/bfnrt"; const char* to = "\"\\/\b\f\n\r\t";
            const std::string all = from; const size_t k = all.find(q);
            if (k == std::string::npos) return false;
            *out += to[k];
        }
        return false;
    }
    bool value(Node* n, int depth) {
        ws();
        if (depth > 200 || i_ >= t_.size()) return false;
        n->b = i_;
        const char c = t_[i_];
        if (c == '"') { n->type = 's'; if (!text(&n->str)) return false; }
        else if (c == '{' || c == '[') {
            const char end = c == '{' ? '}' : ']';
            n->type = c == '{' ? 'o' : 'a';
            ++i_; ws();
            if (i_ < t_.size() && t_[i_] == end) ++i_;
            else for (;;) {
                Node k; ws();
                const size_t from = i_;
                if (c == '{') { if (!text(&k.key)) return false; ws(); if (i_ >= t_.size() || t_[i_++] != ':') return false; }
                if (!value(&k, depth + 1)) return false;
                k.from = from;
                n->kids.push_back(std::move(k));
                ws();
                if (i_ >= t_.size()) return false;
                const char s = t_[i_++];
                if (s == end) break;
                if (s != ',') return false;
            }
        } else {
            n->type = 'v';
            while (i_ < t_.size() && ((t_[i_] >= '0' && t_[i_] <= '9') || (t_[i_] >= 'a' && t_[i_] <= 'z') || t_[i_] == '-' || t_[i_] == '+' || t_[i_] == '.' || t_[i_] == 'E')) ++i_;
            const std::string w = t_.substr(n->b, i_ - n->b);
            if (w != "true" && w != "false" && w != "null") { // número
                char* end = nullptr;
                const size_t d = !w.empty() && w[0] == '-';
                if (w.size() <= d || w[d] < '0' || w[d] > '9' || (w[d] == '0' && w.size() > d + 1 && w[d + 1] >= '0' && w[d + 1] <= '9')) return false;
                if (w.find_first_not_of("0123456789+-.eE") != std::string::npos || (strtod(w.c_str(), &end), *end)) return false;
            }
        }
        n->e = i_;
        return true;
    }
public:
    explicit Parser(const std::string& t) : t_(t) {}
    bool Run(Node* root) {
        if (t_.compare(0, 3, "\xEF\xBB\xBF") == 0) i_ = 3;
        if (!value(root, 0)) return false;
        ws();
        return i_ == t_.size();
    }
};
inline bool Blank(const std::string& t) { return t.find_first_not_of(" \t\r\n", t.compare(0, 3, "\xEF\xBB\xBF") == 0 ? 3 : 0) == std::string::npos; }

inline std::string Quote(const std::string& s) {
    std::string r = "\"";
    for (char c : s) {
        if (c == '"' || c == '\\') { r += '\\'; r += c; }
        else if ((unsigned char)c < 0x20) { static const char h[] = "0123456789abcdef"; r += "\\u00"; r += h[c >> 4 & 15]; r += h[c & 15]; }
        else r += c;
    }
    return r + "\"";
}

struct Event { const char* name; const char* matcher; };
// Terminou: Stop. Precisa de resposta: só os avisos que esperam a pessoa.
constexpr Event kEvents[] = {{"Stop", nullptr}, {"Notification", "permission_prompt|elicitation_dialog|elicitation_url_dialog|agent_needs_input"}};

inline std::string Entry(const Event& ev, const std::string& exe) { // sem shell (args): o caminho não precisa de aspas
    return std::string("{") + (ev.matcher ? "\"matcher\": " + Quote(ev.matcher) + ", " : "") + "\"hooks\": [{\"type\": \"command\", \"command\": " + Quote(exe) +
           ", \"args\": [" + Quote(kMark) + "], \"timeout\": 10}]}";
}
inline bool Ours(const Node& h) {
    const Node* a = h.Get("args");
    if (a && a->type == 'a') for (const Node& x : a->kids) if (x.type == 's' && x.str == kMark) return true;
    return false;
}

// Os hooks do Vizu estão no arquivo, inteiros e apontando para este programa?
inline bool Has(const std::string& text, const std::string& exe) {
    Node root;
    if (!Parser(text).Run(&root)) return false;
    const Node* hooks = root.Get("hooks");
    for (const Event& ev : kEvents) {
        bool found = false;
        const Node* list = hooks ? hooks->Get(ev.name) : nullptr;
        if (list && list->type == 'a') for (const Node& g : list->kids) if (const Node* in = g.Get("hooks"))
            for (const Node& h : in->kids) { const Node* c = h.Get("command"); found |= Ours(h) && c && c->str == exe; }
        if (!found) return false;
    }
    return true;
}

inline void Cut(std::string& t, const Node& in, size_t i) { // tira um item com a vírgula dele
    const auto& k = in.kids;
    size_t a = k[i].from, b = k[i].e;
    if (i) a = k[i - 1].e; else if (k.size() > 1) b = k[1].from; else { a = in.b + 1; b = in.e - 1; }
    t.erase(a, b - a);
}

// Tira só o que é do Vizu, de qualquer versão ou pasta. O grupo, a lista e "hooks" só saem se ficariam vazios. false: não deu para ler.
inline bool Remove(std::string& text) {
    if (Blank(text)) return true;
    for (;;) {
        Node root;
        if (!Parser(text).Run(&root)) return false;
        bool cut = false;
        for (size_t r = 0; r < root.kids.size() && !cut; ++r) {
            const Node& hooks = root.kids[r];
            if (hooks.key != "hooks" || hooks.type != 'o') continue;
            for (size_t e = 0; e < hooks.kids.size() && !cut; ++e) {
                const Node& list = hooks.kids[e];
                if (list.type != 'a') continue;
                for (size_t g = 0; g < list.kids.size() && !cut; ++g) {
                    const Node* in = list.kids[g].Get("hooks");
                    if (!in || in->type != 'a') continue;
                    for (size_t h = 0; h < in->kids.size() && !cut; ++h) {
                        if (!Ours(in->kids[h])) continue;
                        if (in->kids.size() > 1) Cut(text, *in, h);
                        else if (list.kids.size() > 1) Cut(text, list, g);
                        else if (hooks.kids.size() > 1) Cut(text, hooks, e);
                        else Cut(text, root, r);
                        cut = true;
                    }
                }
            }
        }
        if (!cut) return true;
    }
}

// Põe os hooks. shown: o trecho exato que entra, para mostrar antes. false: o arquivo não é um JSON que dê para alterar com segurança.
inline bool Add(std::string& text, const std::string& exe, std::string* shown) {
    std::string t = text;
    if (!Remove(t)) return false;
    if (Blank(t)) t += "{}\n";
    Node root;
    if (!Parser(t).Run(&root) || root.type != 'o') return false;
    const std::string nl = t.find("\r\n") != std::string::npos ? "\r\n" : "\n";
    std::string tab = "  "; // o recuo que o arquivo já usa
    if (!root.kids.empty()) {
        const size_t line = t.rfind('\n', root.kids[0].from);
        if (line != std::string::npos && line > root.b && t.find_first_not_of(" \t", line + 1) == root.kids[0].from && line + 1 < root.kids[0].from) tab = t.substr(line + 1, root.kids[0].from - line - 1);
    }
    auto insert = [&](const Node& in, const std::string& pad, const std::string& item) {
        if (in.kids.empty()) t.replace(in.b + 1, in.e - in.b - 2, nl + pad + tab + item + nl + pad);
        else t.insert(in.kids.back().e, "," + nl + pad + tab + item);
    };
    if (!root.Get("hooks")) {
        insert(root, "", "\"hooks\": {}");
        root = Node(); if (!Parser(t).Run(&root)) return false;
    }
    shown->clear();
    for (const Event& ev : kEvents) {
        const Node* hooks = root.Get("hooks");
        if (hooks->type != 'o') return false;
        const Node* list = hooks->Get(ev.name);
        if (list && list->type != 'a') return false;
        const std::string item = Entry(ev, exe);
        *shown += (shown->empty() ? "" : "\n\n") + Quote(ev.name) + ": [" + (list && !list->kids.empty() ? "…, " : "") + item + "]";
        if (list) insert(*list, tab + tab, item);
        else insert(*hooks, tab, Quote(ev.name) + ": [" + item + "]");
        root = Node(); if (!Parser(t).Run(&root)) return false;
    }
    if (!Has(t, exe)) return false;
    text = t;
    return true;
}

// O que o Claude Code manda ao hook. Só o evento e o nome da pasta do projeto são usados.
struct Notice { char what = 0; std::string where; }; // 'S' terminou, 'N' precisa de resposta, 0 nada a avisar
inline Notice Read(const std::string& json) {
    Notice n; Node root;
    if (!Parser(json).Run(&root)) return n;
    const Node *ev = root.Get("hook_event_name"), *cwd = root.Get("cwd"), *bg = root.Get("background_tasks");
    if (!ev) return n;
    if (ev->str == "Stop") { if (!bg || bg->kids.empty()) n.what = 'S'; } // com tarefa em segundo plano, ainda não terminou
    else if (ev->str == "Notification") n.what = 'N';
    if (cwd) {
        std::string p = cwd->str;
        while (!p.empty() && (p.back() == '/' || p.back() == '\\')) p.pop_back();
        const size_t cut = p.find_last_of("/\\");
        n.where = cut == std::string::npos ? p : p.substr(cut + 1);
    }
    return n;
}
} // namespace claude
