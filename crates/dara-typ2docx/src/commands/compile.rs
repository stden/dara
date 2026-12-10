//! `typ2docx compile` — Typst-проект → .docx.
//!
//! Этот модуль отвечает только за CLI-обвязку: валидирует пути и вызывает
//! библиотечную функцию [`typ2docx::compile`].

use std::path::PathBuf;

use anyhow::{Context, Result};
use log::{info, warn};

/// Параметры подкоманды `compile`.
#[derive(Debug, Clone)]
pub struct CompileOpts {
    /// Корневой каталог проекта Typst.
    pub project_path: PathBuf,
    /// Явный путь к выходному `.docx` (иначе — `<project>/document.docx`).
    pub output: Option<PathBuf>,
    /// Имя корневого `.typ` внутри проекта.
    pub entry: String,
    /// Готовый `.docx`, который нужно вернуть без перепаковки.
    pub reference_docx: Option<PathBuf>,
    /// Какой бэкенд использовать для эмиссии .docx.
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
