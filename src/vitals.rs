//! Live hardware readings for the Home page.

use std::collections::VecDeque;

use crate::engine::registry::{self, RegData};

/// Seconds between samples.
pub const STEP: f64 = 0.5;
/// Samples kept (one minute).
pub const KEEP: usize = 120;

pub struct Vitals {
    pub cpu_name: String,
    pub gpu_name: String,
    /// Total CPU load, 0..1, oldest first.
    pub history: VecDeque<f32>,
    /// Load of each logical core, 0..1.
    pub cores: Vec<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub processes: u32,
    pub uptime_s: u64,
    /// UI time of the newest sample.
    pub last: f64,
    prev: Vec<(u64, u64)>,
}

impl Vitals {
    pub fn new() -> Self {
        Self {
            cpu_name: short_cpu(&reg_text(
                r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "ProcessorNameString",
            )),
            gpu_name: reg_text(
                r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000",
                "DriverDesc",
            ),
            history: VecDeque::with_capacity(KEEP + 1),
            cores: Vec::new(),
            mem_used: 0,
            mem_total: 0,
            processes: 0,
            uptime_s: 0,
            last: -1.0e9,
            prev: sys::core_times(),
        }
    }

    /// Takes a sample if one is due.
    pub fn tick(&mut self, now: f64) {
        if now - self.last < STEP {
            return;
        }
        self.last = now;
        let times = sys::core_times();
        if times.len() == self.prev.len() && !times.is_empty() {
            let mut busy_all = 0u64;
            let mut total_all = 0u64;
            self.cores = times
                .iter()
                .zip(&self.prev)
                .map(|(&(b, t), &(pb, pt))| {
                    let (b, t) = (b.saturating_sub(pb), t.saturating_sub(pt));
                    busy_all += b;
                    total_all += t;
                    (b as f32 / t.max(1) as f32).clamp(0.0, 1.0)
                })
                .collect();
            if total_all > 0 {
                self.history
                    .push_back((busy_all as f32 / total_all as f32).clamp(0.0, 1.0));
                while self.history.len() > KEEP {
                    self.history.pop_front();
                }
            }
        }
        self.prev = times;
        (self.mem_used, self.mem_total) = sys::memory();
        self.processes = sys::processes();
        self.uptime_s = sys::uptime_s();
    }

    pub fn cpu(&self) -> f32 {
        self.history.back().copied().unwrap_or(0.0)
    }
}

/// "AMD Ryzen 7 7800X3D 8-Core Processor" -> "AMD Ryzen 7 7800X3D".
fn short_cpu(name: &str) -> String {
    let name = name.replace("(R)", "").replace("(TM)", "");
    let name = name.split(" @ ").next().unwrap_or_default();
    name.split_whitespace()
        .filter(|w| !w.ends_with("-Core") && *w != "Processor" && *w != "CPU")
        .collect::<Vec<_>>()
        .join(" ")
}

fn reg_text(key: &str, name: &str) -> String {
    match registry::get(key, name) {
        Some(RegData::Text(s)) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

#[cfg(windows)]
mod sys {
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CorePerf {
        idle: i64,
        kernel: i64,
        user: i64,
        reserved: [i64; 2],
        interrupts: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        rest: [u64; 5],
    }

    #[repr(C)]
    #[derive(Default)]
    struct PerfInfo {
        cb: u32,
        sizes: [usize; 9],
        page_size: usize,
        handles: u32,
        processes: u32,
        threads: u32,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(
            class: u32,
            info: *mut c_void,
            len: u32,
            ret: *mut u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(s: *mut MemoryStatus) -> i32;
        fn K32GetPerformanceInfo(info: *mut PerfInfo, cb: u32) -> i32;
        fn GetTickCount64() -> u64;
    }

    /// (busy, total) time of each logical core.
    pub fn core_times() -> Vec<(u64, u64)> {
        const PROCESSOR_PERFORMANCE: u32 = 8;
        let mut buf = [CorePerf::default(); 256];
        let mut len = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(
                PROCESSOR_PERFORMANCE,
                buf.as_mut_ptr().cast(),
                std::mem::size_of_val(&buf) as u32,
                &mut len,
            )
        };
        if status < 0 {
            return Vec::new();
        }
        let n = len as usize / std::mem::size_of::<CorePerf>();
        buf.iter()
            .take(n)
            .map(|c| {
                // Kernel time includes idle time.
                let total = (c.kernel + c.user) as u64;
                (total.saturating_sub(c.idle as u64), total)
            })
            .collect()
    }

    /// (used, total) physical memory in bytes.
    pub fn memory() -> (u64, u64) {
        let mut s = MemoryStatus {
            length: std::mem::size_of::<MemoryStatus>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut s) } == 0 {
            return (0, 0);
        }
        (s.total_phys - s.avail_phys, s.total_phys)
    }

    pub fn processes() -> u32 {
        let cb = std::mem::size_of::<PerfInfo>() as u32;
        let mut info = PerfInfo {
            cb,
            ..Default::default()
        };
        if unsafe { K32GetPerformanceInfo(&mut info, cb) } == 0 {
            return 0;
        }
        info.processes
    }

    pub fn uptime_s() -> u64 {
        unsafe { GetTickCount64() / 1000 }
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn core_times() -> Vec<(u64, u64)> {
        Vec::new()
    }
    pub fn memory() -> (u64, u64) {
        (0, 0)
    }
    pub fn processes() -> u32 {
        0
    }
    pub fn uptime_s() -> u64 {
        0
    }
}
