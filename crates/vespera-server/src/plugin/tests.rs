use std::io::{Cursor, Write};

use super::*;

fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(content.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn manifest(extra: &str) -> String {
    format!(r#"{{"id":"demo","name":{{"zh":"演示","en":"Demo"}},"version":"1.0.0"{extra}}}"#)
}

fn parse(extra: &str, files: &[(&str, &str)]) -> Result<Manifest> {
    let m = manifest(extra);
    let mut entries = vec![(MANIFEST, m.as_str())];
    entries.extend_from_slice(files);
    parse_zip(&make_zip(&entries)).map(|(m, _)| m)
}

#[test]
fn accepts_a_plain_plugin_and_fills_defaults() {
    let m = parse("", &[("main.js", "")]).unwrap();
    assert_eq!(m.entry, "main.js");
    assert_eq!((m.limits.memory_mb, m.limits.timeout_ms), (DEFAULT_MEMORY_MB, DEFAULT_TIMEOUT_MS));
    assert!(m.permissions.is_empty());

    let wrapped = make_zip(&[("demo-1.0/vespera-plugin.json", &manifest("")), ("demo-1.0/main.js", "")]);
    assert!(parse_zip(&wrapped).is_ok(), "one top-level folder is fine");

    let m = parse(r#","limits":{"memory_mb":99999,"timeout_ms":1}"#, &[("main.js", "")]).unwrap();
    assert_eq!((m.limits.memory_mb, m.limits.timeout_ms), (MAX_MEMORY_MB, 100));
}

#[test]
fn rejects_what_it_cannot_run_safely() {
    let main = [("main.js", "")];
    assert!(parse_zip(b"not a zip").is_err());
    assert!(parse("", &[]).is_err(), "no script");
    assert!(parse(r#","entry":"other.js""#, &main).is_err(), "named script missing");
    assert!(parse(r#","permissions":["root"]"#, &main).is_err(), "unknown permission");
    assert!(parse(r#","http":["example.com"]"#, &main).is_err(), "hosts without the permission");
    assert!(parse(r#","permissions":["http"],"http":["exa mple.com"]"#, &main).is_err());
    assert!(parse(r#","public_routes":["/hook"]"#, &main).is_err(), "public routes without the permission");
    assert!(parse(r#","pages":[{"file":"index.html","title":"x"}]"#, &[("main.js", ""), ("index.html", "")]).is_err());
    assert!(parse(r#","pages":[{"file":"ui/a.html","title":"x"}]"#, &main).is_err(), "page missing");
    assert!(parse(r#","vespera":">=99.0.0""#, &main).is_err(), "needs a newer panel");
    assert!(parse(r#","vespera":">=0.1.0-beta.1""#, &main).is_ok());
    for id in ["", "Demo", "a/b", "-x", "../x"] {
        let bad = format!(r#"{{"id":"{id}","name":"x"}}"#);
        assert!(parse_zip(&make_zip(&[(MANIFEST, &bad), ("main.js", "")])).is_err(), "{id}");
    }
    let slip = make_zip(&[(MANIFEST, &manifest("")), ("main.js", ""), ("../evil.sh", "rm")]);
    assert!(parse_zip(&slip).unwrap_err().to_string().contains("unsafe path"));
}

#[test]
fn pages_bring_routes_with_them() {
    let m = parse(r#","pages":[{"file":"ui/index.html","title":"Page"}]"#, &[("main.js", ""), ("ui/index.html", "")])
        .unwrap();
    assert!(m.allows("routes"));
}

#[test]
fn approval_follows_what_is_asked_for() {
    let files = [("main.js", "")];
    let a = parse(r#","permissions":["nodes","notify"]"#, &files).unwrap();
    // Neither the order of permissions nor anything else about the plugin matters.
    let same = parse(r#","permissions":["notify","nodes"],"description":"new","author":"x""#, &files).unwrap();
    assert_eq!(a.approval_hash(), same.approval_hash());
    let more = parse(r#","permissions":["nodes","notify","http"],"http":["example.com"]"#, &files).unwrap();
    assert_ne!(a.approval_hash(), more.approval_hash());
    let other_host = parse(r#","permissions":["nodes","notify","http"],"http":["example.org"]"#, &files).unwrap();
    assert_ne!(more.approval_hash(), other_host.approval_hash());
}

#[test]
fn public_routes() {
    let m =
        parse(r#","permissions":["routes","routes:public"],"public_routes":["/hook","/open/*"]"#, &[("main.js", "")])
            .unwrap();
    assert!(m.is_public_route("/hook"));
    assert!(m.is_public_route("/open") && m.is_public_route("/open/a/b"));
    assert!(!m.is_public_route("/hook/x") && !m.is_public_route("/opening") && !m.is_public_route("/send"));
}

#[test]
fn configuration_defaults() {
    let items: Vec<ConfigItem> = serde_json::from_str(
        r#"[{"type":"title","name":"General"},
            {"key":"greeting","type":"string","name":"Greeting","default":"hi"},
            {"key":"to","type":"channels","name":"Send to"},
            {"key":"about","type":"nodes","name":"Nodes"},
            {"key":"reports","type":"list","name":"Reports","fields":[{"key":"hour","type":"number","name":"Hour","default":9}]}]"#,
    )
    .unwrap();
    let cfg = merged_config(&items, &serde_json::Map::new());
    assert_eq!(cfg, json!({"greeting": "hi", "to": [], "about": {"all_nodes": true, "node_ids": []}, "reports": []}));
    let stored = json!({"greeting": "yo", "reports": [{"hour": 8}], "gone": 1});
    let cfg = merged_config(&items, stored.as_object().unwrap());
    assert_eq!(cfg["greeting"], "yo");
    assert_eq!(cfg["reports"][0]["hour"], 8);
    assert!(cfg.get("gone").is_none(), "only what the manifest declares");
}

#[test]
fn logs_keep_the_latest() {
    let log = LogBuf::default();
    for i in 0..3000 {
        log.push("info", &format!("line {i} {}", "x".repeat(40)));
    }
    let lines = log.lines();
    assert!(lines.iter().map(String::len).sum::<usize>() <= LOG_BYTES);
    assert!(lines.last().unwrap().contains("line 2999"));
    assert!(!lines[0].contains("line 0 "));
}

/// The traffic report plugin's own logic, run in the engine it ships on. The
/// script's top-level functions are globals; `vespera` is a stand-in.
fn traffic_report_vm() -> (rquickjs::Runtime, rquickjs::Context) {
    plugin_vm(TRAFFIC_REPORT)
}

/// A built-in plugin's script loaded with a stand-in for `vespera`.
fn plugin_vm(plugin: &str) -> (rquickjs::Runtime, rquickjs::Context) {
    let (_, files) = BUILTIN.iter().find(|(id, _)| *id == plugin).unwrap();
    let script = std::str::from_utf8(files.iter().find(|(n, _)| *n == "main.js").unwrap().1).unwrap();
    let rt = rquickjs::Runtime::new().unwrap();
    let ctx = rquickjs::Context::full(&rt).unwrap();
    ctx.with(|js| {
        js.eval::<(), _>(
            "globalThis.setTimeout = () => 0;
             globalThis.require = () => ({
                 cron() {}, route() {}, on() {}, log: { info() {}, warn() {} }, plugin: { id: 'x' },
                 time: { now: () => ({ ts: 1795000000, year: 2026, month: 11, day: 16, hour: 9, minute: 5, offset_min: 480 }) },
             });",
        )
        .unwrap();
        js.eval::<(), _>(script).unwrap();
    });
    (rt, ctx)
}

#[test]
fn built_in_plugins_are_valid() {
    for (id, files) in BUILTIN {
        let raw = files.iter().find(|(n, _)| *n == MANIFEST).unwrap().1;
        let mut m: Manifest = serde_json::from_slice(raw).unwrap();
        m.validate(&|path| files.iter().any(|(n, _)| *n == path)).unwrap();
        assert_eq!(&m.id, id);
    }
}

#[test]
fn traffic_report_periods() {
    let (_rt, ctx) = traffic_report_vm();
    let eval = |code: &str| ctx.with(|js| js.eval::<String, _>(code.to_string()).unwrap());
    // (from, to, label) of the period a report sent on a day covers; "none" when none is due.
    let due = |kind: &str, (y, m, d): (i32, u32, u32), weekly_on: u32| {
        eval(&format!(
            "(() => {{ const p = duePeriod('{kind}', day({y}, {m}, {d}), {weekly_on}); \
             return p ? [key(p.from), key(p.to), p.label].join(' ') : 'none'; }})()"
        ))
    };
    // 2026-10-19 is a Monday.
    assert_eq!(due("daily", (2026, 10, 19), 1), "20261018 20261018 2026-10-18");
    assert_eq!(due("weekly", (2026, 10, 19), 1), "20261012 20261018 2026-10-12 ~ 2026-10-18");
    assert_eq!(due("weekly", (2026, 10, 20), 1), "none");
    // Weekly on Fridays.
    assert_eq!(due("weekly", (2026, 10, 23), 5), "20261016 20261022 2026-10-16 ~ 2026-10-22");
    assert_eq!(due("monthly", (2026, 3, 1), 1), "20260201 20260228 2026-02");
    assert_eq!(due("monthly", (2026, 3, 2), 1), "none");
    assert_eq!(due("monthly", (2026, 1, 1), 1), "20251201 20251231 2025-12");
    // A leap year, and a day after a month's end.
    assert_eq!(due("monthly", (2028, 3, 1), 1), "20280201 20280229 2028-02");
    assert_eq!(due("daily", (2026, 3, 1), 1), "20260228 20260228 2026-02-28");
    // Asked for by hand mid-month: the month before.
    assert_eq!(
        eval("(() => { const p = lastPeriod('monthly', day(2026, 3, 17)); return key(p.from) + ' ' + key(p.to); })()"),
        "20260201 20260228"
    );
    assert_eq!(eval("String(key(lastPeriod('weekly', day(2026, 10, 21)).from))"), "20261014");
    assert_eq!(eval("String(lastPeriod('yearly', day(2026, 10, 21)))"), "null");
}

#[test]
fn traffic_report_body() {
    let (_rt, ctx) = traffic_report_vm();
    let eval = |code: &str| ctx.with(|js| js.eval::<String, _>(code.to_string()).unwrap());
    let gib = 1u64 << 30;
    let out = eval(&format!(
        "(() => {{ const l = lines([{{name:'a', rx:{gib}, tx:0}}, {{name:'b', rx:{}, tx:{gib}}}]); \
         return [l.text.split('\\n')[0], l.rx, l.tx].join('|'); }})()",
        2 * gib
    ));
    assert_eq!(out, format!("b：↑ 1.00 GiB  ↓ 2.00 GiB  共 3.00 GiB|{}|{gib}", 3 * gib));
    assert!(
        eval("lines(Array.from({length: 35}, (_, i) => ({name: 'n' + i, rx: i, tx: 0}))).text").ends_with("其余 5 台")
    );
    assert_eq!(eval("lines([]).text"), "（无数据）");
    assert_eq!(eval("[bytes(0), bytes(1023), bytes(1536), bytes(-5)].join(',')"), "0 B,1023 B,1.50 KiB,-5 B");
    // With "all nodes" the list names the ones left out.
    assert_eq!(
        eval(
            "[selected({all_nodes: true, node_ids: [2]}, 1), selected({all_nodes: true, node_ids: [2]}, 2), \
               selected({all_nodes: false, node_ids: [2]}, 2), selected({all_nodes: false, node_ids: [2]}, 1), \
               selected(undefined, 9)].join(',')"
        ),
        "true,false,true,false,true"
    );
}

#[test]
fn rules_become_reports() {
    let rule = models::RuleRow {
        id: 7,
        name: "每日流量".into(),
        kind: "traffic_report".into(),
        params: r#"{"daily":true,"weekly":true,"hour":8,"weekday":5,"template":"{lines}"}"#.into(),
        all_nodes: 0,
        node_ids: "[1,2]".into(),
        channel_ids: "[3]".into(),
        cooldown_s: 0,
        enabled: 1,
    };
    let r = report_from_rule(&rule);
    assert_eq!(
        r,
        json!({
            "id": "7", "name": "每日流量", "enabled": true, "daily": true, "weekly": true, "monthly": true,
            "hour": 8, "weekday": "5", "channels": [3], "nodes": {"all_nodes": false, "node_ids": [1, 2]},
            "template": "{lines}",
        })
    );
    // A rule saved with nothing set keeps the old defaults.
    let bare = models::RuleRow {
        id: 1,
        params: "{}".into(),
        all_nodes: 1,
        node_ids: "[]".into(),
        channel_ids: "[]".into(),
        ..Default::default()
    };
    let r = report_from_rule(&bare);
    assert_eq!(
        (r["daily"].clone(), r["weekly"].clone(), r["monthly"].clone(), r["hour"].clone()),
        (json!(true), json!(false), json!(true), json!(9))
    );
}

/// The metadata store is always SQLite.
#[tokio::test]
async fn traffic_reports_move_once_with_their_markers() {
    use crate::db::models::RuleEdit;
    let dir = std::env::temp_dir().join(format!("vespera-plugin-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = crate::db::Db::connect_meta(&format!("sqlite://{}/vespera.db?mode=rwc", dir.display())).await.unwrap();
    let pool = &db.pool;
    let report = RuleEdit {
        name: "Weekly".into(),
        kind: "traffic_report".into(),
        params: json!({"daily": false, "weekly": true, "monthly": true, "hour": 7, "weekday": 3}),
        all_nodes: true,
        channel_ids: vec![2],
        enabled: true,
        ..Default::default()
    };
    let id = models::rule_insert(pool, &report).await.unwrap();
    let other = RuleEdit {
        name: "Offline".into(),
        kind: "offline".into(),
        all_nodes: true,
        enabled: true,
        ..Default::default()
    };
    models::rule_insert(pool, &other).await.unwrap();
    models::setting_set(pool, &format!("report_marker:{id}:weekly"), "20261104").await.unwrap();
    models::setting_set(pool, &format!("report_marker:{id}:monthly"), "20261001").await.unwrap();

    migrate_traffic_reports(&db).await.unwrap();

    let rules = models::rules_all(pool).await.unwrap();
    assert!(!rules.iter().any(|r| r.kind == "traffic_report"));
    assert!(rules.iter().any(|r| r.kind == "offline"), "other rules stay");
    let left = rules.len();
    let row = models::plugin_get(pool, TRAFFIC_REPORT).await.unwrap().unwrap();
    assert_eq!((row.enabled, row.builtin), (1, 1));
    let cfg: Value = serde_json::from_str(&row.config).unwrap();
    let r = &cfg["reports"][0];
    assert_eq!(cfg["reports"].as_array().unwrap().len(), 1);
    assert_eq!(r["id"], id.to_string());
    assert_eq!(
        (r["name"].as_str(), r["weekly"].as_bool(), r["daily"].as_bool()),
        (Some("Weekly"), Some(true), Some(false))
    );
    assert_eq!((r["hour"].clone(), r["weekday"].clone(), r["channels"].clone()), (json!(7), json!("3"), json!([2])));
    // What was sent stays sent: the plugin reads these as JSON strings.
    let weekly = models::plugin_kv_get(pool, TRAFFIC_REPORT, &format!("marker:{id}:weekly")).await.unwrap();
    assert_eq!(weekly.as_deref(), Some("\"20261104\""));
    assert_eq!(models::plugin_kv_count(pool, TRAFFIC_REPORT).await.unwrap(), 2);
    let settings = models::settings_all(pool).await.unwrap();
    assert!(!settings.keys().any(|k| k.starts_with("report_marker:")));
    let legacy: Value = serde_json::from_str(&settings[LEGACY_KEY]).unwrap();
    assert_eq!(legacy[0]["name"], "Weekly", "the old rule is kept for anyone going back");

    // Again, with the admin's later changes in place: nothing is touched.
    models::plugin_set_config(pool, TRAFFIC_REPORT, r#"{"reports":[]}"#).await.unwrap();
    models::rule_insert(pool, &other).await.unwrap();
    migrate_traffic_reports(&db).await.unwrap();
    assert_eq!(models::plugin_get(pool, TRAFFIC_REPORT).await.unwrap().unwrap().config, r#"{"reports":[]}"#);
    assert_eq!(models::rules_all(pool).await.unwrap().len(), left + 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_fresh_install_gets_the_plugin_with_no_reports() {
    let dir = std::env::temp_dir().join(format!("vespera-plugin-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = crate::db::Db::connect_meta(&format!("sqlite://{}/vespera.db?mode=rwc", dir.display())).await.unwrap();
    migrate_traffic_reports(&db).await.unwrap();
    let row = models::plugin_get(&db.pool, TRAFFIC_REPORT).await.unwrap().unwrap();
    assert_eq!(row.config, r#"{"reports":[]}"#);
    assert!(!models::settings_all(&db.pool).await.unwrap().contains_key(LEGACY_KEY));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn billing_calendar_dates_and_totals() {
    let (_rt, ctx) = plugin_vm("billing-calendar");
    let eval = |code: &str| ctx.with(|js| js.eval::<String, _>(code.to_string()).unwrap());
    // Renews every 30 days from 2026-11-10; the other one just expires on 2026-11-20.
    let nodes = "[{id:1,name:'a',price:5,currency:'USD',cycle:30,renews:true,due:day(2026,11,10)}, \
                  {id:2,name:'b',price:12,currency:'EUR',cycle:365,renews:false,due:day(2026,11,20)}, \
                  {id:3,name:'c',price:2.5,currency:'USD',cycle:30,renews:true,due:day(2026,11,25)}]";
    let month = |y: i32, m: u32| {
        eval(&format!(
            "(() => {{ const r = month({nodes}, {y}, {m}); \
             return Object.keys(r.days).sort().map((d) => d + ':' + r.days[d].map((e) => e.name).join('')).join(' ') \
                 + ' | ' + JSON.stringify(r.totals) + ' | ' + r.count; }})()"
        ))
    };
    assert_eq!(month(2026, 11), r#"2026-11-10:a 2026-11-20:b 2026-11-25:c | {"USD":7.5,"EUR":12} | 3"#);
    // The cycle carries on, and counts back too; the one that only expires shows once.
    assert_eq!(month(2026, 12), r#"2026-12-10:a 2026-12-25:c | {"USD":7.5} | 2"#);
    assert_eq!(month(2026, 10), r#"2026-10-11:a 2026-10-26:c | {"USD":7.5} | 2"#);
    // Two payments of a 30-day cycle can land in one month.
    assert_eq!(month(2027, 3), r#"2027-03-10:a 2027-03-25:c | {"USD":7.5} | 2"#);
    assert_eq!(month(2027, 1), r#"2027-01-09:a 2027-01-24:c | {"USD":7.5} | 2"#);
    assert_eq!(eval(&format!("JSON.stringify(monthlyAverage({nodes}))")), r#"{"USD":7.61,"EUR":1}"#);
    // A timestamp late in the UTC day is already the next day at UTC+8.
    assert_eq!(eval("iso(dateOf(Date.UTC(2026, 10, 16, 20) / 1000, 480))"), "2026-11-17");
    assert_eq!(eval("iso(dateOf(Date.UTC(2026, 10, 16, 20) / 1000, 0))"), "2026-11-16");
}

#[test]
fn billing_calendar_feed() {
    let (_rt, ctx) = plugin_vm("billing-calendar");
    let eval = |code: &str| ctx.with(|js| js.eval::<String, _>(code.to_string()).unwrap());
    let ics = eval(
        "ical('Site', [{id:1,name:'a, b; c',price:5,currency:'USD',cycle:30,renews:true,due:day(2026,12,24)}, \
                       {id:2,name:'plain',price:0,currency:'',cycle:0,renews:false,due:day(2026,12,1)}], true, 3)",
    );
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(ics.matches("BEGIN:VEVENT").count(), 2);
    assert!(ics.contains("SUMMARY:a\\, b\\; c renews\r\n"), "text is escaped");
    assert!(
        ics.contains("DTSTART;VALUE=DATE:20261224\r\nDTEND;VALUE=DATE:20261225\r\nRRULE:FREQ=DAILY;INTERVAL=30\r\n")
    );
    assert!(ics.contains("SUMMARY:plain expires\r\n") && ics.contains("TRIGGER:-P3D"));
    assert_eq!(ics.matches("RRULE").count(), 1, "only the renewing one repeats");
    assert!(ics.find("SUMMARY:plain").unwrap() < ics.find("SUMMARY:a").unwrap(), "soonest first");
    // No reminder when it is set to 0, and long lines fold at 75 octets.
    assert!(
        !eval("ical('Site', [{id:1,name:'x',price:0,currency:'',cycle:0,renews:false,due:day(2026,12,1)}], false, 0)")
            .contains("VALARM")
    );
    let folded = eval("fold('SUMMARY:' + '节点'.repeat(40))");
    assert!(folded.lines().all(|l| l.len() <= 75), "{folded}");
    assert_eq!(folded.replace("\r\n ", "").trim_end(), format!("SUMMARY:{}", "节点".repeat(40)));
}

#[test]
fn status_images_are_well_formed() {
    let (_rt, ctx) = plugin_vm("status-image");
    let eval = |code: &str| ctx.with(|js| js.eval::<String, _>(code.to_string()).unwrap());
    let b = eval(r#"badge('a<b>&"c', 'online', GREEN)"#);
    assert!(b.starts_with("<svg ") && b.ends_with("</svg>"));
    assert!(b.contains("a&lt;b&gt;&amp;&quot;c") && !b.contains("<b>"), "names cannot break out of the image");
    assert_eq!(
        eval("[percent(100).text, percent(99.999).text, percent(97.5).text, percent(null).text].join(' ')"),
        "100% 99.99% 97.50% –"
    );
    assert_eq!(
        eval("[percent(100).color === GREEN, percent(97.5).color === AMBER, percent(80).color === RED].join()"),
        "true,true,true"
    );
    assert_eq!(eval("fit('a very long node name indeed', 60, 11)"), "a very …");
    assert_eq!(eval("[size(0), size(1536), size(5 * 1024 * 1024)].join(' ')"), "0B 1.5K 5.0M");
    // A node with a report draws its bars; without usage it is name and state only.
    let node = "{id:1,uuid:'u',name:'东京 <1>',online:true,region:'JP',os:'Debian', \
                 live:{report:{cpu:42,mem_used:1,mem_total:4,disk_used:9,disk_total:10,net_rx:2048,net_tx:1024}}}";
    let card = eval(&format!("card({node}, {{usage:true}}, true, THEMES.dark)"));
    assert!(
        card.contains("东京 &lt;1&gt;") && card.contains(">42%<") && card.contains(">90%<") && card.contains("在线")
    );
    assert!(!eval(&format!("card({node}, {{usage:false}}, false, THEMES.light)")).contains("42%"));
    let board = eval(&format!(
        "board({{usage:true,limit:1,site:{{name:'Site'}}}}, [{node}, Object.assign({{}}, {node}, {{online:false,live:{{}}}})], false, THEMES.light, '09:05')"
    ));
    assert!(board.contains("1 / 2 online · 09:05") && board.contains("and 1 more"));
    assert_eq!(
        eval(
            "[status({online:false,live:{maintenance:true}}, true).text, status({online:false,live:{}}, false).text].join()"
        ),
        "维护中,offline"
    );
}
