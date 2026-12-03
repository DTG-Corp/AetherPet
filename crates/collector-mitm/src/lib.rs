//! Transparent selective MITM collector for macOS and Windows.

pub mod ca;
pub mod pid_lookup;
pub mod proxy;
pub mod redirector;

pub use ca::{
    ensure_local_root_ca, env_export_snippet, install_ca_to_trust_store, uninstall_ca,
    CaBundlePaths,
};
pub use proxy::{is_llm_target_host, run_mitm_proxy};
