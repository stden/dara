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
    /// Compile a Typst project to `.docx`.
    Compile {
        /// Path to project directory containing the root `.typ` file.
        project_path: PathBuf,

        /// Output file path. Defaults to `document.docx` in the project directory.
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Root entry filename inside the project.
        #[arg(long, default_value = "main.typ")]
        entry: String,

        /// Pre-built reference `.docx` whose bytes are emitted verbatim.
        #[arg(long)]
        reference_docx: Option<PathBuf>,

        /// DOCX backend engine: `manual` (stable) or `docx-rust` (experimental).
        #[arg(long, default_value = "manual")]
        engine: typ2docx::DocxEngine,

        /// Enable INFO logging (repeat for TRACE).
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

/// Initialize `env_logger`: `0` -> WARN, `1` -> INFO, `>= 2` -> TRACE.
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
