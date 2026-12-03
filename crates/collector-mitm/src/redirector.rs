//! Selective OS traffic redirection helpers (macOS `pf` / Windows `WinDivert`).

use monitor_common::TARGET_LLM_DOMAINS;
use std::net::IpAddr;

/// Generates a macOS `pf` anchor configuration that redirects port 443 traffic
/// destined for known LLM provider IPs to the local MITM proxy port.
pub fn generate_macos_pf_rules(proxy_port: u16, resolved_ips: &[IpAddr]) -> String {
    let mut rules = String::from("# AetherPet selective LLM redirection anchor\n");
    for ip in resolved_ips {
        rules.push_str(&format!(
            "rdr pass on lo0 inet proto tcp from any to {ip} port 443 -> 127.0.0.1 port {proxy_port}\n"
        ));
    }
    rules
}

/// Resolves `TARGET_LLM_DOMAINS` to IP addresses via standard DNS lookup.
pub fn resolve_target_llm_ips() -> Vec<IpAddr> {
    use std::net::ToSocketAddrs;
    let mut ips = Vec::new();
    for domain in TARGET_LLM_DOMAINS {
        if *domain == "localhost" || *domain == "127.0.0.1" {
            continue;
        }
        if let Ok(addrs) = (*domain, 443).to_socket_addrs() {
            for addr in addrs {
                if !ips.contains(&addr.ip()) {
                    ips.push(addr.ip());
                }
            }
        }
    }
    ips
}

/// Lists active macOS network services (e.g. "Wi-Fi", "Ethernet") via `networksetup`.
#[cfg(target_os = "macos")]
pub fn list_macos_network_services() -> anyhow::Result<Vec<String>> {
    let out = std::process::Command::new("networksetup")
        .arg("-listallnetworkservices")
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty() && !l.starts_with('*'))
        .map(|l| l.trim().to_string())
        .collect())
}

/// Enables macOS System HTTPS Proxy (`127.0.0.1:<port>`) on active network services.
#[cfg(target_os = "macos")]
pub fn set_macos_system_proxy(enabled: bool, port: u16) -> anyhow::Result<Vec<String>> {
    let services = list_macos_network_services()?;
    let mut updated = Vec::new();
    for svc in services {
        if enabled {
            let s1 = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxy", &svc, "127.0.0.1", &port.to_string()])
                .status()?;
            let s2 = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", &svc, "on"])
                .status()?;
            if s1.success() && s2.success() {
                updated.push(svc);
            }
        } else {
            let s = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", &svc, "off"])
                .status()?;
            if s.success() {
                updated.push(svc);
            }
        }
    }
    Ok(updated)
}

#[cfg(not(target_os = "macos"))]
pub fn set_macos_system_proxy(_enabled: bool, _port: u16) -> anyhow::Result<Vec<String>> {
    anyhow::bail!("macOS system proxy helper is only supported on macOS")
}
