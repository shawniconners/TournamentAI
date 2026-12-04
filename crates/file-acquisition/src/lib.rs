//! Whole public files. No authentication, source policies, pagination or extraction.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::IpAddr,
    path::PathBuf,
    time::Duration,
};
pub const VERSION: &str = "file-acquisition-v2";
pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    Csv,
    Tsv,
    JsonRecords,
}
impl Format {
    pub fn filename(&self) -> &'static str {
        match self {
            Self::Csv => "acquired.csv",
            Self::Tsv => "acquired.tsv",
            Self::JsonRecords => "acquired.json",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub version: String,
    pub url: String,
    pub format: Format,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub expected_sha256: Option<String>,
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        if self.version != VERSION
            || self.title.len() > 200
            || self.expected_sha256.as_ref().is_some_and(|s| {
                s.len() != 64
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err("acquisition_definition");
        }
        url(&self.url)?;
        Ok(())
    }
}
pub fn url(s: &str) -> Result<url::Url> {
    if s.len() > 8192 || s.contains(['\\', '\r', '\n', '\t']) {
        return Err("acquisition_url");
    }
    let u = url::Url::parse(s).map_err(|_| "acquisition_url")?;
    if u.scheme() != "https"
        || u.port_or_known_default() != Some(443)
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.path().contains('%')
        || !matches!(u.host(), Some(url::Host::Domain(_)))
    {
        return Err("acquisition_public_https_required");
    }
    if u.query_pairs().any(|(key, _)| {
        let key = key.to_ascii_lowercase();
        matches!(
            key.as_str(),
            "api_key"
                | "apikey"
                | "api-key"
                | "token"
                | "access_token"
                | "authorization"
                | "password"
                | "secret"
                | "signature"
                | "sig"
                | "awsaccesskeyid"
        ) || key.starts_with("x-amz-")
            || key.starts_with("x-goog-")
    }) {
        return Err("acquisition_authentication_unsupported");
    }
    Ok(u)
}
fn redirected(current: &url::Url, location: &str, hop: usize) -> Result<url::Url> {
    if hop >= 3 {
        return Err("acquisition_redirect_limit");
    }
    let next = current.join(location).map_err(|_| "acquisition_redirect")?;
    url(next.as_str())
}
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [a, b, c, _] = a.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || a == 100 && (64..=127).contains(&b)
                || a == 169 && b == 254
                || a == 172 && (16..=31).contains(&b)
                || a == 192 && (b == 168 || b == 0 || b == 2 || b == 88 && c == 99)
                || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                || a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(a) => {
            if let Some(v) = a.to_ipv4_mapped() {
                return public(IpAddr::V4(v));
            }
            let s = a.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && (s[1] <= 0x1ff || s[1] == 0xdb8))
                && s[0] != 0x2002
                && !(s[0] == 0x3fff && (s[1] & 0xf000) == 0)
        }
    }
}
fn checked_addresses(addrs: &[std::net::SocketAddr]) -> Result<()> {
    if addrs.is_empty()
        || addrs.len() > 128
        || addrs.iter().any(|a| a.port() != 443 || !public(a.ip()))
    {
        Err("acquisition_destination_blocked")
    } else {
        Ok(())
    }
}
fn checked_peer(peer: Option<std::net::SocketAddr>, addrs: &[std::net::SocketAddr]) -> Result<()> {
    if peer.is_none_or(|a| !addrs.contains(&a) || !public(a.ip())) {
        Err("acquisition_peer_unverified")
    } else {
        Ok(())
    }
}
fn visit(current: &url::Url, seen: &mut std::collections::BTreeSet<String>) -> Result<()> {
    if !seen.insert(current.to_string()) {
        Err("acquisition_redirect_loop")
    } else {
        Ok(())
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub definition: Definition,
    pub directory: PathBuf,
}
fn progress(bytes: u64) -> Result<()> {
    println!("{}", json!({"event":"progress","receivedBytes":bytes}));
    std::io::stdout().flush().map_err(|_| "acquisition_output")
}
async fn download(input: &Input) -> Result<Value> {
    input.definition.validate()?;
    let started = unix_ms()?;
    let mut chain = Vec::new();
    let mut current = url(&input.definition.url)?;
    let mut seen = std::collections::BTreeSet::new();
    for hop in 0..=3 {
        progress(0)?;
        visit(&current, &mut seen)?;
        chain.push(current.to_string());
        let host = current.host_str().ok_or("acquisition_url")?;
        let addrs = tokio::time::timeout(
            Duration::from_secs(15),
            tokio::net::lookup_host((host, 443)),
        )
        .await
        .map_err(|_| "acquisition_dns_deadline")?
        .map_err(|_| "acquisition_dns_failed")?
        .collect::<Vec<_>>();
        checked_addresses(&addrs)?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .referer(false)
            .resolve_to_addrs(host, &addrs)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(0)
            .user_agent("TournamentAI/file-acquisition-v2")
            .build()
            .map_err(|_| "acquisition_transport")?;
        let mut response = tokio::time::timeout(
            Duration::from_secs(60),
            client
                .get(current.clone())
                .header("Accept-Encoding", "identity")
                .send(),
        )
        .await
        .map_err(|_| "acquisition_headers_deadline")?
        .map_err(|_| "acquisition_network_or_tls_failed")?;
        checked_peer(response.remote_addr(), &addrs)?;
        if response
            .headers()
            .iter()
            .map(|(k, v)| k.as_str().len() + v.as_bytes().len())
            .sum::<usize>()
            > 65536
        {
            return Err("acquisition_headers_limit");
        }
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or("acquisition_redirect")?;
            current = redirected(&current, location, hop)?;
            continue;
        }
        complete_response(
            response.status().as_u16(),
            response.headers().contains_key("content-range"),
            response
                .headers()
                .get("content-encoding")
                .map(|v| v.as_bytes()),
        )?;
        let mut headers = serde_json::Map::new();
        for name in [
            "content-type",
            "etag",
            "last-modified",
            "content-length",
            "content-encoding",
        ] {
            if let Some(value) = response.headers().get(name) {
                if value.len() > 1024 {
                    return Err("acquisition_provenance_header_limit");
                }
                headers.insert(name.into(), json!(value.as_bytes()));
            }
        }
        let expected = response.content_length();
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(input.directory.join("body.bin"))
            .map_err(|_| "acquisition_staging_storage")?;
        let mut body = Body::new(file);
        progress(0)?;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "acquisition_body_interrupted")?
        {
            body.push(&chunk)?;
            progress(body.bytes)?;
        }
        let (mut file, bytes, digest) =
            body.finish(expected, input.definition.expected_sha256.as_deref())?;
        file.flush().map_err(|_| "acquisition_staging_storage")?;
        file.sync_all().map_err(|_| "acquisition_staging_storage")?;
        return Ok(
            json!({"version":VERSION,"complete":true,"bytes":bytes,"sha256":digest,"body":"body.bin","sourceUrl":input.definition.url,"finalUrl":current.as_str(),"redirects":hop,"redirectChain":chain,"responseHeaders":headers,"status":200,"format":input.definition.format,"retrievalStartedAtUnixMs":started,"bodyCompletedAtUnixMs":unix_ms()?}),
        );
    }
    Err("acquisition_redirect_limit")
}
pub fn child_main() -> std::io::Result<()> {
    let mut size = [0; 4];
    std::io::stdin().read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    if size == 0 || size > 65536 {
        return Err(std::io::Error::other("acquisition_input"));
    }
    let mut bytes = vec![0; size];
    std::io::stdin().read_exact(&mut bytes)?;
    let input: Input =
        serde_json::from_slice(&bytes).map_err(|_| std::io::Error::other("acquisition_input"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let manifest = match runtime.block_on(download(&input)) {
        Ok(v) => v,
        Err(e) => json!({"version":VERSION,"complete":false,"error":e}),
    };
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(input.directory.join("manifest.json"))?;
    serde_json::to_writer(&mut file, &manifest)?;
    file.sync_all()?;
    println!("{}", json!({"event":"finished"}));
    Ok(())
}

fn complete_response(status: u16, range: bool, encoding: Option<&[u8]>) -> Result<()> {
    if status != 200 || range {
        return Err("acquisition_complete_response_required");
    }
    if encoding.is_some_and(|v| v != b"identity") {
        return Err("acquisition_content_encoding_unsupported");
    }
    Ok(())
}
struct Body<W> {
    file: W,
    sha: Sha256,
    bytes: u64,
    tail: Vec<u8>,
}
impl<W: Write> Body<W> {
    fn new(file: W) -> Self {
        Self {
            file,
            sha: Sha256::new(),
            bytes: 0,
            tail: Vec::new(),
        }
    }
    fn push(&mut self, chunk: &[u8]) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(chunk.len() as u64)
            .ok_or("raw_manifest_implementation_limit")?;
        if self.bytes.div_ceil(4 * 1024 * 1024) > 200_000 {
            return Err("raw_manifest_implementation_limit");
        }
        self.tail.extend_from_slice(chunk);
        match std::str::from_utf8(&self.tail) {
            Ok(_) => self.tail.clear(),
            Err(e) if e.error_len().is_none() => {
                self.tail.drain(..e.valid_up_to());
            }
            Err(_) => return Err("acquisition_utf8_required"),
        }
        self.file
            .write_all(chunk)
            .map_err(|_| "acquisition_staging_storage")?;
        self.sha.update(chunk);
        Ok(())
    }
    fn finish(self, expected: Option<u64>, sha: Option<&str>) -> Result<(W, u64, String)> {
        if self.bytes == 0 || !self.tail.is_empty() || expected.is_some_and(|n| n != self.bytes) {
            return Err("acquisition_incomplete_body");
        }
        let digest = format!("{:x}", self.sha.finalize());
        if sha.is_some_and(|s| s != digest) {
            return Err("acquisition_checksum_mismatch");
        }
        Ok((self.file, self.bytes, digest))
    }
}
#[cfg(test)]
mod tests;

fn unix_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "acquisition_clock")?
        .as_millis() as u64)
}
