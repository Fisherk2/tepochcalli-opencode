//! Descarga de modelos vía CLI de HuggingFace (S2, ADR-023 §4.4).
//!
//! Sustituye la descarga en proceso (dentro del venv, vía librería) por
//! el subprocess `uvx --from "huggingface_hub==1.33.0" hf download …` con cwd
//! en `state_dir()` (ADR-017) y el `uvx` del host (nunca el pineado del venv,
//! que nace en I4). El gate `test-embed` (`embedder_gate`) no cambia de
//! semántica: tras la descarga verifica el snapshot materializado.
//!
//! La barra `%` consume el `tqdm` del stderr del hijo (patrón b9, ya en
//! `adapters::std_proc`); el total sale de `hf download … --dry-run` y sin
//! red no hay `%` (nunca un porcentaje inventado, R-offline-1).
//!
//! Umbral 701-1000 justificado con advertencia (CODE_STYLE): un solo tema —
//! descarga vía CLI, snapshots (`slug`/`dir`/`names`/prefijo/purga) y los
//! parsers del stdout del hijo, con sus tests; refactorizar lo antes posible
//! separando los tests, porque partir el código partiría el contrato.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::error::{stash_phase_detail, status_label};
use crate::domain::{is_sha40_revision, CancelToken, WizardError};
use crate::ports::CommandRunner;

use super::flow_cli::{GATE_TIMEOUT, MODELS_DIR, PROBE_TIMEOUT};
use super::installer::RUNTIME_DIR;
use super::prereqs::find_tool_path_in;
use super::text::is_plausible_hf_id;

/// Base canónica de modelos del vault (`<vault>/.tepochcalli/models`, ADR-023
/// §4.3 default): I2 descarga aquí, el gate y el rollback la comparten.
#[must_use]
pub fn models_base_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(MODELS_DIR)
}

/// Pin del CLI de HuggingFace (ADR-023 §4.4; `click` es dependencia núcleo,
// errata documentada: el extra `huggingface_hub[cli]` no existe en v1.33.0).
pub const HF_PIN: &str = "huggingface_hub==1.33.0";
/// Globs de exclusión del snapshot (un solo `--exclude`, ADR-023 §4.4).
pub const EXCLUDE_GLOBS: &str = "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack";
/// Programa lanzado: el `uvx` del host (prerequisito del canal `uvx tepochcalli`).
const UVX_PROGRAM: &str = "uvx";
/// Workspace `.cache/` del flow: la librería limpia los blobs
/// interrumpidos en su `finally`, así que no sirve para reanudar entre
/// procesos; se conserva como workspace, nunca se purga.
pub(super) const MODEL_CACHE_DIR: &str = ".cache";

/// `BAAI/bge-m3` → `BAAI__bge-m3`: un id con `/` no puede anidar el
/// directorio del snapshot. Espejo de `tepochcalli_flow.config.model_slug`.
#[must_use]
pub fn model_slug(model: &str) -> String {
    model.replace('/', "__")
}

/// Snapshot estable del modelo: `<models>/<slug>@<sha>/` — la MISMA fórmula
/// que `tepochcalli_flow.config.Config.embedding_model_path` (D59).
#[must_use]
pub fn snapshot_dir(models_base: &Path, model: &str, revision: &str) -> PathBuf {
    models_base.join(format!("{}@{revision}", model_slug(model)))
}

/// Prefijo `<slug>@` de los snapshots del modelo: el directorio que crea
/// `snapshot_dir` empieza así; D2, el gate y la reutilización offline lo
/// comparan.
#[must_use]
pub fn snapshot_prefix(model: &str) -> String {
    format!("{}@", model_slug(model))
}

/// Nombres de los snapshots de `models_base` (R-offline-2). `.cache/` se
/// excluye: `purge_new_snapshots` la conserva como workspace.
#[must_use]
pub fn snapshot_names(models_base: &Path) -> BTreeSet<String> {
    std::fs::read_dir(models_base)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != MODEL_CACHE_DIR)
                .collect()
        })
        .unwrap_or_default()
}

/// Borra SOLO los snapshots que no estaban en `before`: el snapshot canónico
/// y el workspace `.cache/` nunca se tocan. Errores de fs se ignoran
/// (higiene, no dato del usuario).
pub fn purge_new_snapshots(models_base: &Path, before: &BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(models_base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != MODEL_CACHE_DIR && !before.contains(&name) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// `true` cuando el snapshot existe, trae `config.json` y al menos un peso
/// real (`*.safetensors` o `*.bin`) con bytes. Es MÁS estricta que el read
/// path (`model_store.is_materialized`, que acepta cualquier dir no vacío):
/// el `.cache/` lo escribe HF aunque la descarga muera, y un snapshot parcial
/// (solo `config.json`, SIGKILL) no carga. Los snapshots de HF enlazan a
/// `../../blobs/`: el tamaño se mide sobre el destino del enlace.
/// El writer, el gate y el rollback usan esta regla.
#[must_use]
pub fn snapshot_is_materialized(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let mut found = (false, false);
    visit_snapshot(dir, &mut found);
    found.0 && found.1
}

/// Recorre el árbol del snapshot buscando `(config.json, peso con bytes)`.
/// No sigue enlaces de directorio (evita ciclos); sí sigue enlaces de fichero
/// para medir el blob real.
fn visit_snapshot(dir: &Path, found: &mut (bool, bool)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue; // enlace roto: no cuenta
        };
        if meta.is_dir() {
            let is_link = entry.file_type().is_ok_and(|entry| entry.is_symlink());
            if !is_link && name != MODEL_CACHE_DIR {
                visit_snapshot(&path, found);
            }
        } else if meta.is_file() {
            if name == "config.json" {
                found.0 = true;
            } else if is_weight_name(&name) && meta.len() > 0 {
                found.1 = true;
            }
        }
        if found.0 && found.1 {
            return;
        }
    }
}

/// Peso real del snapshot: formato seguro (safetensors) o pickle (`*.bin`).
fn is_weight_name(name: &str) -> bool {
    name.ends_with(".safetensors") || name.ends_with(".bin")
}

/// V-18/P2: conserva los snapshots materializados y purga el resto de lo
/// nuevo (parciales de una descarga cancelada, sueltos o directorios a
/// medias). Un snapshot es `<slug>@<sha-40>` con `config.json` y pesos
/// (`snapshot_is_materialized`); cualquier otro nombre nuevo se purga aunque
/// tenga contenido (nunca lo materializó el instalador).
/// Devuelve `true` si borró algo.
#[must_use]
pub fn retain_complete_purge_new(models_base: &Path, before: &BTreeSet<String>) -> bool {
    let Ok(entries) = std::fs::read_dir(models_base) else {
        return false;
    };
    let mut removed = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == MODEL_CACHE_DIR || before.contains(&name) {
            continue;
        }
        let path = entry.path();
        let complete =
            path.is_dir() && snapshot_name_is_pinned(&name) && snapshot_is_materialized(&path);
        if complete {
            continue;
        }
        let outcome = if path.is_dir() && !is_symlink(&path) {
            std::fs::remove_dir_all(&path).map_err(|_| ())
        } else {
            // Suelto o enlace: se desvincula sin seguirlo.
            std::fs::remove_file(&path).map_err(|_| ())
        };
        if outcome.is_ok() {
            removed = true;
        }
    }
    removed
}

/// `true` cuando el nombre es un snapshot pineado (`<slug>@<sha-40>`, la
/// MISMA fórmula de `snapshot_dir`/D59).
fn snapshot_name_is_pinned(name: &str) -> bool {
    name.rsplit_once('@')
        .is_some_and(|(_, sha)| is_sha40_revision(sha))
}

/// `true` cuando `path` es un enlace (nunca se sigue para decidir el borrado).
fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Prefijo `uvx --from <pin> hf` compartido por los tres subprocesos.
fn uvx_prefix() -> Vec<String> {
    vec!["--from".to_string(), HF_PIN.to_string(), "hf".to_string()]
}

/// Puerta común de los tres builders: un id hostil (`--local-dir=/tmp`) o
/// una revisión no-SHA-40 (`../x`) se rechazan ANTES de spawnear, aunque el
/// llamador ya las hubiera validado (V-11 no pasa por `validate_model_flags`).
fn check_model_and_revision(model_id: &str, revision: &str) -> Result<(), WizardError> {
    if !is_plausible_hf_id(model_id) {
        return Err(WizardError::ModelInvalid);
    }
    if !is_sha40_revision(revision) {
        return Err(WizardError::Internal);
    }
    Ok(())
}

/// `--` delante del posicional: un id que empiece por `-` nunca se interpreta
/// como flag (la puerta ya lo rechaza; el `--` es la segunda barrera).
fn download_argv_parts(model_id: &str, revision: &str, dest: &Path, dry_run: bool) -> Vec<String> {
    let mut argv = uvx_prefix();
    argv.extend(
        [
            "download",
            "--revision",
            revision,
            "--exclude",
            EXCLUDE_GLOBS,
            "--local-dir",
            &dest.to_string_lossy(),
        ]
        .map(str::to_string),
    );
    if dry_run {
        argv.extend(["--dry-run", "--format", "json"].map(str::to_string));
    }
    argv.extend(["--", model_id].map(str::to_string));
    argv
}

/// Comando exacto de descarga (ADR-023 §4.4): `uvx --from
/// "huggingface_hub==1.33.0" hf download --revision <sha-40> --exclude
/// <globs> --local-dir <MODEL_DIR>/<slug>@<sha> -- <id>`.
pub fn download_argv(
    model_id: &str,
    revision: &str,
    dest: &Path,
) -> Result<Vec<String>, WizardError> {
    check_model_and_revision(model_id, revision)?;
    Ok(download_argv_parts(model_id, revision, dest, false))
}

/// `hf models info --format json -- <id>`: el SHA del HEAD (no existen `hf
/// repo info` ni `hf rev-parse` en v1.33.0; el `--format` global lo consume
/// el grupo en cualquier posición, `_cli_utils._consume_format_flags_for_leaf`).
pub fn models_info_argv(model_id: &str) -> Result<Vec<String>, WizardError> {
    if !is_plausible_hf_id(model_id) {
        return Err(WizardError::ModelInvalid);
    }
    let mut argv = uvx_prefix();
    argv.extend(["models", "info", "--format", "json", "--", model_id].map(str::to_string));
    Ok(argv)
}

/// El total de la barra sale del dry-run con salida JSON (misma descarga +
/// `--dry-run --format json` ANTES del `--`); sin red el hijo falla y NO hay
/// total.
pub fn dry_run_argv(
    model_id: &str,
    revision: &str,
    dest: &Path,
) -> Result<Vec<String>, WizardError> {
    check_model_and_revision(model_id, revision)?;
    Ok(download_argv_parts(model_id, revision, dest, true))
}

/// `uvx` del host resuelto en los dirs del `PATH` (nunca el pineado del
/// venv). `None` = prerequisito ausente (lo diagnostica quien llama, S3).
#[must_use]
pub fn resolve_uvx(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    find_tool_path_in(UVX_PROGRAM, path_dirs)
}

/// Parámetros de la descarga que viajan juntos: `uvx` ya resuelto, base de
/// modelos, id pineado, revisión SHA-40 y token opcional (solo al env del
/// hijo). Evita la firma de 8 argumentos y el error de intercambiar
/// `model_id` por `revision` (mismo patrón que `GateRequest`).
#[derive(Debug, Clone, Copy)]
pub struct DownloadSpec<'a> {
    /// `uvx` del host ya resuelto (`resolve_uvx`).
    pub uvx: &'a Path,
    /// Directorio base de modelos (`MODEL_DIR` del vault, lo resuelve S3).
    pub models_base: &'a Path,
    /// Id del modelo en el Hub (`BAAI/bge-m3`).
    pub model_id: &'a str,
    /// Revisión pineada (SHA de 40 hex, sale de `resolve_head_sha`).
    pub revision: &'a str,
    /// Token para repos `gated` (solo al env del hijo, nunca al argv).
    pub token: Option<&'a str>,
}

/// El token viaja SOLO en el env del hijo (patrón de `flow_cli`). `HF_HOME`
/// apunta a `models` (ADR-023 §4.4) para que el cache de HF no caiga en el
/// home del usuario; el runner hace `env_clear`, así que nada más se hereda.
fn child_env(models: Option<&Path>, token: Option<&str>) -> Vec<(&'static str, String)> {
    let mut env = Vec::with_capacity(2);
    if let Some(models) = models {
        env.push(("HF_HOME", models.to_string_lossy().into_owned()));
    }
    if let Some(secret) = token {
        // shortcut: sin token no hay par que scrubear (T11g).
        env.push(("HF_TOKEN", secret.to_string()));
    }
    env
}

/// Pares prestados para el puerto (el `Vec` dueño vive en el caller).
fn env_refs<'a>(env: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    env.iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect()
}

/// SHA del HEAD vía `hf models info <id> --format json`. Un status distinto
/// de cero o un `sha` ausente/no-hex es `PhaseFailed` con el detalle del hijo
/// en el portador (nunca un SHA inventado); `UserAborted`/`Timeout` se
/// propagan tal cual.
pub fn resolve_head_sha(
    proc: &dyn CommandRunner,
    model_id: &str,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<String, WizardError> {
    let argv = models_info_argv(model_id)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(None, token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    let out = match cancel {
        Some(cancel) => proc.run_cancellable(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
            cancel,
        ),
        None => proc.run_with_timeout(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
        ),
    }?;
    if out.status != 0 {
        stash_phase_detail(status_label(out.status), &out.stderr);
        return Err(WizardError::PhaseFailed);
    }
    parse_head_sha(&out.stdout)
}

/// Recorta el primer bloque `open`..=`close` de `body` (los subcomandos del
/// CLI anteponen prosa al JSON); `None` si falta alguno de los delimitadores.
fn slice_delimited(body: &str, open: char, close: char) -> Option<&str> {
    let start = body.find(open)?;
    let end = body.rfind(close)?;
    Some(&body[start..=end])
}

/// Extrae el `sha` del `models info` (siempre JSON en stdout, `out.dict`).
/// Sin objeto JSON o sin SHA de 40 hex: `PhaseFailed`, nunca un default.
fn parse_head_sha(body: &str) -> Result<String, WizardError> {
    let Some(json) = slice_delimited(body, '{', '}') else {
        stash_phase_detail("exit 0 (unparseable output)".to_string(), body);
        return Err(WizardError::PhaseFailed);
    };
    let sha = serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|root| root.get("sha")?.as_str().map(str::to_string));
    match sha {
        Some(sha) if is_sha40_revision(&sha) => Ok(sha),
        _ => {
            stash_phase_detail("exit 0 (unparseable output)".to_string(), body);
            Err(WizardError::PhaseFailed)
        }
    }
}

/// Total en bytes del dry-run para la barra, o `None` sin red / sin tamaños
/// reales (nunca un porcentaje inventado). Un dry-run fallido NO es un error:
/// la descarga real es quien dictamina.
pub fn dry_run_total_bytes(
    proc: &dyn CommandRunner,
    model_id: &str,
    revision: &str,
    dest: &Path,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<Option<u64>, WizardError> {
    let argv = dry_run_argv(model_id, revision, dest)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(dest.parent(), token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    let out = match cancel {
        Some(cancel) => proc.run_cancellable(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
            cancel,
        ),
        None => proc.run_with_timeout(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
        ),
    }?;
    if out.status != 0 {
        // Sin red (`DryRunError`) u otro fallo del hijo: estado sin `%`.
        return Ok(None);
    }
    Ok(parse_dry_run_total(&out.stdout))
}

/// Suma los `size` del array JSON del dry-run; un `size` nulo o no numérico
/// (o salida no JSON) ⇒ `None`: el total es real o no existe.
fn parse_dry_run_total(body: &str) -> Option<u64> {
    let json = slice_delimited(body, '[', ']')?;
    let items = serde_json::from_str::<Vec<serde_json::Value>>(json).ok()?;
    let mut total = 0u64;
    for item in &items {
        total += item.get("size")?.as_u64()?;
    }
    Some(total)
}

/// Descarga el snapshot con el comando exacto, cwd en `state_dir()` y el
/// `uvx` YA resuelto (`resolve_uvx`). El `tqdm` del stderr alimenta la barra
/// viva que instaló el caller (patrón b9 en el adaptador).
///
/// Cancelación (R-offline-2/P2): purga SOLO el parcial y conserva el snapshot
/// completo previo; el hijo muerto o un status no-cero es `PhaseFailed` con
/// su stderr en el portador. Excepción escrita a R-offline-3: «documentos a
/// su estado original» no cubre modelos acumulados.
pub fn run_download(
    proc: &dyn CommandRunner,
    spec: &DownloadSpec<'_>,
    cancel: &CancelToken,
) -> Result<PathBuf, WizardError> {
    run_download_in(proc, spec, cancel, &super::failure::state_dir())
}

/// Igual que [`run_download`] con cwd explícito (tests sin tocar el state
/// dir real: el cwd solo se REGISTRA en el fake, nunca se escribe).
fn run_download_in(
    proc: &dyn CommandRunner,
    spec: &DownloadSpec<'_>,
    cancel: &CancelToken,
    cwd: &Path,
) -> Result<PathBuf, WizardError> {
    let program = spec.uvx.to_str().ok_or(WizardError::Internal)?;
    let dest = snapshot_dir(spec.models_base, spec.model_id, spec.revision);
    let before = snapshot_names(spec.models_base);
    let argv = download_argv(spec.model_id, spec.revision, &dest)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(Some(spec.models_base), spec.token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    match proc.run_cancellable(program, &args, cwd, &env, GATE_TIMEOUT, cancel) {
        Ok(out) => {
            if out.status != 0 {
                stash_phase_detail(status_label(out.status), &out.stderr);
                return Err(WizardError::PhaseFailed);
            }
            Ok(dest)
        }
        Err(WizardError::UserAborted) => {
            purge_new_snapshots(spec.models_base, &before);
            Err(WizardError::UserAborted)
        }
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "abcdef1234567890abcdef1234567890abcdef12";

    /// El comando de descarga es el exacto de ADR-023 §4.4 (orden y flags).
    #[test]
    fn download_argv_is_the_exact_adr_command() {
        let dest = Path::new("/m/BAAI__bge-m3@abc");
        assert_eq!(
            download_argv("BAAI/bge-m3", SHA, dest).expect("argv válido"),
            [
                "--from",
                "huggingface_hub==1.33.0",
                "hf",
                "download",
                "--revision",
                SHA,
                "--exclude",
                "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack",
                "--local-dir",
                "/m/BAAI__bge-m3@abc",
                "--",
                "BAAI/bge-m3",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn models_info_pregunta_el_sha_del_head_en_json() {
        assert_eq!(
            models_info_argv("BAAI/bge-m3").expect("argv válido"),
            [
                "--from",
                "huggingface_hub==1.33.0",
                "hf",
                "models",
                "info",
                "--format",
                "json",
                "--",
                "BAAI/bge-m3",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn dry_run_es_la_descarga_mas_dry_run_y_json() {
        let dest = Path::new("/m/s@s");
        assert_eq!(
            dry_run_argv("m", SHA, dest).expect("argv válido"),
            [
                "--from",
                "huggingface_hub==1.33.0",
                "hf",
                "download",
                "--revision",
                SHA,
                "--exclude",
                "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack",
                "--local-dir",
                "/m/s@s",
                "--dry-run",
                "--format",
                "json",
                "--",
                "m",
            ]
            .map(str::to_string)
        );
    }

    /// La puerta del chokepoint rechaza id/revisión hostiles antes de spawnear.
    #[test]
    fn builders_reject_a_hostile_id_or_revision() {
        let dest = Path::new("/m/s@s");
        assert_eq!(
            download_argv("--local-dir=/tmp", SHA, dest),
            Err(WizardError::ModelInvalid)
        );
        assert_eq!(download_argv("m", "../x", dest), Err(WizardError::Internal));
        assert_eq!(models_info_argv("m\n"), Err(WizardError::ModelInvalid));
    }

    /// `BAAI/bge-m3` → UN nivel de directorio, no una ruta anidada (misma
    /// fórmula que `tepochcalli_flow.config.model_slug`, D59).
    #[test]
    fn slug_y_snapshot_siguen_la_formula_del_flow() {
        assert_eq!(model_slug("BAAI/bge-m3"), "BAAI__bge-m3");
        assert_eq!(
            model_slug("paraphrase-multilingual-MiniLM-L12-v2"),
            "paraphrase-multilingual-MiniLM-L12-v2"
        );
        assert_eq!(
            snapshot_dir(Path::new("/m"), "BAAI/bge-m3", SHA),
            Path::new("/m").join(format!("BAAI__bge-m3@{SHA}"))
        );
    }

    #[test]
    fn head_sha_sale_del_json_y_exige_40_hex() {
        let body = format!("{{\"id\":\"m\",\"sha\":\"{SHA}\",\"siblings\":[]}}");
        assert_eq!(parse_head_sha(&body).as_deref(), Ok(SHA));
        for bad in [
            "not json at all",
            "{\"id\":\"m\"}",
            "{\"sha\":\"abc123\"}",
            "{\"sha\":\"zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz\"}",
        ] {
            assert_eq!(
                parse_head_sha(bad),
                Err(WizardError::PhaseFailed),
                "sin SHA de 40 hex no hay revisión: {bad}"
            );
        }
    }

    #[test]
    fn dry_run_suma_sizes_y_no_inventa_nada() {
        assert_eq!(
            parse_dry_run_total("[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":2048}]"),
            Some(3072)
        );
        // Un `size` nulo (o salida no JSON) ⇒ sin total, nunca un 0 falso.
        assert_eq!(
            parse_dry_run_total("[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":null}]"),
            None
        );
        assert_eq!(parse_dry_run_total("tabla humana sin json"), None);
    }

    /// R-offline-2: la purga borra SOLO lo que nació durante la descarga
    /// cancelada; el snapshot previo y el workspace `.cache/` sobreviven.
    #[test]
    fn purge_borra_solo_el_snapshot_nuevo() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let old = base.path().join("old@sha");
        let new = base.path().join("new@sha");
        if let Err(err) = std::fs::create_dir_all(&old) {
            panic!("mkdir old: {err}");
        }
        let before = snapshot_names(base.path());
        for dir in [&new, &base.path().join(".cache")] {
            if let Err(err) = std::fs::create_dir_all(dir) {
                panic!("mkdir: {err}");
            }
        }
        if let Err(err) =
            std::fs::write(base.path().join(".cache").join("partial.incomplete"), b"x")
        {
            panic!("write cache: {err}");
        }
        purge_new_snapshots(base.path(), &before);
        assert!(old.is_dir(), "un modelo previo legítimo nunca se toca");
        assert!(
            !new.exists(),
            "el parcial de la descarga cancelada se borra"
        );
        assert!(
            base.path().join(".cache/partial.incomplete").is_file(),
            "`.cache/` se conserva como workspace"
        );
    }

    /// V-18/P2: el rollback conserva el snapshot completo y purga solo el
    /// parcial; el workspace `.cache/` y lo previo sobreviven.
    #[test]
    fn retain_conserva_el_snapshot_completo_y_purga_el_parcial() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const DONE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let old = base.path().join(format!("old@{OLD}"));
        let done = base.path().join(format!("new@{DONE}"));
        let partial = base.path().join("half@incomplete");
        for dir in [&old, &done, &partial, &base.path().join(".cache")] {
            if let Err(err) = std::fs::create_dir_all(dir) {
                panic!("mkdir: {err}");
            }
        }
        if let Err(err) = std::fs::write(done.join("config.json"), b"{}") {
            panic!("write config: {err}");
        }
        if let Err(err) = std::fs::write(done.join("model.safetensors"), b"x") {
            panic!("write: {err}");
        }
        assert!(snapshot_is_materialized(&done));
        assert!(!snapshot_is_materialized(&partial));
        assert!(!snapshot_is_materialized(&base.path().join(".cache")));
        let before: BTreeSet<String> = BTreeSet::from([format!("old@{OLD}")]);
        assert!(retain_complete_purge_new(base.path(), &before));
        assert!(old.is_dir(), "lo previo nunca se toca");
        assert!(done.is_dir(), "el snapshot completo se conserva");
        assert!(!partial.exists(), "el parcial se purga");
        assert!(
            base.path().join(".cache").is_dir(),
            "`.cache/` se conserva como workspace"
        );
        assert!(!retain_complete_purge_new(base.path(), &before));
    }

    #[test]
    fn snapshot_names_tolerates_a_missing_models_dir() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        assert!(snapshot_names(&base.path().join("no-existe")).is_empty());
        purge_new_snapshots(&base.path().join("no-existe"), &BTreeSet::new());
    }
}
