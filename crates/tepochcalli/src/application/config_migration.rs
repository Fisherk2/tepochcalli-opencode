//! Bounded migration of REAL `tepochcalli.toml` during Update (ADR-031):
//! textual transformations only — rename dead key `api_key_env` to
//! `env_name_api_key` in `[embedding]`, append the commented
//! `[extraction]` block if missing, and translate exact allowlisted
//! Spanish wizard comment lines to English (ADR-033). The payload never carries
//! the real TOML (gitignored) and U3 excludes it: without this migration,
//! a beta.20 vault reached beta.21 with the old key (warning + default in
//! the loader) and without the new section, without any warning.
//!
//! Conservative by construction: any form that the textual scan does not
//! understand ⇒ body verbatim + `refused`, and the caller does not write.
//! Values are never logged (only key/section names): the file can have the
//! `api_key` in clear. shortcut: line-by-line textual scan of the house
//! pattern (`text.rs`), without new TOML parser; harden if the current TOML
//! is no longer flat (multiline arrays, keys enclosed in quotes with spaces,
//! or multiline strings already fall into `refused`).

use std::path::Path;

use crate::domain::WizardError;
use crate::ports::emit_log;

use super::embedder_config::{
    config_path, extraction_present, write_config, DEFAULT_EXTRACTION, WIZARD_COMMENT_ES_EN,
};

/// Dead key from beta.20 (the loader no longer recognizes it: warning +
/// default).
const OLD_KEY: &str = "api_key_env";
/// Current name of the same key in the loader and the `.example`.
const NEW_KEY: &str = "env_name_api_key";

/// Result of [`migrate_toml_body`]: the body (verbatim if `refused`) and
/// what transformations were applied. `both_keys` warns without renaming:
/// with both keys active, neither is touched, but the extraction
/// continues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TomlMigration {
    pub body: String,
    pub renamed: bool,
    pub appended_extraction: bool,
    pub translated_comments: bool,
    pub both_keys: bool,
    pub refused: Option<&'static str>,
}

impl TomlMigration {
    fn refused(body: &str, reason: &'static str) -> Self {
        Self {
            body: body.to_string(),
            renamed: false,
            appended_extraction: false,
            translated_comments: false,
            both_keys: false,
            refused: Some(reason),
        }
    }

    #[must_use]
    pub(super) fn changed(&self) -> bool {
        self.renamed || self.appended_extraction || self.translated_comments
    }
}

/// Applies the transformations of ADR-031 (rename + extraction append)
/// plus the ADR-033 exact-allowlist comment translation to `body`
/// (pure, no I/O). It never steps on a present value, it never touches
/// `api_key`, it never inserts the new key if the old one did not exist,
/// translates only whole lines exactly equal to a known Spanish wizard
/// line, and if in doubt it returns the verbatim body with `refused`
/// (static reason, without values).
pub(super) fn migrate_toml_body(body: &str) -> TomlMigration {
    if body.contains("\"\"\"") || body.contains("'''") {
        return TomlMigration::refused(body, "multiline string literal present");
    }
    let mut section: Option<String> = None;
    let mut embedding_headers = 0usize;
    let mut extraction_headers = 0usize;
    let mut old_keys = 0usize;
    let mut new_keys = 0usize;
    // Byte-exact span of the token to be renamed (indentation included
    // outside).
    let mut rename_span: Option<(usize, usize)> = None;
    // Whole-line allowlist spans (ADR-033): exact ES wizard lines only.
    let mut comment_spans: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut offset = 0usize;
    for chunk in body.split_inclusive('\n') {
        let line = chunk.strip_suffix('\n').unwrap_or(chunk);
        for &(es, en) in WIZARD_COMMENT_ES_EN {
            if line == es {
                comment_spans.push((offset, offset + line.len(), en));
            }
        }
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
    let translated_comments = !comment_spans.is_empty();
    let mut replacements = comment_spans;
    if renamed {
        let (start, end) = rename_span.expect("old key counted ⇒ span recorded");
        replacements.push((start, end, NEW_KEY));
    }
    let mut out = body.to_string();
    // Descending by start: earlier offsets stay valid while splicing.
    replacements.sort_by_key(|r| std::cmp::Reverse(r.0));
    for (start, end, replacement) in replacements {
        out.replace_range(start..end, replacement);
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
        translated_comments,
        both_keys,
        refused: None,
    }
}

/// Section name if `trimmed` is a well-formed `[section]` header (end
/// comment allowed); `None` otherwise.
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

/// Span of key token at start of `line` (after indentation):
/// `[A-Za-z0-9_-]` run must end just before the `=` of the line — the
/// explicit word boundary that the `text.rs` prefix trap (`api_key` ⊂
/// `api_key_env` line) requires here.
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

/// Migration of the live TOML from the vault (U2): read, migrate and write
/// ONLY if the body changed, via `write_config` (tmp 0600 + atomic rename
/// — never a direct `fs::write` on the file with the `api_key`). No file ⇒
/// nothing (not created). Rejected ⇒ notice by log and `Ok` (Update
/// continues); write error ⇒ U2 typed `Err` ⇒ rollback to U1 bytes.
/// Notices never interpolate values: only key/section names.
pub(super) fn migrate_live_config(vault: &Path) -> Result<TomlMigration, WizardError> {
    let path = config_path(vault);
    let absent = TomlMigration {
        body: String::new(),
        renamed: false,
        appended_extraction: false,
        translated_comments: false,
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
    if migration.translated_comments {
        emit_log(
            "U2 config migration: translated wizard comment lines to English in \
             .tepochcalli/tepochcalli.toml (values preserved)",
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

    /// Beta.20 body: dead key with a custom value, literal `api_key`
    /// and a hand-made `[chunking]` — everything must survive except the renamed token.
    const BETA20: &str = "# generated by `tepochcalli install` (I3) — gitignored, never commit\n\
                          [embedding]\n\
                          provider = \"litellm\"\n\
                          model = \"qwen3-embedding-8b\"\n\
                          api_key = \"sk-test-no-real\"\n\
                          api_key_env = \"MI_CLAVE_1\"\n\
                          \n\
                          [chunking]\n\
                          max_chunk_size = 1024  # owner's note\n\
                          overlap = 128\n";

    #[test]
    fn beta20_body_is_migrated_preserving_value_and_chunking() {
        let out = migrate_toml_body(BETA20);
        assert_eq!(out.refused, None);
        assert!(out.renamed, "the dead key is renamed");
        assert!(out.appended_extraction, "falta [extraction]");
        assert!(!out.both_keys);
        // Value and api_key verbatim; only the key token changes.
        assert!(
            out.body.contains("env_name_api_key = \"MI_CLAVE_1\"\n"),
            "preserved value:\n{}",
            out.body
        );
        assert!(
            out.body.contains("api_key = \"sk-test-no-real\"\n"),
            "api_key intacta:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("api_key_env"),
            "no trace of the old key:\n{}",
            out.body
        );
        // Hand-made chunking intact and the commented block closes the file.
        assert!(
            out.body.contains("max_chunk_size = 1024  # owner's note\n"),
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

    /// ADR-033: exact Spanish wizard lines become their English
    /// equivalents; values, the `api_key` and an arbitrary user comment
    /// in Spanish survive byte-for-byte (never translated).
    #[test]
    fn spanish_wizard_comment_lines_are_translated_user_comment_preserved() {
        let body = "[embedding]\n\
                    provider = \"litellm\"\n\
                    model = \"qwen3-embedding-8b\"\n\
                    api_key = \"sk-test-no-real\"\n\
                    api_key_env = \"MI_CLAVE_1\"\n\
                    \n\
                    [chunking]\n\
                    max_chunk_size = 1024  # comentario del usuario en español: no tocar\n\
                    overlap = 128\n\
                    \n\
                    # Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:\n\
                    # copiar el ejemplo no cambia defaults — descomenta para sobrescribir.\n\
                    # [extraction]\n\
                    # max_file_bytes = 104857600   # bytes por fichero en el walk (F5); rango admitido [1048576, 1073741824]; default 104857600 (100 MiB)\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(out.renamed && out.translated_comments);
        assert!(!out.appended_extraction, "commented marker already present");
        assert!(
            out.body.contains("env_name_api_key = \"MI_CLAVE_1\"\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains("api_key = \"sk-test-no-real\"\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body
                .contains("max_chunk_size = 1024  # comentario del usuario en español: no tocar\n"),
            "user comment verbatim:\n{}",
            out.body
        );
        assert!(
            out.body.contains(
                "# Per-file limits (spec-embeddings.md §Structure). Keys shown commented out:\n"
            ),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains(
                "# copying the example does not change defaults — uncomment to override.\n"
            ),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains("# max_file_bytes = 104857600   # bytes per file in the walk (F5); allowed range [1048576, 1073741824]; default 104857600 (100 MiB)\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("# Límites por fichero"),
            "got:\n{}",
            out.body
        );
        assert!(
            !out.body.contains("bytes por fichero"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body
                .contains("provider = \"litellm\"\nmodel = \"qwen3-embedding-8b\"\n"),
            "custom values intact:\n{}",
            out.body
        );
        assert!(out.body.contains("overlap = 128\n"), "got:\n{}", out.body);
        // Idempotent: the EN lines are not in the ES allowlist.
        let twice = migrate_toml_body(&out.body);
        assert_eq!(twice.body, out.body);
        assert!(!twice.changed());
    }

    /// ADR-033 allowlist is exact: the short wizard `[chunking]` lines
    /// translate, a near-miss (extra space) does not, and a refused body
    /// stays verbatim (no translation applied).
    #[test]
    fn comment_allowlist_is_exact_and_refused_bodies_stay_verbatim() {
        let body = "[embedding]\nprovider = \"none\"\n\
                    \n\
                    [chunking]\n\
                    max_chunk_size = 1536         # unidad: BYTES, no chars (el splitter mide bytes) — ver F4, spec-rag-engine.md §Chunking\n\
                    overlap = 192                 # 12,5% de max_chunk_size (mismo ratio que el 128/1024 original en chars)\n\
                    #  Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(out.translated_comments);
        assert!(
            out.body.contains("max_chunk_size = 1536         # unit: BYTES, not chars (the splitter measures bytes) — see F4, spec-rag-engine.md §Chunking\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains("overlap = 192                 # 12.5% of max_chunk_size (same ratio as the original 128/1024 in chars)\n"),
            "got:\n{}",
            out.body
        );
        assert!(
            out.body.contains(
                "#  Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:\n"
            ),
            "near-miss preserved:\n{}",
            out.body
        );
        let bad = "[embedding]\nprovider = \"x\"\n# Límites por fichero (spec-embeddings.md §Estructura). Claves comentadas:\nesto no es toml\n";
        let refused = migrate_toml_body(bad);
        assert_eq!(
            refused.refused,
            Some("unrecognized line (expected section header or key = value)")
        );
        assert_eq!(refused.body, bad, "refused ⇒ verbatim, no translation");
        assert!(!refused.changed());
    }

    #[test]
    fn up_to_date_body_is_byte_identical_and_silent() {
        let body = "[embedding]\nprovider = \"litellm\"\n\
                    env_name_api_key = \"MI_CLAVE_1\"\n\
                    [extraction]\nmax_file_bytes = 2097152\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(!out.changed() && !out.both_keys);
        assert_eq!(out.body, body, "identical bytes");
    }

    #[test]
    fn both_keys_present_means_no_rename_but_extraction_still_appends() {
        let body = "[embedding]\nprovider = \"litellm\"\n\
                    api_key_env = \"VIEJA\"\n\
                    env_name_api_key = \"NUEVA\"\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(out.both_keys && !out.renamed, "both ⇒ neither is touched");
        assert!(out.appended_extraction, "extraction proceeds its course");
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
            "the commented one stays intact:\n{}",
            out.body
        );
        assert!(!out.body.contains("\nenv_name_api_key"), "no invented key");
    }

    #[test]
    fn api_key_line_is_not_the_prefix_trap() {
        // `api_key` is a prefix of `api_key_env`: never renamed.
        let body = "[embedding]\nprovider = \"litellm\"\napi_key = \"sk-test-no-real\"\n";
        let out = migrate_toml_body(body);
        assert_eq!(out.refused, None);
        assert!(!out.renamed, "api_key is not api_key_env");
        assert!(
            out.body.contains("api_key = \"sk-test-no-real\"\n"),
            "got:\n{}",
            out.body
        );
        assert!(!out.body.contains("env_name_api_key"), "no invented key");
    }

    #[test]
    fn rename_preserves_indentation_spacing_and_trailing_comment() {
        let body = "[embedding]\n  api_key_env   =   \"MI_CLAVE_1\"  # trailing comment\n";
        let out = migrate_toml_body(body);
        assert!(out.renamed);
        assert!(
            out.body
                .contains("  env_name_api_key   =   \"MI_CLAVE_1\"  # trailing comment\n"),
            "indentation/spacing/comment byte by byte:\n{}",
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
            assert_eq!(out.body, body, "verbatim when in doubt");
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
                .starts_with("[embedding]\nprovider = \"none\"\n\n# Per-file limits"),
            "got:\n{}",
            out.body
        );
    }
}
