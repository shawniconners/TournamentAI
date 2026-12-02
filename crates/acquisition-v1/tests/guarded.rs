use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::Cursor,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tournamentai_acquisition_v1::{
    worker::{Engine, Input, Native, Response, Transport},
    *,
};
struct Stage(PathBuf);
impl Stage {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "TournamentAI-acq-unit-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn manifest(&self) -> Value {
        serde_json::from_slice(&fs::read(self.0.join("manifest.json")).unwrap()).unwrap()
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        for e in fs::read_dir(&self.0).unwrap() {
            fs::remove_file(e.unwrap().path()).unwrap();
        }
        fs::remove_dir(&self.0).unwrap();
    }
}
struct Mock {
    responses: VecDeque<Response>,
    urls: Arc<Mutex<Vec<String>>>,
}
impl Transport for Mock {
    fn get(&mut self, u: &url::Url, _: &Grant, _: Option<&vault::Secret>) -> Result<Response> {
        self.urls.lock().unwrap().push(u.to_string());
        self.responses
            .pop_front()
            .ok_or("acquisition_test_extra_request")
    }
}
fn response(status: u16, body: &[u8], headers: &[(&str, &str)]) -> Response {
    Response {
        status,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: Box::new(Cursor::new(body.to_vec())),
        peer: "93.184.215.14:443".into(),
    }
}
fn page(v: Value) -> Response {
    response(
        200,
        &serde_json::to_vec(&v).unwrap(),
        &[("content-type", "application/json")],
    )
}
fn fixture(pagination: Value) -> (Definition, Grant) {
    let d:Definition=serde_json::from_value(json!({"version":VERSION,"sourceId":"unit-source","title":"unit","url":"https://public.example/data","format":{"kind":"json","recordsPointer":"/data"},"pagination":pagination,"query":{"selection":"fixed"},"selection":"fixed study period","sourceVintage":"retrieval only; availability unknown"})).unwrap();
    let mut g:Grant=serde_json::from_value(json!({"grantId":"owner-unit","sourceId":"unit-source","routes":[{"origin":"https://public.example","pathPrefix":"/data","queryParameters":["selection","page","offset","cursor"]}],"limits":{"maxBytesPerAttempt":1048576,"maxSnapshotBytes":1048576}})).unwrap();
    g.response_contract = Some(ResponseContract {
        format: d.format.clone(),
        pagination: d.pagination.clone(),
    });
    (d, g)
}
fn run(stage: &Stage, d: Definition, g: Grant, responses: Vec<Response>) -> (Value, Vec<String>) {
    let urls = Arc::new(Mutex::new(Vec::new()));
    let finished = Engine::new(
        Input {
            protocol: 1,
            definition: d,
            grant: g,
            directory: stage.0.clone(),
            credential: None,
        },
        Mock {
            responses: responses.into(),
            urls: urls.clone(),
        },
    )
    .unwrap()
    .execute();
    assert_eq!(finished["manifest"], "manifest.json");
    let observed = urls.lock().unwrap().clone();
    (stage.manifest(), observed)
}
#[test]
fn ordered_pages_keep_original_bodies_and_exact_selection() {
    let s = Stage::new();
    let (d, g) = fixture(
        json!({"kind":"page","parameter":"page","start":1,"step":1,"totalPagesPointer":"/total"}),
    );
    let (m, urls) = run(
        &s,
        d,
        g,
        vec![
            page(json!({"total":2,"data":[{"v":2},{"v":1}]})),
            page(json!({"total":2,"data":[{"v":3}]})),
        ],
    );
    assert_eq!(m["complete"], true);
    assert_eq!(m["counts"]["records"], 3);
    assert_eq!(
        fs::read_to_string(s.0.join("projection.json")).unwrap(),
        "[{\"v\":2},{\"v\":1},{\"v\":3}]"
    );
    assert!(urls[0].contains("selection=fixed&page=1"));
    assert!(urls[1].ends_with("selection=fixed&page=2"));
    assert!(s.0.join("response-000001.bin").exists());
    assert_eq!(m["projection"]["adapter"], ADAPTER);
}
#[test]
fn inconsistent_and_repeated_pages_never_publish() {
    for (a, b, error) in [
        (
            json!({"total":2,"data":[{"v":1}]}),
            json!({"total":3,"data":[{"v":2}]}),
            "acquisition_pagination_total_changed",
        ),
        (
            json!({"total":2,"data":[{"v":1}]}),
            json!({"total":2,"data":[{"v":1}]}),
            "acquisition_repeated_page",
        ),
        (
            json!({"total":2,"data":[]}),
            json!({}),
            "acquisition_premature_empty_page",
        ),
    ] {
        let s = Stage::new();
        let (d, g) = fixture(
            json!({"kind":"page","parameter":"page","start":1,"step":1,"totalPagesPointer":"/total"}),
        );
        let (m, _) = run(&s, d, g, vec![page(a), page(b)]);
        assert_eq!(m["complete"], false);
        assert_eq!(m["error"], error);
        assert!(m["projection"].is_null());
    }
}
#[test]
fn offsets_reconcile_without_sampling() {
    for (rows, error) in [
        (vec![json!({"v":3})], None),
        (
            vec![json!({"v":3}), json!({"v":4})],
            Some("acquisition_pagination_total_mismatch"),
        ),
    ] {
        let s = Stage::new();
        let (d, g) = fixture(
            json!({"kind":"offset","parameter":"offset","start":0,"step":2,"totalRecordsPointer":"/total"}),
        );
        let (m, urls) = run(
            &s,
            d,
            g,
            vec![
                page(json!({"total":3,"data":[{"v":1},{"v":2}]})),
                page(json!({"total":3,"data":rows})),
            ],
        );
        assert_eq!(m["error"], json!(error));
        assert!(urls[1].ends_with("offset=2"));
    }
}
#[test]
fn cursor_is_private_and_loops_stop() {
    let s = Stage::new();
    let (d, g) = fixture(json!({"kind":"cursor","parameter":"cursor","nextPointer":"/next"}));
    let (m, urls) = run(
        &s,
        d,
        g,
        vec![
            page(json!({"next":"opaque-secret-token","data":[{"v":1}]})),
            page(json!({"next":"opaque-secret-token","data":[{"v":2}]})),
        ],
    );
    assert_eq!(m["error"], "acquisition_pagination_loop");
    assert_eq!(urls.len(), 2);
    assert!(urls[1].contains("opaque-secret-token"));
    assert!(m["responses"][1]["requestUrl"]
        .as_str()
        .unwrap()
        .contains("opaque-secret-token"));
    assert!(fs::read_to_string(s.0.join("response-000001.bin"))
        .unwrap()
        .contains("opaque-secret-token"));
}
#[test]
fn next_links_cannot_expand_owner_authority_or_change_selection() {
    for next in [
        "https://localhost/data?selection=fixed&page=2",
        "https://public.example/other?selection=fixed&page=2",
        "?selection=changed&page=2",
        "?selection=fixed&unexpected=x",
    ] {
        let s = Stage::new();
        let (d, g) =
            fixture(json!({"kind":"next","nextPointer":"/next","continuationParameters":["page"]}));
        let (m, urls) = run(&s, d, g, vec![page(json!({"next":next,"data":[{"v":1}]}))]);
        assert_eq!(m["complete"], false);
        assert_eq!(urls.len(), 1);
    }
}
#[test]
fn link_header_with_quoted_comma_follows_only_next() {
    let s = Stage::new();
    let (d, g) = fixture(json!({"kind":"link","continuationParameters":["page"]}));
    let first=response(200,b"{\"data\":[{\"v\":1}]}",&[("link","<?selection=fixed&page=2>; rel=\"next\"; title=\"a,b\", <?selection=fixed&page=1>; rel=\"prev\"")]);
    let (m, urls) = run(&s, d, g, vec![first, page(json!({"data":[{"v":2}]}))]);
    assert_eq!(m["complete"], true);
    assert_eq!(urls.len(), 2);
}
#[test]
fn redirect_refuses_local_destination_before_transport() {
    let s = Stage::new();
    let (d, mut g) = fixture(json!({"kind":"none"}));
    g.max_redirects = 1;
    let (m, urls) = run(
        &s,
        d,
        g,
        vec![response(
            302,
            b"redirect body",
            &[("location", "https://127.0.0.1/data")],
        )],
    );
    assert_eq!(m["complete"], false);
    assert_eq!(urls.len(), 1);
    assert_eq!(
        fs::read(s.0.join("response-000001.bin")).unwrap(),
        b"redirect body"
    );
}
#[test]
fn identity_csv_is_byte_exact_and_failure_counts_include_excess_read() {
    let s = Stage::new();
    let (mut d, mut g) = fixture(json!({"kind":"none"}));
    d.format = Format::Csv;
    g.response_contract = Some(ResponseContract {
        format: Format::Csv,
        pagination: Pagination::None,
    });
    let raw = b"date,value\r\n2000-01-01,12.30\r\n";
    let (m, _) = run(
        &s,
        d.clone(),
        g.clone(),
        vec![response(200, raw, &[("content-type", "text/csv")])],
    );
    assert_eq!(m["projection"]["sha256"], digest(raw));
    assert_eq!(fs::read(s.0.join("response-000001.bin")).unwrap(), raw);
    let s = Stage::new();
    g.limits.max_bytes_per_attempt = 8;
    let (m, _) = run(
        &s,
        d,
        g,
        vec![response(200, raw, &[("content-type", "text/csv")])],
    );
    assert_eq!(m["error"], "acquisition_received_byte_limit");
    assert_eq!(m["counts"]["receivedBytes"], 9);
    assert!(m["projection"].is_null());
}
#[test]
fn transfer_and_document_failures_remain_ineligible() {
    for (raw, headers, error) in [
        (
            b"date,value\n1,2".as_slice(),
            vec![("content-type", "text/csv"), ("content-length", "900")],
            "acquisition_content_length_mismatch",
        ),
        (
            b"<html>login</html>".as_slice(),
            vec![("content-type", "text/csv")],
            "acquisition_unexpected_document",
        ),
        (
            b"x,\xff".as_slice(),
            vec![("content-type", "text/csv")],
            "acquisition_utf8_required",
        ),
        (
            b"gzip".as_slice(),
            vec![("content-type", "text/csv"), ("content-encoding", "gzip")],
            "acquisition_content_encoding_unsupported",
        ),
    ] {
        let s = Stage::new();
        let (mut d, mut g) = fixture(json!({"kind":"none"}));
        d.format = Format::Csv;
        g.response_contract = Some(ResponseContract {
            format: Format::Csv,
            pagination: Pagination::None,
        });
        let (m, _) = run(&s, d, g, vec![response(200, raw, &headers)]);
        assert_eq!(m["error"], error);
        assert!(m["projection"].is_null());
    }
}
#[test]
fn metadata_validation_reserves_pagination_and_authentication_fields() {
    let (mut d, mut g) =
        fixture(json!({"kind":"cursor","parameter":"cursor","nextPointer":"/next"}));
    d.query.insert("cursor".into(), "opaque".into());
    assert!(destination::initial(&d, &g).is_err());
    d.query.remove("cursor");
    g.credential_binding = Some("fake-test".into());
    g.credential_origin = Some("https://public.example".into());
    for name in [
        "Range",
        "Host",
        "x[bad]",
        "Accept-Encoding",
        "Authorization",
    ] {
        g.authentication = Some(Authentication::Header { name: name.into() });
        assert!(g.validate().is_err());
    }
    g.authentication = Some(Authentication::Header {
        name: "X-Test-Key".into(),
    });
    assert!(g.validate().is_ok());
}
#[test]
fn native_resolver_blocks_loopback_before_http() {
    let (_, mut g) = fixture(json!({"kind":"none"}));
    g.routes[0].origin = "https://localhost".into();
    let result = Native.get(
        &url::Url::parse("https://localhost/data").unwrap(),
        &g,
        None,
    );
    assert!(matches!(result, Err("acquisition_destination_blocked")));
}
#[test]
fn literal_query_constraints_are_required_on_every_request() {
    let (d, mut g) = fixture(json!({"kind":"none"}));
    g.query_constraints = BTreeMap::from([("selection".into(), vec!["fixed".into()])]);
    assert!(destination::initial(&d, &g).is_ok());
    for text in [
        "https://public.example/data",
        "https://public.example/data?selection=changed",
    ] {
        assert!(destination::authorized(&url::Url::parse(text).unwrap(), &g).is_err());
    }
}
#[test]
fn extreme_owner_numbers_are_rejected_without_arithmetic_overflow() {
    let limits = Limits {
        memory_mib: u64::MAX,
        ..Default::default()
    };
    assert_eq!(limits.validate(), Err("acquisition_policy_invalid"));
    let limits = Limits {
        wall_seconds: u64::MAX,
        ..Default::default()
    };
    assert_eq!(limits.validate(), Err("acquisition_policy_invalid"));
}

#[test]
fn owner_response_contract_prevents_data_pointer_substitution_and_partial_page_selection() {
    let (d, g) = fixture(
        json!({"kind":"page","parameter":"page","start":1,"step":1,"totalPagesPointer":"/meta/pages"}),
    );
    assert!(destination::initial(&d, &g).is_ok());
    {
        let mut bad = d.clone();
        bad.pagination = Pagination::None;
        assert_eq!(
            destination::initial(&bad, &g).unwrap_err(),
            "acquisition_response_contract_not_authorized"
        );
    }
    let mut bad = d.clone();
    bad.pagination = Pagination::Page {
        parameter: "page".into(),
        start: 1,
        step: 1,
        total_pages_pointer: "/data/0/heldoutValue".into(),
    };
    assert_eq!(
        destination::initial(&bad, &g).unwrap_err(),
        "acquisition_response_contract_not_authorized"
    );
    let mut bad = d.clone();
    bad.format = Format::Json {
        records_pointer: "/data/0/privateArray".into(),
    };
    assert_eq!(
        destination::initial(&bad, &g).unwrap_err(),
        "acquisition_response_contract_not_authorized"
    );
    for (start, step) in [(2, 1), (1, 2)] {
        let mut bad = d.clone();
        bad.pagination = Pagination::Page {
            parameter: "page".into(),
            start,
            step,
            total_pages_pointer: "/meta/pages".into(),
        };
        assert_eq!(
            destination::initial(&bad, &g).unwrap_err(),
            "acquisition_response_contract_not_authorized"
        );
    }
}
#[test]
fn owner_hint_can_pin_existing_grants_without_rewriting_their_serialization() {
    let (d, mut g) = fixture(json!({"kind":"none"}));
    g.response_contract = None;
    assert_eq!(
        destination::initial(&d, &g).unwrap_err(),
        "acquisition_response_contract_required"
    );
    let serialized = serde_json::to_string(&g).unwrap();
    assert!(!serialized.contains("responseContract"));
    g.request_hint = Some(RequestHint {
        url: d.url.clone(),
        query: d.query.clone(),
        format: d.format.clone(),
        pagination: d.pagination.clone(),
        notes: "Owner declared response shape".into(),
    });
    assert!(destination::initial(&d, &g).is_ok());
    let encoded = serde_json::to_string(&g).unwrap();
    assert!(!encoded.contains("responseContract"));
    let decoded: Grant = serde_json::from_str(&encoded).unwrap();
    assert_eq!(serde_json::to_string(&decoded).unwrap(), encoded);
}
