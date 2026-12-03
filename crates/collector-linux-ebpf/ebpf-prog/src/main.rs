#![no_std]
#![no_main]

use aya_ebpf::{
    helpers::{bpf_get_current_cgroup_id, bpf_get_current_pid_tgid, bpf_ktime_get_ns, bpf_probe_read_user},
    macros::{map, uprobe, uretprobe},
    maps::{HashMap, RingBuf},
    programs::{ProbeContext, RetProbeContext},
};

const MAX_CHUNK: usize = 16 * 1024;

#[repr(C)]
pub struct TlsEventHeader {
    pub pid: u32,
    pub tgid: u32,
    pub direction: u8,
    pub _pad: [u8; 3],
    pub payload_len: u32,
    pub ssl_ptr: u64,
    pub cgroup_id: u64,
    pub timestamp_ns: u64,
}

#[repr(C)]
pub struct ReadArgs {
    pub ssl_ptr: u64,
    pub buf_ptr: u64,
}

#[map]
static TLS_EVENTS: RingBuf = RingBuf::with_byte_size(16 * 1024 * 1024, 0);

#[map]
static ACTIVE_SSL_READS: HashMap<u64, ReadArgs> = HashMap::with_max_entries(8192, 0);

#[uprobe]
pub fn ssl_write_entry(ctx: ProbeContext) -> u32 {
    let ssl_ptr: u64 = ctx.arg(0).unwrap_or(0);
    let buf_ptr: u64 = ctx.arg(1).unwrap_or(0);
    let len: i32 = ctx.arg(2).unwrap_or(0);
    if len <= 0 || buf_ptr == 0 {
        return 0;
    }
    emit_tls_event(0, ssl_ptr, buf_ptr, len as u32);
    0
}

#[uprobe]
pub fn ssl_read_entry(ctx: ProbeContext) -> u32 {
    let pid_tgid = bpf_get_current_pid_tgid();
    let args = ReadArgs {
        ssl_ptr: ctx.arg(0).unwrap_or(0),
        buf_ptr: ctx.arg(1).unwrap_or(0),
    };
    let _ = ACTIVE_SSL_READS.insert(&pid_tgid, &args, 0);
    0
}

#[uretprobe]
pub fn ssl_read_exit(ctx: RetProbeContext) -> u32 {
    let pid_tgid = bpf_get_current_pid_tgid();
    let Some(args) = (unsafe { ACTIVE_SSL_READS.get(&pid_tgid) }) else {
        return 0;
    };
    let ssl_ptr = args.ssl_ptr;
    let buf_ptr = args.buf_ptr;
    let _ = ACTIVE_SSL_READS.remove(&pid_tgid);

    let ret_len: i32 = ctx.ret().unwrap_or(0);
    if ret_len <= 0 || buf_ptr == 0 {
        return 0;
    }
    emit_tls_event(1, ssl_ptr, buf_ptr, ret_len as u32);
    0
}

#[inline(always)]
fn emit_tls_event(direction: u8, ssl_ptr: u64, buf_ptr: u64, raw_len: u32) {
    let copy_len = (raw_len as usize).min(MAX_CHUNK);
    let hdr_size = core::mem::size_of::<TlsEventHeader>();
    if let Some(mut entry) = TLS_EVENTS.reserve::<[u8; core::mem::size_of::<TlsEventHeader>() + MAX_CHUNK]>(0) {
        let pid_tgid = bpf_get_current_pid_tgid();
        let hdr = TlsEventHeader {
            pid: (pid_tgid >> 32) as u32,
            tgid: pid_tgid as u32,
            direction,
            _pad: [0; 3],
            payload_len: copy_len as u32,
            ssl_ptr,
            cgroup_id: unsafe { bpf_get_current_cgroup_id() },
            timestamp_ns: unsafe { bpf_ktime_get_ns() },
        };
        let buf = entry.as_mut_ptr() as *mut u8;
        unsafe {
            core::ptr::write_unaligned(buf as *mut TlsEventHeader, hdr);
            let dst = core::slice::from_raw_parts_mut(buf.add(hdr_size), copy_len);
            let _ = bpf_probe_read_user(buf.add(hdr_size) as *const u8 as *mut _, dst);
        }
        entry.submit(0);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
