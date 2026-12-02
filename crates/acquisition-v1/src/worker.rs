//! Fixed native worker. Original bodies are staged; no response values reach stdout.
use crate::{
    destination, Authentication, Definition, Format, Grant, Pagination, Result, ADAPTER, VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{Read, Write},
    net::{SocketAddr, ToSocketAddrs},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pub protocol: u32,
    pub definition: Definition,
    pub grant: Grant,
    pub directory: PathBuf,
    pub credential: Option<String>,
}
impl Drop for Input {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        if let Some(s) = &mut self.credential {
            s.zeroize();
        }
    }
}
pub struct Response {
    pub status: u16,
    pub headers: std::collections::BTreeMap<String, String>,
    pub body: Box<dyn Read>,
    pub peer: String,
}
pub trait Transport {
    fn get(
        &mut self,
        url: &url::Url,
        grant: &Grant,
        secret: Option<&crate::vault::Secret>,
    ) -> Result<Response>;
}
pub struct Native;
impl Transport for Native {
    fn get(
        &mut self,
        url: &url::Url,
        grant: &Grant,
        secret: Option<&crate::vault::Secret>,
    ) -> Result<Response> {
        destination::authorized(url, grant)?;
        let request_started = Instant::now();
        let host = url.host_str().ok_or("acquisition_host")?;
        let dns_host = host.to_string();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("public-dns".into())
            .spawn(move || {
                let r = (dns_host.as_str(), 443)
                    .to_socket_addrs()
                    .map(|v| v.collect::<Vec<SocketAddr>>());
                let _ = tx.send(r);
            })
            .map_err(|_| "acquisition_dns_failed")?;
        let addrs = rx
            .recv_timeout(Duration::from_secs(grant.limits.request_seconds))
            .map_err(|_| "acquisition_dns_deadline")?
            .map_err(|_| "acquisition_dns_failed")?;
        if addrs.is_empty()
            || addrs.len() > 128
            || addrs.iter().any(|a| !destination::public(a.ip()))
        {
            return Err("acquisition_destination_blocked");
        }
        let remaining = Duration::from_secs(grant.limits.request_seconds)
            .checked_sub(request_started.elapsed())
            .filter(|v| !v.is_zero())
            .ok_or("acquisition_request_elapsed_limit")?;
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .referer(false)
            .pool_max_idle_per_host(0)
            .resolve_to_addrs(host, &addrs)
            .timeout(remaining)
            .connect_timeout(remaining.min(Duration::from_secs(15)))
            .user_agent("TournamentAI/native-acquisition-v1")
            .build()
            .map_err(|_| "acquisition_transport_configuration")?;
        let request = credential_request(&client, url, grant, secret)?;
        // Never expose reqwest errors: they can contain credential-bearing URLs.
        let response = request
            .send()
            .map_err(|_| "acquisition_network_or_tls_failed")?;
        let peer = response
            .remote_addr()
            .ok_or("acquisition_peer_unverified")?;
        if !addrs.contains(&peer) || !destination::public(peer.ip()) {
            return Err("acquisition_peer_not_authorized");
        }
        let total: usize = response
            .headers()
            .iter()
            .map(|(k, v)| k.as_str().len() + v.as_bytes().len())
            .sum();
        if total > 65536 {
            return Err("acquisition_header_limit");
        }
        let mut headers = std::collections::BTreeMap::new();
        for key in [
            "content-type",
            "content-length",
            "content-encoding",
            "etag",
            "last-modified",
            "date",
            "location",
            "link",
            "retry-after",
        ] {
            if let Some(v) = response.headers().get(key) {
                let s = v.to_str().map_err(|_| "acquisition_header_encoding")?;
                if s.len() > 8192 {
                    return Err("acquisition_header_limit");
                }
                headers.insert(key.into(), s.into());
            }
        }
        Ok(Response {
            status: response.status().as_u16(),
            headers,
            body: Box::new(response),
            peer: peer.to_string(),
        })
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Counts {
    pub requests: u64,
    pub received_bytes: u64,
    pub pages: u64,
    pub records: u64,
    pub staged_bytes: u64,
}
pub struct Engine<T> {
    input: Input,
    transport: T,
    secret: Option<crate::vault::Secret>,
    began: Instant,
    pub counts: Counts,
    responses: Vec<Value>,
    metadata_bytes: usize,
    seen: BTreeSet<String>,
}
fn create(path: &Path) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "acquisition_staging_storage")
}
fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .ok_or("acquisition_pagination_metadata")
}
fn bytes_hash(path: &Path) -> Result<(u64, String)> {
    let mut f = File::open(path).map_err(|_| "acquisition_staging_storage")?;
    let mut b = [0; 65536];
    let mut n = 0;
    let mut h = Sha256::new();
    loop {
        let k = f.read(&mut b).map_err(|_| "acquisition_staging_storage")?;
        if k == 0 {
            break;
        }
        n += k as u64;
        h.update(&b[..k]);
    }
    Ok((n, format!("{:x}", h.finalize())))
}
fn next_link(text: &str) -> Result<Option<String>> {
    let mut segments = Vec::new();
    let (mut start, mut angle, mut quote) = (0, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '"' => quote = !quote,
            '<' if !quote => angle += 1,
            '>' if !quote => angle -= 1,
            ',' if !quote && angle == 0 => {
                segments.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    segments.push(&text[start..]);
    let mut next = None;
    for s in segments {
        let Some(lo) = s.find('<') else { continue };
        let Some(hi) = s.find('>') else {
            return Err("acquisition_link_header");
        };
        if hi <= lo {
            return Err("acquisition_link_header");
        }
        let is_next = s[hi + 1..]
            .split(';')
            .filter_map(|p| p.trim().strip_prefix("rel="))
            .any(|r| {
                r.trim_matches('"')
                    .split_ascii_whitespace()
                    .any(|v| v == "next")
            });
        if is_next {
            if next.is_some() {
                return Err("acquisition_link_ambiguous");
            }
            next = Some(s[lo + 1..hi].to_owned());
        }
    }
    Ok(next)
}
fn next_target(
    base: &url::Url,
    next: &str,
    d: &Definition,
    g: &Grant,
    parameters: &[String],
) -> Result<url::Url> {
    let u = base.join(next).map_err(|_| "acquisition_next_link")?;
    destination::authorized(&u, g)?;
    if u.origin() != base.origin() || u.path() != base.path() {
        return Err("acquisition_pagination_route_changed");
    }
    for (k, v) in &d.query {
        if !parameters.contains(k)
            && u.query_pairs()
                .filter(|(p, _)| p.as_ref() == k)
                .map(|(_, v)| v.to_string())
                .collect::<Vec<_>>()
                != vec![v.clone()]
        {
            return Err("acquisition_selection_changed");
        }
    }
    for (k, _) in u.query_pairs() {
        if !d.query.contains_key(k.as_ref()) && !parameters.iter().any(|p| p == k.as_ref()) {
            return Err("acquisition_selection_changed");
        }
    }
    Ok(u)
}
impl<T: Transport> Engine<T> {
    pub fn new(mut input: Input, transport: T) -> Result<Self> {
        if input.protocol != 1 {
            return Err("acquisition_worker_protocol");
        }
        destination::initial(&input.definition, &input.grant)?;
        let secret = input
            .credential
            .take()
            .map(crate::vault::Secret::new)
            .transpose()?;
        if input.grant.credential_binding.is_some() != secret.is_some() {
            return Err("acquisition_credential_unavailable");
        }
        Ok(Self {
            input,
            transport,
            secret,
            began: Instant::now(),
            counts: Counts::default(),
            responses: Vec::new(),
            metadata_bytes: 0,
            seen: BTreeSet::new(),
        })
    }
    fn progress(&self) -> Result<()> {
        let value = json!({"event":"progress","counts":self.counts});
        println!("{value}");
        std::io::stdout()
            .flush()
            .map_err(|_| "acquisition_worker_output")
    }
    fn deadline(&self) -> Result<()> {
        if self.began.elapsed().as_secs() >= self.input.grant.limits.wall_seconds {
            return Err("acquisition_elapsed_limit");
        }
        Ok(())
    }
    fn response(&mut self, url: &url::Url) -> Result<(PathBuf, Value)> {
        self.deadline()?;
        destination::authorized(url, &self.input.grant)?;
        if self.counts.requests >= self.input.grant.limits.max_requests_per_attempt {
            return Err("acquisition_request_limit");
        }
        self.counts.requests += 1;
        self.progress()?;
        let mut response = self
            .transport
            .get(url, &self.input.grant, self.secret.as_ref())?;
        if response
            .headers
            .get("content-encoding")
            .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
        {
            return Err("acquisition_content_encoding_unsupported");
        }
        let filename = format!("response-{:06}.bin", self.counts.requests);
        let path = self.input.directory.join(&filename);
        let mut file = create(&path)?;
        let mut sha = Sha256::new();
        let mut total = 0u64;
        let mut buffer = [0u8; 65536];
        let index = self.responses.len();
        self.responses.push(json!({"filename":filename,"status":response.status,"origin":url.origin().ascii_serialization(),"requestUrl":url.as_str(),"redirectLocation":response.headers.get("location"),"link":response.headers.get("link"),"pageOrdinal":self.counts.pages,"peer":response.peer,"contentType":response.headers.get("content-type"),"validators":{"etag":response.headers.get("etag"),"lastModified":response.headers.get("last-modified"),"date":response.headers.get("date")},"bytes":0,"complete":false}));
        self.metadata_bytes += serde_json::to_vec(&self.responses[index])
            .map_err(|_| "acquisition_metadata_encoding")?
            .len()
            + 256;
        if self.metadata_bytes > 16 * 1024 * 1024 {
            return Err("acquisition_manifest_format_limit");
        }
        loop {
            self.deadline()?;
            let remaining = self
                .input
                .grant
                .limits
                .max_bytes_per_attempt
                .saturating_sub(self.counts.received_bytes);
            let read_cap = buffer.len().min(remaining.saturating_add(1) as usize);
            let n = response
                .body
                .read(&mut buffer[..read_cap])
                .map_err(|_| "acquisition_body_interrupted")?;
            if n == 0 {
                break;
            }
            self.counts.received_bytes += n as u64;
            self.progress()?;
            if self.counts.received_bytes > self.input.grant.limits.max_bytes_per_attempt {
                return Err("acquisition_received_byte_limit");
            }
            total += n as u64;
            self.counts.staged_bytes += n as u64;
            file.write_all(&buffer[..n])
                .map_err(|_| "acquisition_staging_storage")?;
            sha.update(&buffer[..n]);
            self.responses[index]["bytes"] = json!(total);
            self.progress()?;
        }
        file.sync_all().map_err(|_| "acquisition_staging_storage")?;
        drop(file);
        if let Some(expected) = response.headers.get("content-length") {
            if expected.parse::<u64>().ok() != Some(total) {
                return Err("acquisition_content_length_mismatch");
            }
        }
        self.responses[index]["sha256"] = json!(format!("{:x}", sha.finalize()));
        self.responses[index]["complete"] = json!(true);
        let metadata = json!({"status":response.status,"location":response.headers.get("location"),"link":response.headers.get("link"),"contentType":response.headers.get("content-type")});
        Ok((path, metadata))
    }
    fn fetch(&mut self, start: &url::Url) -> Result<(url::Url, PathBuf, Value)> {
        let mut u = start.clone();
        let mut redirects = 0;
        let mut seen = BTreeSet::new();
        loop {
            if !seen.insert(u.to_string()) {
                return Err("acquisition_redirect_loop");
            }
            let (path, meta) = self.response(&u)?;
            let status = meta["status"].as_u64().ok_or("acquisition_status")?;
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if redirects >= self.input.grant.max_redirects {
                    return Err("acquisition_redirect_not_authorized");
                }
                redirects += 1;
                u = u
                    .join(
                        meta["location"]
                            .as_str()
                            .ok_or("acquisition_redirect_location")?,
                    )
                    .map_err(|_| "acquisition_redirect_location")?;
                destination::authorized(&u, &self.input.grant)?;
                continue;
            }
            if status != 200 {
                return Err(if status == 429 {
                    "acquisition_rate_limited"
                } else if status == 401 || status == 403 {
                    "acquisition_authentication_refused"
                } else {
                    "acquisition_http_status_refused"
                });
            }
            return Ok((u, path, meta));
        }
    }
    fn run(&mut self) -> Result<Value> {
        let d = self.input.definition.clone();
        let mut target = destination::initial(&d, &self.input.grant)?;
        match &d.pagination {
            Pagination::Page {
                parameter, start, ..
            }
            | Pagination::Offset {
                parameter, start, ..
            } => {
                target
                    .query_pairs_mut()
                    .append_pair(parameter, &start.to_string());
            }
            _ => {}
        }
        let is_json = matches!(d.format, Format::Json { .. });
        let mut projection = if is_json {
            let mut f = create(&self.input.directory.join("projection.json"))?;
            f.write_all(b"[")
                .map_err(|_| "acquisition_staging_storage")?;
            Some(f)
        } else {
            None
        };
        let mut projection_bytes = 1u64;
        let mut declared = None;
        let mut first = true;
        let mut ordinal = 0u64;
        let mut visited = BTreeSet::new();
        loop {
            self.deadline()?;
            if self.counts.pages >= self.input.grant.limits.max_pages {
                return Err("acquisition_page_limit");
            }
            if !visited.insert(crate::digest(target.as_str().as_bytes())) {
                return Err("acquisition_pagination_loop");
            }
            let (actual, path, meta) = self.fetch(&target)?;
            self.counts.pages += 1;
            if !is_json {
                let content = meta["contentType"]
                    .as_str()
                    .unwrap_or("")
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim();
                if ![
                    "text/csv",
                    "application/csv",
                    "text/tab-separated-values",
                    "text/plain",
                    "application/octet-stream",
                    "application/vnd.ms-excel",
                ]
                .contains(&content)
                {
                    return Err("acquisition_content_type");
                }
                validate_utf8(&path)?;
                let (bytes, sha) = bytes_hash(&path)?;
                if bytes == 0 {
                    return Err("acquisition_empty_body");
                }
                if bytes > self.input.grant.limits.max_snapshot_bytes {
                    return Err("acquisition_snapshot_byte_limit");
                }
                return Ok(
                    json!({"filename":path.file_name().and_then(|s|s.to_str()),"sha256":sha,"bytes":bytes,"suggestedFilename":if matches!(d.format,Format::Tsv){"acquired.tsv"}else{"acquired.csv"},"adapter":"identity-body-v1"}),
                );
            }
            let size = std::fs::metadata(&path)
                .map_err(|_| "acquisition_staging_storage")?
                .len();
            if size > self.input.grant.limits.max_json_page_bytes {
                return Err("acquisition_json_page_memory_policy");
            }
            let value: Value = serde_json::from_reader(
                File::open(&path).map_err(|_| "acquisition_staging_storage")?,
            )
            .map_err(|_| "acquisition_json_format")?;
            let Format::Json { records_pointer } = &d.format else {
                return Err("acquisition_format");
            };
            let rows = value
                .pointer(records_pointer)
                .and_then(Value::as_array)
                .ok_or("acquisition_records_pointer")?;
            if rows.iter().any(|v| !v.is_object()) {
                return Err("acquisition_record_format");
            }
            if !rows.is_empty() {
                let fingerprint = crate::digest(
                    &serde_json::to_vec(rows).map_err(|_| "acquisition_json_format")?,
                );
                if !self.seen.insert(fingerprint) {
                    return Err("acquisition_repeated_page");
                }
            }
            for row in rows {
                let bytes = serde_json::to_vec(row).map_err(|_| "acquisition_json_format")?;
                projection_bytes =
                    projection_bytes.saturating_add(bytes.len() as u64 + u64::from(!first));
                if projection_bytes + 1 > self.input.grant.limits.max_snapshot_bytes {
                    return Err("acquisition_snapshot_byte_limit");
                }
                let f = projection.as_mut().ok_or("acquisition_format")?;
                if !first {
                    f.write_all(b",")
                        .map_err(|_| "acquisition_staging_storage")?;
                }
                f.write_all(&bytes)
                    .map_err(|_| "acquisition_staging_storage")?;
                first = false;
                self.counts.records += 1;
            }
            let next = match &d.pagination {
                Pagination::None => None,
                Pagination::Page {
                    parameter,
                    start,
                    step,
                    total_pages_pointer,
                } => {
                    let total = number(
                        value
                            .pointer(total_pages_pointer)
                            .ok_or("acquisition_pagination_metadata")?,
                    )?;
                    if declared.is_some_and(|n| n != total) {
                        return Err("acquisition_pagination_total_changed");
                    }
                    declared = Some(total);
                    if total == 0 && !rows.is_empty() {
                        return Err("acquisition_pagination_metadata");
                    }
                    if self.counts.pages < total {
                        if rows.is_empty() {
                            return Err("acquisition_premature_empty_page");
                        }
                        ordinal = ordinal
                            .checked_add(1)
                            .ok_or("acquisition_pagination_limit")?;
                        let n = start
                            .checked_add(
                                ordinal
                                    .checked_mul(*step)
                                    .ok_or("acquisition_pagination_limit")?,
                            )
                            .ok_or("acquisition_pagination_limit")?;
                        Some(replace_query(&actual, parameter, &n.to_string()))
                    } else {
                        None
                    }
                }
                Pagination::Offset {
                    parameter,
                    start,
                    step,
                    total_records_pointer,
                } => {
                    let total = number(
                        value
                            .pointer(total_records_pointer)
                            .ok_or("acquisition_pagination_metadata")?,
                    )?;
                    if declared.is_some_and(|n| n != total) {
                        return Err("acquisition_pagination_total_changed");
                    }
                    declared = Some(total);
                    if self.counts.records + start < total {
                        if rows.len() as u64 != *step {
                            return Err("acquisition_pagination_step_mismatch");
                        }
                        ordinal = ordinal
                            .checked_add(*step)
                            .ok_or("acquisition_pagination_limit")?;
                        let n = start
                            .checked_add(ordinal)
                            .ok_or("acquisition_pagination_limit")?;
                        Some(replace_query(&actual, parameter, &n.to_string()))
                    } else {
                        if self.counts.records + start != total {
                            return Err("acquisition_pagination_total_mismatch");
                        }
                        None
                    }
                }
                Pagination::Cursor {
                    parameter,
                    next_pointer,
                } => match value.pointer(next_pointer) {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) if s.is_empty() => None,
                    Some(Value::String(s)) if s.len() <= 8192 => {
                        Some(replace_query(&actual, parameter, s))
                    }
                    _ => return Err("acquisition_cursor_format"),
                },
                Pagination::Next {
                    next_pointer,
                    continuation_parameters,
                } => match value.pointer(next_pointer) {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) if s.is_empty() => None,
                    Some(Value::String(s)) => Some(next_target(
                        &actual,
                        s,
                        &d,
                        &self.input.grant,
                        continuation_parameters,
                    )?),
                    _ => return Err("acquisition_next_link"),
                },
                Pagination::Link {
                    continuation_parameters,
                } => next_link(meta["link"].as_str().unwrap_or("")).and_then(|s| {
                    s.map(|s| {
                        next_target(&actual, &s, &d, &self.input.grant, continuation_parameters)
                    })
                    .transpose()
                })?,
            };
            self.progress()?;
            if let Some(next) = next {
                target = next;
            } else {
                break;
            }
        }
        let mut f = projection.take().ok_or("acquisition_format")?;
        f.write_all(b"]")
            .map_err(|_| "acquisition_staging_storage")?;
        f.sync_all().map_err(|_| "acquisition_staging_storage")?;
        drop(f);
        let (bytes, sha) = bytes_hash(&self.input.directory.join("projection.json"))?;
        Ok(
            json!({"filename":"projection.json","sha256":sha,"bytes":bytes,"suggestedFilename":"acquired.json","adapter":ADAPTER}),
        )
    }
    pub fn execute(mut self) -> Value {
        let result = self.run();
        let (projection, error) = match result {
            Ok(v) => (v, Value::Null),
            Err(code) => (Value::Null, json!(code)),
        };
        let manifest = json!({"version":VERSION,"complete":error.is_null(),"error":error,"counts":self.counts,"responses":self.responses,"projection":projection,"consistency":"retrieval interval; provider-wide atomicity and historical availability unverified","recovery":"Whole new retrieval attempt; no unverified byte/page continuation"});
        let Ok(file) = create(&self.input.directory.join("manifest.json")) else {
            return json!({"event":"finished","error":"acquisition_manifest_storage"});
        };
        if serde_json::to_writer(&file, &manifest).is_err() || file.sync_all().is_err() {
            return json!({"event":"finished","error":"acquisition_manifest_storage"});
        }
        json!({"event":"finished","manifest":"manifest.json"})
    }
}
fn replace_query(u: &url::Url, key: &str, value: &str) -> url::Url {
    let pairs: Vec<_> = u
        .query_pairs()
        .filter(|(k, _)| k.as_ref() != key)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut next = u.clone();
    next.set_query(None);
    for (k, v) in pairs {
        next.query_pairs_mut().append_pair(&k, &v);
    }
    next.query_pairs_mut().append_pair(key, value);
    next
}
fn validate_utf8(path: &Path) -> Result<()> {
    let mut file = File::open(path).map_err(|_| "acquisition_staging_storage")?;
    let mut pending = Vec::new();
    let mut bytes = [0; 65536];
    let mut initial = true;
    loop {
        let n = file
            .read(&mut bytes)
            .map_err(|_| "acquisition_staging_storage")?;
        if n == 0 {
            break;
        }
        pending.extend_from_slice(&bytes[..n]);
        if initial {
            let t = String::from_utf8_lossy(&pending[..pending.len().min(64)])
                .trim_start_matches('\u{feff}')
                .trim_start()
                .to_lowercase();
            if t.starts_with("<html") || t.starts_with("<!doctype") || t.starts_with("<?xml") {
                return Err("acquisition_unexpected_document");
            }
            initial = false;
        }
        match std::str::from_utf8(&pending) {
            Ok(_) => pending.clear(),
            Err(e) if e.error_len().is_none() => {
                pending.drain(..e.valid_up_to());
            }
            Err(_) => return Err("acquisition_utf8_required"),
        }
    }
    if !pending.is_empty() {
        return Err("acquisition_utf8_required");
    }
    Ok(())
}
pub fn child_main() -> std::io::Result<()> {
    let mut header = [0; 4];
    std::io::stdin().read_exact(&mut header)?;
    let n = u32::from_be_bytes(header) as usize;
    if n == 0 || n > 65536 {
        return Err(std::io::Error::other("acquisition_worker_input_limit"));
    }
    let mut bytes = zeroize::Zeroizing::new(vec![0; n]);
    std::io::stdin().read_exact(&mut bytes)?;
    let result = serde_json::from_slice::<Input>(&bytes)
        .map_err(|_| "acquisition_worker_input")
        .and_then(|v| Engine::new(v, Native))
        .map(|engine| engine.execute())
        .unwrap_or_else(|code| json!({"event":"finished","error":code}));
    println!("{result}");
    Ok(())
}

fn credential_request(
    client: &reqwest::blocking::Client,
    url: &url::Url,
    grant: &Grant,
    secret: Option<&crate::vault::Secret>,
) -> Result<reqwest::blocking::RequestBuilder> {
    let mut actual = url.clone();
    let auth =
        grant.credential_origin.as_deref() == Some(url.origin().ascii_serialization().as_str());
    if let Some(Authentication::Query { parameter }) = &grant.authentication {
        if url.query_pairs().any(|(k, _)| k.as_ref() == parameter) {
            return Err("acquisition_credential_parameter_reserved");
        }
        if auth {
            actual.query_pairs_mut().append_pair(
                parameter,
                secret.ok_or("acquisition_credential_unavailable")?.value(),
            );
        }
    }
    let mut request = client
        .get(actual)
        .header(
            reqwest::header::ACCEPT,
            "text/csv, text/tab-separated-values, application/json, text/plain;q=0.8",
        )
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if auth {
        if let Some(authentication) = &grant.authentication {
            let secret = secret.ok_or("acquisition_credential_unavailable")?;
            let (name, text) = match authentication {
                Authentication::Bearer => ("authorization", format!("Bearer {}", secret.value())),
                Authentication::Header { name } => (name.as_str(), secret.value().to_string()),
                Authentication::Query { .. } => ("", String::new()),
            };
            if !name.is_empty() {
                let mut value = reqwest::header::HeaderValue::from_str(&text)
                    .map_err(|_| "acquisition_credential_invalid")?;
                value.set_sensitive(true);
                request = request.header(name, value);
            }
        }
    }
    Ok(request)
}

#[cfg(test)]
mod authentication_tests {
    use super::*;
    #[test]
    fn credentials_are_sent_only_to_the_exact_bound_origin_and_headers_are_sensitive() {
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let secret = crate::vault::Secret::new("synthetic-test-only-private-value".into()).unwrap();
        let mut grant:Grant=serde_json::from_value(json!({"grantId":"auth-test","sourceId":"auth-test","routes":[{"origin":"https://one.example","pathPrefix":"/","queryParameters":[]},{"origin":"https://two.example","pathPrefix":"/","queryParameters":[]}],"credentialBinding":"test-only","credentialOrigin":"https://one.example","authentication":{"kind":"bearer"}})).unwrap();
        for auth in [
            Authentication::Bearer,
            Authentication::Header {
                name: "X-Test-Key".into(),
            },
            Authentication::Query {
                parameter: "private_key".into(),
            },
        ] {
            grant.authentication = Some(auth.clone());
            grant.validate().unwrap();
            for domain in ["one.example", "two.example"] {
                let u = url::Url::parse(&format!("https://{domain}/data")).unwrap();
                let r = credential_request(&client, &u, &grant, Some(&secret))
                    .unwrap()
                    .build()
                    .unwrap();
                let expected = domain == "one.example";
                match &auth {
                    Authentication::Bearer => {
                        assert_eq!(r.headers().contains_key("authorization"), expected)
                    }
                    Authentication::Header { name } => {
                        assert_eq!(r.headers().contains_key(name), expected)
                    }
                    Authentication::Query { parameter } => assert_eq!(
                        r.url()
                            .query_pairs()
                            .any(|(k, v)| k == parameter.as_str() && v == secret.value()),
                        expected
                    ),
                }
                assert!(!format!("{:?}", r.headers()).contains(secret.value()));
            }
        }
        grant.authentication = Some(Authentication::Query {
            parameter: "private_key".into(),
        });
        let u = url::Url::parse("https://one.example/data?private_key=forged").unwrap();
        assert!(matches!(
            credential_request(&client, &u, &grant, Some(&secret)),
            Err("acquisition_credential_parameter_reserved")
        ));
    }
}
