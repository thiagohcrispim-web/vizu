// vizu-core - a parte do Vizu sem janelas: ajustes, textos, desenho, conversores e lógica testável.
// Mapa dos módulos, donos e convenções: rust/PORTING.md.
#![allow(clippy::excessive_precision, clippy::approx_constant)] // constantes copiadas do C++ como estão

// base: só a base e o coordenador editam
pub mod canvas;
pub mod cmdline;
pub mod config;
pub mod diag;
pub mod dib;
pub mod disks;
pub mod error;
pub mod feather;
pub mod fonts;
pub mod http;
pub mod i18n;
pub mod jobs;
pub mod reg;
pub mod sealed;
pub mod svg;
pub mod testutil;
pub mod text;
pub mod ui;
pub mod win;

// A: conversores
pub mod cdr;
pub mod color_info;
pub mod convert;
pub mod extras;
pub mod formats;
pub mod ocr;
pub mod office;
pub mod ops;
pub mod palette_font;
pub mod pantone;
pub mod pdf;
pub mod pdf_edit;
pub mod pdf_pptx;
pub mod pdfium;
pub mod vector_convert;
pub mod vector_sink;
pub mod webp;

// B: ilha e widgets
pub mod ical;
pub mod island_live;
pub mod media;

// C: painel
pub mod clean;
pub mod clean_targets;
pub mod clip_store;

// D: Explorer, instalação e atualização
pub mod claude_hook;
pub mod record;
pub mod update;
pub mod vector_bundle;

/// A mesma versão do Vizu.rc.
pub const VERSION: &str = env!("VIZU_VERSAO");
