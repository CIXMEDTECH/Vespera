//! Single background writer that batches high-volume inserts (metric rollups,
//! ping results, traffic counters) into few transactions.

use anyhow::Result;
use sqlx::AnyPool;
use tokio::sync::{mpsc, oneshot};
use vespera_proto::PingResult;

use super::values_placeholders;

#[derive(Debug, Clone, Copy)]
pub struct MetricRow {
    pub node_id: i64,
    pub res: i64,
    pub ts: i64,
    pub cpu: f64,
    pub cpu_max: f64,
    pub mem: i64,
    pub swap: i64,
    pub disk: i64,
    pub net_rx: i64,
    pub net_tx: i64,
    pub load1: f64,
    pub tcp: i64,
    pub udp: i64,
    pub procs: i64,
    pub samples: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct TrafficDelta {
    pub node_id: i64,
    pub day: i64,
    pub rx: i64,
    pub tx: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct Baseline {
    pub node_id: i64,
    pub rx: i64,
    pub tx: i64,
    pub boot: i64,
    pub last_seen: i64,
}

pub enum WriteOp {
    Metrics(Vec<MetricRow>),
    Pings(i64, Vec<PingResult>),
    Traffic(Vec<TrafficDelta>),
    Baselines(Vec<Baseline>),
    /// Resolves once every op queued before it has been committed.
    Barrier(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct Writer {
    tx: mpsc::Sender<WriteOp>,
}

impl Writer {
    pub fn spawn(pool: AnyPool) -> Self {
        let (tx, rx) = mpsc::channel(4096);
        tokio::spawn(run(pool, rx));
        Self { tx }
    }

    pub fn send(&self, op: WriteOp) {
        if let Err(e) = self.tx.try_send(op) {
            tracing::warn!("db writer queue full, dropping batch: {e}");
        }
    }

    pub async fn barrier(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(WriteOp::Barrier(tx)).await.is_ok() {
            let _ = rx.await;
        }
    }
}

async fn run(pool: AnyPool, mut rx: mpsc::Receiver<WriteOp>) {
    let mut ops = Vec::with_capacity(256);
    while rx.recv_many(&mut ops, 256).await > 0 {
        let mut metrics = Vec::new();
        let mut pings = Vec::new();
        let mut traffic = Vec::new();
        let mut baselines = Vec::new();
        let mut barriers = Vec::new();
        for op in ops.drain(..) {
            match op {
                WriteOp::Metrics(v) => metrics.extend(v),
                WriteOp::Pings(node, v) => pings.extend(v.into_iter().map(|p| (node, p))),
                WriteOp::Traffic(v) => traffic.extend(v),
                WriteOp::Baselines(v) => baselines.extend(v),
                WriteOp::Barrier(b) => barriers.push(b),
            }
        }
        if let Err(e) = flush(&pool, &metrics, &pings, &traffic, &baselines).await {
            tracing::error!("db writer flush failed: {e:#}");
        }
        for b in barriers {
            let _ = b.send(());
        }
    }
}

async fn flush(
    pool: &AnyPool,
    metrics: &[MetricRow],
    pings: &[(i64, PingResult)],
    traffic: &[TrafficDelta],
    baselines: &[Baseline],
) -> Result<()> {
    if metrics.is_empty() && pings.is_empty() && traffic.is_empty() && baselines.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;

    for chunk in metrics.chunks(200) {
        let sql = format!(
            "INSERT INTO metrics (node_id, res, ts, cpu, cpu_max, mem, swap, disk, net_rx, net_tx, load1, tcp, udp, procs, samples) \
             VALUES {} ON CONFLICT (node_id, res, ts) DO UPDATE SET cpu=excluded.cpu, cpu_max=excluded.cpu_max, mem=excluded.mem, \
             swap=excluded.swap, disk=excluded.disk, net_rx=excluded.net_rx, net_tx=excluded.net_tx, load1=excluded.load1, \
             tcp=excluded.tcp, udp=excluded.udp, procs=excluded.procs, samples=excluded.samples",
            values_placeholders(chunk.len(), 15)
        );
        let mut q = sqlx::query(&sql);
        for m in chunk {
            q = q
                .bind(m.node_id)
                .bind(m.res)
                .bind(m.ts)
                .bind(m.cpu)
                .bind(m.cpu_max)
                .bind(m.mem)
                .bind(m.swap)
                .bind(m.disk)
                .bind(m.net_rx)
                .bind(m.net_tx)
                .bind(m.load1)
                .bind(m.tcp)
                .bind(m.udp)
                .bind(m.procs)
                .bind(m.samples);
        }
        q.execute(&mut *tx).await?;
    }

    for chunk in pings.chunks(500) {
        let sql = format!(
            "INSERT INTO ping_records (node_id, task_id, ts, rtt_us) VALUES {}",
            values_placeholders(chunk.len(), 4)
        );
        let mut q = sqlx::query(&sql);
        for (node, p) in chunk {
            q = q.bind(*node).bind(p.task_id).bind(p.ts).bind(p.rtt_us.map(|v| v as i64));
        }
        q.execute(&mut *tx).await?;
    }

    for t in traffic {
        sqlx::query(
            "INSERT INTO traffic_daily (node_id, day, rx, tx) VALUES ($1,$2,$3,$4) ON CONFLICT (node_id, day) \
             DO UPDATE SET rx = traffic_daily.rx + excluded.rx, tx = traffic_daily.tx + excluded.tx",
        )
        .bind(t.node_id)
        .bind(t.day)
        .bind(t.rx)
        .bind(t.tx)
        .execute(&mut *tx)
        .await?;
    }

    for b in baselines {
        sqlx::query(
            "UPDATE nodes SET traffic_rx_base=$1, traffic_tx_base=$2, traffic_boot=$3, last_seen=$4 WHERE id=$5",
        )
        .bind(b.rx)
        .bind(b.tx)
        .bind(b.boot)
        .bind(b.last_seen)
        .bind(b.node_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}
