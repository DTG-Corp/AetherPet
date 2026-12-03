//! Linux eBPF TLS collector (`aya`): attaches uprobes to `SSL_write` / `SSL_read`
//! across system `libssl.so`, Python wheels, and Docker container overlayfs mounts.

use anyhow::Result;
use monitor_common::RawTlsChunk;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

/// Scans `/proc/<pid>/maps` for loaded `libssl.so` or bundled OpenSSL shared objects.
pub fn discover_libssl_paths_in_proc_maps(maps_content: &str) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for line in maps_content.lines() {
        let Some(path_col) = line.split_whitespace().nth(5) else {
            continue;
        };
        if path_col.contains("libssl.so") || path_col.contains("_ssl.cpython") {
            let p = PathBuf::from(path_col);
            if seen.insert(p.clone()) {
                paths.push(p);
            }
        }
    }
    paths
}

/// Extracts a container ID/name from `/proc/<pid>/cgroup` content if running inside Docker/containerd.
pub fn parse_container_from_cgroup(cgroup_content: &str) -> Option<String> {
    for line in cgroup_content.lines() {
        if let Some(idx) = line.find("docker-") {
            let id = line[idx + 7..]
                .split('.')
                .next()
                .unwrap_or("")
                .chars()
                .take(12)
                .collect::<String>();
            if !id.is_empty() {
                return Some(id);
            }
        }
        if let Some(idx) = line.find("/docker/") {
            let id = line[idx + 8..]
                .split('/')
                .next()
                .unwrap_or("")
                .chars()
                .take(12)
                .collect::<String>();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

/// Reads `/proc/<pid>/comm` to get the process name on Linux.
pub fn read_proc_comm(pid: u32) -> String {
    let p = Path::new("/proc").join(pid.to_string()).join("comm");
    std::fs::read_to_string(p)
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| format!("pid-{pid}"))
}

/// Runs the Linux eBPF RingBuf collector.
#[cfg(target_os = "linux")]
pub async fn run_ebpf_collector(chunk_tx: mpsc::Sender<RawTlsChunk>) -> Result<()> {
    use aya::maps::RingBuf;
    use aya::programs::UProbe;
    use aya::Ebpf;
    use monitor_common::{Direction, EbpfTlsEventHeader};
    use tracing::{info, warn};

    let ebpf_path = std::env::var("AETHERPET_EBPF_OBJ")
        .unwrap_or_else(|_| "/usr/local/lib/aetherpet/aetherpet-ebpf.o".to_string());
    let bytes = std::fs::read(&ebpf_path)?;
    let mut bpf = Ebpf::load(&bytes)?;

    let libssl_candidates = [
        PathBuf::from("/lib/x86_64-linux-gnu/libssl.so.3"),
        PathBuf::from("/lib/aarch64-linux-gnu/libssl.so.3"),
        PathBuf::from("/usr/lib/libssl.so.3"),
        PathBuf::from("/usr/lib64/libssl.so.3"),
    ];

    let mut attached = HashSet::new();
    for lib in libssl_candidates {
        if lib.exists() && attached.insert(lib.clone()) {
            attach_ssl_probes(&mut bpf, &lib)?;
            info!(lib = %lib.display(), "Attached eBPF SSL uprobes");
        }
    }

    // Scan existing /proc/*/maps for containerized or bundled libssl
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            if let Ok(maps) = std::fs::read_to_string(entry.path().join("maps")) {
                for lib in discover_libssl_paths_in_proc_maps(&maps) {
                    if lib.exists() && attached.insert(lib.clone()) {
                        if let Err(err) = attach_ssl_probes(&mut bpf, &lib) {
                            warn!(lib = %lib.display(), error = %err, "Failed attaching uprobe");
                        }
                    }
                }
            }
        }
    }

    let mut ring = RingBuf::try_from(bpf.map_mut("TLS_EVENTS").ok_or_else(|| {
        anyhow::anyhow!("missing TLS_EVENTS RingBuf map in eBPF object")
    })?)?;

    loop {
        while let Some(item) = ring.next() {
            let data: &[u8] = &item;
            let hdr_size = std::mem::size_of::<EbpfTlsEventHeader>();
            if data.len() < hdr_size {
                continue;
            }
            let hdr = unsafe { std::ptr::read_unaligned(data.as_ptr() as *const EbpfTlsEventHeader) };
            let payload_len = (hdr.payload_len as usize).min(data.len() - hdr_size);
            let payload = data[hdr_size..hdr_size + payload_len].to_vec();

            let direction = if hdr.direction == 0 {
                Direction::OutboundRequest
            } else {
                Direction::InboundResponse
            };
            let proc_name = read_proc_comm(hdr.pid);
            let cgroup = std::fs::read_to_string(format!("/proc/{}/cgroup", hdr.pid)).ok();
            let container_name = cgroup.as_deref().and_then(parse_container_from_cgroup);

            let _ = chunk_tx.try_send(RawTlsChunk {
                pid: hdr.pid,
                process_name: proc_name,
                container_name,
                connection_id: RawTlsChunk::make_connection_id(hdr.pid, hdr.ssl_ptr),
                direction,
                timestamp_ns: hdr.timestamp_ns,
                payload,
            });
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

#[cfg(target_os = "linux")]
fn attach_ssl_probes(bpf: &mut aya::Ebpf, lib_path: &Path) -> Result<()> {
    use aya::programs::UProbe;
    let write_prog: &mut UProbe = bpf.program_mut("ssl_write_entry").unwrap().try_into()?;
    write_prog.load()?;
    write_prog.attach(Some("SSL_write"), 0, lib_path, None)?;

    let read_entry: &mut UProbe = bpf.program_mut("ssl_read_entry").unwrap().try_into()?;
    read_entry.load()?;
    read_entry.attach(Some("SSL_read"), 0, lib_path, None)?;

    let read_ret: &mut UProbe = bpf.program_mut("ssl_read_exit").unwrap().try_into()?;
    read_ret.load()?;
    read_ret.attach(Some("SSL_read"), 0, lib_path, None)?;
    Ok(())
}

/// Stub on non-Linux hosts so the workspace builds cleanly on macOS and Windows.
#[cfg(not(target_os = "linux"))]
pub async fn run_ebpf_collector(_chunk_tx: mpsc::Sender<RawTlsChunk>) -> Result<()> {
    anyhow::bail!("eBPF collector is only supported on Linux; use `--mode mitm` on macOS/Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_libssl_from_proc_maps() {
        let sample = "7f1234000000-7f1234020000 r-xp 00000000 08:01 12345 /usr/lib/x86_64-linux-gnu/libssl.so.3\n\
                      7f1234020000-7f1234030000 r-xp 00000000 08:01 99999 /usr/lib/libc.so.6\n";
        let found = discover_libssl_paths_in_proc_maps(sample);
        assert_eq!(found, vec![PathBuf::from("/usr/lib/x86_64-linux-gnu/libssl.so.3")]);
    }

    #[test]
    fn parses_docker_container_id_from_cgroup() {
        let cg = "0::/system.slice/docker-a1b2c3d4e5f67890.scope\n";
        assert_eq!(parse_container_from_cgroup(cg).as_deref(), Some("a1b2c3d4e5f6"));
    }
}
