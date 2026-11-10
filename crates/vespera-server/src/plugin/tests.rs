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
