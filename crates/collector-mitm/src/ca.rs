//! Per-machine Root CA generation, secure storage, and OS trust-store helpers.

use anyhow::{Context, Result};
use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use std::path::{Path, PathBuf};
use tracing::info;

pub const CA_COMMON_NAME: &str = "AetherPet Local LLM Monitor CA";

#[derive(Debug, Clone)]
pub struct CaBundlePaths {
    pub dir: PathBuf,
    pub cert_pem: PathBuf,
    pub key_pem: PathBuf,
}

impl CaBundlePaths {
    pub fn default_dir() -> PathBuf {
        dirs_or_home().join(".aetherpet").join("ca")
    }

    pub fn new(dir: impl AsRef<Path>) -> Self {
        let dir = dir.as_ref().to_path_buf();
        Self {
            cert_pem: dir.join("aetherpet-ca.crt"),
            key_pem: dir.join("aetherpet-ca.key"),
            dir,
        }
    }
}

fn dirs_or_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Ensures a unique per-machine Root CA exists on disk and returns `(cert_pem, key_pem)`.
pub fn ensure_local_root_ca(paths: &CaBundlePaths) -> Result<(String, String)> {
    if paths.cert_pem.exists() && paths.key_pem.exists() {
        let cert = std::fs::read_to_string(&paths.cert_pem)
            .with_context(|| format!("reading {}", paths.cert_pem.display()))?;
        let key = std::fs::read_to_string(&paths.key_pem)
            .with_context(|| format!("reading {}", paths.key_pem.display()))?;
        return Ok((cert, key));
    }

    std::fs::create_dir_all(&paths.dir)
        .with_context(|| format!("creating CA dir {}", paths.dir.display()))?;

    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, CA_COMMON_NAME);
    dn.push(DnType::OrganizationName, "AetherPet Local Observability");
    params.distinguished_name = dn;

    let key_pair = KeyPair::generate()?;
    let cert = params.self_signed(&key_pair)?;

    let cert_pem = cert.pem();
    let key_pem = key_pair.serialize_pem();

    std::fs::write(&paths.cert_pem, &cert_pem)?;
    std::fs::write(&paths.key_pem, &key_pem)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&paths.key_pem, std::fs::Permissions::from_mode(0o600));
    }

    info!(cert = %paths.cert_pem.display(), "Generated unique local Root CA");
    Ok((cert_pem, key_pem))
}

/// Checks if the AetherPet Root CA is already trusted in the user's Keychain (macOS).
pub fn is_ca_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("security")
            .args(["find-certificate", "-c", CA_COMMON_NAME])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Installs the Root CA into the current user's OS trust store.
pub fn install_ca_to_trust_store(cert_pem_path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("security")
            .args([
                "add-trusted-cert",
                "-d",
                "-r",
                "trustRoot",
                "-k",
                &format!(
                    "{}/Library/Keychains/login.keychain-db",
                    std::env::var("HOME").unwrap_or_default()
                ),
            ])
            .arg(cert_pem_path)
            .status()
            .context("running macOS `security add-trusted-cert`")?;
        if !status.success() {
            anyhow::bail!("`security add-trusted-cert` exited with {status}");
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let status = std::process::Command::new("certutil")
            .args(["-addstore", "-user", "ROOT"])
            .arg(cert_pem_path)
            .status()
            .context("running Windows `certutil -addstore`")?;
        if !status.success() {
            anyhow::bail!("`certutil` exited with {status}");
        }
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = cert_pem_path;
        Ok(())
    }
}

/// Removes the Root CA from the OS trust store and deletes local CA files.
pub fn uninstall_ca(paths: &CaBundlePaths) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        if paths.cert_pem.exists() {
            let _ = std::process::Command::new("security")
                .args(["remove-trusted-cert", "-d"])
                .arg(&paths.cert_pem)
                .status();
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("certutil")
            .args(["-delstore", "-user", "ROOT", CA_COMMON_NAME])
            .status();
    }

    if paths.cert_pem.exists() {
        let _ = std::fs::remove_file(&paths.cert_pem);
    }
    if paths.key_pem.exists() {
        let _ = std::fs::remove_file(&paths.key_pem);
    }
    Ok(())
}

/// Returns shell environment exports so Python/Node.js agents trust the local CA.
pub fn env_export_snippet(cert_pem_path: &Path) -> String {
    let p = cert_pem_path.display();
    format!(
        "export SSL_CERT_FILE=\"{p}\"\nexport REQUESTS_CA_BUNDLE=\"{p}\"\nexport NODE_EXTRA_CA_CERTS=\"{p}\"\nexport HTTPS_PROXY=\"http://127.0.0.1:8443\""
    )
}
