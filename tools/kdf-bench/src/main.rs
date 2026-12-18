use std::env;
use std::process::ExitCode;
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

#[path = "../../../crates/workspace-kdf/src/argon.rs"]
mod argon;

const PASSPHRASE: &str = "A2345-BCDEF-GHJKM-NPQRS-TUVWX";
const WARMUP_ROUNDS: usize = 3;
const CSV_HEADER: &str = "os,arch,memory_kib,iterations,lanes,workers,warmup_rounds,measured_rounds,derivations,failures,p50_ms,p95_ms,batch_p50_ms,batch_p95_ms,baseline_peak_rss_kib,peak_rss_kib";

#[derive(Clone, Copy)]
struct Profile {
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
}

impl Profile {
    fn parse(name: &str) -> Result<Self, String> {
        let (memory_mib, iterations, lanes) = match name {
            "19-2-1" => (19, 2, 1),
            "32-3-1" => (32, 3, 1),
            "64-2-1" => (64, 2, 1),
            "64-3-2" => (64, 3, 2),
            _ => return Err(format!("unknown Argon2id profile: {name}")),
        };
        Ok(Self {
            memory_kib: memory_mib * 1024,
            iterations,
            lanes,
        })
    }
}

#[derive(PartialEq, Eq)]
struct Keys {
    namespace: String,
    meta: Zeroizing<[u8; 32]>,
    auth: Zeroizing<[u8; 32]>,
}

fn derive_keys(profile: Profile) -> Result<Keys, String> {
    let master = argon::derive_master(
        PASSPHRASE.trim().as_bytes(),
        profile.memory_kib,
        profile.iterations,
        profile.lanes,
    )?;
    let namespace = hex::encode(blake3::derive_key("fastdesk/v2/namespace", &master[..]));
    Ok(Keys {
        namespace,
        meta: Zeroizing::new(blake3::derive_key("fastdesk/v2/meta", &master[..])),
        auth: Zeroizing::new(blake3::derive_key("fastdesk/v2/tunnel-auth", &master[..])),
    })
}

struct Sample {
    start: Instant,
    end: Instant,
    matches: bool,
}

fn measure(profile: Profile, reference: &Keys) -> Sample {
    let start = Instant::now();
    let result = derive_keys(profile);
    let end = Instant::now();
    let matches = match result {
        Ok(actual) => &actual == reference,
        Err(err) => {
            eprintln!("derivation failed: {err}");
            false
        }
    };
    Sample {
        start,
        end,
        matches,
    }
}

fn measure_round(profile: Profile, workers: usize, reference: &Keys) -> Vec<Sample> {
    if workers == 1 {
        return vec![measure(profile, reference)];
    }

    let ready = Barrier::new(2);
    let worker = || {
        ready.wait();
        measure(profile, reference)
    };
    thread::scope(|scope| {
        let first = scope.spawn(worker);
        let second = worker();
        vec![first.join().unwrap(), second]
    })
}

#[cfg(windows)]
fn peak_rss_kib() -> Result<usize, String> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // The pseudo handle for this process stays valid and does not need closing.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(counters.PeakWorkingSetSize / 1024)
}

#[cfg(any(target_os = "android", target_os = "linux"))]
fn peak_rss_kib() -> Result<usize, String> {
    let status = std::fs::read_to_string("/proc/self/status").map_err(|err| err.to_string())?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.strip_suffix("kB"))
        .and_then(|value| value.trim().parse().ok())
        .ok_or("missing /proc/self/status VmHWM in KiB".into())
}

#[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
fn peak_rss_kib() -> Result<usize, String> {
    Err("process peak RSS measurement requires Windows, Android or Linux".into())
}

fn percentile_ms(sorted: &[Duration], percentile: usize) -> f64 {
    let rank = (sorted.len() * percentile).div_ceil(100);
    sorted[rank - 1].as_secs_f64() * 1000.0
}

fn run_matrix_cell(profile: Profile, workers: usize, rounds: usize) -> Result<(), String> {
    let baseline_peak_rss = peak_rss_kib()?;
    let reference = derive_keys(profile)?;
    for _ in 0..WARMUP_ROUNDS {
        if measure_round(profile, workers, &reference)
            .iter()
            .any(|sample| !sample.matches)
        {
            return Err("a warm-up derivation failed or disagreed with the reference".into());
        }
    }

    let mut latency = Vec::with_capacity(rounds * workers);
    let mut batches = Vec::with_capacity(rounds);
    let mut failures = 0;
    for _ in 0..rounds {
        let samples = measure_round(profile, workers, &reference);
        let start = samples.iter().map(|sample| sample.start).min().unwrap();
        let end = samples.iter().map(|sample| sample.end).max().unwrap();
        batches.push(end - start);
        for sample in samples {
            latency.push(sample.end - sample.start);
            failures += usize::from(!sample.matches);
        }
    }
    let peak_rss = peak_rss_kib()?;
    latency.sort_unstable();
    batches.sort_unstable();
    println!(
        "{},{},{},{},{},{workers},{WARMUP_ROUNDS},{rounds},{},{failures},{:.3},{:.3},{:.3},{:.3},{baseline_peak_rss},{peak_rss}",
        env::consts::OS,
        env::consts::ARCH,
        profile.memory_kib,
        profile.iterations,
        profile.lanes,
        latency.len(),
        percentile_ms(&latency, 50),
        percentile_ms(&latency, 95),
        percentile_ms(&batches, 50),
        percentile_ms(&batches, 95),
    );
    if failures != 0 {
        return Err(format!(
            "{failures} derivations failed or disagreed with the reference"
        ));
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--header"] {
        println!("{CSV_HEADER}");
        return Ok(());
    }
    if !(2..=3).contains(&args.len()) {
        return Err(
            "usage: fastdesk-kdf-bench <19-2-1|32-3-1|64-2-1|64-3-2> <1|2> [rounds]".into(),
        );
    }
    let profile = Profile::parse(&args[0])?;
    let workers = match args[1].as_str() {
        "1" => 1,
        "2" => 2,
        _ => return Err("workers must be 1 or 2".into()),
    };
    let rounds = args.get(2).map_or(Ok(40), |rounds| rounds.parse());
    let rounds = rounds
        .ok()
        .filter(|rounds| (1..=10_000).contains(rounds))
        .ok_or("rounds must be an integer between 1 and 10000")?;
    run_matrix_cell(profile, workers, rounds)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
