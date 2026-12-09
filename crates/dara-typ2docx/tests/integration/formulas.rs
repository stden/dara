// ── Компиляция формул Typst → DOCX ───────────────────────────────────────
//
// Покрытие конструкций Typst-математики на сквозном пайплайне (typst-eval →
// walker → document_builder). Юнит-тесты OMML по узлам — в
// `src/math_handler/tests.rs`; здесь проверяем, что реальный Typst-источник
// доходит до `word/document.xml` с ожидаемыми OMML- и текстовыми слоями.

// ── Дроби ────────────────────────────────────────────────────────────────

#[test]
fn inline_fraction_emits_omml_frac() {
    let src = "Имеем $a/b$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:f>") && xml.contains("<m:num>") && xml.contains("<m:den>"),
        "дробь должна разворачиваться в OMML <m:f><m:num/><m:den/>: {xml}"
    );
    assert!(
        !xml.contains("<w:vanish/>") && !xml.contains("a / b"),
        "дробь не должна дублироваться скрытым/плоским текстовым слоем: {xml}"
    );
}

#[test]
fn display_fraction_keeps_equation_style_and_omml_frac() {
    let src = "$ D / N $ <eq_frac>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:f>"),
        "выключная дробь должна сохранять OMML <m:f>: {xml}"
    );
    assert!(
        xml.contains("<w:pStyle w:val=\"Equation\"/>"),
        "выключная дробь должна получать стиль Equation: {xml}"
    );
    assert!(
        !xml.contains("D / N"),
        "выключная дробь не должна дублироваться плоским текстом: {xml}"
    );
}

#[test]
fn fraction_with_sum_in_denominator_emits_omml() {
    let src = "$ S = D / (D + I) $ <eq_share>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:f>") && xml.contains("<m:den>"),
        "дробь с суммой в знаменателе должна разворачиваться в OMML <m:f>: {xml}"
    );
    assert!(
        !xml.contains("S = D / (D + I)"),
        "дробь не должна дублироваться плоским текстовым слоем: {xml}"
    );
}

// ── Корни ────────────────────────────────────────────────────────────────

#[test]
fn inline_sqrt_emits_rad_with_hidden_degree() {
    let src = "Имеем $sqrt(x)$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:rad>"),
        "sqrt должен порождать <m:rad>: {xml}"
    );
    assert!(
        xml.contains("<m:degHide m:val=\"1\"/>"),
        "у sqrt степень корня скрывается: {xml}"
    );
    assert!(
        !xml.contains("sqrt(x)"),
        "корень не должен дублироваться плоским текстом «sqrt(x)»: {xml}"
    );
}

#[test]
fn inline_nth_root_emits_rad_without_hidden_degree() {
    let src = "Имеем $root(3, x)$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:rad>"),
        "n-й корень должен порождать <m:rad>: {xml}"
    );
    assert!(
        !xml.contains("<m:degHide"),
        "у корня n-й степени степень не скрывается: {xml}"
    );
    assert!(
        !xml.contains("root_3"),
        "корень не должен дублироваться плоским текстом «root_3(x)»: {xml}"
    );
}

// ── Греческие буквы и символы из symbol_lookup ───────────────────────────

#[test]
fn greek_letters_render_as_unicode_in_omml() {
    let src = "Имеем $alpha + beta$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:oMath>") && xml.contains("α") && xml.contains("β"),
        "греческие буквы должны попадать в OMML как юникод: {xml}"
    );
}

#[test]
fn capital_greek_letter_renders_as_unicode() {
    let src = "Изменение $Delta x$ величины.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("Δ"),
        "заглавная Δ должна попадать в видимый слой: {xml}"
    );
}

#[test]
fn sum_operator_renders_as_unicode_sigma() {
    let src = "Сумма $sum_(i=1)^n a_i$ ряда.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("∑"),
        "оператор sum должен превращаться в Σ (U+2211): {xml}"
    );
    assert!(
        xml.contains("<m:sSubSup>"),
        "sum с нижним и верхним пределом должен идти через sSubSup: {xml}"
    );
}

// ── Имена функций — прямой шрифт ─────────────────────────────────────────

#[test]
fn known_function_uses_upright_style_in_omml() {
    // `op("sin")` гарантирует, что Typst отдаст TextElem с буквальной
    // строкой «sin», которую classify_text распознает как функцию.
    let src = "Имеем $op(\"sin\")(x)$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("sin"),
        "имя функции должно попадать в xml: {xml}"
    );
    assert!(
        xml.contains("<m:sty m:val=\"p\"/>"),
        "имя функции должно набираться прямым шрифтом sty=\"p\": {xml}"
    );
}

// Штрихи (PrimesElem) и lr()-разделители — конструкции Typst, которые
// материализуются только на этапе layout. До них доходят юнит-тесты в
// `src/math_handler/tests.rs` (Sym для prime, Delim для lr); интеграционный
// pipeline через typst-eval до них не дотягивается.

// ── Нумерация нескольких выключных формул ────────────────────────────────

#[test]
fn two_block_equations_get_sequential_numbers() {
    let src = "$ a + b $ <eq_one>\n\n$ c + d $ <eq_two>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("(1)") && xml.contains("(2)"),
        "две выключные формулы вне глав должны нумероваться (1), (2): {xml}"
    );
}

#[test]
fn block_equations_inside_chapter_use_chapter_dot_index() {
    let src = "= Глава\n\n$ a + b $ <eq_first>\n\n$ c + d $ <eq_second>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("(1.1)") && xml.contains("(1.2)"),
        "формулы внутри главы должны нумероваться (1.1), (1.2): {xml}"
    );
}

// ── Ссылки на формулы (@label) ───────────────────────────────────────────

#[test]
fn ref_to_labeled_equation_resolves_to_parenthesized_number() {
    let src = "$ R = D / N $ <eq_r>\n\nСм. формулу @eq_r выше.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    let para = paragraph_xml_containing(&xml, "См. формулу");
    assert!(
        para.contains("(1)"),
        "ссылка @eq_r должна резолвиться в номер формулы «(1)»: {para}"
    );
    assert!(
        para.contains("<w:hyperlink"),
        "ссылка на формулу должна оформляться как hyperlink на закладку: {para}"
    );
}
