//! Wall time and CPU time of one piece of work. The CPU time is the whole process's, every
//! thread of it (vImage spreads its work over the cores; `VideoToolbox`, `ImageIO` and Metal run
//! theirs on threads of their own), and apart from it the CPU time of the services
//! `VideoToolbox` runs this process's encoders and decoders in. What runs on the GPU or the
//! media engine is in the wall time only.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default)]
pub struct Took {
    pub wall: Duration,
    pub cpu: Duration,
    /// In `VideoToolbox`'s services, working for this process.
    pub helpers: Duration,
}

impl std::ops::Add for Took {
    type Output = Took;

    fn add(self, other: Took) -> Took {
        Took {
            wall: self.wall + other.wall,
            cpu: self.cpu + other.cpu,
            helpers: self.helpers + other.helpers,
        }
    }
}

/// Runs `work` and says how long it took.
pub fn time<T>(work: impl FnOnce() -> Result<T>) -> Result<(T, Took)> {
    let helpers = helpers();
    let helpers_before = helpers_cpu(&helpers);
    let cpu_before = cpu()?;
    let started = Instant::now();
    let done = work()?;
    let wall = started.elapsed();
    let cpu = cpu()?.saturating_sub(cpu_before);
    let helpers = helpers_cpu(&helpers).saturating_sub(helpers_before);
    Ok((done, Took { wall, cpu, helpers }))
}

/// The CPU time this process has used, in user and system time together.
fn cpu() -> Result<Duration> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a valid, writable `rusage`, filled in when the call succeeds.
    let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if status != 0 {
        bail!("getrusage failed: {}", std::io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so it filled `usage` in.
    let usage = unsafe { usage.assume_init() };
    Ok(seconds(usage.ru_utime) + seconds(usage.ru_stime))
}

fn seconds(time: libc::timeval) -> Duration {
    let secs = u64::try_from(time.tv_sec).unwrap_or(0);
    let micros = u64::try_from(time.tv_usec).unwrap_or(0);
    Duration::from_secs(secs) + Duration::from_micros(micros)
}

/// The services `VideoToolbox` runs codecs in, one of each for each process that uses them.
const HELPERS: [&[u8]; 2] = [b"VTEncoderXPCService", b"VTDecoderXPCService"];

/// When a process started, in microseconds since the epoch.
fn started(pid: i32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` is a writable `proc_bsdinfo` of `size` bytes.
    let written =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    (written == size).then(|| {
        // SAFETY: the call wrote the whole of it.
        let info = unsafe { info.assume_init() };
        info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec
    })
}

/// `VideoToolbox`'s services started since this process was: those working for it. (Another
/// process's are older, unless it started using `VideoToolbox` while this ran.)
fn helpers() -> Vec<i32> {
    let Some(since) = started(std::process::id().cast_signed()) else {
        return Vec::new();
    };
    let mut pids = vec![0i32; 8192];
    let room = i32::try_from(pids.len() * size_of::<i32>()).unwrap_or(i32::MAX);
    // SAFETY: `pids` has `room` bytes to write the process ids into.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), room) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    pids.retain(|&pid| {
        let mut name = [0u8; 64];
        // SAFETY: `name` has room for the 64 bytes said.
        let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), 64) };
        let name = &name[..usize::try_from(length).unwrap_or(0)];
        HELPERS.contains(&name) && started(pid).is_some_and(|at| at >= since)
    });
    pids
}

/// The CPU time `pids` have used so far, those still running.
fn helpers_cpu(pids: &[i32]) -> Duration {
    let mut timebase = mach2::mach_time::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: a valid, writable timebase.
    let status = unsafe { mach2::mach_time::mach_timebase_info(&raw mut timebase) };
    if status != 0 || timebase.denom == 0 {
        return Duration::ZERO;
    }
    let ticks: u64 = (pids.iter())
        .filter_map(|&pid| {
            let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::zeroed();
            // SAFETY: `usage` is a writable `rusage_info_v0`, the flavour asked for.
            let status = unsafe {
                libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, usage.as_mut_ptr().cast())
            };
            (status == 0).then(|| {
                // SAFETY: the call succeeded, so it filled `usage` in.
                let usage = unsafe { usage.assume_init() };
                usage.ri_user_time + usage.ri_system_time
            })
        })
        .sum();
    let nanos = u128::from(ticks) * u128::from(timebase.numer) / u128::from(timebase.denom);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// The middle of each of `took`'s times, each in milliseconds.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Median {
    pub wall: f64,
    pub cpu: f64,
    pub helpers_cpu: f64,
}

/// `work` done `runs` times after [`super::WARMUP`] untimed, and the middle of its times.
pub fn repeat<T>(runs: usize, mut work: impl FnMut() -> Result<T>) -> Result<Median> {
    let mut took: Vec<Took> = Vec::with_capacity(runs);
    for run in 0..super::WARMUP + runs {
        let (_, timed) = time(&mut work)?;
        if run >= super::WARMUP {
            took.push(timed);
        }
    }
    Ok(median(&took))
}

pub fn median(took: &[Took]) -> Median {
    let pick = |of: fn(&Took) -> Duration| {
        let mut ms: Vec<f64> = took.iter().map(|t| of(t).as_secs_f64() * 1000.).collect();
        ms.sort_by(f64::total_cmp);
        match ms.len() {
            0 => 0.,
            n if n % 2 == 1 => ms[n / 2],
            n => f64::midpoint(ms[n / 2 - 1], ms[n / 2]),
        }
    };
    Median {
        wall: pick(|t| t.wall),
        cpu: pick(|t| t.cpu),
        helpers_cpu: pick(|t| t.helpers),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel's count of a process's time, in Mach time, read for the services, agrees with
    /// `getrusage` once converted: the conversion is right.
    #[test]
    fn a_process_counted_by_its_id_agrees_with_getrusage() {
        let pid = std::process::id().cast_signed();
        let (own, counted) = (cpu().unwrap(), helpers_cpu(&[pid]));
        let mut x = 1u64;
        while cpu().unwrap().checked_sub(own).unwrap() < Duration::from_millis(200) {
            for _ in 0..100_000 {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        let own = cpu().unwrap().checked_sub(own).unwrap().as_secs_f64();
        let counted = helpers_cpu(&[pid]).checked_sub(counted).unwrap().as_secs_f64();
        assert!((counted / own - 1.).abs() < 0.2, "{counted} against {own}");
    }
}
