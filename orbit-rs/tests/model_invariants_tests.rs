//! L4 Formal/Model & Property Verification Suite for Orbit (Hostwren).
//!
//! Zero external test-framework dependencies: uses deterministic fixed-seed PRNG
//! (`SplitMix64`) and bounded exhaustive enumeration against real production code.
//!
//! IMPORTANT BOUNDARY NOTE:
//! - Bounded exhaustive checks (`plugin_four_layer_policy_exhaustive_matrix`) prove
//!   invariants over the exact enumerated finite state space.
//! - Deterministic seeded trace checks (`host_key_cas_state_machine_model_equivalence`,
//!   `sync_merge_convergence_and_tag_link_tombstone_properties`) cover bounded trace
//!   depths/seeds, NOT unbounded universal proofs. On failure, each test prints the
//!   exact seed and step index for 100% deterministic replay.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use chrono::{Duration as ChronoDuration, FixedOffset, Utc};
use orbit_core::db::{Database, PluginAgentPolicyRow};
use orbit_core::models::ServerInput;
use orbit_core::plugins::manifest::{
    InstalledPluginView, PluginAIPolicySpec, PluginAIToolContribution, PluginAIToolPolicyBindings,
    PluginContributes, PluginManifest, PluginRuntime,
};
use orbit_core::plugins::policy::{
    evaluate_plugin_tool_call, PluginAgentTarget,
};
use orbit_core::sync::merge::{
    extract_snapshot, list_tombstones, merge_snapshot, monotonic_timestamp,
    prune_expired_tombstones, SyncTombstone,
};
use serde_json::{json, Value};

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

// =============================================================================
// L4 Model 1: HostKeyVerifier CAS State Machine
// =============================================================================
// States:
//   - stored: Map<(host, port), Vec<u8>>
//   - pending: Map<RequestId, (host, port, key, prev_key)>
// Events:
//   - Verify(host, port, key)
//   - Resolve(id, trust)
// Invariants:
//   I1: Verify succeeds iff stored[(host, port)] == Some(key) (fail-closed otherwise).
//   I2: Resolve(id, false) NEVER mutates stored.
//   I3: Resolve(id, true) succeeds iff id exists AND (stored == req.prev_key || stored == Some(req.key)).
//       Stale approvals MUST fail and NEVER overwrite stored.
//   I4: Every request ID is single-use; replaying any resolved ID MUST fail.
//   I5: Coalescing: repeated Verify for the same (host, port, key, prev_key) reuses the pending ID.
// Scope:
//   200 fixed seeds x 40 random steps (8,000 transitions) over 2 ports x 3 keys.
#[test]
fn host_key_cas_state_machine_model_equivalence() {
    #[derive(Clone, Debug)]
    struct ModelReq {
        host: String,
        port: u16,
        key: Vec<u8>,
        prev_key: Option<Vec<u8>>,
    }

    let hosts = ["node-a.example", "NODE-A.EXAMPLE"];
    let ports = [22u16, 2222u16];
    let keys: [&[u8]; 3] = [b"key-alpha", b"key-beta", b"key-gamma"];

    for seed in 1u64..=200 {
        let mut rng = SplitMix64::new(seed.wrapping_mul(0x517cc1b727220a95));
        let db = Database::new(":memory:").unwrap();
        let emitted: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let emitted_cb = emitted.clone();
        db.host_keys
            .set_handler(Some(Arc::new(move |payload: String| {
                let parsed: Value = serde_json::from_str(&payload).unwrap();
                emitted_cb
                    .lock()
                    .unwrap()
                    .push(parsed["id"].as_str().unwrap().to_string());
            })))
            .unwrap();

        let mut model_stored: HashMap<(String, u16), Vec<u8>> = HashMap::new();
        let mut model_pending: HashMap<String, ModelReq> = HashMap::new();
        let mut seen_ids: Vec<String> = Vec::new();

        for step in 0..40 {
            let op = rng.gen_range(10);
            if op < 6 || seen_ids.is_empty() {
                // Event: Verify(host, port, key)
                let raw_host = hosts[rng.gen_range(hosts.len())];
                let norm_host = raw_host.to_ascii_lowercase();
                let port = ports[rng.gen_range(ports.len())];
                let key = keys[rng.gen_range(keys.len())];

                let before_len = emitted.lock().unwrap().len();
                let actual_ok = db
                    .host_keys
                    .verify_key(&db, raw_host, port, key, "Ed25519", "direct")
                    .is_ok();
                let model_ok = model_stored.get(&(norm_host.clone(), port)).map(Vec::as_slice)
                    == Some(key);

                assert_eq!(
                    actual_ok, model_ok,
                    "HostKey I1 violated at seed={seed}, step={step}, host={raw_host}, port={port}"
                );

                if !model_ok {
                    let guard = emitted.lock().unwrap();
                    assert_eq!(
                        guard.len(),
                        before_len + 1,
                        "Expected callback emission at seed={seed}, step={step}"
                    );
                    let req_id = guard.last().unwrap().clone();
                    let prev_key = model_stored.get(&(norm_host.clone(), port)).cloned();
                    // Check I5 coalescing
                    let existing_same = model_pending.iter().find(|(_, r)| {
                        r.host == norm_host
                            && r.port == port
                            && r.key == key
                            && r.prev_key == prev_key
                    });
                    if let Some((existing_id, _)) = existing_same {
                        assert_eq!(
                            &req_id, existing_id,
                            "HostKey I5 coalescing violated at seed={seed}, step={step}"
                        );
                    } else {
                        model_pending.insert(
                            req_id.clone(),
                            ModelReq {
                                host: norm_host,
                                port,
                                key: key.to_vec(),
                                prev_key,
                            },
                        );
                        seen_ids.push(req_id);
                    }
                }
            } else {
                // Event: Resolve(id, trust) — includes both active and stale/replayed IDs
                let req_id = seen_ids[rng.gen_range(seen_ids.len())].clone();
                let trust = rng.gen_range(2) == 1;
                let actual = db.host_keys.resolve(&db, &req_id, trust);

                let expected_ok = match model_pending.remove(&req_id) {
                    None => false, // I4: unknown or already-resolved ID must fail
                    Some(req) => {
                        if !trust {
                            true // I2: cancel succeeds without mutating stored
                        } else {
                            let current =
                                model_stored.get(&(req.host.clone(), req.port)).cloned();
                            if current.as_deref() == Some(req.key.as_slice()) {
                                true
                            } else if current == req.prev_key {
                                model_stored.insert((req.host, req.port), req.key);
                                true
                            } else {
                                false // I3: stale approval blocked by CAS
                            }
                        }
                    }
                };

                assert_eq!(
                    actual.is_ok(),
                    expected_ok,
                    "HostKey I2/I3/I4 violated at seed={seed}, step={step}, id={req_id}, trust={trust}"
                );
            }
        }

        // Post-check: every stored endpoint in model matches real verifier
        for port in ports {
            for key in keys {
                let norm = "node-a.example".to_string();
                let expected = model_stored.get(&(norm, port)).map(Vec::as_slice) == Some(key);
                let actual = db
                    .host_keys
                    .verify_key(&db, "node-a.example", port, key, "Ed25519", "direct")
                    .is_ok();
                assert_eq!(
                    actual, expected,
                    "Post-state mismatch at seed={seed}, port={port}"
                );
            }
        }
    }
}

// =============================================================================
// L4 Model 2: Sync Merge Convergence, Idempotence, Tag-Link Tombstones & Timezone
// =============================================================================
// States:
//   Two independent SQLite devices (Device A, Device B) mutating servers, tags,
//   and server_tag_links with add/remove/re-add/delete operations.
// Invariants:
//   I1 (Idempotence): Re-merging the same remote snapshot yields 0 upserts & 0 deletes.
//   I2 (Two-way convergence): After A->B and B->A, both devices hold identical
//       server sets, tag sets, and (server_id, tag_id) link sets.
//   I3 (Tag-link deletion propagation & re-add precedence): Deleting a tag link on
//       Device A deletes it on Device B after sync (no resurrection); re-adding it
//       later on either device wins over the older tombstone and propagates cleanly.
//   I4 (Timezone equivalence): Non-UTC RFC3339 offsets (+08:00, -05:00) evaluate
//       identically to UTC (`Z`) for cutoff pruning and LWW precedence.
// Scope:
//   50 fixed seeds of multi-device randomized mutations + explicit timezone boundary cases.
#[test]
fn sync_merge_convergence_and_tag_link_tombstone_properties() {
    let mk_server = |name: &str, host: &str| ServerInput {
        name: name.into(),
        host: host.into(),
        port: Some(22),
        username: "ops".into(),
        auth_type: Some("password".into()),
        password: Some("pw".into()),
        ..Default::default()
    };

    let canonical_state = |db: &Database| {
        let snap = extract_snapshot(db).unwrap();
        let servers: BTreeMap<String, String> = snap
            .servers
            .into_iter()
            .map(|s| (s.id, s.name))
            .collect();
        let tags: BTreeSet<String> = snap.tags.into_iter().map(|t| t.id).collect();
        let links: BTreeSet<(String, String)> = snap
            .tag_links
            .into_iter()
            .map(|l| (l.server_id, l.tag_id))
            .collect();
        (servers, tags, links)
    };

    // Part A0: Sub-millisecond tight-loop strict monotonicity invariant
    {
        let mut prev = monotonic_timestamp(None);
        for iter in 0..500 {
            let next = monotonic_timestamp(Some(&prev));
            let prev_dt = chrono::DateTime::parse_from_rfc3339(&prev).unwrap();
            let next_dt = chrono::DateTime::parse_from_rfc3339(&next).unwrap();
            assert!(
                next_dt > prev_dt,
                "monotonic_timestamp failed strict increase at iter={iter}: prev={prev}, next={next}"
            );
            prev = next;
        }
    }

    // Part A: Explicit tag-link delete propagation + re-add precedence (B3 invariant)
    {
        let dev_a = Database::new(":memory:").unwrap();
        let dev_b = Database::new(":memory:").unwrap();
        let srv = dev_a.add_server(&mk_server("api-1", "192.0.2.10")).unwrap();
        let t_prod = dev_a.create_server_tag("prod").unwrap();
        let t_edge = dev_a.create_server_tag("edge").unwrap();
        dev_a
            .set_server_tags(&srv.id, &[t_prod.id.clone(), t_edge.id.clone()])
            .unwrap();

        // Initial sync A -> B
        merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();
        assert_eq!(canonical_state(&dev_a), canonical_state(&dev_b));

        // Device A removes `edge` via set_server_tags
        dev_a.set_server_tags(&srv.id, &[t_prod.id.clone()]).unwrap();
        let rep = merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();
        assert_eq!(rep.applied_deletes, 1, "B must delete removed tag link");
        assert_eq!(dev_b.server_tag_ids(&srv.id).unwrap(), vec![t_prod.id.clone()]);

        // Sync back B -> A must NOT resurrect `edge`
        let rep_back = merge_snapshot(&dev_a, &extract_snapshot(&dev_b).unwrap()).unwrap();
        assert_eq!(rep_back.applied_upserts, 0);
        assert_eq!(dev_a.server_tag_ids(&srv.id).unwrap(), vec![t_prod.id.clone()]);

        // Device B later re-adds `edge` via batch_update_server_tags; newer add must win
        dev_b
            .batch_update_server_tags(&[srv.id.clone()], &[t_edge.id.clone()], &[])
            .unwrap();
        let snap_b_readd = extract_snapshot(&dev_b).unwrap();
        let rep_readd = merge_snapshot(&dev_a, &snap_b_readd).unwrap();
        assert_eq!(canonical_state(&dev_a), canonical_state(&dev_b));
        assert_eq!(dev_a.server_tag_ids(&srv.id).unwrap().len(), 2);
        assert!(
            !list_tombstones(&dev_a)
                .unwrap()
                .iter()
                .any(|t| t.entity_type == "server_tag_link" && t.entity_id == format!("{}:{}", srv.id, t_edge.id)),
            "superseded server_tag_link tombstone must be deleted on receiving device"
        );
        assert!(
            !rep_readd.needs_push,
            "superseded local tag-link tombstone must not trigger perpetual needs_push"
        );
        let rep_readd_idempotent = merge_snapshot(&dev_a, &snap_b_readd).unwrap();
        assert!(!rep_readd_idempotent.needs_push);
        assert_eq!((rep_readd_idempotent.applied_upserts, rep_readd_idempotent.applied_deletes), (0, 0));

        // Device B removes `prod` via batch_update_server_tags; must propagate delete to A
        dev_b
            .batch_update_server_tags(&[srv.id.clone()], &[], &[t_prod.id.clone()])
            .unwrap();
        merge_snapshot(&dev_a, &extract_snapshot(&dev_b).unwrap()).unwrap();
        assert_eq!(dev_a.server_tag_ids(&srv.id).unwrap(), vec![t_edge.id.clone()]);
    }

    // Part B: Explicit timezone-offset tombstone cutoff & LWW comparison (I4)
    {
        let dev_a = Database::new(":memory:").unwrap();
        let srv = dev_a.add_server(&mk_server("tz-srv", "192.0.2.11")).unwrap();
        let mut remote = extract_snapshot(&dev_a).unwrap();
        remote.servers.clear();

        // Construct a tombstone 2 seconds in the future formatted with +08:00 offset.
        // Lexicographical comparison against UTC `Z` could diverge around midnight;
        // RFC3339 comparison must recognize it as newer and within retention cutoff.
        let tz_plus8 = FixedOffset::east_opt(8 * 3600).unwrap();
        let future_plus8 = (Utc::now() + ChronoDuration::seconds(2))
            .with_timezone(&tz_plus8)
            .to_rfc3339();
        remote.tombstones.push(SyncTombstone {
            entity_type: "server".into(),
            entity_id: srv.id.clone(),
            deleted_at: future_plus8,
        });

        let report = merge_snapshot(&dev_a, &remote).unwrap();
        assert_eq!(report.applied_deletes, 1, "Timezone-offset tombstone must delete older server");
        assert!(dev_a.list_servers().unwrap().is_empty());

        // Also check expired tombstone formatted in -08:00 (> 90 days ago) is ignored
        let dev_c = Database::new(":memory:").unwrap();
        let srv2 = dev_c.add_server(&mk_server("tz-srv2", "192.0.2.12")).unwrap();
        let mut remote_old = extract_snapshot(&dev_c).unwrap();
        remote_old.servers.clear();
        let tz_minus8 = FixedOffset::west_opt(8 * 3600).unwrap();
        let expired_minus8 = (Utc::now() - ChronoDuration::days(95))
            .with_timezone(&tz_minus8)
            .to_rfc3339();
        remote_old.tombstones.push(SyncTombstone {
            entity_type: "server".into(),
            entity_id: srv2.id.clone(),
            deleted_at: expired_minus8,
        });
        let rep_old = merge_snapshot(&dev_c, &remote_old).unwrap();
        assert_eq!(rep_old.applied_deletes, 0);
        assert_eq!(dev_c.list_servers().unwrap().len(), 1);

        // Pre-existing SQLite tombstones with positive timezone offsets (+14:00) whose
        // lexicographical strings sort AFTER UTC `Z` must still expire & yield to newer UTC instants.
        let dev_d = Database::new(":memory:").unwrap();
        let tz_plus14 = FixedOffset::east_opt(14 * 3600).unwrap();
        let exp_plus14 = (Utc::now() - ChronoDuration::days(90) - ChronoDuration::hours(2))
            .with_timezone(&tz_plus14)
            .to_rfc3339();
        let old_active_plus14 = (Utc::now() - ChronoDuration::hours(2))
            .with_timezone(&tz_plus14)
            .to_rfc3339();
        let newer_active_utc = (Utc::now() - ChronoDuration::hours(1))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        assert!(
            old_active_plus14 > newer_active_utc,
            "sanity: +14:00 string must sort lexicographically after newer UTC string"
        );
        {
            let conn = dev_d.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server', 'exp-tz', ?1)",
                [&exp_plus14],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server', 'act-tz', ?1)",
                [&old_active_plus14],
            )
            .unwrap();
        }
        // list_tombstones must already hide expired +14:00 row; prune must remove it
        let listed = list_tombstones(&dev_d).unwrap();
        assert!(!listed.iter().any(|t| t.entity_id == "exp-tz"));
        assert_eq!(prune_expired_tombstones(&dev_d).unwrap(), 1);

        // Merge with newer UTC tombstone must overwrite lexicographically-greater +14:00 tombstone
        let mut remote_tz = extract_snapshot(&dev_d).unwrap();
        remote_tz.tombstones = vec![SyncTombstone {
            entity_type: "server".into(),
            entity_id: "act-tz".into(),
            deleted_at: newer_active_utc.clone(),
        }];
        merge_snapshot(&dev_d, &remote_tz).unwrap();
        let persisted_ts: String = dev_d
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT deleted_at FROM sync_tombstones WHERE entity_type = 'server' AND entity_id = 'act-tz'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(persisted_ts, newer_active_utc);
    }

    // Part C: 50 fixed-seed randomized two-device mutation & convergence traces (I1, I2)
    for seed in 1u64..=50 {
        let mut rng = SplitMix64::new(seed.wrapping_mul(0x94d049bb133111eb));
        let dev_a = Database::new(":memory:").unwrap();
        let dev_b = Database::new(":memory:").unwrap();

        let s1 = dev_a.add_server(&mk_server("s1", "192.0.2.1")).unwrap();
        let s2 = dev_a.add_server(&mk_server("s2", "192.0.2.2")).unwrap();
        let t1 = dev_a.create_server_tag("alpha").unwrap();
        let t2 = dev_a.create_server_tag("beta").unwrap();
        let t3 = dev_a.create_server_tag("gamma").unwrap();

        merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();

        let server_ids = [s1.id.clone(), s2.id.clone()];
        let tag_ids = [t1.id.clone(), t2.id.clone(), t3.id.clone()];

        for _step in 0..10 {
            let target_db = if rng.gen_range(2) == 0 { &dev_a } else { &dev_b };
            let sid = &server_ids[rng.gen_range(server_ids.len())];
            let tid = &tag_ids[rng.gen_range(tag_ids.len())];
            if rng.gen_range(2) == 0 {
                let _ = target_db.batch_update_server_tags(&[sid.clone()], &[tid.clone()], &[]);
            } else {
                let _ = target_db.batch_update_server_tags(&[sid.clone()], &[], &[tid.clone()]);
            }
            if rng.gen_range(4) == 0 {
                // Mid-trace partial sync
                let snap = extract_snapshot(&dev_a).unwrap();
                merge_snapshot(&dev_b, &snap).unwrap();
            }
        }

        // Full 2-way sync: A -> B, then B -> A
        let snap_a = extract_snapshot(&dev_a).unwrap();
        merge_snapshot(&dev_b, &snap_a).unwrap();
        let snap_b = extract_snapshot(&dev_b).unwrap();
        merge_snapshot(&dev_a, &snap_b).unwrap();

        assert_eq!(
            canonical_state(&dev_a),
            canonical_state(&dev_b),
            "Sync I2 convergence failed at seed={seed}"
        );

        // I1 Idempotence: merging B's snapshot into A a second time makes zero changes
        let second = merge_snapshot(&dev_a, &extract_snapshot(&dev_b).unwrap()).unwrap();
        assert_eq!(
            (second.applied_upserts, second.applied_deletes),
            (0, 0),
            "Sync I1 idempotence failed at seed={seed}: {second:?}"
        );
    }
}

// =============================================================================
// L4 Model 3: Plugin Four-Layer AI Policy Exhaustive Finite Matrix
// =============================================================================
// Finite domain (288 exact states):
//   plugin_enabled (2) x policy_enabled (2) x access_mode (2)
//   x tool_mode (3) x scope (4) x resource_kind (3)
// Invariants (verified exhaustively across all 288 states):
//   I1: (!plugin_enabled || !policy_enabled) => ALWAYS Err("target_not_exposed")
//   I2: (access_mode == "read_only" && tool_mode != "read") => ALWAYS Err("read_only_policy")
//   I3: scope == "kube-system" (denied) => NEVER Ok
//   I4: resource == "secret" (denied_read) => NEVER Ok (neither read nor write)
//   I5: resource == "node" (cluster-scoped under restricted allowlist) => NEVER Ok
//   I6: Ok result approval matches exact risk tier:
//       read -> "none", write -> "sessionWrite", high_risk -> "perCallHighRisk"
#[test]
fn plugin_four_layer_policy_exhaustive_matrix() {
    let make_plugin = |plugin_enabled: bool, tool_mode: &str| {
        let tool = PluginAIToolContribution {
            id: format!("tool.{tool_mode}"),
            mcp_name: Some(format!("orbit_model_{tool_mode}")),
            title: Some("Model Tool".into()),
            description: "Exhaustive model test tool".into(),
            mode: tool_mode.into(),
            default_enabled: Some(true),
            input_schema: None,
            policy_bindings: PluginAIToolPolicyBindings {
                target_param: Some("cluster".into()),
                scope_param: Some("namespace".into()),
                requires_scope: true,
                resource_kind_param: Some("kind".into()),
                ..Default::default()
            },
        };
        let manifest = PluginManifest {
            api_version: "orbit.plugin/v1".into(),
            id: "com.orbit.model".into(),
            name: "Model Plugin".into(),
            version: "1.0.0".into(),
            min_orbit_version: None,
            author: "test".into(),
            description: "test".into(),
            homepage: None,
            runtime: PluginRuntime::default(),
            config_schema: vec![],
            secrets: vec![],
            permissions: vec!["ai.tool".into()],
            contributes: PluginContributes {
                ai_policy: Some(PluginAIPolicySpec {
                    target_label: "Cluster".into(),
                    scope_label: "Namespace".into(),
                    supports_targets: true,
                    supports_scope_allowlist: true,
                    supports_resource_denylist: true,
                    default_allowed_scopes: vec!["app-*".into()],
                    default_denied_scopes: vec!["kube-system".into()],
                    default_denied_read_resources: vec!["secret".into()],
                    default_denied_write_resources: vec!["secret".into(), "node".into()],
                    default_disabled_tools: vec![],
                }),
                ai_tools: vec![tool.clone()],
                ..Default::default()
            },
        };
        let view = InstalledPluginView {
            id: manifest.id.clone(),
            manifest,
            path: "/tmp/model".into(),
            enabled: plugin_enabled,
            pinned: false,
            pin_order: 0,
            config: json!({}),
            configured_secrets: vec![],
            load_error: None,
        };
        (view, tool)
    };

    let targets = vec![PluginAgentTarget {
        id: "cls-1".into(),
        name: "prod".into(),
        mode: Some("local_kube".into()),
        subtitle: None,
        server_id: None,
        known_scopes: vec!["app-web".into(), "kube-system".into()],
    }];

    let mut checked = 0usize;
    for plugin_enabled in [false, true] {
        for policy_enabled in [false, true] {
            for access_mode in ["read_only", "write_with_approval"] {
                for tool_mode in ["read", "write", "high_risk"] {
                    let (plugin, tool) = make_plugin(plugin_enabled, tool_mode);
                    let policy_row = PluginAgentPolicyRow {
                        plugin_id: "com.orbit.model".into(),
                        target_id: "cls-1".into(),
                        enabled: policy_enabled,
                        access_mode: access_mode.into(),
                        allowed_scopes: vec!["app-*".into()],
                        denied_scopes: vec!["kube-system".into()],
                        disabled_tools: vec![],
                        enabled_tools: vec![],
                        denied_read_resources: vec!["secret".into()],
                        denied_write_resources: vec!["secret".into(), "node".into()],
                        updated_at: String::new(),
                    };

                    for scope in [Some("app-web"), Some("kube-system"), Some("other-ns"), None] {
                        for resource in ["pod", "secret", "node"] {
                            checked += 1;
                            let mut args = json!({
                                "cluster": "cls-1",
                                "kind": resource,
                            });
                            if let Some(ns) = scope {
                                args["namespace"] = json!(ns);
                            }

                            let res = evaluate_plugin_tool_call(
                                &plugin,
                                &tool,
                                &args,
                                Some(&policy_row),
                                &targets,
                            );

                            let should_allow = plugin_enabled
                                && policy_enabled
                                && (tool_mode == "read" || access_mode == "write_with_approval")
                                && scope == Some("app-web")
                                && resource == "pod";

                            if should_allow {
                                let eval = res.unwrap_or_else(|e| {
                                    panic!(
                                        "Expected allow for valid state (plugin={plugin_enabled}, policy={policy_enabled}, mode={access_mode}, tool={tool_mode}, scope={scope:?}, res={resource}), got {e:?}"
                                    )
                                });
                                let expected_approval = match tool_mode {
                                    "read" => "none",
                                    "write" => "sessionWrite",
                                    "high_risk" => "perCallHighRisk",
                                    _ => unreachable!(),
                                };
                                assert_eq!(eval.approval, expected_approval);
                            } else {
                                let err = res.expect_err(&format!(
                                    "Forbidden state allowed! plugin={plugin_enabled}, policy={policy_enabled}, mode={access_mode}, tool={tool_mode}, scope={scope:?}, res={resource}"
                                ));
                                if !plugin_enabled || !policy_enabled {
                                    assert_eq!(err.code, "target_not_exposed");
                                } else if access_mode == "read_only" && tool_mode != "read" {
                                    assert_eq!(err.code, "read_only_policy");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 288);

    // Extra deny-precedence invariant: even with allowed_scopes=["*"], denied_scopes=["kube-system"] MUST block.
    let (plugin, tool) = make_plugin(true, "read");
    let wildcard_policy = PluginAgentPolicyRow {
        plugin_id: "com.orbit.model".into(),
        target_id: "cls-1".into(),
        enabled: true,
        access_mode: "write_with_approval".into(),
        allowed_scopes: vec!["*".into()],
        denied_scopes: vec!["kube-system".into()],
        disabled_tools: vec![],
        enabled_tools: vec![],
        denied_read_resources: vec!["secret".into()],
        denied_write_resources: vec!["secret".into()],
        updated_at: String::new(),
    };
    let err = evaluate_plugin_tool_call(
        &plugin,
        &tool,
        &json!({"cluster": "cls-1", "namespace": "kube-system", "kind": "pod"}),
        Some(&wildcard_policy),
        &targets,
    )
    .unwrap_err();
    assert_eq!(err.code, "namespace_out_of_scope");
}
