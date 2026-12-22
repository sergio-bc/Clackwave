//! Update checking against the project's GitHub releases.
//!
//! Clackwave ships without any HTTP, JSON or hashing crates, so this module keeps
//! that property: a minimal JSON reader, a SHA-256 implementation checked against
//! the FIPS 180-4 test vectors, and numeric version comparison. Everything in this
//! file is platform independent; the network transport lives behind `cfg` further
//! down (WinHTTP on Windows, a `curl`/`wget` child process on Linux).
//!
//! The primary source is `updates.json`, the manifest attached to every release:
//! it needs no token and is not rate limited. The GitHub API payload parser
//! (`release_from_api`, with `RELEASES_API` as its endpoint) is kept for tests and
//! tools that already have that JSON; the app itself never calls the API.

use std::fmt;

/// GitHub API endpoint for the latest Clackwave release.
/// Not fetched by the app (the manifest is the primary source); kept for tests and tools.
pub const RELEASES_API: &str = "https://api.github.com/repos/sergio-bc/Clackwave/releases/latest";
/// Manifest attached to every release (no rate limit, no token).
pub const RELEASES_MANIFEST: &str =
    "https://github.com/sergio-bc/Clackwave/releases/latest/download/updates.json";
/// Human readable releases page, opened when an update cannot be installed automatically.
pub const RELEASES_PAGE: &str = "https://github.com/sergio-bc/Clackwave/releases/latest";

// ---------------------------------------------------------------------------
// Versions
// ---------------------------------------------------------------------------

/// Strips a leading `v`/`V` and validates `MAJOR[.MINOR[.PATCH[.BUILD]]]` with numeric parts.
pub fn normalize_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
    if trimmed.is_empty() || !trimmed.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Numeric parts of a normalized version. A part that does not fit in u64 is
/// saturated instead of dropped, so it still compares as huge and never shifts the
/// following parts into the wrong position (1.<huge>.5 must stay newer than 1.5).
fn version_parts(version: &str) -> Vec<u64> {
    normalize_version(version)
        .map(|v| v.split('.').map(|p| p.parse::<u64>().unwrap_or(u64::MAX)).collect())
        .unwrap_or_default()
}

/// True when `latest` is a strictly newer numeric version than `current`.
/// Missing components compare as 0 (`1.3` > `1.2.9`, `1.2.1` == `1.2.1.0`).
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (version_parts(latest), version_parts(current));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Minimal JSON reader
// ---------------------------------------------------------------------------

/// Small JSON tree, enough for GitHub release payloads and the update manifest.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Number(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }
}

/// Parses a complete JSON document; returns None on any syntax error.
pub fn parse_json(text: &str) -> Option<Json> {
    let mut parser = JsonParser { bytes: text.as_bytes(), pos: 0, depth: 0 };
    let value = parser.value()?;
    parser.skip_ws();
    if parser.pos == parser.bytes.len() {
        Some(value)
    } else {
        None
    }
}

/// Deepest nesting the reader accepts; a hostile document cannot overflow the stack.
const MAX_JSON_DEPTH: usize = 64;

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl JsonParser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn expect(&mut self, want: u8) -> Option<()> {
        if self.bump()? == want {
            Some(())
        } else {
            None
        }
    }

    fn value(&mut self) -> Option<Json> {
        if self.depth >= MAX_JSON_DEPTH {
            return None;
        }
        self.depth += 1;
        let value = self.value_inner();
        self.depth -= 1;
        value
    }

    fn value_inner(&mut self) -> Option<Json> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::String),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            _ => self.number(),
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Option<Json> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn object(&mut self) -> Option<Json> {
        self.expect(b'{')?;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek()? == b'}' {
            self.pos += 1;
            return Some(Json::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            let value = self.value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.bump()? {
                b',' => continue,
                b'}' => return Some(Json::Object(entries)),
                _ => return None,
            }
        }
    }

    fn array(&mut self) -> Option<Json> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek()? == b']' {
            self.pos += 1;
            return Some(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match self.bump()? {
                b',' => continue,
                b']' => return Some(Json::Array(items)),
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            match self.bump()? {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => match self.bump()? {
                    b'"' => out.push(b'"'),
                    b'\\' => out.push(b'\\'),
                    b'/' => out.push(b'/'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'u' => {
                        let hi = self.hex4()?;
                        let code = if (0xD800..0xDC00).contains(&hi) {
                            // Surrogate pair: the low half must follow as \uXXXX.
                            self.expect(b'\\')?;
                            self.expect(b'u')?;
                            let lo = self.hex4()?;
                            if !(0xDC00..0xE000).contains(&lo) {
                                return None;
                            }
                            0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                        } else {
                            hi
                        };
                        let ch = char::from_u32(code)?;
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    _ => return None,
                },
                b => out.push(b),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let digit = (self.bump()? as char).to_digit(16)?;
            value = value * 16 + digit;
        }
        Some(value)
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
            self.pos += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.pos]).ok()?.parse::<f64>().ok().map(Json::Number)
    }
}

// ---------------------------------------------------------------------------
// GitHub release / update manifest
// ---------------------------------------------------------------------------

/// One downloadable file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateAsset {
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

/// What the app needs to know about the newest release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub windows: Option<UpdateAsset>,
    pub linux: Option<UpdateAsset>,
}

impl UpdateInfo {
    /// The asset that fits the platform this binary runs on.
    pub fn asset_for_platform(&self) -> Option<&UpdateAsset> {
        if cfg!(windows) {
            self.windows.as_ref()
        } else {
            self.linux.as_ref()
        }
    }
}

// ---------------------------------------------------------------------------
// In-app updater state
// ---------------------------------------------------------------------------

/// How often the app checks for updates on its own.
#[cfg_attr(not(windows), allow(dead_code))] // the in-app updater is Windows-only for now
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Seconds since the Unix epoch (0 when the system clock is before 1970).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Live state of the in-app updater, shared between the UI thread and its workers.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading(UpdateInfo),
    Installing(UpdateInfo),
    Failed(String),
}

#[cfg_attr(not(windows), allow(dead_code))]
impl UpdateState {
    /// True while a check or an install is in flight; action buttons are ignored then.
    pub fn is_busy(&self) -> bool {
        matches!(self, UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Installing(_))
    }

    /// True when the last check finished successfully (used to stamp `last_update_check`).
    pub fn check_succeeded(&self) -> bool {
        matches!(self, UpdateState::UpToDate | UpdateState::Available(_))
    }
}

fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

fn is_windows_setup(name: &str) -> bool {
    let n = lower(name);
    n.starts_with("clackwave-") && n.ends_with("-setup-x64.exe") && !n.ends_with(".sha256")
}

fn is_any_exe(name: &str) -> bool {
    let n = lower(name);
    n.ends_with(".exe") && !n.ends_with(".sha256")
}

fn is_linux_deb(name: &str) -> bool {
    lower(name).ends_with(".deb")
}

fn is_linux_bundle(name: &str) -> bool {
    let n = lower(name);
    n.contains("linux") && n.ends_with(".tar.gz")
}

fn checksum_of(asset: &Json) -> Option<String> {
    let digest = asset.get("digest")?.as_str()?;
    let hex = digest.strip_prefix("sha256:")?;
    let hex = hex.trim().to_ascii_lowercase();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex)
    } else {
        None
    }
}

fn asset_from_json(asset: &Json) -> Option<UpdateAsset> {
    Some(UpdateAsset {
        name: asset.get("name")?.as_str()?.to_string(),
        url: asset.get("browser_download_url")?.as_str()?.to_string(),
        sha256: checksum_of(asset),
        size: asset.get("size").and_then(Json::as_u64),
    })
}

fn pick_assets(assets: &[UpdateAsset]) -> (Option<UpdateAsset>, Option<UpdateAsset>) {
    let windows = assets
        .iter()
        .find(|a| is_windows_setup(&a.name))
        .or_else(|| assets.iter().find(|a| is_any_exe(&a.name)))
        .cloned();
    let linux = assets
        .iter()
        .find(|a| is_linux_deb(&a.name))
        .or_else(|| assets.iter().find(|a| is_linux_bundle(&a.name)))
        .cloned();
    (windows, linux)
}

fn info_from_parts(version: Option<String>, notes: Option<String>, page: Option<String>, assets: &[UpdateAsset]) -> Option<UpdateInfo> {
    let version = normalize_version(&version?)?;
    let (windows, linux) = pick_assets(assets);
    Some(UpdateInfo {
        version,
        notes: notes.unwrap_or_default(),
        page: trusted_page(page),
        windows,
        linux,
    })
}

/// The manifest may name any page URL; only GitHub-owned HTTPS pages are used,
/// otherwise the known releases page is opened instead.
fn trusted_page(page: Option<String>) -> String {
    page.filter(|p| parse_https_url(p).map(|u| is_trusted_host(&u.host)).unwrap_or(false))
        .unwrap_or_else(|| RELEASES_PAGE.to_string())
}

/// Parses a GitHub "latest release" payload (`/releases/latest`).
pub fn release_from_api(json: &str) -> Option<UpdateInfo> {
    let root = parse_json(json)?;
    let version = ["tag_name", "name", "version"].iter().find_map(|k| root.get(k)?.as_str().map(str::to_string));
    let notes = ["body", "notes"].iter().find_map(|k| root.get(k)?.as_str().map(str::to_string));
    let page = ["html_url", "page"].iter().find_map(|k| root.get(k)?.as_str().map(str::to_string));
    let assets: Vec<UpdateAsset> = root.get("assets")?.as_array()?.iter().filter_map(asset_from_json).collect();
    info_from_parts(version, notes, page, &assets)
}

/// Parses `updates.json`, the manifest attached to every release:
/// `{"version":"1.2.1","notes":"...","windows":{"url":"...","sha256":"..."},"linux":{...}}`.
pub fn manifest_from_json(json: &str) -> Option<UpdateInfo> {
    let root = parse_json(json)?;
    let version = root.get("version").or_else(|| root.get("tag_name"))?.as_str().map(str::to_string);
    let notes = root.get("notes").or_else(|| root.get("body")).and_then(Json::as_str).map(str::to_string);
    let page = root.get("page").or_else(|| root.get("html_url")).and_then(Json::as_str).map(str::to_string);
    let mut assets = Vec::new();
    for (platform, name) in [("windows", "Clackwave-Setup-x64.exe"), ("linux", "Clackwave-linux-x64.deb")] {
        let Some(entry) = root.get(platform) else { continue };
        let (url, sha256, size) = match entry {
            Json::String(url) => (Some(url.clone()), None, None),
            other => (
                other.get("url").and_then(Json::as_str).map(str::to_string),
                other.get("sha256").and_then(Json::as_str).map(str::to_string),
                other.get("size").and_then(Json::as_u64),
            ),
        };
        if let Some(url) = url {
            assets.push(UpdateAsset { name: name.to_string(), url, sha256, size });
        }
    }
    info_from_parts(version, notes, page, &assets)
}

// ---------------------------------------------------------------------------
// SHA-256 (FIPS 180-4)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Incremental SHA-256 hasher.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
            block: [0; 64],
            block_len: 0,
            total: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let block = self.block;
                compress(&mut self.state, &block);
                self.block_len = 0;
            }
        }
        while data.len() >= 64 {
            let (head, tail) = data.split_at(64);
            let mut block = [0u8; 64];
            block.copy_from_slice(head);
            compress(&mut self.state, &block);
            data = tail;
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bit_len = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.block_len != 56 {
            self.update(&[0]);
        }
        self.update(&bit_len.to_be_bytes());
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }

    for (slot, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *slot = slot.wrapping_add(add);
    }
}

/// Lowercase hex SHA-256 of a byte slice.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex(&hasher.finish())
}

/// Lowercase hex of a digest.
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256(..)")
    }
}

// ---------------------------------------------------------------------------
// HTTPS transport
// ---------------------------------------------------------------------------

/// Upper bound for any file the updater downloads (installers are ~40 MB).
pub const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;

/// A parsed `https://host/path` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpsUrl {
    pub host: String,
    pub path: String,
}

/// Parses an absolute HTTPS URL; rejects other schemes, empty hosts and odd characters.
pub fn parse_https_url(url: &str) -> Option<HttpsUrl> {
    // Whitespace and control characters are split differently by HTTP clients than
    // by this parser, so reject them before looking at the shape of the URL.
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty()
        || !host
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return None;
    }
    Some(HttpsUrl { host: host.to_ascii_lowercase(), path: path.to_string() })
}

/// True for the GitHub-owned hosts the updater downloads from.
pub fn is_trusted_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "github.com" || host == "api.github.com" || host.ends_with(".githubusercontent.com")
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Fetches an HTTPS URL into memory. Redirects that downgrade to plain HTTP are
/// refused on every platform (WinHTTP by policy on Windows, curl `--proto-redir`
/// or the manual wget redirect loop on Linux), and the response is capped at
/// `limit` bytes.
pub fn http_get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let parsed = parse_https_url(url).ok_or_else(|| format!("unsupported update URL: {url}"))?;
    if !is_trusted_host(&parsed.host) {
        return Err(format!("refusing to download from untrusted host: {}", parsed.host));
    }
    http_get_impl(url, limit)
}

#[cfg(windows)]
fn http_get_impl(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    use std::ffi::c_void;
    use std::ptr;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    // windows-sys does not export the WinHTTP helper macros; these are their values.
    const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const HTTPS_PORT: u16 = 443;
    const QUERY_STATUS_CODE: u32 = 19;
    const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let parsed = parse_https_url(url).ok_or_else(|| format!("unsupported update URL: {url}"))?;
    let agent = wide("Clackwave updater");
    let host = wide(&parsed.host);
    let path = wide(&parsed.path);
    let verb = wide("GET");
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        WinHttpSetTimeouts(session.0, 5000, 10000, 10000, 30000);
        let connect = Handle(WinHttpConnect(session.0, host.as_ptr(), HTTPS_PORT, 0));
        if connect.0.is_null() {
            return Err(format!("cannot connect to {}", parsed.host));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0 {
            return Err("WinHttpSendRequest failed".to_string());
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err("WinHttpReceiveResponse failed".to_string());
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        if WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE | QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            ptr::null_mut(),
        ) == 0
        {
            return Err("cannot read the HTTP status code".to_string());
        }
        if status != 200 {
            return Err(format!("HTTP {status} for {url}"));
        }
        // Schannel validates the server certificate against the Windows store;
        // nothing here may weaken that.
        // The socket timeouts above bound single operations only, so a server that
        // trickles data could keep this loop alive forever. Cap the whole download.
        const DOWNLOAD_DEADLINE: Duration = Duration::from_secs(180);
        let deadline = Instant::now() + DOWNLOAD_DEADLINE;
        let mut out = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        loop {
            if Instant::now() >= deadline {
                return Err(format!("download from {url} timed out"));
            }
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return Err("WinHttpQueryDataAvailable failed".to_string());
            }
            if available == 0 {
                break;
            }
            let want = available.min(buf.len() as u32);
            let mut read: u32 = 0;
            if WinHttpReadData(request.0, buf.as_mut_ptr() as *mut c_void, want, &mut read) == 0 {
                return Err("WinHttpReadData failed".to_string());
            }
            if read == 0 {
                break;
            }
            if out.len() as u64 + u64::from(read) > limit {
                return Err(format!("response from {url} is larger than {limit} bytes"));
            }
            out.extend_from_slice(&buf[..read as usize]);
        }
        Ok(out)
    }
}

/// Overall deadline for one download; curl and wget also get their own limits.
#[cfg(not(windows))]
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Redirects the wget fallback follows by hand (wget cannot restrict their scheme).
#[cfg(not(windows))]
const MAX_WGET_REDIRECTS: usize = 5;

/// Reads `child`'s stdout with an overall deadline and the size cap, then waits for
/// it. Stderr belongs to the caller. The child is killed when the deadline is hit.
#[cfg(not(windows))]
fn read_download(
    child: &mut std::process::Child,
    url: &str,
    limit: u64,
) -> Result<(Vec<u8>, std::process::ExitStatus), String> {
    use std::io::Read;
    use std::sync::mpsc;
    use std::time::Instant;

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("cannot read the downloader output".to_string());
    };
    // Read on a helper thread so a stalled server cannot block the deadline.
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(16);
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(Ok(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    break;
                }
            }
        }
    });

    let deadline = Instant::now() + DOWNLOAD_TIMEOUT;
    let mut out = Vec::new();
    let mut failure = None;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            failure = Some(format!("download from {url} timed out"));
            break;
        }
        match rx.recv_timeout(remaining) {
            Ok(Ok(chunk)) => {
                // Enforce the cap chunk by chunk, before the whole body is in memory.
                if out.len() as u64 + chunk.len() as u64 > limit {
                    failure = Some(format!("response from {url} is larger than {limit} bytes"));
                    break;
                }
                out.extend_from_slice(&chunk);
            }
            Ok(Err(e)) => {
                failure = Some(format!("reading the download failed: {e}"));
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                failure = Some(format!("download from {url} timed out"));
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(message) = failure {
        // Closing the channel and killing the child unblocks the reader thread.
        drop(rx);
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        return Err(message);
    }
    let status = child.wait().map_err(|e| format!("waiting for the download failed: {e}"))?;
    let _ = reader.join();
    Ok((out, status))
}

#[cfg(not(windows))]
fn http_get_impl(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    use std::process::{Command, Stdio};

    parse_https_url(url).ok_or_else(|| format!("unsupported update URL: {url}"))?;
    let cap = limit.to_string();
    // --proto-redir refuses redirects that downgrade to plain HTTP.
    let curl = Command::new("curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            &cap,
            "--max-time",
            "60",
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match curl {
        Ok(child) => child,
        Err(_) => return wget_get(url, limit),
    };
    let (body, status) = read_download(&mut child, url, limit)?;
    if status.success() {
        Ok(body)
    } else {
        Err(format!("download failed for {url} (exit {:?})", status.code()))
    }
}

/// wget fallback. `--https-only` only restricts recursive downloads, so redirects
/// are followed here by hand: every hop must be HTTPS or the download is refused.
#[cfg(not(windows))]
fn wget_get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut current = url.to_string();
    for _ in 0..=MAX_WGET_REDIRECTS {
        let mut child = Command::new("wget")
            // --max-redirect=0 stops wget before it follows a redirect we did not check.
            .args([
                "-O",
                "-",
                "--https-only",
                "--max-redirect=0",
                "--timeout=60",
                "--tries=1",
                "--server-response",
                &current,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("no downloader available (curl or wget): {e}"))?;
        // Drain stderr in parallel (progress output can be long) and keep its start,
        // which holds the response headers with a possible Location line.
        let stderr_reader = child.stderr.take().map(|mut stderr| {
            std::thread::spawn(move || {
                let mut log = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    match stderr.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if log.len() < 16 * 1024 {
                                log.extend_from_slice(&buf[..n]);
                            }
                        }
                    }
                }
                String::from_utf8_lossy(&log).into_owned()
            })
        });
        let result = read_download(&mut child, &current, limit);
        let log = stderr_reader.map(|reader| reader.join().unwrap_or_default()).unwrap_or_default();
        let (body, status) = result?;
        let location = log.lines().find_map(|line| {
            let rest = line.trim().strip_prefix("Location:")?.trim();
            Some(rest.trim_end_matches("[following]").trim().to_string())
        });
        match location {
            Some(next) => {
                if !next.to_ascii_lowercase().starts_with("https://") {
                    return Err(format!("refusing a non-HTTPS redirect from {current} to {next}"));
                }
                current = next;
            }
            None if status.success() => return Ok(body),
            None => return Err(format!("download failed for {current} (exit {:?})", status.code())),
        }
    }
    Err(format!("too many redirects while downloading {url}"))
}

/// Downloads and parses `updates.json` (or `url_override`, used by tests).
pub fn fetch_update_info(url_override: Option<&str>) -> Result<UpdateInfo, String> {
    let url = url_override.unwrap_or(RELEASES_MANIFEST);
    let body = http_get(url, 1024 * 1024)?;
    let text = String::from_utf8(body).map_err(|_| "update manifest is not UTF-8".to_string())?;
    manifest_from_json(&text).ok_or_else(|| "update manifest is malformed".to_string())
}

/// Checks the manifest for a release newer than `current`.
pub fn check_for_update(current: &str, url_override: Option<&str>) -> Result<(UpdateInfo, bool), String> {
    let info = fetch_update_info(url_override)?;
    let newer = is_newer(&info.version, current);
    Ok((info, newer))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_urls_are_parsed_and_hosts_restricted() {
        let u = parse_https_url("https://github.com/sergio-bc/Clackwave/releases/latest/download/updates.json").unwrap();
        assert_eq!(u.host, "github.com");
        assert_eq!(u.path, "/sergio-bc/Clackwave/releases/latest/download/updates.json");
        let u = parse_https_url("https://example.com").unwrap();
        assert_eq!(u.path, "/");
        assert!(parse_https_url("http://github.com/x").is_none());
        assert!(parse_https_url("https:///missing-host").is_none());
        assert!(parse_https_url("https://exa mple.com/x").is_none());
        assert!(parse_https_url("https://github.com/a\tb").is_none());
        assert!(parse_https_url("https://github.com/a\nb").is_none());
        assert!(is_trusted_host("github.com"));
        assert!(is_trusted_host("api.github.com"));
        assert!(is_trusted_host("objects.githubusercontent.com"));
        assert!(!is_trusted_host("evil.com"));
        assert!(!is_trusted_host("github.com.evil.com"));
        assert!(!is_trusted_host("evil-githubusercontent.com"));
    }

    #[test]
    fn version_normalization_and_comparison() {
        assert_eq!(normalize_version(" v1.2.1 "), Some("1.2.1".into()));
        assert_eq!(normalize_version("1.2"), Some("1.2".into()));
        assert_eq!(normalize_version("1.2.1.4"), Some("1.2.1.4".into()));
        assert_eq!(normalize_version("v"), None);
        assert_eq!(normalize_version("1.x"), None);
        assert_eq!(normalize_version(""), None);
        assert!(is_newer("1.2.2", "1.2.1"));
        assert!(is_newer("1.3", "1.2.9"));
        assert!(is_newer("2", "1.9.9"));
        assert!(!is_newer("1.2.1", "1.2.1"));
        assert!(!is_newer("1.2.1", "1.2.1.0"));
        assert!(!is_newer("1.2", "1.2.1"));
        assert!(!is_newer("garbage", "1.2.1"));
        assert!(!is_newer("1.2.1", "garbage"));
        // A part too large for u64 saturates instead of being dropped (which made
        // 1.<huge>.5 compare equal to 1.5).
        assert!(is_newer("1.99999999999999999999.5", "1.5"));
        assert!(!is_newer("1.5", "1.99999999999999999999.5"));
        assert!(is_newer("2", "1.99999999999999999999"));
    }

    #[test]
    fn update_state_tracks_progress() {
        let info = UpdateInfo { version: "1.3.0".into(), ..UpdateInfo::default() };
        assert!(!UpdateState::Idle.is_busy());
        assert!(UpdateState::Checking.is_busy());
        assert!(UpdateState::Downloading(info.clone()).is_busy());
        assert!(UpdateState::Installing(info.clone()).is_busy());
        assert!(!UpdateState::Available(info.clone()).is_busy());
        assert!(UpdateState::Available(info.clone()).check_succeeded());
        assert!(UpdateState::UpToDate.check_succeeded());
        assert!(!UpdateState::Failed("offline".into()).check_succeeded());
        assert_eq!(UpdateState::Available(info.clone()), UpdateState::Available(info));
        assert_ne!(UpdateState::Idle, UpdateState::Checking);
    }

    #[test]
    fn json_reader_handles_objects_arrays_and_escapes() {
        let v = parse_json(r#"{"a": [1, 2.5, true, false, null], "b": "x\"y\\z\n\u00e9\ud83d\ude00"}"#).unwrap();
        assert_eq!(v.get("a").unwrap().as_array().unwrap()[0].as_u64(), Some(1));
        assert_eq!(v.get("b").unwrap().as_str(), Some("x\"y\\z\n\u{e9}\u{1F600}"));
        assert!(parse_json("").is_none());
        assert!(parse_json("[1,]").is_none());
        assert!(parse_json("{} trailing").is_none());
        assert!(parse_json(r#""\ud83d""#).is_none());
    }

    #[test]
    fn json_reader_rejects_excessive_nesting() {
        // One value call per array plus one for the scalar: the scalar sits at depth n.
        let allowed = format!("{}1{}", "[".repeat(MAX_JSON_DEPTH - 1), "]".repeat(MAX_JSON_DEPTH - 1));
        assert!(parse_json(&allowed).is_some());
        let too_deep = format!("{}1{}", "[".repeat(MAX_JSON_DEPTH), "]".repeat(MAX_JSON_DEPTH));
        assert!(parse_json(&too_deep).is_none());
        let objects = format!("{}1{}", "{\"a\":".repeat(MAX_JSON_DEPTH), "}".repeat(MAX_JSON_DEPTH));
        assert!(parse_json(&objects).is_none());
    }

    #[test]
    fn release_api_picks_setup_and_deb_assets() {
        let json = r#"{
            "tag_name": "v1.3.0",
            "body": "New stuff",
            "html_url": "https://github.com/sergio-bc/Clackwave/releases/tag/v1.3.0",
            "assets": [
                {"name": "Clackwave-1.3.0-Setup-x64.exe.sha256", "browser_download_url": "https://x/setup.sha256", "size": 65},
                {"name": "Clackwave-1.3.0-linux-x64.tar.gz", "browser_download_url": "https://x/linux.tar.gz", "size": 10},
                {"name": "Clackwave-1.3.0-Setup-x64.exe", "browser_download_url": "https://x/setup.exe", "size": 20, "digest": "sha256:AA"},
                {"name": "Clackwave-1.3.0-linux-x64.deb", "browser_download_url": "https://x/linux.deb", "size": 30},
                {"name": "updates.json", "browser_download_url": "https://x/updates.json", "size": 5}
            ]
        }"#;
        let info = release_from_api(json).unwrap();
        assert_eq!(info.version, "1.3.0");
        assert_eq!(info.notes, "New stuff");
        assert!(info.page.ends_with("/v1.3.0"));
        assert_eq!(info.windows.as_ref().unwrap().url, "https://x/setup.exe");
        // Invalid digest (not 64 hex chars) is ignored instead of trusted.
        assert_eq!(info.windows.as_ref().unwrap().sha256, None);
        assert_eq!(info.linux.as_ref().unwrap().url, "https://x/linux.deb");
    }

    #[test]
    fn release_api_prefers_named_setup_over_loose_exe() {
        let json = r#"{"tag_name":"v1.2.2","assets":[
            {"name": "uninstaller.exe", "browser_download_url": "https://x/un.exe"},
            {"name": "Clackwave-1.2.2-Setup-x64.exe", "browser_download_url": "https://x/setup.exe", "digest": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}
        ]}"#;
        let info = release_from_api(json).unwrap();
        assert_eq!(info.windows.unwrap().name, "Clackwave-1.2.2-Setup-x64.exe");
        assert!(info.linux.is_none());
    }

    #[test]
    fn manifest_parses_objects_and_plain_strings() {
        let json = r#"{"version":"1.3.0","notes":"hello","windows":{"url":"https://x/setup.exe","sha256":"abc"},"linux":"https://x/clackwave.deb"}"#;
        let info = manifest_from_json(json).unwrap();
        assert_eq!(info.version, "1.3.0");
        assert_eq!(info.notes, "hello");
        assert_eq!(info.page, RELEASES_PAGE);
        assert_eq!(info.windows.unwrap().url, "https://x/setup.exe");
        assert_eq!(info.linux.unwrap().url, "https://x/clackwave.deb");
        assert!(manifest_from_json(r#"{"version":"nope"}"#).is_none());
    }

    #[test]
    fn manifest_page_must_be_a_trusted_https_url() {
        let evil = r#"{"version":"1.3.0","page":"https://evil.example/update"}"#;
        assert_eq!(manifest_from_json(evil).unwrap().page, RELEASES_PAGE);
        let insecure = r#"{"version":"1.3.0","page":"http://github.com/sergio-bc/Clackwave"}"#;
        assert_eq!(manifest_from_json(insecure).unwrap().page, RELEASES_PAGE);
        let trusted = r#"{"version":"1.3.0","page":"https://github.com/sergio-bc/Clackwave/releases/tag/v1.3.0"}"#;
        assert_eq!(
            manifest_from_json(trusted).unwrap().page,
            "https://github.com/sergio-bc/Clackwave/releases/tag/v1.3.0"
        );
    }

    #[test]
    fn sha256_matches_fips_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Incremental updates across block boundaries must match the one-shot hash.
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let oneshot = sha256_hex(&data);
        let mut hasher = Sha256::new();
        for chunk in data.chunks(37) {
            hasher.update(chunk);
        }
        assert_eq!(hex(&hasher.finish()), oneshot);
    }
}
