/// Экранирует XML-спецсимволы в тексте.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Суммарная длина текста всех `Run::Text`/`Run::Code` ячейки в знаках.
fn cell_text_len(cell: &Cell) -> usize {
    cell.runs
        .iter()
        .map(|r| match r {
            Run::Text { text, .. } => text.chars().count(),
            Run::Code(t) => t.chars().count(),
            _ => 0,
        })
        .sum()
}

/// Распределяет `usable` twips по столбцам согласно их `ColSpec`.
/// `Fixed` берётся как есть; `Auto` оценивается по самой длинной строке
/// текста столбца; остаток делится между `Fraction` пропорционально
/// долям. При переполнении все ширины масштабируются вниз.
pub fn resolve_widths(columns: &[ColSpec], usable: u32, header: &[Row], body: &[Row]) -> Vec<u32> {
    debug_assert!(
        !columns.is_empty(),
        "resolve_widths: columns must be non-empty"
    );
    let n = columns.len();
    let auto_natural = |col: usize| -> u32 {
        let longest = header
            .iter()
            .chain(body)
            .filter_map(|r| r.cells.get(col))
            .map(cell_text_len)
            .max()
            .unwrap_or(0) as u32;
        (longest * CHAR_TWIPS).clamp(MIN_COL, AUTO_CAP)
    };

    let mut widths = vec![MIN_COL; n];
    let mut fixed_sum = 0u32;
    let mut fr_sum = 0f32;
    for (i, c) in columns.iter().enumerate() {
        match c {
            ColSpec::Fixed(w) => {
                widths[i] = (*w).max(MIN_COL);
                fixed_sum += widths[i];
            }
            ColSpec::Auto => {
                widths[i] = auto_natural(i);
                fixed_sum += widths[i];
            }
            ColSpec::Fraction(f) => fr_sum += f.max(0.0),
        }
    }

    let remaining = (usable as i64 - fixed_sum as i64).max(0) as u32;
    for (i, c) in columns.iter().enumerate() {
        if let ColSpec::Fraction(f) = c {
            widths[i] = if fr_sum > 0.0 {
                ((remaining as f32) * (f.max(0.0) / fr_sum)) as u32
            } else {
                0
            }
            .max(MIN_COL);
        }
    }

    let total: u32 = widths.iter().sum();
    if total > usable {
        let k = usable as f32 / total as f32;
        for w in &mut widths {
            // Масштабируем вниз, но не уже минимальной ширины столбца.
            // При очень большом числе столбцов сумма после клампа может
            // снова превысить usable — это физически неизбежно.
            *w = (((*w as f32) * k) as u32).max(MIN_COL);
        }
    } else if total < usable && n > 1 {
        let flexible: Vec<usize> = columns
            .iter()
            .enumerate()
            .filter_map(|(i, c)| matches!(c, ColSpec::Auto | ColSpec::Fraction(_)).then_some(i))
            .collect();
        let targets: Vec<usize> = if flexible.is_empty() {
            (0..n).collect()
        } else {
            flexible
        };
        let extra = usable - total;
        let per_col = extra / targets.len() as u32;
        let mut remainder = extra % targets.len() as u32;
        for i in targets {
            widths[i] += per_col;
            if remainder > 0 {
                widths[i] += 1;
                remainder -= 1;
            }
        }
    }
    widths
}
