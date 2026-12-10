//! Command line interface for the Typst to Word compiler.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

mod commands;

#[derive(Parser, Debug)]
#[command(
    name = "typ2docx",
    version,
    about = "Компилятор Typst → Microsoft Word (.docx) с настоящими OMML-формулами",
    long_about = "typ2docx загружает Typst-проект (со всеми #include и #import),\n\
                  разрешает все переменные через официальный typst-eval, а затем\n\
                  записывает результат в .docx. Формулы становятся редактируемыми\n\
                  формулами Word (OMML), а не картинками и не текстом.",
    propagate_version = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Скомпилировать проект Typst в .docx.
    Compile {
        /// Путь к каталогу проекта (должен содержать корневой .typ).
        project_path: PathBuf,

        /// Имя выходного файла. По умолчанию document.docx в каталоге проекта.
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Имя корневого файла внутри проекта.
        #[arg(long, default_value = "main.typ")]
        entry: String,

        /// Готовый DOCX-эталон: записать его байты как результат компиляции.
        #[arg(long)]
        reference_docx: Option<PathBuf>,

        /// Бэкенд DOCX: manual (стабильный) или docx-rust (экспериментальный).
        #[arg(long, default_value = "manual")]
        engine: typ2docx::DocxEngine,

        /// Подробный вывод (INFO). Двойной флаг включает TRACE-уровень.
        #[arg(short, long, action = clap::ArgAction::Count)]
        verbose: u8,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Compile {
            project_path,
            output,
            entry,
            reference_docx,
            engine,
            verbose,
        } => {
            init_logging(verbose);
            commands::compile::run(commands::compile::CompileOpts {
                project_path,
                output,
                entry,
                reference_docx,
                engine,
            })
        }
    }
}

/// Инициализировать env_logger. `0` → WARN, `1` → INFO, `≥2` → TRACE.
fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => "warn",
        1 => "info",
        _ => "trace",
    };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(level))
        .format_timestamp(None)
        .init();
}
