//! `typ2docx compile` — compile a Typst project to `.docx`.
//!
//! Thin CLI adapter: validates paths and delegates to [`typ2docx::compile`].

use std::path::PathBuf;

use anyhow::{Context, Result};
use log::{info, warn};

/// Options for the `compile` subcommand.
#[derive(Debug, Clone)]
pub struct CompileOpts {
    /// Root directory of the Typst project.
    pub project_path: PathBuf,
    /// Explicit path to output `.docx` (defaults to `<project>/document.docx`).
    pub output: Option<PathBuf>,
    /// Root `.typ` filename inside the project.
    pub entry: String,
    /// Pre-built `.docx` returned verbatim without repacking.
    pub reference_docx: Option<PathBuf>,
    /// Backend engine used to emit `.docx`.
    pub engine: typ2docx::DocxEngine,
}

pub fn run(opts: CompileOpts) -> Result<()> {
    let project = opts
        .project_path
        .canonicalize()
        .with_context(|| format!("каталог проекта не найден: {}", opts.project_path.display()))?;

    let entry_path = project.join(&opts.entry);
    anyhow::ensure!(
        entry_path.exists(),
        "корневой файл не найден: {}",
        entry_path.display()
    );

    let output = opts
        .output
        .clone()
        .unwrap_or_else(|| project.join("document.docx"));

    info!("корень проекта: {}", project.display());
    info!("точка входа:    {}", entry_path.display());
    info!("выход:          {}", output.display());

    let artifacts = typ2docx::compile(typ2docx::CompileOptions {
        project_root: project.clone(),
        entry: entry_path.clone(),
        reference_docx: opts.reference_docx.clone(),
        engine: opts.engine,
        metadata: typ2docx::DocMetadata::default(),
    })
    .context("компиляция завершилась ошибкой")?;

    std::fs::write(&output, &artifacts.docx)
        .with_context(|| format!("не могу записать {}", output.display()))?;
    info!("записан .docx ({} байт)", artifacts.docx.len());

    for warning in &artifacts.warnings {
        warn!("typst: {}", warning);
    }

    println!("готово: {}", output.display());
    Ok(())
}
