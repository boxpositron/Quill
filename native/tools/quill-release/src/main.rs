//! The native app's release steps, as the release workflow runs them:
//!
//! - `keygen` prints a new Ed25519 key pair: the public half is the build's
//!   `QUILL_UPDATE_PUBLIC_KEY`, the secret half the `QUILL_UPDATE_SIGNING_KEY` secret.
//! - `pack <dir> <out.tar.zst>` packs a directory (the `.app`'s parent, the Windows
//!   install folder) as an update payload.
//! - `manifest` writes the signed `schema: 1` manifest the app's updater reads, from
//!   `--target <key>=<file>` pairs whose files are published under `--base-url`.

use std::path::Path;
use std::process::ExitCode;

use base64::Engine as _;
use rune_update::packaging::manifest::{
    ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest, generate_keypair, sha256_checksum,
};
use rune_update::tar_zst::{PackOptions, pack_dir};

/// Must match `updates::APP`, `ARTIFACT` and `CHANNEL` in the app.
const APP: &str = "quill-native";
const ARTIFACT: &str = "desktop";
const CHANNEL: &str = "stable";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("keygen") => keygen(),
        Some("pack") => pack(&args[1..]),
        Some("manifest") => manifest(&args[1..]),
        _ => Err("usage: quill-release keygen | pack <dir> <out.tar.zst> | manifest --version <v> --sequence <n> --base-url <url> --out <file> [--notes <text>] --target <key>=<file>...".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("quill-release: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen() -> Result<(), String> {
    let pair = generate_keypair().map_err(|e| e.to_string())?;
    println!("QUILL_UPDATE_PUBLIC_KEY={}", pair.public_key_base64());
    println!("QUILL_UPDATE_SIGNING_KEY={}", pair.secret_key_base64().as_str());
    Ok(())
}

fn pack(args: &[String]) -> Result<(), String> {
    let [dir, out] = args else { return Err("pack takes <dir> <out.tar.zst>".into()) };
    let stats = pack_dir(Path::new(dir), Path::new(out), &PackOptions::default()).map_err(|e| e.to_string())?;
    println!("packed {} files ({} bytes) into {out}", stats.files, stats.uncompressed_bytes);
    Ok(())
}

fn manifest(args: &[String]) -> Result<(), String> {
    let mut opts = std::collections::HashMap::new();
    let mut targets = Vec::new();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--target" => {
                let (key, file) = value.split_once('=').ok_or("--target takes <key>=<file>")?;
                targets.push((key.to_string(), file.to_string()));
            }
            "--version" | "--sequence" | "--base-url" | "--out" | "--notes" => {
                opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    let need = |k: &str| opts.get(k).cloned().ok_or_else(|| format!("--{k} is required"));
    let base = need("base-url")?;
    let secret = std::env::var("QUILL_UPDATE_SIGNING_KEY").map_err(|_| "QUILL_UPDATE_SIGNING_KEY is not set")?;
    let secret: [u8; 32] = base64::engine::general_purpose::STANDARD
        .decode(secret.trim())
        .map_err(|e| format!("QUILL_UPDATE_SIGNING_KEY is not base64: {e}"))?
        .try_into()
        .map_err(|_| "QUILL_UPDATE_SIGNING_KEY is not a 32-byte Ed25519 key")?;
    if targets.is_empty() {
        return Err("at least one --target is required".into());
    }
    let mut inputs = Vec::new();
    for (key, file) in targets {
        let bytes = std::fs::read(&file).map_err(|e| format!("reading {file}: {e}"))?;
        let name = Path::new(&file).file_name().and_then(|n| n.to_str()).ok_or("bad file name")?;
        inputs.push(TargetArtifactInput {
            target_key: key,
            url: format!("{}/{name}", base.trim_end_matches('/')),
            size: bytes.len() as u64,
            checksum: sha256_checksum(&bytes),
            patches: Vec::new(),
        });
    }
    let json = build_and_sign_manifest(
        &ManifestBuildInput {
            app: APP.into(),
            artifact: ARTIFACT.into(),
            channel: CHANNEL.into(),
            sequence: need("sequence")?.parse().map_err(|_| "--sequence must be a number")?,
            version: need("version")?,
            rollout_percent: 100,
            required: false,
            notes: opts.get("notes").cloned(),
            targets: inputs,
        },
        Some(&secret),
    )
    .map_err(|e| e.to_string())?;
    let out = need("out")?;
    std::fs::write(&out, json).map_err(|e| format!("writing {out}: {e}"))?;
    println!("wrote {out}");
    Ok(())
}
