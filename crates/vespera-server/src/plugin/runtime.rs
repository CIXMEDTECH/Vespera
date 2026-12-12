//! One plugin's JavaScript VM, on a thread of its own. This is the only file that
//! knows the engine (QuickJS): everything a plugin can do goes through a handful of
//! native functions here and the `prelude.js` built on them, and every host call is
//! a named JSON operation answered by [`super::host`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

use rquickjs::{CatchResultExt, Context, Ctx, Exception, Function, Runtime};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::PluginCtx;
use crate::state::St;

const PRELUDE: &str = include_str!("prelude.js");
/// Jobs a plugin can have waiting; events past it are dropped, requests refused.
const QUEUE: usize = 256;
/// Host calls a plugin can have in flight.
const MAX_PENDING_OPS: usize = 64;
/// How long one host call may take.
const OP_TIMEOUT: Duration = Duration::from_secs(30);
/// Runs over the time limit in a row before a plugin is turned off.
const STRIKES: u32 = 3;
const STACK: usize = 1 << 20;

pub enum Job {
    Event {
        name: String,
        payload: Value,
    },
    Http {
        req: Value,
        reply: oneshot::Sender<Value>,
    },
    /// The next picture of a stream a route answered with: `{svg}` or `{error}`.
    Frame {
        stream: u64,
        reply: oneshot::Sender<Value>,
    },
    /// Nobody watches the stream any more; the plugin can let go of it.
    CloseStream(u64),
    Resolve {
        id: u64,
        result: Result<Value, String>,
    },
    Stop,
}

pub struct Limits {
    pub memory: usize,
    pub timeout: Duration,
}

/// A running plugin, as the rest of the panel sees it.
pub struct Handle {
    tx: SyncSender<Job>,
    thread: parking_lot::Mutex<Option<std::thread::JoinHandle<()>>>,
    abort: Arc<AtomicBool>,
    /// Events dropped because the plugin was not keeping up.
    pub dropped: AtomicU64,
    /// Bytes the VM holds, as of its last turn.
    pub memory: Arc<AtomicU64>,
}

impl Handle {
    /// Queue an event; a plugin that is behind loses it.
    pub fn event(&self, name: &str, payload: &Value) {
        if self.tx.try_send(Job::Event { name: name.to_string(), payload: payload.clone() }).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Hand a request to the plugin; `None` when it has too much waiting already.
    pub fn http(&self, req: Value) -> Option<oneshot::Receiver<Value>> {
        let (reply, rx) = oneshot::channel();
        match self.tx.try_send(Job::Http { req, reply }) {
            Ok(()) => Some(rx),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => None,
        }
    }

    /// Ask for the next picture of a stream; `None` when the plugin is swamped.
    pub fn frame(&self, stream: u64) -> Option<oneshot::Receiver<Value>> {
        let (reply, rx) = oneshot::channel();
        self.tx.try_send(Job::Frame { stream, reply }).ok().map(|()| rx)
    }

    pub fn close_stream(&self, stream: u64) {
        let _ = self.tx.try_send(Job::CloseStream(stream));
    }

    pub fn queued_dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Stop the VM, interrupting whatever it is running, and wait for its thread.
    pub async fn stop(&self) {
        self.abort.store(true, Ordering::Relaxed);
        let _ = self.tx.try_send(Job::Stop);
        let thread = self.thread.lock().take();
        if let Some(t) = thread {
            let join = tokio::task::spawn_blocking(move || t.join());
            // A thread stuck in a host function cannot be killed; it is left behind.
            let _ = tokio::time::timeout(Duration::from_secs(3), join).await;
        }
    }
}

/// The server's local time, for cron and for `vespera.time.now()`.
fn local_time() -> String {
    use chrono::{Datelike, Timelike};
    let t = chrono::Local::now();
    json!({
        "ts": t.timestamp(),
        "year": t.year(), "month": t.month(), "day": t.day(),
        "hour": t.hour(), "minute": t.minute(), "second": t.second(),
        // 1 = Monday ... 7 = Sunday
        "weekday": t.weekday().number_from_monday(),
        "date": t.format("%Y-%m-%d").to_string(),
        "offset_min": t.offset().local_minus_utc() / 60,
    })
    .to_string()
}

/// What the native functions share on the plugin's thread.
#[derive(Default)]
struct Local {
    next_id: u64,
    ops: usize,
    http: HashMap<u64, oneshot::Sender<Value>>,
}

/// Start a plugin. Resolves `ready` once its script has run (or failed to).
pub fn start(
    st: St,
    plugin: Arc<PluginCtx>,
    script: String,
    limits: Limits,
    ready: oneshot::Sender<Result<(), String>>,
) -> std::io::Result<Handle> {
    let (tx, rx) = sync_channel::<Job>(QUEUE);
    let abort = Arc::new(AtomicBool::new(false));
    let memory = Arc::new(AtomicU64::new(0));
    let tokio = tokio::runtime::Handle::current();
    let thread = {
        let (tx, abort, memory) = (tx.clone(), abort.clone(), memory.clone());
        std::thread::Builder::new().name(format!("plugin-{}", plugin.id)).stack_size(4 << 20).spawn(move || {
            let id = plugin.id.clone();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(&st, &plugin, &script, &limits, &tokio, tx, rx, &abort, &memory, ready)
            }));
            let failure = match outcome {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(_) => Some("the plugin's VM crashed".to_string()),
            };
            // Stopped on purpose: nothing to report.
            if let Some(error) = failure.filter(|_| !abort.load(Ordering::Relaxed)) {
                plugin.log("error", &error);
                let st = st.clone();
                tokio.spawn(async move { st.plugins.failed(&st, &id, &error).await });
            }
        })?
    };
    Ok(Handle { tx, thread: parking_lot::Mutex::new(Some(thread)), abort, dropped: AtomicU64::new(0), memory })
}

#[allow(clippy::too_many_arguments)]
fn run(
    st: &St,
    plugin: &Arc<PluginCtx>,
    script: &str,
    limits: &Limits,
    tokio: &tokio::runtime::Handle,
    tx: SyncSender<Job>,
    rx: std::sync::mpsc::Receiver<Job>,
    abort: &Arc<AtomicBool>,
    memory: &Arc<AtomicU64>,
    ready: oneshot::Sender<Result<(), String>>,
) -> Result<(), String> {
    let fail = |e: rquickjs::Error| format!("cannot start the VM: {e}");
    let rt = Runtime::new().map_err(fail)?;
    rt.set_memory_limit(limits.memory);
    rt.set_max_stack_size(STACK);
    // Milliseconds since `epoch` after which the running script is interrupted; 0 for never.
    let epoch = Instant::now();
    let deadline = Arc::new(AtomicU64::new(0));
    {
        let (deadline, abort) = (deadline.clone(), abort.clone());
        rt.set_interrupt_handler(Some(Box::new(move || {
            let d = deadline.load(Ordering::Relaxed);
            abort.load(Ordering::Relaxed) || (d != 0 && epoch.elapsed().as_millis() as u64 > d)
        })));
    }
    let ctx = Context::full(&rt).map_err(fail)?;
    let local = Rc::new(RefCell::new(Local::default()));

    let installed = ctx.with(|js| -> rquickjs::Result<()> {
        let g = js.globals();
        g.set("__plugin", json!({"id": plugin.id, "version": plugin.manifest.version}).to_string())?;
        let p = plugin.clone();
        g.set("__log", Function::new(js.clone(), move |level: String, msg: String| p.log(&level, &msg))?)?;
        g.set("__time", Function::new(js.clone(), local_time)?)?;

        let (l, p, st, tokio, tx) = (local.clone(), plugin.clone(), st.clone(), tokio.clone(), tx.clone());
        let op = move |js: Ctx<'_>, name: String, args: String| -> rquickjs::Result<f64> {
            let id = {
                let mut l = l.borrow_mut();
                if l.ops >= MAX_PENDING_OPS {
                    return Err(Exception::throw_message(&js, "too many host calls in flight"));
                }
                l.ops += 1;
                l.next_id += 1;
                l.next_id
            };
            let (p, st, tx) = (p.clone(), st.clone(), tx.clone());
            tokio.spawn(async move {
                let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
                let result = match tokio::time::timeout(OP_TIMEOUT, super::host::call(&st, &p, &name, args)).await {
                    Ok(r) => r,
                    Err(_) => Err(format!("{name} timed out")),
                };
                // The queue is only ever full when the plugin is stuck; its promise then never settles.
                let _ = tx.try_send(Job::Resolve { id, result });
            });
            Ok(id as f64)
        };
        g.set("__op", Function::new(js.clone(), op)?)?;

        let l = local.clone();
        let reply = move |rid: f64, body: String| {
            if let Some(tx) = l.borrow_mut().http.remove(&(rid as u64)) {
                let _ = tx.send(serde_json::from_str(&body).unwrap_or(Value::Null));
            }
        };
        g.set("__reply", Function::new(js.clone(), reply)?)?;
        Ok(())
    });
    installed.map_err(fail)?;

    // Run `f` inside the VM under the time limit, then everything it queued (promise
    // reactions). Returns whether the limit was hit.
    let limit_ms = limits.timeout.as_millis() as u64;
    let enter = |what: &str, f: &dyn Fn(&Ctx<'_>) -> rquickjs::Result<()>| -> (bool, Option<String>) {
        let started = epoch.elapsed().as_millis() as u64;
        deadline.store(started + limit_ms, Ordering::Relaxed);
        let mut error = ctx.with(|js| f(&js).catch(&js).err().map(|e| e.to_string()));
        while rt.is_job_pending() {
            if let Err(e) = rt.execute_pending_job() {
                error.get_or_insert_with(|| format!("{e:?}"));
                break;
            }
        }
        deadline.store(0, Ordering::Relaxed);
        memory.store(rt.memory_usage().memory_used_size as u64, Ordering::Relaxed);
        let late = epoch.elapsed().as_millis() as u64 - started >= limit_ms;
        if let Some(e) = &error {
            plugin.log(
                "error",
                &if late { format!("{what}: ran over the {limit_ms} ms limit") } else { format!("{what}: {e}") },
            );
        }
        (late, error)
    };

    let (_, error) = enter("prelude", &|js| js.eval::<(), _>(PRELUDE));
    if let Some(e) = error {
        let _ = ready.send(Err(format!("prelude: {e}")));
        return Ok(());
    }
    let (late, error) = enter("load", &|js| js.eval::<(), _>(script));
    if let Some(e) = error {
        let e = if late { format!("the script ran over the {limit_ms} ms limit while loading") } else { e };
        let _ = ready.send(Err(e));
        return Ok(());
    }
    let _ = ready.send(Ok(()));

    let call = |name: &'static str, a: String, b: String| {
        enter(name, &move |js| {
            let f: Function = js.globals().get(name)?;
            f.call::<_, ()>((a.clone(), b.clone()))
        })
    };
    let mut strikes = 0;
    let mut wait = 0u64;
    loop {
        if abort.load(Ordering::Relaxed) {
            return Ok(());
        }
        let late = match rx.recv_timeout(Duration::from_millis(wait.clamp(1, 1000))) {
            Ok(Job::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => false,
            Ok(Job::Event { name, payload }) => {
                call("__dispatch", "event".into(), json!({"name": name, "payload": payload}).to_string()).0
            }
            Ok(Job::Http { mut req, reply }) => {
                let rid = {
                    let mut l = local.borrow_mut();
                    // Requests whose caller gave up are of no use to anyone.
                    l.http.retain(|_, tx| !tx.is_closed());
                    l.next_id += 1;
                    let rid = l.next_id;
                    l.http.insert(rid, reply);
                    rid
                };
                req["rid"] = json!(rid);
                call("__dispatch", "http".into(), req.to_string()).0
            }
            Ok(Job::Frame { stream, reply }) => {
                let rid = {
                    let mut l = local.borrow_mut();
                    l.http.retain(|_, tx| !tx.is_closed());
                    l.next_id += 1;
                    let rid = l.next_id;
                    l.http.insert(rid, reply);
                    rid
                };
                call("__dispatch", "frame".into(), json!({"rid": rid, "stream": stream}).to_string()).0
            }
            Ok(Job::CloseStream(stream)) => call("__dispatch", "close".into(), json!({"stream": stream}).to_string()).0,
            Ok(Job::Resolve { id, result }) => {
                let mut l = local.borrow_mut();
                l.ops = l.ops.saturating_sub(1);
                drop(l);
                let (ok, body) = match result {
                    Ok(Value::Null) => (true, String::new()),
                    Ok(v) => (true, v.to_string()),
                    Err(e) => (false, e),
                };
                enter("__resolve", &move |js| {
                    let f: Function = js.globals().get("__resolve")?;
                    f.call::<_, ()>((id as f64, ok, body.clone()))
                })
                .0
            }
        };
        // Timers and cron, and how long until the next one.
        let next = std::cell::Cell::new(1000u64);
        let (tick_late, _) = enter("__tick", &|js| {
            let f: Function = js.globals().get("__tick")?;
            next.set(f.call::<_, f64>(())?.max(1.0) as u64);
            Ok(())
        });
        wait = next.get();
        strikes = if late || tick_late { strikes + 1 } else { 0 };
        if strikes >= STRIKES {
            return Err(format!("turned off: it ran over the {limit_ms} ms limit {STRIKES} times in a row"));
        }
    }
}
