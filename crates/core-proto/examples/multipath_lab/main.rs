mod model;
mod network;
mod transport;

use std::fs::File;
use std::io::{self, BufWriter, Write};

use model::{Crossing, Metrics, Strategy};
use network::{Scenario, FPS};

const SEED: u64 = 0x5f41_57de_5c0d_e202;
const DEFAULT_SECONDS: u64 = 12;

struct Config {
    csv: Option<String>,
    seconds: u64,
    seed: u64,
}

impl Config {
    fn parse() -> Result<Option<Self>, String> {
        let mut config = Self {
            csv: None,
            seconds: DEFAULT_SECONDS,
            seed: SEED,
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--help" | "-h" => return Ok(None),
                "--csv" => config.csv = Some(args.next().ok_or("--csv needs a file path")?),
                "--seconds" => {
                    config.seconds = args
                        .next()
                        .ok_or("--seconds needs a value")?
                        .parse()
                        .map_err(|_| "--seconds needs an integer")?;
                    if !(1..=60).contains(&config.seconds) {
                        return Err("--seconds must be within 1..=60".into());
                    }
                }
                "--seed" => {
                    config.seed = args
                        .next()
                        .ok_or("--seed needs a value")?
                        .parse()
                        .map_err(|_| "--seed needs a decimal u64")?;
                }
                _ => return Err(format!("unknown argument {flag} (see --help)")),
            }
        }
        Ok(Some(config))
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let Some(config) = Config::parse()? else {
        println!("multipath_lab [--csv PATH] [--seconds 1..=60] [--seed U64]");
        println!("Runs local iroh verification and replay, then writes the virtual matrix CSV to PATH or stdout.");
        return Ok(());
    };
    transport::verify_paths().await?;
    replay(config.seed).await?;
    let output: Box<dyn Write> = match config.csv {
        Some(path) => Box::new(File::create(&path).map_err(|e| format!("{path}: {e}"))?),
        None => Box::new(io::stdout().lock()),
    };
    let mut writer = BufWriter::new(output);
    matrix(&mut writer, config.seconds, config.seed).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    Ok(())
}

async fn replay(seed: u64) -> Result<(), String> {
    // Same scenario axes as the matrix, shortened to make actual datagram replay
    // practical. The receiver consumes returned QUIC payloads after virtual
    // impairment, including reverse input and recovery traffic.
    let scenario = Scenario {
        loss_ppm: 20_000,
        delta_ms: 10,
        blackhole: true,
        frames: 44,
        seed,
    };
    let strategy = Strategy::S3;
    let (expected, crossing) = model::run(scenario, strategy, Crossing::Record(Default::default()));
    let Crossing::Record([primary_tx, primary_rx, secondary_tx, secondary_rx]) = crossing else {
        unreachable!();
    };
    let counts = [
        primary_tx.len(),
        primary_rx.len(),
        secondary_tx.len(),
        secondary_rx.len(),
    ];
    if counts.contains(&0) {
        return Err(format!(
            "loopback replay did not exercise all lanes: {counts:?}"
        ));
    }
    let paths = transport::PathPair::open().await?;
    let (primary, secondary) = tokio::try_join!(
        async {
            let tx = paths.transfer(0, false, primary_tx).await?;
            let rx = paths.transfer(0, true, primary_rx).await?;
            Ok::<_, String>([tx.into(), rx.into()])
        },
        async {
            let tx = paths.transfer(1, false, secondary_tx).await?;
            let rx = paths.transfer(1, true, secondary_rx).await?;
            Ok::<_, String>([tx.into(), rx.into()])
        },
    )?;
    let [primary_tx, primary_rx] = primary;
    let [secondary_tx, secondary_rx] = secondary;
    let (actual, _) = model::run(
        scenario,
        strategy,
        Crossing::Replay([primary_tx, primary_rx, secondary_tx, secondary_rx]),
    );
    if actual != expected {
        return Err("loopback replay changed virtual experiment metrics".into());
    }
    eprintln!(
        "iroh wire replay S3, 2% GE, 10 ms separation, primary blackhole: path packets {counts:?} (forward/reverse per path), decoded {}/{} frames",
        actual.video_latency_us.len(), scenario.frames
    );
    Ok(())
}

fn matrix(writer: &mut impl Write, seconds: u64, seed: u64) -> io::Result<()> {
    writeln!(writer, concat!(
        "seed,duration_s,ge_loss_ppm,secondary_delta_ms,primary_blackhole,strategy,frames,",
        "complete_frames,delivered_frames,effective_coverage_pct,p50_ms,p95_ms,p99_ms,",
        "primary_video_sent,primary_video_lost,primary_loss_ppm,data_shards,missing_data_shards,effective_loss_ppm,",
        "fec_frames,stalls,stall_ms,idr_requests,forced_idrs,idr_recoveries,forced_idr_recoveries,",
        "nack_requests,retransmitted_shards,primary_bytes,secondary_bytes,total_bytes,byte_ratio_vs_s0,",
        "secondary_peak_100ms_mbps,dynamic_secondary_bytes,capped_secondary_bytes,protection_windows,protected_frames,",
        "audio_sent,audio_delivered,input_sent,input_delivered,primary_packets,primary_dropped,secondary_packets,secondary_dropped"
    ))?;
    for loss_ppm in [5_000, 20_000, 50_000] {
        for delta_ms in [0, 10, 25, 50] {
            for blackhole in [false, true] {
                let scenario = Scenario {
                    loss_ppm,
                    delta_ms,
                    blackhole,
                    frames: (seconds * FPS) as usize,
                    seed,
                };
                let mut baseline_bytes = 1;
                for strategy in Strategy::ALL {
                    let (metrics, _) = model::run(scenario, strategy, Crossing::Virtual);
                    if strategy == Strategy::S0 {
                        baseline_bytes = metrics.total_bytes();
                    }
                    write_row(writer, scenario, strategy, &metrics, baseline_bytes)?;
                }
            }
        }
    }
    Ok(())
}

fn write_row(
    writer: &mut impl Write,
    scenario: Scenario,
    strategy: Strategy,
    m: &Metrics,
    baseline: u64,
) -> io::Result<()> {
    let pct = m.video_latency_us.len() as f64 * 100.0 / scenario.frames as f64;
    let latency = |p| m.p_ms(p).map_or_else(String::new, |ms| format!("{ms:.3}"));
    let ppm = |lost, sent: u64| lost * 1_000_000 / sent.max(1);
    write!(
        writer,
        "{},{},{},{},{},{strategy:?},{},{},{},{pct:.6},{},{},{},",
        scenario.seed,
        scenario.frames as u64 / FPS,
        scenario.loss_ppm,
        scenario.delta_ms,
        scenario.blackhole,
        scenario.frames,
        m.assembled_frames,
        m.video_latency_us.len(),
        latency(50),
        latency(95),
        latency(99),
    )?;
    write!(
        writer,
        "{},{},{},{},{},{},{},{},{:.3},{},{},{},{},{},{},",
        m.primary_video_sent,
        m.primary_video_lost,
        ppm(m.primary_video_lost, m.primary_video_sent),
        m.data_shards,
        m.missing_data_shards,
        ppm(m.missing_data_shards, m.data_shards),
        m.fec_frames,
        m.stalls,
        m.stall_us as f64 / 1000.0,
        m.idr_requests,
        m.forced_idrs,
        m.idr_recoveries,
        m.forced_idr_recoveries,
        m.nack_requests,
        m.retransmitted_shards,
    )?;
    writeln!(
        writer,
        "{},{},{},{:.6},{:.6},{},{},{},{},{},{},{},{},{},{},{},{}",
        m.channel_bytes[0],
        m.channel_bytes[1],
        m.total_bytes(),
        m.total_bytes() as f64 / baseline as f64,
        m.secondary_peak_mbps,
        m.dynamic_secondary_bytes,
        m.capped_secondary_bytes,
        m.protection_windows,
        m.protected_frames,
        m.audio_sent,
        m.audio_delivered,
        m.input_sent,
        m.input_delivered,
        m.channel_sent[0],
        m.channel_lost[0],
        m.channel_sent[1],
        m.channel_lost[1],
    )
}
