# dara-typ2docx

Compile local Typst projects into editable Microsoft Word (`.docx`) documents. The `typ2docx` CLI and Rust library embed Typst 0.14 and use the local project directory for includes, imports, and assets. A separate Typst installation is unnecessary. Typst registry imports such as `@preview/...` are unsupported.

## Install and convert

Use a current stable Rust toolchain. The crate declares Rust 1.89 and edition 2024.

Run from the Dara repository root.

```bash
cargo install --path crates/dara-typ2docx

project="$(mktemp -d)"
cat > "$project/main.typ" <<'TYP'
= Acme report

The relationship is $x^2 + y^2 = z^2$.
TYP

typ2docx compile "$project" --entry main.typ --output "$project/report.docx"
```

## Compile options

- `--entry <file>` selects the `.typ` file relative to the project directory. It defaults to `main.typ`.
- `-o, --output <path>` writes the DOCX to the given path. It defaults to `document.docx` in the project directory.
- `--engine manual` is the default. It writes editable Office Math (OMML) equations, tables, and figures. It uses an A4 Word page profile with preset margins and styles.
- `--engine docx-rust` selects the experimental backend for headings, paragraphs, and lists. It emits placeholders for features such as equations and tables.
- `--reference-docx <path>` copies an existing DOCX byte for byte as the result. Relative reference paths resolve from the project directory.
- `-v` enables informational logging. `-vv` enables trace logging.

Rust callers can use `typ2docx::compile` and write the returned DOCX bytes to any destination.
