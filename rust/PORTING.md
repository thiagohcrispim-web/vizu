# Vizu em Rust: mapa da reescrita

O C++ continua sendo o programa publicado até o Rust passar nos testes. Tudo do Rust fica em `rust/`. Não edite o C++, o `build.sh` da raiz, `latest.json`, `dist/` nem o workflow de release.

## Compilar e testar

Precisa do alvo `x86_64-pc-windows-gnu` do rustup, do MinGW, do wine e do xvfb.

| Comando (dentro de `rust/`) | Faz |
|---|---|
| `./nativas.sh` | libwebp e libcdr, uma vez só. O `build.sh` chama se faltar. |
| `cargo build` | tudo em modo de desenvolvimento |
| `cargo test -p vizu-core nome` | testes no wine (`-p vizu` e `-p design_thumbs` para as outras duas) |
| `./build.sh` | release em `build/rust-saida/` |
| `./build.sh testes` | release, todos os testes e a fumaça (abre, segunda instância, `/quit`) |
| `./fumaca.sh Vizu.exe foto.png` | só a fumaça, com foto da tela |
| `./wine-run.sh programa.exe` | roda no prefixo de teste `build/wine-rust`, sem rede (`VIZU_REDE=1` libera) |

`build/pdfium.dll.gz` vem do `./build.sh` da raiz. Os arquivos gerados ficam em `build/`, que o git e o pré-teste ignoram.

Vários agentes ao mesmo tempo: cada um com seu `git worktree`. Se dividirem a mesma pasta, cada um exporta `CARGO_TARGET_DIR` e `WINEPREFIX` próprios, senão os testes de um esperam ou derrubam os do outro.

## Crates

- `core` (`vizu-core`): lógica sem janela, ajustes, desenho, conversores. É aqui que ficam quase todos os testes.
- `app` (`vizu`): o `Vizu.exe`. Janelas, bandeja, laço de mensagens.
- `thumbs` (`design_thumbs`): a `DesignThumbs.dll` do Explorer, com os mesmos CLSIDs.

## Donos

| Dono | Assunto | Linhas de C++ | Testes do C++ a portar (`tests/`) |
|---|---|--:|---|
| base | fundação | 3132 | nenhum |
| A | conversores | 8028 (1.839 são a tabela Pantone) | `cdr_tests`, `format_tests`, `office_tests`, `pptx_tests`, `vector_tests` |
| B | ilha e widgets | 6946 | `ical_tests`, `island_tests`, `media_tests` |
| C | painel | 6799 | `clean_tests`, `clip_tests` |
| D | Explorer, instalador, gravação, WallEngine, avisos do Claude | 5648 | `claude_tests`, `record_tests`, `vector_bundle_tests` |

`isolated_registry.h` já virou `vizu_core::testutil::IsolatedRegistry`. Chuva, corações, jogo, gravação e avisos do Claude passaram de B para D para equilibrar a carga.

**Só a base ou o coordenador edita:** `rust/Cargo.toml`, `Cargo.lock`, `.cargo/`, os `Cargo.toml` e `build.rs` das crates, os scripts `.sh`, este arquivo, `core/src/lib.rs`, `app/src/main.rs` e todo módulo marcado "base" nas tabelas. Precisa de uma feature do `windows` ou de mudar uma função da base? Peça ao coordenador.

Cada dono edita só os seus arquivos. Um módulo que crescer pode virar pasta (`settings/mod.rs`, `settings/paint.rs`) sem mexer no `main.rs`.

## Regras

1. **Nada finge que funciona.** Função não portada devolve `Err(not_ported!("modulo::funcao"))`. Sem retorno, usa `pending!("modulo::funcao")` (só no `app`). As duas gravam `NÃO PORTADO: ...` uma vez no `erros.log`. Pedido da pessoa passa por `app::show(...)`, que mostra o erro num aviso.
2. **Estado é de um módulo só.** `thread_local!` privado com `Cell` ou `RefCell`, exposto por funções pequenas. Outra thread fala com a tela por `app::main_target().post_box(msg, w, valor)` ou por um `win::Target` da sua janela; quem recebe usa `take_box` uma única vez.
3. **Não segure um `RefCell` emprestado ao chamar o Windows.** `SetWindowPos`, `DestroyWindow`, `SendMessage`, `ShowWindow`, menus e `MessageBox` voltam para o procedimento da janela na mesma hora. Copie o que precisa, solte e só então chame.
4. **Assinatura pública já declarada não muda** sem avisar o coordenador: outro dono pode estar chamando. Função nova é livre.
5. **Mesmo comportamento do C++.** Chaves do registro, padrões, limites, nomes de classe, números de mensagem e textos nos três idiomas iguais. Chave nova entra em `reset.rs` e em `docs/AJUSTES-E-CHAVES.md`.
6. **`unsafe` em ajudantes pequenos.** Nenhum panic sai de janela, callback ou DLL: janelas usam `win::Window`; callback de hook, thread do Windows ou COM usa `catch_unwind`.
7. **Os rascunhos listados em `.github/precheck/fora-do-build.txt` não são portados.** Não crie `.h` nem `.cpp` em `rust/` (o pré-teste recusa); código C++ de apoio usa `.cc`.
8. Comentários em português, só onde o código não se explica. Porte os testes do C++ junto com o módulo.
9. Ao terminar um item, avise o coordenador para mudar a situação dele nas tabelas.

## O que já existe

**`vizu_core`**
- `error`: `Res<T>`, `Error::msg`, `not_ported!`. `text`: caminhos, `ext_of` (".psd"), `unique_path`, `data_path`. `reg`: `read_*`/`write_*` na chave do Vizu, `*_at` para outras chaves.
- `config`: `cfg()`, `lite()`, `update(|c| ...)` e depois `save()`. `i18n`: `t(pt, en, es)`, `tf!((pt, en, es), valores)`.
- `diag`: `log`, `note`, `diag_hr!`. `win`: `Com`, `Handle`, `Target`, `take_box`, `resource`, `proc`, `now_ms`. `http::get`, `sealed` (DPAPI), `disks`.
- `ui`: `Painter` (texto, ícone, forma, sombra, controles), `Anim`, `Spring`, `Surface` (janela), `make_theme`, `kit` (paleta, caixa e botão da Limpeza e dos widgets). `canvas::Canvas` desenha num `Dib` para janelas em camadas.
- `jobs::run`: a fila de conversões inteira; espera as funções de A.

**`app`**
- `win`: `trait Window` com `win::create::<Minha>(...)`, `win::paint`, `win::present(h, &dib, x, y, alfa)`, `point(lp)`, `scale(h)`, `taskbar_rect()`.
- `app`: `theme()`, `main_wnd()`, `main_target()`, `file_list()`, `show(res)`.
- `toast::show(titulo, texto, ms, State)` com `set_action` antes. `batches::start(...)`, `files()`, `progress()`, `kinds()`.
- `theme::apply()`, `theme::wall_apply()`, `presets`, `global_keys`, `tray::restart(args)`, `autostart`, `updater::check(true)`, `reset::run()`.

Mensagem ou temporizador novo da janela principal entra em `msg.rs` e `mainwnd.rs` (base). Janela própria trata os seus.

**Diferenças de propósito em relação ao C++**
- `jobs`: todo motivo de falha vai para o relatório de erros (o C++ perdia alguns).
- Panic numa janela é registrado e o programa segue.
- `clock::update` grava só as chaves que mudaram; o preset do C++ regrava todas, com os mesmos valores.
- Enquanto D não porta `installer`, abrir o `Vizu.exe` em Rust fora da pasta de instalação mostra um erro e sai. Para testar, use `/settings`.

**No wine**, o degradê dos cartões do Crispy sai laranja chapado. O C++ sai igual: não é erro da portagem.

## Vizu.cpp, linha a linha

"app/x.rs" é `rust/app/src/x.rs`; "core/x.rs" é `rust/core/src/x.rs`. "Portado" quer dizer escrito e compilado; os testes que existem estão em cada módulo.

| Linhas | Dono | Situação | Onde fica em Rust | O que é |
|---|---|---|---|---|
| 1–37 | base | portado | app/main.rs, app/msg.rs | includes, mensagens, temporizadores |
| 38–142 | base | portado | core/config.rs | struct Config, limites, gravar e ler |
| 143–190 | base | portado | app/app.rs, app/batches.rs, app/toast.rs; o resto do estado está nos módulos de D | estado global, dividido por dono |
| 191–207 | base | portado | app/theme.rs (default_font) | fonte padrão |
| 208–399 | D | não portado | app/explorer.rs (class_of já está em app/win.rs) | lista em foco e seleção no Explorer |
| 400–480 | D | não portado | app/preview.rs | thread de carga e cache |
| 481–505 | base | portado | core/win.rs (font_installed) | fontes instaladas |
| 506–784 | D | não portado | app/preview.rs | tamanho, abrir, fechar, vizinhos |
| 785–861 | base | portado | app/batches.rs, app/toast.rs | estado da conversão e do aviso, ShowToast |
| 862–883 | base | portado | app/updater.rs | CheckForUpdates |
| 884–1035 | D | em parte | app/hotkeys.rs (log portado); OnHotkey dos globais em app/global_keys.rs | Alt segurado, teclas da prévia, eventos de foco |
| 1036–1387 | D | não portado | app/preview.rs | desenho da prévia |
| 1388–1447 | base | portado | app/theme.rs | menus escuros, RainCfg, WallApply, ApplyTheme |
| 1448–1662 | base | em parte | app/mainwnd.rs; pintura, mouse e WM_LOADED: app/preview.rs (D, não portado) | WndProc |
| 1663–1715 | base | portado | app/batches.rs | StartBatches, BaseJob |
| 1716–1810 | D | não portado | app/zip.rs | compactar |
| 1811–1829 | base | portado | app/batches.rs (kinds) | tipos da seleção |
| 1830–2393 | D | não portado | app/radial.rs | menu circular do Alt |
| 2394–2555 | C | não portado | app/dialogs.rs | Redimensionar e Páginas |
| 2556–2789 | C | não portado | app/crop.rs | editor de recorte |
| 2790–2888 | base | portado | app/toast.rs | RevealOutputs, ToastProc |
| 2889–2917 | base | portado | app/main.rs, app/theme.rs, app/mainwnd.rs | includes dos .inc.h, tema e saída da Limpeza |
| 2918–3038 | C | não portado | app/settings.rs | ids, estado, histórico de páginas |
| 3039–3109 | base | portado | app/global_keys.rs | atalhos globais, nome da tecla |
| 3110–3133 | C | não portado | app/settings.rs (usa global_keys::set, register e unregister) | captura da tecla na página Teclado |
| 3134–3179 | base | portado | app/presets.rs | ApplyPreset, DetectPreset, LoadPreset |
| 3180–3194 | C | não portado | app/settings.rs (chama presets::touched) | quais opções tiram do preset; versão curta |
| 3195–5250 | C | não portado | app/settings.rs | caixas de texto, deslizantes, ações, busca, PaintSettings, SettingsProc, VizuDim |
| 5251–5297 | base | portado | app/autostart.rs | atalhos .lnk |
| 5298–5351 | base | portado | app/tray.rs | bandeja e reinício |
| 5352–5461 | D | não portado | app/new_menu.rs | Novo > Pasta Padrão Maker |
| 5462–5586 | D | não portado | app/diagnose.rs | /diag |
| 5587–5839 | D | em parte | app/installer.rs (install_dir, running_installed e cleanup_old portados) | instalar, atualizar, desinstalar |
| 5840–5874 | base | portado | app/crash.rs | crash.log |
| 5875–5890 | base | portado | app/main.rs (diag_context) | DiagContext |
| 5891–5947 | D | não portado | app/self_test.rs | autoteste |
| 5948–5965 | base | portado | app/reset.rs | ResetSettings |
| 5966–6156 | base | portado | app/main.rs, core/cmdline.rs | wWinMain |

## Os outros arquivos do build

| Arquivo | Linhas | Dono | Situação | Onde fica em Rust |
|---|--:|---|---|---|
| CdrVector.h | 924 | A | portado | core/cdr.rs (is_cdr) e core/native/cdr_shim.cc |
| ColorInfo.h | 106 | A | portado | core/color_info.rs |
| Convert.h | 333 | A | portado | core/convert.rs (PdfWriter, alfa e tamanhos portados) |
| Extras.h | 203 | A | portado | core/extras.rs |
| Formats.h | 1381 | A | portado | core/formats.rs (listas de extensões portadas) |
| Ocr.h | 231 | A | portado | core/ocr.rs |
| Office.h | 218 | A | portado | core/office.rs |
| Ops.h | 324 | A | portado | core/ops.rs |
| PaletteFont.h | 278 | A | portado | core/palette_font.rs |
| Pantone.h | 1839 | A | portado | core/pantone.rs (é uma tabela: gere com script) |
| Pdf.h | 201 | A | portado | core/pdf.rs, core/pdfium.rs |
| PdfEdit.h | 535 | A | portado | core/pdf_edit.rs |
| PdfPptx.h | 886 | A | portado | core/pdf_pptx.rs |
| VectorConvert.h | 368 | A | portado | core/vector_convert.rs |
| engines/VectorSink.h | 201 | A | não se aplica | nada chama este código no C++; core/vector_sink.rs é o coletor do libcdr |
| Agenda.inc.h | 654 | B | não portado | app/agenda.rs |
| AiBattery.inc.h | 541 | B | não portado | app/ai_battery.rs |
| AiNotch.inc.h | 622 | B | em parte | app/ai_notch.rs |
| Clock.inc.h | 865 | B | em parte | app/clock.rs (Opts portado), app/agenda.rs (agenda.txt) |
| GoogleCal.inc.h | 211 | B | não portado | app/gcal.rs |
| Ical.h | 413 | B | não portado | core/ical.rs |
| Island.inc.h | 851 | B | em parte | app/island.rs |
| IslandFiles.inc.h | 372 | B | não portado | app/island_files.rs |
| IslandLive.h | 59 | B | não portado | core/island_live.rs |
| IslandOpen.inc.h | 387 | B | em parte | app/island_open.rs (abas e blocos portados) |
| Media.inc.h | 433 | B | não portado | core/media.rs |
| MusicUi.inc.h | 374 | B | não portado | app/music_ui.rs |
| WallCal.inc.h | 406 | B | não portado | app/wallcal.rs |
| Widgets.inc.h | 758 | B | não portado | app/widgets.rs |
| Clean.h | 668 | C | não portado | core/clean.rs (discos: core/disks.rs, portado) |
| CleanTargets.h | 75 | C | não portado | core/clean_targets.rs |
| CleanUi.inc.h | 1010 | C | em parte | app/clean_ui.rs (paleta, caixa e botão: core/ui/kit.rs, portados) |
| ClipStore.h | 377 | C | não portado | core/clip_store.rs (cifra: core/sealed.rs, portado) |
| Clipboard.inc.h | 488 | C | não portado | app/clipboard.rs |
| Inspect.inc.h | 565 | C | não portado | app/inspect.rs |
| OcrUi.inc.h | 547 | C | não portado | app/ocr_ui.rs |
| Tutorial.inc.h | 457 | C | não portado | app/tutorial.rs |
| ClaudeHook.h | 257 | D | não portado | core/claude_hook.rs |
| ClaudeUi.inc.h | 121 | D | não portado | app/claude_ui.rs |
| DesignThumbs.cpp | 406 | D | em parte | thumbs/src/lib.rs (falta o painel Preview) |
| Game.inc.h | 441 | D | não portado | app/game.rs |
| Hearts.inc.h | 135 | D | não portado | app/hearts.rs |
| InstallerUi.h | 293 | D | não portado | app/installer.rs |
| Rain.inc.h | 625 | D | não portado | app/rain.rs |
| Record.h | 479 | D | não portado | core/record.rs |
| RecordUi.inc.h | 284 | D | não portado | app/record_ui.rs |
| Update.h | 115 | D | em parte | core/update.rs (compare; HttpsGet: core/http.rs) |
| VectorBundle.h | 232 | D | não portado | core/vector_bundle.rs |
| Diag.h | 212 | base | portado | core/diag.rs |
| Feather.h | 89 | base | portado | core/feather.rs, core/svg.rs |
| Fonts.h | 77 | base | portado | core/fonts.rs |
| I18n.h | 35 | base | portado | core/i18n.rs |
| Jobs.h | 351 | base | portado | core/jobs.rs |
| Ui.h | 1084 | base | portado | core/ui/ |

Bibliotecas que continuam nativas: pdfium (`core/pdfium.rs`, recurso 330), libwebp (`core/webp.rs`; ligação testada, `encode` é de A) e libcdr (`core/native/cdr_shim.cc`; o leitor em Rust é de A).
