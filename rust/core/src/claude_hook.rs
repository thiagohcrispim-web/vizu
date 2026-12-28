//! Os avisos do Claude Code: põe e tira os dois hooks do Vizu no settings.json, e lê o que o Claude Code manda.
//! Fonte: ClaudeHook.h. Dono: D. Formato: https://code.claude.com/docs/en/hooks
//!
//! O arquivo é da pessoa. Só entra e só sai o trecho do Vizu; todo o resto fica igual, byte por byte (por isso Vec<u8>).
//! O que não dá para ler com certeza (comentário, vírgula sobrando, arquivo cortado) não é alterado.

/// O argumento que diz que o hook é do Vizu.
pub const MARK: &str = "/claude-aviso";
const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind { Object, List, Text, #[default] Value }
#[derive(Debug, Default)]
struct Node {
    kind: Kind,
    /// Onde o valor começa e termina no texto.
    b: usize, e: usize,
    /// Onde o membro começa: a chave, em objeto; o próprio valor, em lista.
    from: usize,
    key: Vec<u8>,
    /// O texto já sem as barras de escape.
    str: Vec<u8>,
    kids: Vec<Node>,
}
impl Node {
    /// Chave repetida: vale a última, como no Claude Code.
    fn get(&self, k: &str) -> Option<&Node> { if self.kind == Kind::Object { self.kids.iter().rfind(|n| n.key == k.as_bytes()) } else { None } }
}

struct Parser<'a> { t: &'a [u8], i: usize }
impl Parser<'_> {
    fn run(t: &[u8]) -> Option<Node> {
        let mut p = Parser { t, i: if t.starts_with(BOM) { 3 } else { 0 } };
        let root = p.value(0)?;
        p.ws();
        (p.i == t.len()).then_some(root)
    }
    fn peek(&self) -> Option<u8> { self.t.get(self.i).copied() }
    fn next(&mut self) -> Option<u8> { let c = self.peek()?; self.i += 1; Some(c) }
    fn ws(&mut self) { while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) { self.i += 1; } }
    fn hex4(&mut self) -> Option<u32> {
        let mut v = 0;
        for _ in 0..4 { v = v * 16 + (self.next()? as char).to_digit(16)?; }
        Some(v)
    }
    fn text(&mut self) -> Option<Vec<u8>> {
        if self.next()? != b'"' { return None; }
        let mut out = vec![];
        loop {
            match self.next()? {
                b'"' => return Some(out),
                0..=0x1F => return None,
                b'\\' => {
                    let q = self.next()?;
                    if q == b'u' {
                        let mut v = self.hex4()?;
                        if (0xD800..0xDC00).contains(&v) && self.t[self.i..].starts_with(b"\\u") {
                            let back = self.i;
                            self.i += 2;
                            let lo = self.hex4()?;
                            if (0xDC00..0xE000).contains(&lo) { v = 0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00); } else { self.i = back; }
                        }
                        out.extend_from_slice(char::from_u32(v).unwrap_or('\u{FFFD}').encode_utf8(&mut [0; 4]).as_bytes());
                    } else {
                        out.push(b"\"\\/\x08\x0C\n\r\t"[b"\"\\/bfnrt".iter().position(|c| *c == q)?]);
                    }
                }
                c => out.push(c),
            }
        }
    }
    fn value(&mut self, depth: usize) -> Option<Node> {
        self.ws();
        if depth > 200 { return None; }
        let mut n = Node { b: self.i, ..Default::default() };
        match self.peek()? {
            b'"' => { n.kind = Kind::Text; n.str = self.text()?; }
            c @ (b'{' | b'[') => {
                let object = c == b'{';
                let end = if object { b'}' } else { b']' };
                n.kind = if object { Kind::Object } else { Kind::List };
                self.i += 1;
                self.ws();
                if self.peek() == Some(end) { self.i += 1; }
                else {
                    loop {
                        self.ws();
                        let from = self.i;
                        let key = if object { let k = self.text()?; self.ws(); if self.next()? != b':' { return None; } k } else { vec![] };
                        n.kids.push(Node { from, key, ..self.value(depth + 1)? });
                        self.ws();
                        match self.next()? { s if s == end => break, b',' => {} _ => return None }
                    }
                }
            }
            _ => {
                while matches!(self.peek(), Some(b'0'..=b'9' | b'a'..=b'z' | b'-' | b'+' | b'.' | b'E')) { self.i += 1; }
                let w = std::str::from_utf8(&self.t[n.b..self.i]).ok()?;
                if !matches!(w, "true" | "false" | "null") {
                    let d = w.strip_prefix('-').unwrap_or(w).as_bytes();
                    if !d.first()?.is_ascii_digit() || (d[0] == b'0' && d.get(1).is_some_and(u8::is_ascii_digit)) { return None; }
                    if !w.bytes().all(|c| b"0123456789+-.eE".contains(&c)) || w.parse::<f64>().is_err() { return None; }
                }
            }
        }
        n.e = self.i;
        Some(n)
    }
}
fn blank(t: &[u8]) -> bool { t.strip_prefix(BOM).unwrap_or(t).iter().all(|c| b" \t\r\n".contains(c)) }

fn quote(s: &str) -> String {
    let mut r = String::from("\"");
    for c in s.chars() {
        match c { '"' | '\\' => { r.push('\\'); r.push(c); } '\0'..='\x1F' => r += &format!("\\u00{:02x}", c as u32), _ => r.push(c) }
    }
    r + "\""
}

struct Event { name: &'static str, matcher: Option<&'static str> }
/// Terminou: Stop. Precisa de resposta: só os avisos que esperam a pessoa.
const EVENTS: [Event; 2] = [Event { name: "Stop", matcher: None }, Event { name: "Notification", matcher: Some("permission_prompt|elicitation_dialog|elicitation_url_dialog|agent_needs_input") }];

/// Sem shell (args): o caminho não precisa de aspas.
fn entry(ev: &Event, exe: &str) -> String {
    let m = ev.matcher.map(|m| format!("\"matcher\": {}, ", quote(m))).unwrap_or_default();
    format!("{{{m}\"hooks\": [{{\"type\": \"command\", \"command\": {}, \"args\": [{}], \"timeout\": 10}}]}}", quote(exe), quote(MARK))
}
fn ours(h: &Node) -> bool { h.get("args").is_some_and(|a| a.kind == Kind::List && a.kids.iter().any(|x| x.kind == Kind::Text && x.str == MARK.as_bytes())) }

/// Os hooks do Vizu estão no arquivo, inteiros e apontando para este programa?
pub fn has(text: &[u8], exe: &str) -> bool {
    let Some(root) = Parser::run(text) else { return false };
    let hooks = root.get("hooks");
    EVENTS.iter().all(|ev| {
        let list = hooks.and_then(|h| h.get(ev.name)).filter(|l| l.kind == Kind::List);
        list.is_some_and(|l| l.kids.iter().filter_map(|g| g.get("hooks")).flat_map(|i| &i.kids).any(|h| ours(h) && h.get("command").is_some_and(|c| c.str == exe.as_bytes())))
    })
}

/// Tira um item com a vírgula dele.
fn cut(t: &mut Vec<u8>, inside: &Node, i: usize) {
    let k = &inside.kids;
    let r = if i > 0 { k[i - 1].e..k[i].e } else if k.len() > 1 { k[0].from..k[1].from } else { inside.b + 1..inside.e - 1 };
    t.drain(r);
}
/// O próximo trecho do Vizu: o objeto ou a lista de onde tirar e a posição nele.
fn find_ours(root: &Node) -> Option<(&Node, usize)> {
    for (r, hooks) in root.kids.iter().enumerate().filter(|(_, h)| h.key == b"hooks" && h.kind == Kind::Object) {
        for (e, list) in hooks.kids.iter().enumerate().filter(|(_, l)| l.kind == Kind::List) {
            for (g, group) in list.kids.iter().enumerate() {
                let Some(inside) = group.get("hooks").filter(|i| i.kind == Kind::List) else { continue };
                let Some(h) = inside.kids.iter().position(ours) else { continue };
                return Some(if inside.kids.len() > 1 { (inside, h) } else if list.kids.len() > 1 { (list, g) } else if hooks.kids.len() > 1 { (hooks, e) } else { (root, r) });
            }
        }
    }
    None
}
/// Tira só o que é do Vizu, de qualquer versão ou pasta. O grupo, a lista e "hooks" só saem se ficariam vazios. None: não deu para ler.
pub fn remove(text: &[u8]) -> Option<Vec<u8>> {
    let mut t = text.to_vec();
    if blank(&t) { return Some(t); }
    loop {
        let root = Parser::run(&t)?;
        let Some((inside, i)) = find_ours(&root) else { return Some(t) };
        cut(&mut t, inside, i);
    }
}

/// Põe os hooks: o texto novo e o trecho exato que entra, para mostrar antes. None: não é um JSON que dê para alterar com segurança.
pub fn add(text: &[u8], exe: &str) -> Option<(Vec<u8>, String)> {
    let mut t = remove(text)?;
    if blank(&t) { t.extend_from_slice(b"{}\n"); }
    let mut root = Parser::run(&t).filter(|r| r.kind == Kind::Object)?;
    let nl = if t.windows(2).any(|w| w == b"\r\n") { "\r\n" } else { "\n" };
    let tab = indent(&t, &root).unwrap_or_else(|| "  ".into()); // o recuo que o arquivo já usa
    let insert = |t: &mut Vec<u8>, inside: &Node, pad: &str, item: &str| match inside.kids.last() {
        None => { t.splice(inside.b + 1..inside.e - 1, format!("{nl}{pad}{tab}{item}{nl}{pad}").into_bytes()); }
        Some(k) => { t.splice(k.e..k.e, format!(",{nl}{pad}{tab}{item}").into_bytes()); }
    };
    if root.get("hooks").is_none() { insert(&mut t, &root, "", "\"hooks\": {}"); root = Parser::run(&t)?; }
    let mut shown = String::new();
    for ev in &EVENTS {
        let hooks = root.get("hooks").filter(|h| h.kind == Kind::Object)?;
        let list = hooks.get(ev.name);
        if list.is_some_and(|l| l.kind != Kind::List) { return None; }
        let item = entry(ev, exe);
        if !shown.is_empty() { shown += "\n\n"; }
        shown += &format!("{}: [{}{item}]", quote(ev.name), if list.is_some_and(|l| !l.kids.is_empty()) { "…, " } else { "" });
        match list { Some(l) => insert(&mut t, l, &tab.repeat(2), &item), None => insert(&mut t, hooks, &tab, &format!("{}: [{item}]", quote(ev.name))) }
        root = Parser::run(&t)?;
    }
    has(&t, exe).then_some((t, shown))
}
fn indent(t: &[u8], root: &Node) -> Option<String> {
    let from = root.kids.first()?.from;
    let line = t[..from].iter().rposition(|c| *c == b'\n').filter(|l| *l > root.b)? + 1;
    let pad = &t[line..from];
    (!pad.is_empty() && pad.iter().all(|c| b" \t".contains(c))).then(|| String::from_utf8_lossy(pad).into_owned())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What { Finished, NeedsYou }
/// O que o Claude Code manda ao hook. Só o evento e o nome da pasta do projeto são usados. None = nada a avisar.
pub fn read(json: &[u8]) -> Option<(What, String)> {
    let root = Parser::run(json)?;
    let what = match root.get("hook_event_name")?.str.as_slice() {
        b"Stop" if root.get("background_tasks").is_none_or(|b| b.kids.is_empty()) => What::Finished, // com tarefa em segundo plano, ainda não terminou
        b"Notification" => What::NeedsYou,
        _ => return None,
    };
    let cwd = root.get("cwd").map(|c| String::from_utf8_lossy(&c.str).into_owned()).unwrap_or_default();
    Some((what, cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().into()))
}

/// tests/claude_tests.cpp: o settings.json da pessoa volta igual, byte por byte, e o que não dá para ler não é tocado.
#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = "C:\\Users\\José da Silva\\AppData\\Local\\Programs\\Vizu\\Vizu.exe";
    fn find(t: &[u8], s: &str) -> bool { t.windows(s.len()).any(|w| w == s.as_bytes()) }

    #[test]
    fn ida_e_volta() {
        for (before, what) in [
            ("{}", "vazio com chaves"), ("{\n  \"model\": \"opus\"\n}\n", "um ajuste"),
            ("{\r\n\t\"model\": \"opus\",\r\n\t\"env\": {\"A\": \"1\"}\r\n}\r\n", "Windows com tab"),
            ("\u{FEFF}{\"model\":\"opus\"}", "BOM, numa linha"),
            ("{\n    \"hooks\": {\n        \"Stop\": [\n            {\"hooks\": [{\"type\": \"command\", \"command\": \"echo \\\"}]\\\" // oi\"}]}\n        ]\n    },\n    \"theme\": \"dark\"\n}", "já tinha Stop"),
            ("{\n  \"hooks\": {\n    \"SessionStart\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notch agent-hook\"}]}],\n    \"Notification\": [{\"matcher\": \"\", \"hooks\": []}]\n  }\n}\n", "hooks de outro programa"),
        ] {
            let b = before.as_bytes();
            let (t, shown) = add(b, EXE).expect(what);
            assert!(has(&t, EXE) && t != b, "{what}");
            for e in &EVENTS { assert!(find(&t, &entry(e, EXE)) && shown.contains(&entry(e, EXE)), "{what}: o trecho mostrado é o que entrou"); }
            assert_eq!(add(&t, EXE).unwrap().0, t, "{what}: ligar duas vezes não repete");
            let moved = add(&t, "D:\\outra\\Vizu.exe").unwrap().0;
            assert!(!find(&moved, "Silva") && !has(&moved, EXE), "{what}: mudou de pasta, troca o caminho");
            assert_eq!(remove(&t).as_deref(), Some(b), "{what}");
        }
        let (t, _) = add(b"", EXE).unwrap();
        assert!(has(&t, EXE));
        assert_eq!(remove(&t).unwrap(), b"{}\n");
        // byte que não é UTF-8 no arquivo da pessoa também volta igual
        let raw = b"{\"a\": \"\xE9\"}";
        assert_eq!(remove(&add(raw, EXE).unwrap().0).unwrap(), raw);
    }
    /// O formato gravado pelo C++ 20.3.1 é o mesmo: quem atualiza continua com os avisos ligados.
    #[test]
    fn mesmo_texto_do_cpp() {
        let (t, _) = add(b"{}", "C:\\V.exe").unwrap();
        assert_eq!(String::from_utf8(t).unwrap(), concat!("{\n  \"hooks\": {\n    \"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"C:\\\\V.exe\", \"args\": [\"/claude-aviso\"], \"timeout\": 10}]}],\n",
            "    \"Notification\": [{\"matcher\": \"permission_prompt|elicitation_dialog|elicitation_url_dialog|agent_needs_input\", \"hooks\": [{\"type\": \"command\", \"command\": \"C:\\\\V.exe\", \"args\": [\"/claude-aviso\"], \"timeout\": 10}]}]\n  }\n}"));
    }
    #[test]
    fn nao_toca_no_que_nao_entende() {
        for x in ["{", "[]", "{\"a\": 1,}", "{ // comentário\n}", "{\"hooks\": []}", "{\"hooks\": {\"Stop\": {}}}", "{\"a\": 01x}", "{} {}", "{\"a\" 1}", "texto", "{\"a\": 1e}", "{\"a\": nulo}"] { assert!(add(x.as_bytes(), EXE).is_none(), "{x}"); }
        assert!(add(&[b'['; 5000], EXE).is_none(), "aninhado demais não derruba");
        // o hook do Vizu dividindo o grupo com o de outro programa: só o do Vizu sai
        let t = br#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "x", "args": ["/claude-aviso"]}, {"type": "command", "command": "meu"}]}]}}"#;
        assert_eq!(remove(t).unwrap(), br#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "meu"}]}]}}"#);
    }
    #[test]
    fn aviso_recebido() {
        let r = |s: &str| read(s.as_bytes());
        assert_eq!(r(r#"{"cwd": "C:\\Users\\eu\\caf\u00e9\\", "hook_event_name": "Stop", "last_assistant_message": "\"cwd\": \"falso\""}"#), Some((What::Finished, "café".into())));
        assert_eq!(r(r#"{"cwd": "/home/eu/site", "hook_event_name": "Notification", "notification_type": "permission_prompt"}"#), Some((What::NeedsYou, "site".into())));
        assert_eq!(r(r#"{"hook_event_name": "Notification"}"#), Some((What::NeedsYou, String::new())));
        assert_eq!(r(r#"{"hook_event_name": "Stop", "background_tasks": [{"id": "1"}]}"#), None);
        assert_eq!(r(r#"{"hook_event_name": "Stop", "background_tasks": []}"#).unwrap().0, What::Finished);
        for s in [r#"{"hook_event_name": "PreToolUse"}"#, "", r#"{"hook_event_name""#] { assert_eq!(r(s), None); }
    }
}
