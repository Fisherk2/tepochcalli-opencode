//! Top-level usage texts and the `--help`/`--version`/usage-error printers
//! (byte-exact strings, T6 contract).

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) fn usage_top() -> &'static str {
    "Usage: tepochcalli [<command>] [options]\n\
     \n\
     Without a command, tepochcalli opens the H5 menu: install, update,\n\
     change embedder, remove or exit (choosing touches nothing).\n\
     \n\
     Commands:\n  \
     install            install a vault\n  \
     update             update the payload files (staging + rename)\n  \
     config embedder    pick the embedding provider\n  \
     reindex            rebuild the index\n  \
     remove             remove the runtime\n\
     \n\
     Options:\n  \
     --help     print this help\n  \
     --version  print the version\n"
}

pub(crate) fn usage_for(command: &str) -> String {
    // Empty command = the menu (`tepochcalli --help`): the top usage.
    if command.is_empty() {
        return usage_top().to_string();
    }
    if command == "install" {
        return "Usage: tepochcalli install [options]\n\
         \nOptions:\n  \
         --non-interactive  never prompt; a missing answer is a typed error\n  \
         --skip-model       preselect \"configure later\" (degraded, no index)\n  \
         --model <id>       local embedder already chosen: skips the ID prompt\n  \
         and the download confirmation (implies consent)\n  \
         --revision <sha40> pin the HuggingFace commit (with --model; otherwise\n  \
         the HF API fixes the SHA, and no SHA means no config)\n  \
         --device <cpu|cuda|cuda:N>  device for --model (default: live config or cpu)\n  \
         --vault <path>     vault directory (default: current directory)\n  \
         --payload <path>   local payload tree (default: obsidian-workspace/\n  \
         embedded in the wheel; no download from GitHub Releases)\n  \
         --payload-url <url>   override the payload asset URL (dev/tests;\n  \
         needs --payload-sha256)\n  \
         --payload-sha256 <hex>  expected SHA-256 for --payload-url\n  \
         --resume           skip phases already done (artifacts + .install-state)\n  \
         --offline          no network: local payload + cached model only\n  \
         --help     print this help\n  \
         --version  print the version\n"
            .to_string();
    }
    if command == "config embedder" {
        return "Usage: tepochcalli config embedder [options]\n\
         \nOptions:\n  \
         --vault <path>      vault directory (default: current directory)\n  \
         --model <id>        local embedder already chosen: skips the V-10 menu\n  \
         and the ID prompt\n  \
         --revision <sha40>  pin the HuggingFace commit (with --model; otherwise\n  \
         the HF API fixes the SHA)\n  \
         --non-interactive  never prompt; a missing answer is a typed error\n  \
         --confirm          mandatory: the change leaves the index stale until index_refresh\n  \
         --help     print this help\n  \
         --version  print the version\n"
            .to_string();
    }
    if command == "reindex" {
        return "Usage: tepochcalli reindex [options]\n\
         \nOptions:\n  \
         --confirm          mandatory: the rebuild is destructive (full re-index)\n  \
         --vault <path>     vault directory (default: current directory)\n  \
         --non-interactive  never prompt; a missing answer is a typed error\n  \
         --help     print this help\n  \
         --version  print the version\n"
            .to_string();
    }
    if command == "update" {
        return "Usage: tepochcalli update [options]\n\
         \nStages .opencode/, .tepochcalli/, .gitignore, opencode.json and AGENTS.md\n\
         in .tepochcalli-staging/ and publishes them by rename (no backup copy).\n\
         Runtime artifacts (venv/, db/, models/, bin/, tepochcalli.toml) are excluded.\n\
         \nOptions:\n  \
         --vault <path>     vault directory (default: current directory)\n  \
         --payload <path>   local payload tree (default: obsidian-workspace/\n  \
         embedded in the wheel; no download from GitHub Releases)\n  \
         --payload-url <url>   override the payload asset URL (dev/tests;\n  \
         needs --payload-sha256)\n  \
         --payload-sha256 <hex>  expected SHA-256 for --payload-url\n  \
         --non-interactive  never prompt; a missing answer is a typed error\n  \
         --help     print this help\n  \
         --version  print the version\n"
            .to_string();
    }
    if command == "remove" {
        return "Usage: tepochcalli remove [options]\n\
         \nOptions:\n  \
         --vault <path>     vault directory (default: current directory)\n  \
         --confirm          mandatory: the remove deletes the whole runtime\n  \
         --non-interactive  never prompt; a missing answer is a typed error\n  \
         --help     print this help\n  \
         --version  print the version\n"
            .to_string();
    }
    format!(
        "Usage: tepochcalli {command} [options]\n\
         \nOptions:\n  \
         --help     print this help\n  \
         --version  print the version\n"
    )
}

pub(crate) fn print_help(stdout: &mut dyn std::io::Write, command: Option<&str>) {
    match command {
        None => {
            let _ = stdout.write_all(usage_top().as_bytes());
        }
        Some(cmd) => {
            let _ = stdout.write_all(usage_for(cmd).as_bytes());
        }
    }
}

pub(crate) fn print_version(stdout: &mut dyn std::io::Write) {
    let _ = writeln!(stdout, "tepochcalli {VERSION}");
}

pub(crate) fn unknown(stderr: &mut dyn std::io::Write, arg: &str) -> u8 {
    let _ = writeln!(stderr, "unknown subcommand: {arg}");
    let _ = stderr.write_all(usage_top().as_bytes());
    2
}

pub(crate) fn bare_config(stderr: &mut dyn std::io::Write) -> u8 {
    let _ = stderr.write_all(usage_top().as_bytes());
    let _ = writeln!(stderr, "Usage: tepochcalli config <embedder> [options]");
    2
}
