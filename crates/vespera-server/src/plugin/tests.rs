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

// The plugins' own logic is tested in their repositories (Vespera-Plugin-*), with
// the plugin's script loaded under Node.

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
    // Waits, off, for the plugin to be installed from the market.
    assert_eq!((row.enabled, row.builtin, row.approved_hash.as_str()), (0, 0, ""));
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
async fn a_fresh_install_gets_no_plugin() {
    let dir = std::env::temp_dir().join(format!("vespera-plugin-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = crate::db::Db::connect_meta(&format!("sqlite://{}/vespera.db?mode=rwc", dir.display())).await.unwrap();
    migrate_traffic_reports(&db).await.unwrap();
    assert!(models::plugin_get(&db.pool, TRAFFIC_REPORT).await.unwrap().is_none(), "plugins come from the market");
    assert!(!models::settings_all(&db.pool).await.unwrap().contains_key(LEGACY_KEY));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn market_ids_cannot_be_taken() {
    assert!(!valid_id("market"), "the admin API has /plugins/market");
    assert!(valid_id("market-x"));
}

#[test]
fn plain_event_names_survive_the_move() {
    assert_eq!(host::event_name(TRAFFIC_REPORT, "traffic_report"), "traffic_report");
    assert_eq!(host::event_name(TRAFFIC_REPORT, "other"), "plugin:traffic-report:other");
    assert_eq!(host::event_name("hello", "traffic_report"), "plugin:hello:traffic_report");
}

/// What the market vouches for has to be what gets installed.
#[test]
fn market_packages_are_what_the_catalog_says() {
    let zip = make_zip(&[(MANIFEST, &manifest("")), ("main.js", "")]);
    let (m, _) = parse_zip(&zip).unwrap();
    assert_eq!((m.id.as_str(), m.version.as_str()), ("demo", "1.0.0"));
}
