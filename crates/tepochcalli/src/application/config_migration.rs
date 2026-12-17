//! Migración acotada del `tepochcalli.toml` REAL durante Update (ADR-031):
//! dos transformaciones textuales y nada más — renombrar la clave muerta
//! `api_key_env` a `env_name_api_key` en `[embedding]` y anexar el bloque
//! `[extraction]` comentado si falta. El payload nunca porta el TOML real
//! (gitignored) y U3 lo excluye: sin esta migración, un vault de beta.20
//! llegaba a beta.21 con la clave vieja (warning + default en el loader) y
//! sin la sección nueva, sin ningún aviso.
//!
//! Conservador por construcción: cualquier forma que el escaneo textual no
//! entiende ⇒ cuerpo verbatim + `refused`, y el caller no escribe. Los
//! valores jamás se loguean (solo nombres de clave/sección): el fichero
//! puede llevar la `api_key` en claro.
// shortcut: escaneo textual línea a línea del patrón de la casa (`text.rs`), sin parser TOML nuevo; endurecer si el TOML real deja de ser plano (arrays multilínea, claves entrecomilladas con espacios o strings multilínea ya caen en `refused`).

use std::path::Path;

use crate::domain::WizardError;
use crate::ports::emit_log;

use super::embedder_config::{config_path, extraction_present, write_config, DEFAULT_EXTRACTION};

/// Clave muerta de beta.20 (el loader ya no la reconoce: warning + default).
const OLD_KEY: &str = "api_key_env";
/// Nombre vigente de la misma clave en el loader y el `.example`.
const NEW_KEY: &str = "env_name_api_key";

/// Resultado de [`migrate_toml_body`]: el cuerpo (verbatim si `refused`)
/// y qué transformaciones se aplicaron. `both_keys` avisa sin renombrar:
/// con ambas claves activas no se toca ninguna, pero la extracción sigue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TomlMigration {
    pub body: String,
    pub renamed: bool,
    pub appended_extraction: bool,
    pub both_keys: bool,
    pub refused: Option<&'static str>,
}

impl TomlMigration {
    fn refused(body: &str, reason: &'static str) -> Self {
        Self {
            body: body.to_string(),
            renamed: false,
            appended_extraction: false,
            both_keys: false,
            refused: Some(reason),
        }
    }

    #[must_use]
    pub(super) fn changed(&self) -> bool {
        self.renamed || self.appended_extraction
    }
}

/// Aplica las dos transformaciones de ADR-031 a `body` (puro, sin I/O).
/// Nunca pisa un valor presente, nunca toca `api_key`, nunca inserta la
/// clave nueva si no existía la vieja, y ante cualquier duda devuelve el
/// cuerpo verbatim con `refused` (motivo estático, sin valores).
pub(super) fn migrate_toml_body(body: &str) -> TomlMigration {
    if body.contains("\"\"\"") || body.contains("'''") {
        return TomlMigration::refused(body, "multiline string literal present");
    }
    let mut section: Option<String> = None;
    let mut embedding_headers = 0usize;
    let mut extraction_headers = 0usize;
    let mut old_keys = 0usize;
    let mut new_keys = 0usize;
    // Span byte-exacto del token a renombrar (indentación incluida fuera).
    let mut rename_span: Option<(usize, usize)> = None;
    let mut offset = 0usize;
    for chunk in body.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            offset += chunk.len();
            continue;
        }
        if let Some(header) = header_name(trimmed) {
            match header {
                "embedding" => embedding_headers += 1,
                "extraction" => extraction_headers += 1,
                _ => {}
            }
            section = Some(header.to_string());
            offset += chunk.len();
            continue;
        }
        if trimmed.starts_with('[') {
            return TomlMigration::refused(body, "malformed section header");
        }
        let Some(eq) = line.find('=') else {
            return TomlMigration::refused(
                body,
                "unrecognized line (expected section header or key = value)",
            );
        };
        let key_part = line[..eq].trim();
        if key_part.is_empty()
            || key_part
                .chars()
                .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '"' | '\'')))
        {
            return TomlMigration::refused(
                body,
                "unrecognized line (expected section header or key = value)",
            );
        }
        if section.as_deref() == Some("embedding") {
            if let Some((start, end)) = key_token_span(line, eq) {
                let token = &line[start..end];
                if token == OLD_KEY {
                    old_keys += 1;
                    rename_span = Some((offset + start, offset + end));
                } else if token == NEW_KEY {
                    new_keys += 1;
                }
            }
        }
        offset += chunk.len();
    }
    if embedding_headers == 0 {
        return TomlMigration::refused(body, "missing [embedding] section");
    }
    if embedding_headers > 1 {
        return TomlMigration::refused(body, "duplicate [embedding] section");
    }
    if extraction_headers > 1 {
        return TomlMigration::refused(body, "duplicate [extraction] section");
    }
    if old_keys > 1 || new_keys > 1 {
        return TomlMigration::refused(body, "duplicate 'api_key_env'/'env_name_api_key' keys");
    }

    let both_keys = old_keys == 1 && new_keys == 1;
    let renamed = old_keys == 1 && new_keys == 0;
    let mut out = body.to_string();
    if renamed {
        let (start, end) = rename_span.expect("old key counted ⇒ span recorded");
        out.replace_range(start..end, NEW_KEY);
    }
    let appended_extraction = !extraction_present(body);
    if appended_extraction {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(DEFAULT_EXTRACTION);
    }
    TomlMigration {
        body: out,
        renamed,
        appended_extraction,
        both_keys,
        refused: None,
    }
}

/// Nombre de sección si `trimmed` es una cabecera `[seccion]` bien formada
/// (comentario final permitido); `None` en cualquier otro caso.
fn header_name(trimmed: &str) -> Option<&str> {
    let inner = trimmed.strip_prefix('[')?;
    let close = inner.find(']')?;
    let after = inner[close + 1..].trim();
    if !after.is_empty() && !after.starts_with('#') {
        return None;
    }
    let name = inner[..close].trim();
    (!name.is_empty()).then_some(name)
}

/// Span del token de clave al inicio de `line` (tras la indentación): el
/// run de `[A-Za-z0-9_-]` debe terminar justo antes del `=` de la línea —
/// el límite de palabra explícito que la trampa de prefijo de `text.rs`
/// (`api_key` ⊂ línea de `api_key_env`) exige aquí.
fn key_token_span(line: &str, eq: usize) -> Option<(usize, usize)> {
    let indent_end = line.find(|c: char| !c.is_whitespace())?;
    let mut end = indent_end;
    for (i, c) in line[indent_end..].char_indices() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
            end = indent_end + i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == indent_end || line[end..eq].trim() != "" {
        return None;
    }
    Some((indent_end, end))
}

/// Migración del TOML vivo del vault (U2): lee, migra y escribe SOLO si el
/// cuerpo cambió, vía `write_config` (tmp 0600 + rename atómico — jamás un
/// `fs::write` directo sobre el fichero con la `api_key`). Sin fichero ⇒
/// nada (no se crea). Rechazada ⇒ aviso por log y `Ok` (Update continúa);
/// error de escritura ⇒ `Err` tipado de U2 ⇒ rollback a los bytes de U1.
/// Los avisos nunca interpolan valores: solo nombres de clave/sección.
pub(super) fn migrate_live_config(vault: &Path) -> Result<TomlMigration, WizardError> {
    let path = config_path(vault);
    let absent = TomlMigration {
        body: String::new(),
        renamed: false,
        appended_extraction: false,
        both_keys: false,
        refused: None,
    };
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(absent),
        Err(_) => {
            emit_skip("unreadable");
            return Ok(TomlMigration::refused("", "unreadable"));
        }
    };
    if meta.file_type().is_symlink() {
        emit_skip("symbolic link");
        return Ok(TomlMigration::refused("", "symbolic link"));
    }
    let raw = match std::fs::read(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(absent),
        Err(_) => {
            emit_skip("unreadable");
            return Ok(TomlMigration::refused("", "unreadable"));
        }
    };
    let body = match String::from_utf8(raw) {
        Ok(body) => body,
        Err(_) => {
            emit_skip("not valid UTF-8");
            return Ok(TomlMigration::refused("", "not valid UTF-8"));
        }
    };
    let migration = migrate_toml_body(&body);
    if let Some(reason) = migration.refused {
        emit_skip(reason);
        return Ok(migration);
    }
    if migration.changed() {
        write_config(vault, &migration.body)?;
    }
    if migration.both_keys {
        emit_log(
            "U2 config migration: both 'api_key_env' and 'env_name_api_key' present in \
             .tepochcalli/tepochcalli.toml; leaving both unchanged \
             (sync it manually with tepochcalli.toml.example)",
        );
    }
    if migration.renamed {
        emit_log(
            "U2 config migration: renamed 'api_key_env' -> 'env_name_api_key' in \
             .tepochcalli/tepochcalli.toml (value preserved)",
        );
    }
    if migration.appended_extraction {
        emit_log(
            "U2 config migration: added commented [extraction] defaults to \
             .tepochcalli/tepochcalli.toml",
        );
    }
    Ok(migration)
}

fn emit_skip(reason: &str) {
    emit_log(&format!(
        "U2 config migration skipped: .tepochcalli/tepochcalli.toml left unchanged \
         ({reason}); sync it manually with tepochcalli.toml.example"
    ));
}

#[cfg(test)]
mod tests {
    use super::migrate_toml_body;

    /// Cuerpo de beta.20: clave muerta con valor custom, `api_key` literal
    /// y `[chunking]` a mano — todo debe sobrevivir salvo el token renombrado.
    const BETA20: &str = "# generated by `tepochcalli install` (I3) — gitignored, never commit\n\
                          [embedding]\n\
                          provider = \"litellm\"\n\
                          model = \"qwen3-embedding-8b\"\n\
                          api_key = \"sk-test-no-real\"\n\
                          api_key_env = \"MI_CLAVE_1\"\n\
                          \n\
                          [chunking]\n\
                          max_chunk_size = 1024  # nota del dueño\n\
                          overlap = 128\n";

    #[test]
    fn beta20_body_is_migrated_preserving_value_and_chunking() {
        let out = migrate_toml_body(BETA20);
        assert_eq!(out.refused, None);
        assert!(out.renamed, "la clave muerta se renombra");
        assert!(out.appended_extraction, "falta [extraction]");
        assert!(!out.both_keys);
        // Valor y api_key verbatim; solo cambia el token de la clave.
        assert!(
            out.body.contains("env_name_api_key = \"MI_CLAVE_1\"\n"),
            "valor conservado:\n{}",
            out.body
        );
        assert!(
            out.body.contains("api_key = \"sk-test-no-real\"\n"),
            "api_key intacta:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("api_key_env"),
            "sin rastro de la clave vieja:\n{}",
            out.body
        );
        // Chunking a mano intacto y el bloque comentado cierra el fichero.
        assert!(
            out.body
                .contains("max_chunk_size = 1024  # nota del dueño\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body
                .contains("# [extraction]\n# max_file_bytes = 104857600"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.ends_with("default 10000000\n"),
            "got:\n{}",
            out.body
        );
    }

    #[test]
    fn up_to_date_body_is_byte_identical_and_silent() {
        let body = "[embedding]\nprovider = \"litellm\"\n\
                    env_name_api_key = \"MI_CLAVE_1\"\n\
                    [extraction]\nmax_file_bytes = 2097152\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(!out.changed() && !out.both_keys);
        assert_eq!(out.body, body, "bytes idénticos");
    }

    #[test]
    fn both_keys_present_means_no_rename_but_extraction_still_appends() {
        let body = "[embedding]\nprovider = \"litellm\"\n\
                    api_key_env = \"VIEJA\"\n\
                    env_name_api_key = \"NUEVA\"\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(out.both_keys && !out.renamed, "ambas ⇒ no se toca ninguna");
        assert!(out.appended_extraction, "la extracción sigue su curso");
        assert!(
            out.body.contains("api_key_env = \"VIEJA\"\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains("env_name_api_key = \"NUEVA\"\n"),
            "got:\n{}",
            out.body
        );
    }

    #[test]
    fn commented_old_key_is_never_renamed() {
        let body = "[embedding]\nprovider = \"litellm\"\n# api_key_env = \"MI_CLAVE_1\"\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(!out.renamed && !out.both_keys);
        assert!(
            out.body.contains("# api_key_env = \"MI_CLAVE_1\"\n"),
            "la comentada queda intacta:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("\nenv_name_api_key"),
            "sin clave inventada"
        );
    }

    #[test]
    fn api_key_line_is_not_the_prefix_trap() {
        // `api_key` es prefijo de `api_key_env`: jamás se renombra.
        let body = "[embedding]\nprovider = \"litellm\"\napi_key = \"sk-test-no-real\"\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(!out.renamed, "api_key no es api_key_env");
        assert!(
            out.body.contains("api_key = \"sk-test-no-real\"\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("env_name_api_key"),
            "sin clave inventada"
        );
    }

    #[test]
    fn rename_preserves_indentation_spacing_and_trailing_comment() {
        let body = "[embedding]\n  api_key_env   =   \"MI_CLAVE_1\"  # comentario final\n";
        let out = migrate_toml_body(body);
        assert!(out.renamed);
        assert!(
            out.body
                .contains("  env_name_api_key   =   \"MI_CLAVE_1\"  # comentario final\n"),
            "indentación/espaciado/comentario byte a byte:\n{}",
            out.body
        );
    }

    #[test]
    fn refuses_conservatively_and_returns_the_body_verbatim() {
        let cases: [(&str, &str); 6] = [
            (
                "[embedding]\nprovider = \"x\"\ndoc = \"\"\"abc\"\"\"\n",
                "multiline string literal present",
            ),
            (
                "[embedding]\nprovider = \"x\"\nesto no es toml\n",
                "unrecognized line (expected section header or key = value)",
            ),
            ("provider = \"x\"\n", "missing [embedding] section"),
            (
                "[embedding]\nprovider = \"x\"\n[extraction]\na = 1\n[extraction]\nb = 2\n",
                "duplicate [extraction] section",
            ),
            (
                "[embedding]\napi_key_env = \"A\"\napi_key_env = \"B\"\n",
                "duplicate 'api_key_env'/'env_name_api_key' keys",
            ),
            (
                "[embedding]\nenv_name_api_key = \"A\"\nenv_name_api_key = \"B\"\n",
                "duplicate 'api_key_env'/'env_name_api_key' keys",
            ),
        ];
        for (body, reason) in cases {
            let out = migrate_toml_body(body);
            assert_eq!(out.refused, Some(reason), "body:\n{body}");
            assert_eq!(out.body, body, "verbatim ante la duda");
            assert!(!out.changed());
        }
    }

    #[test]
    fn migration_is_idempotent() {
        let once = migrate_toml_body(BETA20);
        let twice = migrate_toml_body(&once.body);
        assert_eq!(twice.body, once.body, "migrate(migrate(x)) == migrate(x)");
        assert!(!twice.changed() && !twice.both_keys);
        assert_eq!(twice.refused, None);
    }

    #[test]
    fn body_without_trailing_newline_still_appends_cleanly() {
        let body = "[embedding]\nprovider = \"none\"";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(out.appended_extraction);
        assert!(
            out.body
                .starts_with("[embedding]\nprovider = \"none\"\n\n# Límites"),
            "got:\n{}",
            out.body
        );
    }
}
