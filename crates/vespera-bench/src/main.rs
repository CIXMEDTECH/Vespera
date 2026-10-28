//! Load generator: opens `--agents` connections with the given tokens (or one
//! token reused, which the panel resolves to a single node) and reports at
//! `--interval` seconds, optionally emitting fake SSH logins.
//!
//! cargo run -p vespera-bench --release -- -e ws://127.0.0.1:25880 --tokens tok1,tok2

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use vespera_proto::*;

#[derive(Parser)]
struct Args {
    /// Panel base URL (ws:// or wss://)
    #[arg(short, long, default_value = "ws://127.0.0.1:25880")]
    endpoint: String,
    /// Comma-separated node tokens; agents cycle through them
    #[arg(long, value_delimiter = ',')]
    tokens: Vec<String>,
    /// Number of simulated agents (defaults to the number of tokens)
    #[arg(long)]
    agents: Option<usize>,
    /// Report interval in seconds
    #[arg(long, default_value_t = 1.0)]
    interval: f64,
    /// Emit a fake SSH login every N seconds per agent (0 = never)
    #[arg(long, default_value_t = 0)]
    ssh_every: u64,
    /// Vary OS names and public IPs per agent and start with non-zero
    /// since-boot traffic counters, for trying out the web UI
    #[arg(long)]
    varied: bool,
}

/// (OS string, public IPv4) pairs used with `--varied`.
const VARIED: &[(&str, &str)] = &[
    ("Debian GNU/Linux 12 (bookworm)", "45.32.0.1"),
    ("Ubuntu 24.04.1 LTS", "133.242.0.1"),
    ("Alpine Linux v3.20", "1.1.1.1"),
    ("Rocky Linux 9.4 (Blue Onyx)", "85.214.0.1"),
    ("Arch Linux", "139.162.0.1"),
    ("CentOS Stream 9", "103.152.0.1"),
    ("Proxmox VE 8.2", "51.15.0.1"),
    ("OpenWrt 23.05.3", "203.80.96.1"),
    ("Fedora Linux 40 (Server Edition)", "8.8.8.8"),
    ("AlmaLinux 9.4", "185.199.108.1"),
];

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Arc::new(Args::parse());
    anyhow::ensure!(!args.tokens.is_empty(), "--tokens is required");
    let n = args.agents.unwrap_or(args.tokens.len());
    let sent = Arc::new(AtomicU64::new(0));
    for i in 0..n {
        let args = args.clone();
        let sent = sent.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = agent(&args, i, &sent).await {
                    eprintln!("agent {i}: {e:#}");
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
    let start = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let s = sent.load(Ordering::Relaxed);
        println!(
            "{:>6.0}s  frames sent: {s}  ({:.0}/s)",
            start.elapsed().as_secs_f64(),
            s as f64 / start.elapsed().as_secs_f64()
        );
    }
}

async fn agent(args: &Args, i: usize, sent: &AtomicU64) -> Result<()> {
    let token = &args.tokens[i % args.tokens.len()];
    let mut req = format!("{}{}", args.endpoint.trim_end_matches('/'), AGENT_WS_PATH).into_client_request()?;
    req.headers_mut().insert("Authorization", format!("Bearer {token}").parse()?);
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await?;
    let send = |m: AgentMsg| Message::Binary(encode(&m).into());
    ws.send(send(AgentMsg::Hello(Hello { proto: PROTO_VERSION, agent_version: "bench".into() }))).await?;
    let mut seq = loop {
        match ws.next().await {
            Some(Ok(Message::Binary(b))) => {
                if let ServerMsg::Welcome(w) = decode::<ServerMsg>(&b)? {
                    break w.ssh_acked_seq;
                }
            }
            Some(Ok(_)) => {}
            _ => anyhow::bail!("closed during handshake"),
        }
    };
    const GIB: u64 = 1 << 30;
    ws.send(send(AgentMsg::BasicInfo(BasicInfo {
        cpu_name: "Bench CPU".into(),
        cpu_cores: 4,
        arch: "x86_64".into(),
        os: if args.varied { VARIED[i % VARIED.len()].0.into() } else { "BenchOS".into() },
        kernel: "6.0".into(),
        virtualization: "kvm".into(),
        mem_total: 8 * GIB,
        swap_total: GIB,
        disk_total: 100 * GIB,
        ipv4: Some(if args.varied { VARIED[i % VARIED.len()].1.into() } else { format!("198.51.100.{}", i % 250 + 1) }),
        ipv6: None,
        boot_time: now_ms() / 1000 - 86400,
    })))
    .await?;
    let mut tick = tokio::time::interval(Duration::from_secs_f64(args.interval));
    let base = if args.varied { (i as u64 + 1) * 37 * GIB } else { 0 };
    let (mut rx_total, mut tx_total) = (base, base / 3);
    let started = Instant::now();
    let mut last_ssh = Instant::now();
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let rx = fastrand::u64(100_000..5_000_000);
                let tx = fastrand::u64(50_000..2_000_000);
                rx_total += rx;
                tx_total += tx;
                ws.send(send(AgentMsg::Report(Report {
                    ts_ms: now_ms(),
                    cpu: fastrand::f32() * 100.0,
                    mem_used: fastrand::u64(GIB..7 * GIB),
                    mem_total: 8 * GIB,
                    swap_used: 0,
                    swap_total: GIB,
                    disk_used: 40 * GIB,
                    disk_total: 100 * GIB,
                    net_rx: rx,
                    net_tx: tx,
                    net_rx_total: rx_total,
                    net_tx_total: tx_total,
                    load1: fastrand::f32() * 4.0,
                    load5: 1.0,
                    load15: 1.0,
                    tcp: fastrand::u32(10..500),
                    udp: 5,
                    procs: 150,
                    uptime: 86400 + started.elapsed().as_secs(),
                }))).await?;
                sent.fetch_add(1, Ordering::Relaxed);
                if args.ssh_every > 0 && last_ssh.elapsed().as_secs() >= args.ssh_every {
                    last_ssh = Instant::now();
                    seq += 1;
                    ws.send(send(AgentMsg::SshEvents(vec![SshEvent {
                        seq,
                        ts: (now_ms() / 1000) as i64,
                        user: "root".into(),
                        ip: "203.0.113.7".into(),
                        port: 50000,
                        method: "publickey".into(),
                        key_fp: Some("SHA256:bench".into()),
                    }]))).await?;
                }
            }
            msg = ws.next() => match msg {
                Some(Ok(_)) => {}
                _ => anyhow::bail!("closed"),
            }
        }
    }
}
