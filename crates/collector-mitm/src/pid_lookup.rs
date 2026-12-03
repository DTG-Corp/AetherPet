//! Cross-platform Source Port -> (PID, process_name) lookup for local proxy clients.

/// Resolves the owning `(pid, process_name)` for a local TCP client port.
pub fn lookup_pid_by_source_port(source_port: u16) -> (u32, String) {
    #[cfg(target_os = "macos")]
    {
        if let Some(found) = macos_lookup_port(source_port) {
            return found;
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(found) = windows_lookup_port(source_port) {
            return found;
        }
    }

    let _ = source_port;
    (0, "unknown".to_string())
}

#[cfg(target_os = "macos")]
fn macos_lookup_port(source_port: u16) -> Option<(u32, String)> {
    use libproc::libproc::file_info::{pidfdinfo, ListFDs, ProcFDType};
    use libproc::libproc::net_info::{SocketFDInfo, SocketInfoKind};
    use libproc::libproc::proc_pid::{listpidinfo, name, pidinfo};
    use libproc::processes::{pids_by_type, ProcFilter};
    use libproc::libproc::task_info::TaskAllInfo;

    let pids = pids_by_type(ProcFilter::All).ok()?;
    for pid in pids {
        if pid <= 0 {
            continue;
        }
        let Ok(info) = pidinfo::<TaskAllInfo>(pid as i32, 0) else {
            continue;
        };
        let Ok(fds) = listpidinfo::<ListFDs>(pid as i32, info.pbsd.pbi_nfiles as usize) else {
            continue;
        };
        for fd in fds {
            if fd.proc_fdtype == ProcFDType::Socket as u32 {
                if let Ok(sock) = pidfdinfo::<SocketFDInfo>(pid as i32, fd.proc_fd) {
                    if sock.psi.soi_kind == SocketInfoKind::Tcp as i32 {
                        // SAFETY: `soi_kind == Tcp` guarantees `pri_tcp` union field is active.
                        let tcp = unsafe { sock.psi.soi_proto.pri_tcp };
                        let local_port = u16::from_be(tcp.tcpsi_ini.insi_lport as u16);
                        if local_port == source_port {
                            let proc_name = name(pid as i32).unwrap_or_else(|_| "unknown".into());
                            return Some((pid as u32, proc_name));
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_lookup_port(source_port: u16) -> Option<(u32, String)> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
    };
    use windows::Win32::Networking::WinSock::AF_INET;

    let mut size: u32 = 0;
    unsafe {
        let _ = GetExtendedTcpTable(
            None,
            &mut size,
            false,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let ret = GetExtendedTcpTable(
            Some(buf.as_mut_ptr() as *mut _),
            &mut size,
            false,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if ret != 0 {
            return None;
        }
        let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
        let rows = std::slice::from_raw_parts(
            table.table.as_ptr() as *const MIB_TCPROW_OWNER_PID,
            table.dwNumEntries as usize,
        );
        for row in rows {
            let local_port = u16::from_be(row.dwLocalPort as u16);
            if local_port == source_port {
                let pid = row.dwOwningPid;
                return Some((pid, format!("pid-{pid}.exe")));
            }
        }
    }
    None
}
