//! R-offline-1 (T13) e2e: sin red el wizard sale tipado ANTES de tocar el
//! vault — cero ficheros, ni `.tepochcalli/`.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

use tepochcalli::WizardError;

/// Un puerto loopback cerrado como base de releases: sin red real, sin DNS.
fn dead_base_url() -> String {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind a port to close")
        .local_addr()
        .expect("loopback addr")
        .port();
    format!("http://127.0.0.1:{port}")
}

/// Los proxies del entorno no deben interceptar el loopback de los tests
/// (misma regla que los tests hermanos de este fichero, en forma de helper):
/// `NO_PROXY` cubre todo y el resto de `*PROXY` se retira del hijo.
fn scrub_proxies(cmd: &mut Command) {
    cmd.env("NO_PROXY", "*");
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        cmd.env_remove(var);
    }
}

#[test]
fn install_sin_red_no_escribe_nada() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("vault vacío");
    // El default ya no toca red (payload embebido): el caso de red muerta se
    // ejerce con el override `--payload-url`, única rama que sondea.
    let base = dead_base_url();
    let url = format!("{base}/p.tar.gz");
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &base);
    // Los proxies del entorno no deben interceptar el loopback muerto.
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "el fallo debe nombrar el preflight y la causa de red, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 0,
        "sin red no se escribe nada: ni .tepochcalli/ ni marcas, got {entries} entradas"
    );
}

/// R-offline-1 (T13) en H7: el override `--payload-url` es la única rama del
/// update sin preflight de facto, así que su sonda corta antes del write.
#[test]
fn update_sin_red_no_escribe_nada() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("vault vacío");
    // H7 solo actualiza un workspace instalado: el runtime es el gate de uso.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("runtime");
    std::fs::write(
        vault.join(".tepochcalli/pyproject.toml"),
        "version = \"0.0.9\"\n",
    )
    .expect("runtime fixture");
    let url = format!("{}/p.tar.gz", dead_base_url());
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "update",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ]);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn update");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "el fallo debe nombrar el preflight y la causa de red, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 1,
        "sin red el update no escribe nada: ni staging, ni .opencode/, ni opencode.json; \
         got {entries} entradas"
    );
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "el preflight corta antes de crear el staging"
    );
    assert!(!vault.join(".gitignore").exists());
}

/// Hueco #2 — R-offline-1 (T13) en H6: el override `--payload-url` es la
/// rama de `install` que alcanzaría su primer write sin red por otro lado,
/// así que su sonda corta en el preflight ANTES de tocar el vault.
///
/// Regresión que detecta: si el wiring del preflight de H6 desapareciera
/// (o `payload_endpoint` dejara de devolver el override), el fallo llegaría
/// en I1 con contexto `stage I1` — no `preflight` — tras haber entrado en
/// la etapa que escribe. El exit 20 por sí solo no basta: I1 moriría con el
/// mismo código.
#[test]
fn install_con_payload_url_muerto_corta_en_preflight_sin_tocar_el_vault() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("vault vacío");
    let url = format!("{}/p.tar.gz", dead_base_url());
    let sha = "0".repeat(64);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &sha,
    ]);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("preflight") && stderr.contains("download failed"),
        "el fallo debe nombrar el preflight y la causa de red, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(&vault).expect("vault readable").count();
    assert_eq!(
        entries, 0,
        "sin red el install no escribe nada: ni .tepochcalli/ ni marcas, got {entries} entradas"
    );
}

/// Hueco #11(a) — R-offline-1 (T13) en H7: `--payload` local NO sondea —
/// el update aplica el payload con la red totalmente caída (base de
/// releases apuntando a un puerto muerto + proxies muertos).
///
/// Regresión que detecta: si la rama local de `update` empezara a resolver
/// el payload de release (o a sondear con la release URL), moriría en el
/// preflight (contexto `preflight`, exit 20) en vez de aplicar el payload;
/// la base de releases muerta hace determinista que cualquier intento de
/// red falle en lugar de pasar por accidente en una máquina con red.
///
/// Contrato S4 (ADR-024 §4.1): `AGENTS.md` ya no viaja en el Update — el
/// payload local se aplica en las 3 entradas gestionadas (aquí
/// `.opencode/`) y el backup U1 se crea sin red.
#[test]
fn update_con_payload_local_y_red_muerta_lo_aplica() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let payload = dir.path().join("payload");
    std::fs::create_dir_all(&vault).expect("vault");
    std::fs::create_dir_all(&payload).expect("payload");
    // H7 solo actualiza un workspace instalado: el runtime es el gate de uso.
    std::fs::create_dir_all(vault.join(".tepochcalli")).expect("runtime");
    std::fs::write(
        vault.join(".tepochcalli/pyproject.toml"),
        "version = \"0.0.9\"\n",
    )
    .expect("runtime fixture");
    // U4/U5 se saltan por artefacto (venv + TOML `none`): sin red ni venv real.
    // beta.22: el no-op exige además el delta vacío con locks reales iguales,
    // el `torch` cpu del venv, el paquete MCP y la verificación en verde.
    std::fs::create_dir_all(vault.join(".tepochcalli/venv/bin")).expect("venv");
    std::fs::write(vault.join(".tepochcalli/venv/bin/python"), b"python").expect("venv python");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            vault.join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("python ejecutable");
    }
    let site = vault.join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join("tepochcalli_mcp")).expect("paquete mcp");
    std::fs::create_dir_all(site.join("torch-2.15.0+cpu.dist-info")).expect("torch cpu");
    std::fs::write(
        vault.join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::write(vault.join(".tepochcalli/.installed-extra"), b"cpu\n").expect("marker extra");
    let lock = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";
    std::fs::write(vault.join(".tepochcalli/uv.lock"), lock).expect("uv lock");
    std::fs::write(vault.join("AGENTS.md"), "# AGENTS viejo\n").expect("vault fixture");
    std::fs::write(payload.join("AGENTS.md"), "# AGENTS nuevo\n").expect("payload fixture");
    std::fs::create_dir_all(payload.join(".tepochcalli")).expect("payload runtime");
    std::fs::write(payload.join(".tepochcalli/uv.lock"), lock).expect("payload lock");
    std::fs::create_dir_all(payload.join(".opencode")).expect("payload scope");
    std::fs::write(payload.join(".opencode/nuevo.md"), "# nuevo\n").expect("payload fixture");

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "update",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload",
        payload.to_str().expect("utf8 tmp"),
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", dead_base_url());
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn update");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "un payload local no necesita red, stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("preflight"),
        "la rama local no puede sondear, got:\n{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(vault.join(".opencode/nuevo.md")).expect("alcance aplicado"),
        "# nuevo\n",
        "el payload local se aplica aunque la red esté caída"
    );
    assert_eq!(
        std::fs::read_to_string(vault.join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS viejo\n",
        "AGENTS.md quedó fuera del alcance S4"
    );
    assert!(
        !vault.join("AGENTS.md.bak").exists(),
        "el update no crea .bak (staging + rename)"
    );
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "el staging se borra tras publicar"
    );
    assert_eq!(
        std::fs::read_dir(&vault)
            .expect("vault readable")
            .filter_map(Result::ok)
            .filter(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-"))
            .count(),
        1,
        "el backup U1 se crea sin red"
    );
}

/// Hueco #1 — R-offline-1 (T13): `--offline` OMITE la sonda. La ventana
/// con endpoint `Some` es un `--offline --resume` con override `--payload-url`
/// cuya I1 está resuelta por artefacto: el endpoint es la URL muerta, el
/// guard pasa por el brazo resume y el install completa en 0.
///
/// Regresión que detecta: si el término `!offline` desapareciera de la
/// condición del preflight (`cli/install.rs`), la sonda mataría el install
/// con contexto `preflight` y exit 20 en vez de terminar en 0 — con la
/// URL muerta el fallo sería determinista.
///
/// Fixture: el de `offline_resume_with_litellm_config_does_not_veto`
/// (`e2e_install_atomicity.rs`) — litellm + artefactos I1–I5 ⇒ guard en
/// verde y todas las fases saltan.
#[test]
fn install_offline_con_override_de_url_no_sondea() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let rt = vault.join(".tepochcalli");
    std::fs::create_dir_all(&rt).expect("config dir");
    std::fs::create_dir_all(rt.join("db")).expect("db dir");
    std::fs::create_dir_all(rt.join("bin")).expect("bin dir");
    std::fs::create_dir_all(rt.join("venv").join("bin")).expect("venv bin dir");
    std::fs::write(rt.join("bin").join("uv"), b"fake-uv").expect("uv artifact");
    std::fs::write(
        rt.join("venv").join("bin").join("python"),
        b"#!/bin/sh\nexit 0\n",
    )
    .expect("venv artifact");
    std::fs::write(rt.join(".install-intent"), b"AGENTS.md\n").expect("intent artifact");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/emb\"\napi_key = \"sk-fake\"\n",
    )
    .expect("config artifact");
    std::fs::write(
        rt.join("db").join("index-meta.json"),
        b"{\"model\":\"openai/emb\",\"dims\":null}\n",
    )
    .expect("meta artifact");
    std::fs::write(
        vault.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n",
    )
    .expect("I1 artifact");
    assert!(!rt.join("models").exists(), "el pin exige models/ ausente");

    let dead = dead_base_url();
    let url = format!("{dead}/p.tar.gz");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--offline",
        "--resume",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &"0".repeat(64),
    ])
    // Endpoint = URL del override: si la sonda corriera, moriría aquí.
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &dead);
    scrub_proxies(&mut cmd);
    let out = cmd.output().expect("spawn install --offline --resume");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--offline con el guard en verde no puede fallar, stderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("preflight"),
        "`--offline` debe omitir la sonda, got:\n{stderr}"
    );
    assert!(
        stderr.contains("resume: I1 already done"),
        "I1 por artefacto ⇒ override con URL pero sin sonda, got:\n{stderr}"
    );
}

/// B1 (ahora solo para `--payload-url`): un 404 del asset del override es
/// «no existe el asset», no un problema de transporte. El preflight
/// status-aware corta en ~ms (HEAD con presupuesto de 8 s), antes del primer
/// write; I1 nunca entra en escena. El default embebido no tiene sidecar.
#[test]
fn install_con_asset_404_falla_rapido_y_sin_escribir() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let url = format!("{base}/p.tar.gz");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept preflight HEAD");
        let mut reader = BufReader::new(socket.try_clone().expect("clone socket"));
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => break,
                Ok(_) if header.trim().is_empty() => break,
                Ok(_) => {}
            }
        }
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .expect("write 404");
    });

    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("vault vacío");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tepochcalli"));
    cmd.args([
        "install",
        "--non-interactive",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload-url",
        &url,
        "--payload-sha256",
        &"0".repeat(64),
    ])
    .env("TEPOCHCALLI_RELEASE_BASE_URL", &base);
    scrub_proxies(&mut cmd);

    let start = Instant::now();
    let out = cmd.output().expect("spawn install");
    let elapsed = start.elapsed();
    server.join().expect("server thread");
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(
        out.status.code(),
        Some(i32::from(WizardError::NetDownload.exit_code())),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("no asset exists for this version"),
        "el fallo debe nombrar la causa, no solo `download failed`: {stderr}"
    );
    assert!(
        stderr.contains(&url),
        "el panel debe mostrar la URL del asset ausente: {stderr}"
    );
    assert!(
        elapsed <= Duration::from_secs(8),
        "el preflight status-aware debe fallar dentro del presupuesto de 8 s, tardó {elapsed:?}"
    );
    assert_eq!(
        std::fs::read_dir(&vault).expect("vault readable").count(),
        0,
        "sin asset no se escribe nada: ni .tepochcalli/ ni marcas"
    );
}
