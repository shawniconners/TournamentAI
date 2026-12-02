use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const VERSION: &str = "https-acquisition-v1";
pub const ADAPTER: &str = "ordered-json-records-v1";
pub type Result<T> = std::result::Result<T, &'static str>;
pub fn digest(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(b))
}
pub fn identity(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Definition {
    pub version: String,
    pub source_id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    pub format: Format,
    pub pagination: Pagination,
    pub selection: String,
    pub source_vintage: String,
    #[serde(default)]
    pub credential_binding: Option<String>,
    #[serde(default)]
    pub predecessor: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Format {
    Csv,
    Tsv,
    Json {
        #[serde(rename = "recordsPointer")]
        records_pointer: String,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Pagination {
    None,
    Page {
        parameter: String,
        start: u64,
        step: u64,
        #[serde(rename = "totalPagesPointer")]
        total_pages_pointer: String,
    },
    Offset {
        parameter: String,
        start: u64,
        step: u64,
        #[serde(rename = "totalRecordsPointer")]
        total_records_pointer: String,
    },
    Cursor {
        parameter: String,
        #[serde(rename = "nextPointer")]
        next_pointer: String,
    },
    Next {
        #[serde(rename = "nextPointer")]
        next_pointer: String,
        #[serde(rename = "continuationParameters")]
        continuation_parameters: Vec<String>,
    },
    Link {
        #[serde(rename = "continuationParameters")]
        continuation_parameters: Vec<String>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    pub origin: String,
    pub path_prefix: String,
    pub query_parameters: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Authentication {
    Bearer,
    Header { name: String },
    Query { parameter: String },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grant {
    pub grant_id: String,
    pub source_id: String,
    pub routes: Vec<Route>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub documentation_url: Option<String>,
    #[serde(default)]
    pub request_hint: Option<RequestHint>,
    #[serde(default)]
    pub query_constraints: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub credential_binding: Option<String>,
    #[serde(default)]
    pub authentication: Option<Authentication>,
    #[serde(default)]
    pub credential_origin: Option<String>,
    #[serde(default)]
    pub max_redirects: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_contract: Option<ResponseContract>,
    #[serde(default)]
    pub limits: Limits,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResponseContract {
    pub format: Format,
    pub pagination: Pagination,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestHint {
    pub url: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    pub format: Format,
    pub pagination: Pagination,
    pub notes: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub max_attempts: u64,
    pub max_requests: u64,
    pub max_received_bytes: u64,
    pub max_requests_per_attempt: u64,
    pub max_bytes_per_attempt: u64,
    pub max_snapshot_bytes: u64,
    pub max_pages: u64,
    pub max_json_page_bytes: u64,
    pub max_pending: u64,
    #[serde(rename = "memoryMiB")]
    pub memory_mib: u64,
    pub cpu_seconds: u64,
    pub wall_seconds: u64,
    pub request_seconds: u64,
    pub storage_bytes: u64,
    pub temporary_storage_bytes: u64,
    pub physical_headroom_bytes: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_attempts: 20,
            max_requests: 1000,
            max_received_bytes: 2 * 1024 * 1024 * 1024,
            max_requests_per_attempt: 100,
            max_bytes_per_attempt: 256 * 1024 * 1024,
            max_snapshot_bytes: 256 * 1024 * 1024,
            max_pages: 100,
            max_json_page_bytes: 8 * 1024 * 1024,
            max_pending: 4,
            memory_mib: 512,
            cpu_seconds: 300,
            wall_seconds: 600,
            request_seconds: 60,
            storage_bytes: 4 * 1024 * 1024 * 1024,
            temporary_storage_bytes: 2 * 1024 * 1024 * 1024,
            physical_headroom_bytes: 256 * 1024 * 1024,
        }
    }
}
impl Limits {
    pub fn validate(&self) -> Result<()> {
        if !(64..=131072).contains(&self.memory_mib)
            || self.max_attempts > 1_000_000
            || self.max_requests == 0
            || self.max_requests > 1_000_000
            || self.max_received_bytes == 0
            || self.max_received_bytes > 1_099_511_627_776
            || self.max_requests_per_attempt == 0
            || self.max_requests_per_attempt > 100_000
            || self.max_bytes_per_attempt == 0
            || self.max_bytes_per_attempt > self.max_received_bytes
            || self.max_snapshot_bytes == 0
            || self.max_snapshot_bytes > 1_099_511_627_776
            || self.max_pages == 0
            || self.max_pages > 10_000
            || self.max_json_page_bytes == 0
            || self.max_json_page_bytes > self.memory_mib * 1024 * 1024 / 16
            || self.max_json_page_bytes > 128 * 1024 * 1024
            || self.max_pending == 0
            || self.max_pending > 64
            || !(1..=86400).contains(&self.wall_seconds)
            || !(1..=86400).contains(&self.cpu_seconds)
            || self.request_seconds == 0
            || self.request_seconds > self.wall_seconds
            || self.storage_bytes
                < self
                    .max_bytes_per_attempt
                    .saturating_add(self.max_snapshot_bytes)
            || self.temporary_storage_bytes
                < self
                    .max_bytes_per_attempt
                    .saturating_add(self.max_snapshot_bytes)
            || self.physical_headroom_bytes < 16 * 1024 * 1024
            || [
                self.storage_bytes,
                self.temporary_storage_bytes,
                self.physical_headroom_bytes,
            ]
            .iter()
            .any(|n| *n > i64::MAX as u64)
        {
            return Err("acquisition_policy_invalid");
        }
        Ok(())
    }
}
fn pointer(s: &str) -> bool {
    s.len() <= 512 && (s.is_empty() || s.starts_with('/')) && !s.contains(['\r', '\n'])
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        if self.version != VERSION
            || !identity(&self.source_id)
            || self.title.is_empty()
            || self.title.len() > 200
            || self.selection.is_empty()
            || self.selection.len() > 2000
            || self.source_vintage.is_empty()
            || self.source_vintage.len() > 2000
            || self.query.len() > 40
            || self
                .query
                .iter()
                .any(|(k, v)| !parameter(k) || v.len() > 4096)
            || self
                .credential_binding
                .as_ref()
                .is_some_and(|s| !identity(s))
            || self
                .predecessor
                .as_ref()
                .is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("acquisition_definition");
        }
        crate::destination::url(&self.url)?;
        match &self.format {
            Format::Json { records_pointer } if !pointer(records_pointer) => {
                return Err("acquisition_records_pointer")
            }
            _ => {}
        }
        if !matches!(self.pagination, Pagination::None)
            && !matches!(self.format, Format::Json { .. })
        {
            return Err("acquisition_pagination_format");
        }
        match &self.pagination {
            Pagination::Page {
                parameter: p,
                step,
                total_pages_pointer,
                ..
            } if !parameter(p) || *step == 0 || !pointer(total_pages_pointer) => {
                return Err("acquisition_pagination")
            }
            Pagination::Offset {
                parameter: p,
                step,
                total_records_pointer,
                ..
            } if !parameter(p) || *step == 0 || !pointer(total_records_pointer) => {
                return Err("acquisition_pagination")
            }
            Pagination::Cursor {
                parameter: p,
                next_pointer,
            } if !parameter(p) || !pointer(next_pointer) => return Err("acquisition_pagination"),
            Pagination::Next {
                next_pointer,
                continuation_parameters,
            } if !pointer(next_pointer)
                || continuation_parameters.is_empty()
                || continuation_parameters.iter().any(|p| !parameter(p)) =>
            {
                return Err("acquisition_pagination")
            }
            Pagination::Link {
                continuation_parameters,
            } if continuation_parameters.is_empty()
                || continuation_parameters.iter().any(|p| !parameter(p)) =>
            {
                return Err("acquisition_pagination")
            }
            _ => {}
        }
        match &self.pagination {
            Pagination::Page { parameter, .. }
            | Pagination::Offset { parameter, .. }
            | Pagination::Cursor { parameter, .. }
                if self.query.contains_key(parameter) =>
            {
                return Err("acquisition_pagination_parameter_reserved")
            }
            Pagination::Next {
                continuation_parameters,
                ..
            }
            | Pagination::Link {
                continuation_parameters,
            } if continuation_parameters.len() > 40
                || continuation_parameters
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != continuation_parameters.len()
                || continuation_parameters
                    .iter()
                    .any(|p| self.query.contains_key(p)) =>
            {
                return Err("acquisition_pagination_parameter_reserved")
            }
            _ => {}
        }
        Ok(())
    }
}
pub fn parameter(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-[]".contains(&b))
}
impl Grant {
    /// Response extraction can affect observable counters. Only the owner can
    /// authorize those paths, completeness rules and generated page parameters.
    pub fn authorize_response(&self, d: &Definition) -> Result<()> {
        let contract = self
            .response_contract
            .as_ref()
            .map(|r| (&r.format, &r.pagination))
            .or_else(|| {
                self.request_hint
                    .as_ref()
                    .map(|h| (&h.format, &h.pagination))
            });
        if let Some((format, pagination)) = contract {
            if &d.format != format || &d.pagination != pagination {
                return Err("acquisition_response_contract_not_authorized");
            }
        } else if !matches!(d.format, Format::Csv | Format::Tsv)
            || !matches!(d.pagination, Pagination::None)
        {
            return Err("acquisition_response_contract_required");
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        self.limits.validate()?;
        if !identity(&self.grant_id)
            || !identity(&self.source_id)
            || self.routes.is_empty()
            || self.routes.len() > 16
            || self.max_redirects > 5
            || self.description.len() > 2000
            || self
                .documentation_url
                .as_ref()
                .is_some_and(|s| crate::destination::url(s).is_err())
            || self
                .credential_binding
                .as_ref()
                .is_some_and(|s| !identity(s))
            || self.credential_binding.is_some() != self.authentication.is_some()
            || self.credential_binding.is_some() != self.credential_origin.is_some()
        {
            return Err("acquisition_grant");
        }
        for r in &self.routes {
            let u = crate::destination::url(&r.origin)?;
            if u.origin().ascii_serialization() != r.origin
                || !r.path_prefix.starts_with('/')
                || r.path_prefix.contains(['?', '#', '\\', '%'])
                || r.query_parameters.len() > 40
                || r.query_parameters.iter().any(|p| !parameter(p))
            {
                return Err("acquisition_route");
            }
        }
        if let Some(c) = &self.response_contract {
            Definition {
                version: VERSION.into(),
                source_id: self.source_id.clone(),
                title: "Owner response contract".into(),
                url: self.routes[0].origin.clone(),
                query: BTreeMap::new(),
                format: c.format.clone(),
                pagination: c.pagination.clone(),
                selection: "Owner response extraction and completeness rules".into(),
                source_vintage: "Unverified".into(),
                credential_binding: None,
                predecessor: None,
            }
            .validate()?;
        }
        if let Some(origin) = &self.credential_origin {
            if !self.routes.iter().any(|r| &r.origin == origin) {
                return Err("acquisition_credential_origin");
            }
        }
        if let Some(Authentication::Header { name }) = &self.authentication {
            if name.is_empty()
                || name.len() > 100
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || [
                    "host",
                    "cookie",
                    "proxy-authorization",
                    "authorization",
                    "connection",
                    "transfer-encoding",
                    "content-length",
                    "accept",
                    "accept-encoding",
                    "range",
                    "if-range",
                    "if-match",
                    "if-none-match",
                    "upgrade",
                    "te",
                    "trailer",
                ]
                .contains(&name.to_ascii_lowercase().as_str())
            {
                return Err("acquisition_authentication");
            }
        }
        if let Some(Authentication::Query { parameter: p }) = &self.authentication {
            if !parameter(p) || self.query_constraints.contains_key(p) {
                return Err("acquisition_authentication");
            }
        }
        if self.query_constraints.len() > 40
            || self.query_constraints.iter().any(|(k, v)| {
                !parameter(k) || v.is_empty() || v.len() > 100 || v.iter().any(|s| s.len() > 4096)
            })
        {
            return Err("acquisition_query_constraints");
        }
        Ok(())
    }
}

pub fn definition_schema() -> serde_json::Value {
    use serde_json::json;
    let object = |properties: serde_json::Value, required: Vec<&str>| json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    let parameter = json!({"type":"string","pattern":"^[A-Za-z0-9_\\[\\]-]{1,100}$"});
    let pointer = json!({"type":"string","maxLength":512,"description":"JSON Pointer; empty selects the root"});
    let names =
        json!({"type":"array","items":parameter,"minItems":1,"maxItems":40,"uniqueItems":true});
    let format = json!({"oneOf":[object(json!({"kind":{"enum":["csv","tsv"]}}),vec!["kind"]),object(json!({"kind":{"const":"json"},"recordsPointer":pointer}),vec!["kind","recordsPointer"])]});
    let pagination = json!({"oneOf":[
    object(json!({"kind":{"const":"none"}}),vec!["kind"]),
    object(json!({"kind":{"const":"page"},"parameter":parameter,"start":{"type":"integer","minimum":0},"step":{"type":"integer","minimum":1},"totalPagesPointer":pointer}),vec!["kind","parameter","start","step","totalPagesPointer"]),
    object(json!({"kind":{"const":"offset"},"parameter":parameter,"start":{"type":"integer","minimum":0},"step":{"type":"integer","minimum":1},"totalRecordsPointer":pointer}),vec!["kind","parameter","start","step","totalRecordsPointer"]),
    object(json!({"kind":{"const":"cursor"},"parameter":parameter,"nextPointer":pointer}),vec!["kind","parameter","nextPointer"]),
    object(json!({"kind":{"const":"next"},"nextPointer":pointer,"continuationParameters":names}),vec!["kind","nextPointer","continuationParameters"]),
    object(json!({"kind":{"const":"link"},"continuationParameters":names}),vec!["kind","continuationParameters"])
    ]});
    object(
        json!({"version":{"const":VERSION},"sourceId":{"type":"string","maxLength":80},"title":{"type":"string","minLength":1,"maxLength":200},"url":{"type":"string","maxLength":8192,"description":"Public HTTPS origin/path; put all query parameters in query"},"query":{"type":"object","maxProperties":40,"additionalProperties":{"type":"string","maxLength":4096}},"format":format,"pagination":pagination,"selection":{"type":"string","minLength":1,"maxLength":2000},"sourceVintage":{"type":"string","minLength":1,"maxLength":2000},"credentialBinding":{"type":["string","null"]},"predecessor":{"type":["string","null"]}}),
        vec![
            "version",
            "sourceId",
            "title",
            "url",
            "format",
            "pagination",
            "selection",
            "sourceVintage",
        ],
    )
}
