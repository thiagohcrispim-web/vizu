// texts.rs - termos de uso, "Sobre o programa", nomes das páginas e índice da busca.
use super::*;
use vizu_core::i18n::t;

pub const TERMS: &str = "Termos de uso\n1. O Vizu é um programa da CrispyPixel. Ao instalar ou usar, você concorda com estes termos. Se não concordar, desinstale.\n2. Você pode usar o Vizu em quantos computadores quiser, para uso pessoal ou profissional. Não é permitido vender, alugar, redistribuir modificado ou se apresentar como autor do programa.\n3. O Vizu é fornecido \"como está\". Fazemos o possível para que funcione bem, mas não garantimos que estará livre de erros ou que servirá para um fim específico.\n4. Seus arquivos são responsabilidade sua. Conversões criam arquivos novos e não sobrescrevem os originais; a Limpeza move itens para a Lixeira ou apaga temporários que você escolheu. Mantenha cópias de segurança do que for importante.\n5. Na extensão permitida pela lei, a CrispyPixel não responde por perdas de dados, lucros cessantes, prazos perdidos ou danos indiretos decorrentes do uso ou da impossibilidade de uso do Vizu.\n6. Marcas citadas (Adobe, Photoshop, Illustrator, InDesign, CorelDRAW, Windows e outras) pertencem a seus donos. O Vizu não é afiliado a elas. Componentes de código aberto seguem suas próprias licenças.\n7. Os termos podem mudar em versões novas; a versão em vigor é sempre a que aparece aqui.\n\nPrivacidade\n• Seus arquivos nunca saem do computador. Prévias, miniaturas, conversões, OCR e Limpeza acontecem só no seu PC.\n• Histórico da área de transferência (desligado por padrão): se você ligar, até 200 itens ficam cifrados em %LOCALAPPDATA%\\DesignThumbs\\area-de-transferencia, só para o seu usuário do Windows. Não entra o que o programa de origem marca como privado, nem o que vem de KeePass, KeePassXC, 1Password, Bitwarden e dos programas que você escolher. Dá para apagar um item ou tudo.\n• Google Agenda (só se você conectar): o Vizu baixa a sua agenda do Google pelo link iCal que você colar, por https, a cada 15 minutos. O link e a última cópia ficam cifrados em %LOCALAPPDATA%\\DesignThumbs\\google-agenda. Só leitura: nada é enviado nem mudado no Google. O link nunca entra no log, nos relatórios nem no histórico da área de transferência. Desconectar apaga os dois.\n• Avisos do Claude Code (desligados por padrão): se você ligar, o Vizu acrescenta dois hooks oficiais ao settings.json do Claude Code e mostra o trecho antes. Do que o Claude Code manda, usa só o evento (terminou ou precisa de resposta) e o nome da pasta do projeto, para mostrar na ilha: nada é guardado nem enviado. Desligar, redefinir ou desinstalar tira só esse trecho.\n• Relatórios de erro anônimos (ligados por padrão; desligue em Configurações › Sistema): quando algo falha, o Vizu envia versão do Vizu e do Windows, escala da tela, tema, idioma, edição, recursos ligados, onde e qual foi o erro, o resultado do autoteste e um número aleatório da instalação. Nunca envia nomes de arquivo, pastas, conteúdo, nome de usuário ou do computador.\n• Para que servem: só para encontrar e corrigir defeitos. Não vendemos, não usamos para publicidade e não juntamos com outros dados.\n• Onde ficam: o relatório passa por um servidor da Cloudflare, que apaga caminhos e e-mails por segurança, e vira uma issue pública no repositório do Vizu no GitHub (github.com/thiagohcrispim-web/vizu). Por isso ele não contém nada que identifique você.\n• O registro local de erros fica em %LOCALAPPDATA%\\DesignThumbs\\erros.log e você pode apagá-lo quando quiser.\n• Atualizações: o Vizu consulta o GitHub para saber se há versão nova; essa consulta não envia dados seus.\n• Seus direitos (LGPD): você pode desligar o envio a qualquer momento e pedir a remoção de um relatório pelo GitHub do Vizu.";
pub const TERMS_EN: &str = "Terms of use\n1. Vizu is made by CrispyPixel. By installing or using it you agree to these terms. If you don't agree, uninstall it.\n2. You may use Vizu on as many computers as you like, for personal or professional work. You may not sell, rent, redistribute modified copies or claim authorship.\n3. Vizu is provided \"as is\", without warranty that it is error-free or fit for a particular purpose.\n4. Your files are your responsibility. Conversions create new files and never overwrite originals; Cleanup moves items to the Recycle Bin or deletes temporary files you chose. Keep backups of anything important.\n5. To the extent permitted by law, CrispyPixel is not liable for data loss, lost profits, missed deadlines or indirect damages arising from using or being unable to use Vizu.\n6. Trademarks mentioned belong to their owners; Vizu is not affiliated with them. Open-source components keep their own licenses.\n7. These terms may change in new versions; the one shown here is the one in force.\n\nPrivacy\n• Your files never leave your computer.\n• Clipboard history (off by default): if you turn it on, up to 200 items are kept encrypted in %LOCALAPPDATA%\\DesignThumbs\\area-de-transferencia, for your Windows user only. Content flagged as private by the source program is skipped, and so is anything from KeePass, KeePassXC, 1Password, Bitwarden and programs you choose. You can delete one item or everything.\n• Google Calendar (only if you connect it): Vizu downloads your Google calendar through the iCal link you paste, over https, every 15 minutes. The link and the last copy are kept encrypted in %LOCALAPPDATA%\\DesignThumbs\\google-agenda. Read only: nothing is sent to or changed in Google. The link never goes into the log, the reports or the clipboard history. Disconnecting deletes both.\n• Claude Code alerts (off by default): if you turn them on, Vizu adds two official hooks to Claude Code's settings.json and shows them first. From what Claude Code sends, it uses only the event (finished or needs an answer) and the project folder name, to show on the island: nothing is stored or sent. Turning off, resetting or uninstalling removes only that part.\n• Anonymous error reports (on by default; turn off in Settings › System): Vizu and Windows version, display scale, theme, language, edition, features in use, where and what failed, the self-test result and a random install number. Never file names, folders, contents, user or computer names.\n• Used only to find and fix bugs. Never sold or used for ads.\n• Reports pass through a Cloudflare server, which strips paths and e-mails, and become public issues in Vizu's GitHub repository (github.com/thiagohcrispim-web/vizu), so they contain nothing that identifies you.\n• The local log is %LOCALAPPDATA%\\DesignThumbs\\erros.log; delete it whenever you like.\n• You can turn sending off at any time and ask for a report to be removed through Vizu's GitHub.";
pub const ABOUT: &str = "O Vizu ensina o Explorer a entender arquivos de design e fotografia: miniaturas e painel de visualização (Alt+P) \
    para Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fontes, paletas e RAW de câmeras.\n\n\
    Preview com Espaço: selecione um arquivo e aperte Espaço. Setas trocam de arquivo, a roda do mouse dá zoom e arrastar move. \
    Z mostra em 100%, 0 ajusta, PgUp/PgDn troca páginas, Enter abre no programa e Ctrl+C copia a imagem. \
    Embaixo aparecem tamanho, DPI, cor, câmera e as fontes usadas (as que faltam ficam em vermelho).\n\n\
    Menu circular: selecione arquivos e segure Alt. Converta para PNG, JPG, PDF, WEBP ou TIFF, ou compacte em ZIP; use ferramentas \
    (redimensionar, recortar, girar, cinza, sem metadados), PDF (juntar na ordem dos cliques, dividir, extrair páginas, comprimir), \
    extras (camadas do PSD, folha de cores, HEX/CSS, ASE↔ACO, amostra de fonte). Gire a roda do mouse ou clique no centro para trocar de lado.\n\n\
    Conta-gotas: no preview, passe o mouse para ver o HEX da cor e clique para copiar (ótimo com paletas .ase/.aco).\n\n\
    Novo › Pastas Padrão Vizu cria as pastas da lista, cada uma com _Morto (edite em Outros › Pastas Padrão Vizu).\n\n\
    Leve: não escuta o teclado e só trabalha quando você pede.";
pub const ABOUT_EN: &str = "Vizu teaches File Explorer to understand design and photo files: thumbnails and the preview pane (Alt+P) \
    for Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fonts, palettes and camera RAW.\n\n\
    Space preview: select a file and press Space. Arrows switch files, the mouse wheel zooms and dragging pans. \
    Z shows 100%, 0 fits, PgUp/PgDn change pages, Enter opens the file and Ctrl+C copies the image. \
    The bottom bar shows size, DPI, color, camera and the fonts used (missing ones in red).\n\n\
    Radial menu: select files and hold Alt. Convert to PNG, JPG, PDF, WEBP or TIFF, or compress to ZIP; use tools (resize, crop, rotate, grayscale, strip metadata), \
    PDF (merge in click order, split, extract pages, compress), extras (PSD layers, color sheet, HEX/CSS, ASE↔ACO, font specimen). \
    Scroll the mouse wheel or click the center to flip sides.\n\n\
    Color picker: in the preview, hover to see the HEX color and click to copy it (great with .ase/.aco palettes).\n\n\
    New › Vizu folder set creates the folders on your list, each with _Morto (edit it in Other › Vizu folder set).\n\n\
    Lightweight: it doesn't listen to the keyboard and only works when you ask.";
pub const ABOUT_ES: &str = "Vizu enseña al Explorador a entender archivos de diseño y fotografía: miniaturas y panel de vista previa (Alt+P) \
    para Photoshop, Illustrator, InDesign, PDF, EPS, SVG, CorelDRAW, Affinity, XD, Sketch, Krita, Procreate, fuentes, paletas y RAW de cámaras.\n\n\
    Vista previa con Espacio: selecciona un archivo y pulsa Espacio. Las flechas cambian de archivo, la rueda del ratón hace zoom y arrastrar mueve. \
    Z muestra al 100%, 0 ajusta, RePág/AvPág cambian de página, Enter abre el archivo y Ctrl+C copia la imagen. \
    Abajo aparecen tamaño, DPI, color, cámara y las fuentes usadas (las que faltan en rojo).\n\n\
    Menú circular: selecciona archivos y mantén Alt. Convierte a PNG, JPG, PDF, WEBP o TIFF, o comprime en ZIP; usa herramientas (redimensionar, recortar, girar, grises, sin metadatos), \
    PDF (unir en el orden de clic, dividir, extraer páginas, comprimir), extras (capas de PSD, hoja de colores, HEX/CSS, ASE↔ACO, muestra de fuente). \
    Gira la rueda del ratón o haz clic al centro para cambiar de lado.\n\n\
    Cuentagotas: en la vista previa, pasa el ratón para ver el color HEX y haz clic para copiarlo (ideal con paletas .ase/.aco).\n\n\
    Nuevo › Carpetas estándar Vizu crea las carpetas de tu lista, cada una con _Morto (edítala en Otros › Carpetas estándar Vizu).\n\n\
    Ligero: no escucha el teclado y solo trabaja cuando lo pides.";

pub fn page_name(pg: i32) -> &'static str {
    match pg {
    PG_GERAL => t("Geral", "General", "General"),
    PG_VER => t("Visualizar", "Preview", "Visualizar"),
    PG_CONV => t("Converter", "Convert", "Convertir"),
    PG_RELOGIO => t("Relógio e Agenda", "Clock and Agenda", "Reloj y Agenda"),
    PG_WIDGETS => "Widgets",
    PG_ISLE => t("Ilha", "Island", "Isla"),
    PG_FERR => t("Ferramentas", "Tools", "Herramientas"),
    PG_WALL => "Wall Engine",
    _ => t("Teclado", "Keyboard", "Teclado"),
    }
}
/// `parent`: recurso a que o ajuste pertence ("" = nenhum); `widget`: posição dele em Kind::ALL.
pub struct Entry { pub page: i32, pub title: &'static str, pub parent: &'static str, pub widget: Option<usize> }
pub fn search_index() -> Vec<Entry> {
    let e = |page, title, parent| Entry { page, title, parent, widget: None };
    let w = |title, parent, i| Entry { page: PG_WIDGETS, title, parent, widget: Some(i) };
    let atalho = t("Atalho", "Shortcut", "Atajo");
    let clip_name = t("Área de transferência", "Clipboard", "Portapapeles");
    let limpeza = t("Ferramenta de Limpeza do PC", "PC Cleanup tool", "Herramienta de Limpieza del PC");
    let ocr = t("Ler texto da tela - OCR", "Read screen text - OCR", "Leer texto de la pantalla - OCR");
    let gravar = t("Gravar tela", "Record screen", "Grabar pantalla");
    let botao = t("Crie seu Botão de Atalho Personalizado", "Create your Custom Shortcut Button", "Crea tu Botón de Atajo Personalizado");
    vec![
        e(PG_GERAL, t("Tutorial", "Tutorial", "Tutorial"), ""),
        e(PG_GERAL, t("Abrir com o Windows", "Open with Windows", "Abrir con Windows"), ""),
        e(PG_GERAL, t("Pasta do programa", "Program folder", "Carpeta del programa"), ""),
        e(PG_GERAL, t("Fechar o Vizu", "Quit Vizu", "Cerrar Vizu"), ""),
        e(PG_GERAL, t("Desinstalar o Vizu", "Uninstall Vizu", "Desinstalar Vizu"), ""),
        e(PG_GERAL, t("Tema", "Theme", "Tema"), ""),
        e(PG_GERAL, t("Cor de destaque", "Accent color", "Color de acento"), ""),
        e(PG_GERAL, t("Velocidade da animação", "Animation speed", "Velocidad de la animación"), ""),
        e(PG_GERAL, t("Redefinir ajustes", "Reset settings", "Restablecer ajustes"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Procurar atualizações", "Check for updates", "Buscar actualizaciones"), ""),
        e(PG_GERAL, t("Sobre o programa", "About", "Acerca del programa"), ""),
        e(PG_GERAL, t("Agradecimentos", "Thanks", "Agradecimientos"), ""),
        e(PG_GERAL, t("Fonte da interface", "Interface font", "Fuente de la interfaz"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Ícone na área de notificação", "Notification area icon", "Icono en el área de notificación"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Idioma", "Language", "Idioma"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Atualizar automaticamente", "Update automatically", "Actualizar automáticamente"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Enviar relatórios de erro anônimos", "Send anonymous error reports", "Enviar informes de error anónimos"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Inspeção do Vizu", "Vizu inspection", "Inspección de Vizu"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Resetar atalhos do menu radial", "Reset radial menu shortcuts", "Restablecer accesos del menú radial"), t("Sistema", "System", "Sistema")),
        e(PG_GERAL, t("Termos de uso e privacidade", "Terms of use and privacy", "Términos de uso y privacidad"), t("Sistema", "System", "Sistema")),
        e(PG_VER, t("Pré-visualizar com Espaço", "Preview with Space", "Vista previa con Espacio"), ""),
        e(PG_VER, t("Conta-gotas", "Color picker", "Cuentagotas"), ""),
        e(PG_CONV, t("Conversão rápida", "Quick conversion", "Conversión rápida"), t("Alt", "Alt", "Alt")),
        e(PG_CONV, t("Qualidade do JPG e do WEBP", "JPG and WEBP quality", "Calidad de JPG y WEBP"), t("Conversão rápida", "Quick conversion", "Conversión rápida")),
        e(PG_RELOGIO, t("Mini-relógio", "Mini clock", "Mini reloj"), ""),
        e(PG_RELOGIO, t("Agenda", "Agenda", "Agenda"), ""),
        e(PG_RELOGIO, t("Google Agenda", "Google Calendar", "Google Calendar"), t("Agenda", "Agenda", "Agenda")),
        e(PG_RELOGIO, t("Foco (Pomodoro)", "Focus (Pomodoro)", "Foco (Pomodoro)"), ""),
        e(PG_ISLE, t("Mostrar a ilha", "Show the island", "Mostrar la isla"), ""),
        e(PG_ISLE, t("Posição da ilha", "Island position", "Posición de la isla"), ""),
        e(PG_ISLE, t("Avisos do Claude Code", "Claude Code alerts", "Avisos de Claude Code"), ""),
        e(PG_ISLE, t("Ocultar a ilha sozinha", "Auto-hide the island", "Ocultar la isla automáticamente"), ""),
        e(PG_ISLE, t("Formato da ilha", "Island shape", "Forma de la isla"), ""),
        e(PG_ISLE, t("Abrir a ilha", "Open the island", "Abrir la isla"), ""),
        e(PG_ISLE, t("Tamanho da ilha", "Island size", "Tamaño de la isla"), ""),
        e(PG_ISLE, t("Velocidade da ilha", "Island speed", "Velocidad de la isla"), ""),
        e(PG_ISLE, t("Monitores da ilha", "Island monitors", "Monitores de la isla"), ""),
        e(PG_ISLE, t("Abas da ilha", "Island tabs", "Pestañas de la isla"), ""),
        e(PG_ISLE, t("Blocos do Início", "Home blocks", "Bloques de Inicio"), ""),
        e(PG_ISLE, t("Atividade ao vivo", "Live activity", "Actividad en vivo"), ""),
        e(PG_ISLE, t("Receber arquivos arrastados", "Receive dragged files", "Recibir archivos arrastrados"), ""),
        e(PG_WIDGETS, t("Seus widgets", "Your widgets", "Tus widgets"), ""),
        e(PG_WIDGETS, t("Adicionar widgets", "Add widgets", "Añadir widgets"), ""),
        w(t("Espaço em disco", "Disk space", "Espacio en disco"), "", 0),
        w(t("Desempenho", "Performance", "Rendimiento"), "", 1),
        w(t("Uso de IA", "AI usage", "Uso de IA"), "", 2),
        w(t("Avisar com pouco espaço", "Warn when space is low", "Avisar con poco espacio"), t("Espaço em disco", "Disk space", "Espacio en disco"), 0),
        w(t("Limite de atenção", "Warning threshold", "Límite de atención"), t("Uso de IA", "AI usage", "Uso de IA"), 2),
        w(t("Limite crítico", "Critical threshold", "Límite crítico"), t("Uso de IA", "AI usage", "Uso de IA"), 2),
        w(t("Bateria dos acessórios", "Accessory battery", "Batería de accesorios"), "", 3),
        w(t("Fixar na barra de tarefas", "Pin to the taskbar", "Fijar en la barra de tareas"), t("Bateria dos acessórios", "Accessory battery", "Batería de accesorios"), 3),
        w(t("Música", "Music", "Música"), "", 4),
        w(t("Fixar na barra de tarefas", "Pin to the taskbar", "Fijar en la barra de tareas"), t("Música", "Music", "Música"), 4),
        e(PG_FERR, limpeza, ""), e(PG_FERR, t("Mostrar no relógio", "Show on the clock", "Mostrar en el reloj"), limpeza), e(PG_FERR, atalho, limpeza),
        e(PG_FERR, clip_name, ""), e(PG_FERR, t("Histórico do que foi copiado", "History of what was copied", "Historial de lo copiado"), clip_name), e(PG_FERR, t("Programas ignorados", "Ignored programs", "Programas ignorados"), clip_name), e(PG_FERR, atalho, clip_name),
        e(PG_FERR, ocr, ""), e(PG_FERR, t("Mostrar no relógio", "Show on the clock", "Mostrar en el reloj"), ocr), e(PG_FERR, atalho, ocr),
        e(PG_FERR, gravar, ""), e(PG_FERR, t("Mostrar no relógio", "Show on the clock", "Mostrar en el reloj"), gravar), e(PG_FERR, atalho, gravar),
        e(PG_FERR, botao, ""), e(PG_FERR, t("Endereço", "Address", "Dirección"), botao),
        e(PG_WALL, t("Wallpaper animado", "Animated wallpaper", "Fondo animado"), ""),
        e(PG_WALL, "Into_the_Matrix", t("Wallpaper animado", "Animated wallpaper", "Fondo animado")),
        e(PG_WALL, "The_Eye", t("Wallpaper animado", "Animated wallpaper", "Fondo animado")),
        e(PG_WALL, "WallClock", ""),
        e(PG_WALL, t("Modo vidro", "Glass mode", "Modo vidrio"), "WallClock"),
        e(PG_WALL, t("Calendário no fundo", "Calendar on the background", "Calendario en el fondo"), ""),
        w(t("Modo compacto", "Compact mode", "Modo compacto"), t("Música", "Music", "Música"), 4),
        e(PG_TECLADO, t("Seus atalhos", "Your shortcuts", "Tus atajos"), ""),
        e(PG_TECLADO, t("Abrir a Agenda", "Open the Agenda", "Abrir la Agenda"), atalho), e(PG_TECLADO, t("Iniciar o Foco (Pomodoro)", "Start Focus (Pomodoro)", "Iniciar el Foco (Pomodoro)"), atalho),
        e(PG_TECLADO, t("Tocar ou pausar a música", "Play or pause music", "Reproducir o pausar la música"), atalho), e(PG_TECLADO, t("Abrir as Configurações", "Open Settings", "Abrir la Configuración"), atalho),
        e(PG_TECLADO, t("Restaurar atalhos", "Restore shortcuts", "Restaurar atajos"), ""),
    ]
}
