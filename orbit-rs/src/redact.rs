use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactKind {
    PemPrivateKey,
    UrlCredentials,
    BearerAuth,
    KnownApiToken,
    SensitiveKv,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedactSummary {
    pub redacted: bool,
    pub count: usize,
    pub kinds: Vec<RedactKind>,
}

impl RedactSummary {
    pub fn record(&mut self, kind: RedactKind) {
        self.redacted = true;
        self.count += 1;
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
    }

    pub fn merge(&mut self, other: &RedactSummary) {
        if other.count == 0 {
            return;
        }
        self.redacted = true;
        self.count += other.count;
        for kind in &other.kinds {
            if !self.kinds.contains(kind) {
                self.kinds.push(*kind);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedactOutput {
    pub text: String,
    pub summary: RedactSummary,
}

const PLACEHOLDER_PRIVATE_KEY: &str = "[REDACTED:PRIVATE_KEY]";
const PLACEHOLDER_URL_SECRET: &str = "[REDACTED:URL_SECRET]";
const PLACEHOLDER_AUTH_TOKEN: &str = "[REDACTED:AUTH_TOKEN]";
const PLACEHOLDER_API_TOKEN: &str = "[REDACTED:API_TOKEN]";
const PLACEHOLDER_SECRET: &str = "[REDACTED:SECRET]";

/// Single authoritative list of JSON secret fields stripped on non-secret export and UI DTOs.
pub const CREDENTIAL_JSON_FIELDS: &[&str] = &[
    "password",
    "private_key",
    "key_passphrase",
    "proxy_password",
];

pub fn strip_secret_fields(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for key in CREDENTIAL_JSON_FIELDS {
                map.remove(*key);
            }
            for child in map.values_mut() {
                strip_secret_fields(child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                strip_secret_fields(item);
            }
        }
        _ => {}
    }
}

pub fn redact_text(input: &str) -> RedactOutput {
    if input.is_empty() {
        return RedactOutput {
            text: String::new(),
            summary: RedactSummary::default(),
        };
    }

    let mut summary = RedactSummary::default();
    let step1 = redact_pem_private_keys(input, &mut summary);
    let step2 = redact_url_credentials(&step1, &mut summary);
    let step3 = redact_bearer_auth(&step2, &mut summary);
    let step4 = redact_known_api_tokens(&step3, &mut summary);
    let step5 = redact_sensitive_kv(&step4, &mut summary);

    RedactOutput {
        text: step5,
        summary,
    }
}

fn find_pem_begin(s: &str, from: usize) -> Option<(usize, usize)> {
    const PREFIX: &str = "-----BEGIN ";
    const SUFFIX: &str = "PRIVATE KEY-----";
    let mut search = from;
    while let Some(rel) = s[search..].find(PREFIX) {
        let start = search + rel;
        let line_end = s[start..].find('\n').map(|i| start + i).unwrap_or(s.len());
        let header = s[start..line_end].trim_end_matches('\r');
        if header.ends_with(SUFFIX) && header.len() >= PREFIX.len() + SUFFIX.len() {
            let middle = &header[PREFIX.len()..header.len() - SUFFIX.len()];
            if middle
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
            {
                return Some((start, line_end));
            }
        }
        search = start + PREFIX.len();
    }
    None
}

fn find_pem_end(s: &str, from: usize) -> Option<usize> {
    const PREFIX: &str = "-----END ";
    const SUFFIX: &str = "PRIVATE KEY-----";
    let mut search = from;
    while let Some(rel) = s[search..].find(PREFIX) {
        let start = search + rel;
        let line_end = s[start..].find('\n').map(|i| start + i).unwrap_or(s.len());
        let footer = s[start..line_end].trim_end_matches('\r');
        if footer.ends_with(SUFFIX) && footer.len() >= PREFIX.len() + SUFFIX.len() {
            let middle = &footer[PREFIX.len()..footer.len() - SUFFIX.len()];
            if middle
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
            {
                return Some(start + footer.len());
            }
        }
        search = start + PREFIX.len();
    }
    None
}

fn redact_pem_private_keys(input: &str, summary: &mut RedactSummary) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some((begin_start, header_end)) = find_pem_begin(input, cursor) {
        out.push_str(&input[cursor..begin_start]);
        if let Some(end_pos) = find_pem_end(input, header_end) {
            out.push_str(PLACEHOLDER_PRIVATE_KEY);
            summary.record(RedactKind::PemPrivateKey);
            cursor = end_pos;
        } else {
            let remainder = &input[header_end..];
            let has_key_body = remainder
                .lines()
                .skip(1)
                .any(|line| {
                    let trimmed = line.trim();
                    trimmed.len() >= 16
                        && trimmed
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b':' | b' ' | b'-'))
                });
            if has_key_body {
                out.push_str(PLACEHOLDER_PRIVATE_KEY);
                summary.record(RedactKind::PemPrivateKey);
                cursor = input.len();
                break;
            } else {
                out.push_str(&input[begin_start..header_end]);
                cursor = header_end;
            }
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn is_url_scheme_boundary(prev: Option<u8>) -> bool {
    match prev {
        None => true,
        Some(b) => !(b.is_ascii_alphanumeric() || b == b'_' || b == b'+' || b == b'-' || b == b'.'),
    }
}

fn redact_url_credentials(input: &str, summary: &mut RedactSummary) -> String {
    const SCHEMES: &[&str] = &[
        "postgresql://",
        "postgres://",
        "mongodb+srv://",
        "mongodb://",
        "mysql://",
        "rediss://",
        "redis://",
        "amqps://",
        "amqp://",
        "https://",
        "http://",
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched_scheme_len = None;
        if is_url_scheme_boundary(if i > 0 { Some(bytes[i - 1]) } else { None }) {
            for scheme in SCHEMES {
                let len = scheme.len();
                if i + len <= bytes.len() && bytes[i..i + len].eq_ignore_ascii_case(scheme.as_bytes()) {
                    matched_scheme_len = Some(len);
                    break;
                }
            }
        }

        if let Some(scheme_len) = matched_scheme_len {
            let auth_start = i + scheme_len;
            let mut j = auth_start;
            let mut colon_pos = None;
            let mut at_pos = None;
            while j < bytes.len() {
                let b = bytes[j];
                if b == b'@' {
                    at_pos = Some(j);
                    break;
                }
                if b == b'/' || b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b')' | b']') {
                    break;
                }
                if b == b':' && colon_pos.is_none() {
                    colon_pos = Some(j);
                }
                j += 1;
            }

            if let (Some(colon), Some(at)) = (colon_pos, at_pos) {
                let user = &input[auth_start..colon];
                let pass = &input[colon + 1..at];
                if !user.is_empty() && !pass.is_empty() && !is_placeholder_value(pass) {
                    out.push_str(&input[i..colon + 1]);
                    out.push_str(PLACEHOLDER_URL_SECRET);
                    out.push('@');
                    summary.record(RedactKind::UrlCredentials);
                    i = at + 1;
                    continue;
                }
            }

            out.push_str(&input[i..auth_start]);
            i = auth_start;
            continue;
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_auth_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')
}

fn redact_bearer_auth(input: &str, summary: &mut RedactSummary) -> String {
    const HEADER: &[u8] = b"authorization:";
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if i + HEADER.len() <= bytes.len()
            && bytes[i..i + HEADER.len()].eq_ignore_ascii_case(HEADER)
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut p = i + HEADER.len();
            while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
                p += 1;
            }
            let scheme_len = if p + 6 <= bytes.len() && bytes[p..p + 6].eq_ignore_ascii_case(b"bearer") {
                Some(6)
            } else if p + 5 <= bytes.len() && bytes[p..p + 5].eq_ignore_ascii_case(b"basic") {
                Some(5)
            } else {
                None
            };

            if let Some(slen) = scheme_len {
                let after_scheme = p + slen;
                let mut tok_start = after_scheme;
                while tok_start < bytes.len() && matches!(bytes[tok_start], b' ' | b'\t') {
                    tok_start += 1;
                }
                if tok_start > after_scheme {
                    let mut tok_end = tok_start;
                    while tok_end < bytes.len() && is_auth_token_byte(bytes[tok_end]) {
                        tok_end += 1;
                    }
                    let token = &input[tok_start..tok_end];
                    if token.len() >= 12 && !is_placeholder_value(token) {
                        out.push_str(&input[i..tok_start]);
                        out.push_str(PLACEHOLDER_AUTH_TOKEN);
                        summary.record(RedactKind::BearerAuth);
                        i = tok_end;
                        continue;
                    }
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_token_left_boundary(prev: Option<u8>) -> bool {
    match prev {
        None => true,
        Some(b) => !(b.is_ascii_alphanumeric() || b == b'_'),
    }
}

fn match_known_api_token(bytes: &[u8], i: usize) -> Option<usize> {
    if !is_token_left_boundary(if i > 0 { Some(bytes[i - 1]) } else { None }) {
        return None;
    }

    let rest = &bytes[i..];

    if rest.starts_with(b"github_pat_") {
        let mut end = i + 11;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        if end - (i + 11) >= 22 {
            return Some(end);
        }
    }

    if rest.len() >= 24
        && rest[0] == b'g'
        && rest[1] == b'h'
        && matches!(rest[2], b'p' | b'o' | b'u' | b's' | b'r')
        && rest[3] == b'_'
    {
        let mut end = i + 4;
        while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
            end += 1;
        }
        if end - (i + 4) >= 20 {
            return Some(end);
        }
    }

    if rest.starts_with(b"sk-") {
        let mut end = i + 3;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'-')
        {
            end += 1;
        }
        let body = &bytes[i + 3..end];
        if body.len() >= 20 && body.iter().any(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
            return Some(end);
        }
    }

    if rest.starts_with(b"sk_live_") || rest.starts_with(b"sk_test_") {
        let mut end = i + 8;
        while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
            end += 1;
        }
        if end - (i + 8) >= 16 {
            return Some(end);
        }
    }

    if rest.len() >= 20 && rest.starts_with(b"AKIA") {
        let slice = &rest[4..20];
        if slice.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            let next_ok = rest
                .get(20)
                .map(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                .unwrap_or(true);
            if next_ok {
                return Some(i + 20);
            }
        }
    }

    if rest.len() >= 39 && rest.starts_with(b"AIza") {
        let slice = &rest[4..39];
        if slice
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        {
            let next_ok = rest
                .get(39)
                .map(|b| !(b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-'))
                .unwrap_or(true);
            if next_ok {
                return Some(i + 39);
            }
        }
    }

    if rest.len() >= 21
        && rest[0] == b'x'
        && rest[1] == b'o'
        && rest[2] == b'x'
        && matches!(rest[3], b'b' | b'a' | b'p' | b'r' | b's')
        && rest[4] == b'-'
    {
        let mut end = i + 5;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-') {
            end += 1;
        }
        if end - (i + 5) >= 16 {
            return Some(end);
        }
    }

    None
}

fn redact_known_api_tokens(input: &str, summary: &mut RedactSummary) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if let Some(end) = match_known_api_token(bytes, i) {
            out.push_str(PLACEHOLDER_API_TOKEN);
            summary.record(RedactKind::KnownApiToken);
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

pub fn is_sensitive_column_name(raw_key: &str) -> bool {
    is_sensitive_key(raw_key)
}

pub fn is_placeholder(val: &str) -> bool {
    is_placeholder_value(val)
}

fn is_sensitive_key(raw_key: &str) -> bool {
    let normalized: String = raw_key
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '-' | ' '))
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect();

    if normalized.is_empty() || normalized.len() > 64 {
        return false;
    }

    const EXCLUDED_SUFFIXES: &[&str] = &[
        "_PATH",
        "_FILE",
        "_DIR",
        "_ENV",
        "_ENABLED",
        "_ENABLE",
        "_DISABLED",
        "_COUNT",
        "_LENGTH",
        "_MIN_LEN",
        "_MAX_LEN",
        "_TTL",
        "_TIMEOUT",
        "_HEADER",
        "_NAME",
        "_TYPE",
        "_MODE",
        "_FORMAT",
        "_ALGO",
        "_ALGORITHM",
        "_METHOD",
        "_EXPIRES",
        "_EXPIRY",
        "_ROTATION",
        "_PROMPT",
        "_REQUIRED",
        "_AUTH",
        "_POLICY",
    ];
    for suffix in EXCLUDED_SUFFIXES {
        if normalized.ends_with(suffix) {
            return false;
        }
    }

    const KEYWORDS: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "API_KEY",
        "APIKEY",
        "ACCESS_KEY",
        "PRIVATE_KEY",
        "AUTH_TOKEN",
        "CLIENT_SECRET",
        "DB_PASS",
        "REDIS_PASS",
        "MYSQL_PWD",
        "PGPASSWORD",
    ];

    KEYWORDS.iter().any(|kw| normalized.contains(kw))
}

fn is_placeholder_value(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains("[REDACTED:") {
        return true;
    }
    if (trimmed.starts_with('<') && trimmed.ends_with('>'))
        || (trimmed.starts_with("${") && trimmed.ends_with('}'))
        || (trimmed.starts_with("{{") && trimmed.ends_with("}}"))
    {
        return true;
    }
    if trimmed.starts_with('$')
        && trimmed.len() > 1
        && trimmed[1..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return true;
    }
    if trimmed.chars().all(|c| c == '*' || c == '•' || c == 'x' || c == 'X') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "null" | "none" | "nil" | "true" | "false" | "redacted" | "changeme" | "placeholder"
    ) || lower.starts_with("your_")
        || lower.starts_with("replace_")
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.'
}

fn redact_sensitive_kv(input: &str, summary: &mut RedactSummary) -> String {
    let mut out = String::with_capacity(input.len());
    let mut start = 0;
    for (idx, ch) in input.char_indices() {
        if ch == '\n' {
            redact_sensitive_kv_line(&input[start..=idx], &mut out, summary);
            start = idx + 1;
        }
    }
    if start < input.len() {
        redact_sensitive_kv_line(&input[start..], &mut out, summary);
    }
    out
}

fn redact_sensitive_kv_line(line: &str, out: &mut String, summary: &mut RedactSummary) {
    let trimmed_start = line.trim_start();
    if trimmed_start.starts_with('#') || trimmed_start.starts_with("//") {
        out.push_str(line);
        return;
    }

    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            if let Some(close_rel) = bytes[i + 1..].iter().position(|&b| b == quote) {
                let key_end = i + 1 + close_rel;
                let key = &line[i + 1..key_end];
                if is_sensitive_key(key) {
                    let mut p = key_end + 1;
                    while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
                        p += 1;
                    }
                    if p < bytes.len() && (bytes[p] == b':' || bytes[p] == b'=') {
                        let sep = p;
                        p += 1;
                        while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
                            p += 1;
                        }
                        if let Some((val_start, val_end, next_i)) = parse_value_span(line, p) {
                            let val = &line[val_start..val_end];
                            if !is_placeholder_value(val) {
                                out.push_str(&line[i..val_start]);
                                out.push_str(PLACEHOLDER_SECRET);
                                out.push_str(&line[val_end..next_i]);
                                summary.record(RedactKind::SensitiveKv);
                                i = next_i;
                                continue;
                            }
                        }
                        out.push_str(&line[i..=sep]);
                        i = sep + 1;
                        continue;
                    }
                }
            }
        }

        if (bytes[i].is_ascii_alphabetic() || bytes[i] == b'-')
            && (i == 0 || !is_key_char(bytes[i - 1]))
        {
            let is_cli_flag = bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-');
            let key_start = i;
            let mut key_end = i;
            while key_end < bytes.len() && is_key_char(bytes[key_end]) {
                key_end += 1;
            }
            let key = &line[key_start..key_end];
            if is_sensitive_key(key) {
                let mut p = key_end;
                while p < bytes.len() && matches!(bytes[p], b' ' | b'\t') {
                    p += 1;
                }
                let has_sep = p < bytes.len()
                    && (bytes[p] == b'='
                        || (bytes[p] == b':'
                            && bytes
                                .get(p + 1)
                                .map(|&b| matches!(b, b' ' | b'\t' | b'"' | b'\''))
                                .unwrap_or(false)));
                let has_cli_space_val = is_cli_flag && p > key_end && p < bytes.len() && bytes[p] != b'-';

                if has_sep || has_cli_space_val {
                    let val_scan_start = if has_sep {
                        let mut q = p + 1;
                        while q < bytes.len() && matches!(bytes[q], b' ' | b'\t') {
                            q += 1;
                        }
                        q
                    } else {
                        p
                    };

                    if let Some((val_start, val_end, next_i)) = parse_value_span(line, val_scan_start) {
                        let val = &line[val_start..val_end];
                        if !is_placeholder_value(val) {
                            out.push_str(&line[key_start..val_start]);
                            out.push_str(PLACEHOLDER_SECRET);
                            out.push_str(&line[val_end..next_i]);
                            summary.record(RedactKind::SensitiveKv);
                            i = next_i;
                            continue;
                        }
                    }
                }
            }
        }

        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
}

fn parse_value_span(line: &str, start: usize) -> Option<(usize, usize, usize)> {
    let bytes = line.as_bytes();
    if start >= bytes.len() || matches!(bytes[start], b'\n' | b'\r') {
        return None;
    }

    if bytes[start] == b'"' || bytes[start] == b'\'' {
        let quote = bytes[start];
        let val_start = start + 1;
        let mut j = val_start;
        while j < bytes.len() {
            if quote == b'"' && bytes[j] == b'\\' && j + 1 < bytes.len() {
                j += 2;
                continue;
            }
            if bytes[j] == quote {
                return Some((val_start, j, j + 1));
            }
            if bytes[j] == b'\n' || bytes[j] == b'\r' {
                return None;
            }
            j += 1;
        }
        return None;
    }

    let mut end = start;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;
    while end < bytes.len() {
        let b = bytes[end];
        if b == b'{' {
            brace_depth += 1;
            end += 1;
            continue;
        }
        if b == b'}' {
            if brace_depth > 0 {
                brace_depth -= 1;
                end += 1;
                continue;
            }
            break;
        }
        if b == b'[' {
            bracket_depth += 1;
            end += 1;
            continue;
        }
        if b == b']' {
            if bracket_depth > 0 {
                bracket_depth -= 1;
                end += 1;
                continue;
            }
            break;
        }
        if b.is_ascii_whitespace() || matches!(b, b',' | b';' | b')' | b'#') {
            break;
        }
        end += 1;
    }
    if end == start {
        return None;
    }
    Some((start, end, end))
}

pub struct StreamingRedactor {
    pending: String,
    summary: RedactSummary,
}

impl StreamingRedactor {
    const MAX_LINE_TAIL_BYTES: usize = 256;
    const MAX_PEM_BLOCK_BYTES: usize = 16 * 1024;

    pub fn new() -> Self {
        Self {
            pending: String::new(),
            summary: RedactSummary::default(),
        }
    }

    pub fn summary(&self) -> RedactSummary {
        self.summary.clone()
    }

    pub fn push(&mut self, chunk: &str) -> (String, RedactSummary) {
        if chunk.is_empty() {
            return (String::new(), RedactSummary::default());
        }
        self.pending.push_str(chunk);

        if let Some((pem_start, header_end)) = find_pem_begin(&self.pending, 0) {
            if find_pem_end(&self.pending, header_end).is_none() {
                let pem_len = self.pending.len() - pem_start;
                if pem_len < Self::MAX_PEM_BLOCK_BYTES {
                    if pem_start > 0 {
                        let prefix = self.pending[..pem_start].to_string();
                        self.pending.drain(..pem_start);
                        let redacted = redact_text(&prefix);
                        self.summary.merge(&redacted.summary);
                        return (redacted.text, redacted.summary);
                    }
                    return (String::new(), RedactSummary::default());
                } else {
                    let prefix = self.pending[..pem_start].to_string();
                    self.pending.clear();
                    let mut redacted = redact_text(&prefix);
                    redacted.text.push_str(PLACEHOLDER_PRIVATE_KEY);
                    redacted.summary.record(RedactKind::PemPrivateKey);
                    self.summary.merge(&redacted.summary);
                    return (redacted.text, redacted.summary);
                }
            }
        }

        if let Some(last_nl) = self.pending.rfind('\n') {
            let flush_end = last_nl + 1;
            let ready = self.pending[..flush_end].to_string();
            self.pending.drain(..flush_end);
            let redacted = redact_text(&ready);
            self.summary.merge(&redacted.summary);
            return (redacted.text, redacted.summary);
        }

        if self.pending.len() > Self::MAX_LINE_TAIL_BYTES {
            let mut cut = self.pending.len() - Self::MAX_LINE_TAIL_BYTES;
            while cut > 0 && !self.pending.is_char_boundary(cut) {
                cut -= 1;
            }
            if let Some(ws) = self.pending[..cut].rfind(|c: char| c.is_ascii_whitespace()) {
                cut = ws + 1;
            }
            if cut > 0 {
                let ready = self.pending[..cut].to_string();
                self.pending.drain(..cut);
                let redacted = redact_text(&ready);
                self.summary.merge(&redacted.summary);
                return (redacted.text, redacted.summary);
            }
        }

        (String::new(), RedactSummary::default())
    }

    pub fn finish(&mut self) -> (String, RedactSummary) {
        if self.pending.is_empty() {
            return (String::new(), RedactSummary::default());
        }
        let rest = std::mem::take(&mut self.pending);
        let redacted = redact_text(&rest);
        self.summary.merge(&redacted.summary);
        (redacted.text, redacted.summary)
    }
}

impl Default for StreamingRedactor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_multiline_rsa_private_key() {
        let input = "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA1234567890abcdef\nzyxwvutsrqponmlkjihgfedcba==\n-----END RSA PRIVATE KEY-----\nafter";
        let out = redact_text(input);
        assert_eq!(out.text, "before\n[REDACTED:PRIVATE_KEY]\nafter");
        assert!(out.summary.redacted);
        assert_eq!(out.summary.count, 1);
        assert_eq!(out.summary.kinds, vec![RedactKind::PemPrivateKey]);
    }

    #[test]
    fn redacts_openssh_ed25519_private_key() {
        let input = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmU=\n-----END OPENSSH PRIVATE KEY-----";
        let out = redact_text(input);
        assert_eq!(out.text, "[REDACTED:PRIVATE_KEY]");
        assert_eq!(out.summary.count, 1);
    }

    #[test]
    fn redacts_truncated_pem_private_key() {
        let input = "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSj";
        let out = redact_text(input);
        assert_eq!(out.text, "[REDACTED:PRIVATE_KEY]");
        assert_eq!(out.summary.count, 1);
    }

    #[test]
    fn redacts_postgres_and_redis_url_credentials() {
        let input = "DATABASE_URL=postgres://admin:S3cr3tPass!@10.0.0.5:5432/prod\nREDIS_URL=redis://default:r3d1s_pw@127.0.0.1:6379/0";
        let out = redact_text(input);
        assert_eq!(
            out.text,
            "DATABASE_URL=postgres://admin:[REDACTED:URL_SECRET]@10.0.0.5:5432/prod\nREDIS_URL=redis://default:[REDACTED:URL_SECRET]@127.0.0.1:6379/0"
        );
        assert_eq!(out.summary.count, 2);
        assert_eq!(out.summary.kinds, vec![RedactKind::UrlCredentials]);
    }

    #[test]
    fn redacts_mysql_and_http_url_credentials() {
        let input = "curl https://ci_bot:super_secret_token@git.internal/repo.git mysql://root:pw1234@db:3306/app";
        let out = redact_text(input);
        assert!(out.text.contains("https://ci_bot:[REDACTED:URL_SECRET]@git.internal/repo.git"));
        assert!(out.text.contains("mysql://root:[REDACTED:URL_SECRET]@db:3306/app"));
        assert_eq!(out.summary.count, 2);
    }

    #[test]
    fn keeps_urls_without_password_intact() {
        let input = "https://github.com/ibreez3/orbit http://127.0.0.1:8080/health postgres://localhost:5432/mydb";
        let out = redact_text(input);
        assert_eq!(out.text, input);
        assert!(!out.summary.redacted);
        assert_eq!(out.summary.count, 0);
    }

    #[test]
    fn redacts_bearer_and_basic_authorization_headers() {
        let input = "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig\nauthorization: basic dXNlcjpwYXNzd29yZDEyMw==";
        let out = redact_text(input);
        assert_eq!(
            out.text,
            "Authorization: Bearer [REDACTED:AUTH_TOKEN]\nauthorization: basic [REDACTED:AUTH_TOKEN]"
        );
        assert_eq!(out.summary.count, 2);
        assert_eq!(out.summary.kinds, vec![RedactKind::BearerAuth]);
    }

    #[test]
    fn redacts_known_api_tokens() {
        let openai = ["sk-", "proj-AbCdEf1234567890GhIjKlMnOpQr"].concat();
        let gh = ["ghp", "_1234567890abcdef1234567890abcdef1234"].concat();
        let pat = ["github_", "pat_11AAAAAA0123456789abcdef_XYZ123456"].concat();
        let aws = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
        let gcp = ["AIza", "SyD-1234567890abcdefGHIJKLMNO_12345"].concat();
        let slack = ["xoxb", "-123456789012-1234567890123-AbCdEfGhIjKl"].concat();
        let input = format!(
            "openai {openai}\ngh {gh}\npat {pat}\naws {aws}\ngcp {gcp}\nslack {slack}"
        );
        let out = redact_text(&input);
        assert_eq!(out.summary.count, 6);
        assert!(!out.text.contains(&openai[..8]));
        assert!(!out.text.contains(&gh[..4]));
        assert!(!out.text.contains(&pat[..11]));
        assert!(!out.text.contains(&aws));
        assert!(!out.text.contains(&gcp[..7]));
        assert!(!out.text.contains(&slack[..5]));
        assert_eq!(out.summary.kinds, vec![RedactKind::KnownApiToken]);
    }

    #[test]
    fn redacts_env_yaml_json_and_cli_sensitive_kv() {
        let input = "export DB_PASSWORD=\"p@ssw0rd!\"\n\
                     API_KEY='my_custom_key_123'\n\
                     client_secret: supersecretvalue\n\
                     {\"db_pass\": \"hunter2\", \"username\": \"alice\"}\n\
                     mysql --password=rootpass -u root";
        let out = redact_text(input);
        assert!(out.text.contains("export DB_PASSWORD=\"[REDACTED:SECRET]\""));
        assert!(out.text.contains("API_KEY='[REDACTED:SECRET]'"));
        assert!(out.text.contains("client_secret: [REDACTED:SECRET]"));
        assert!(out.text.contains("\"db_pass\": \"[REDACTED:SECRET]\""));
        assert!(out.text.contains("\"username\": \"alice\""));
        assert!(out.text.contains("mysql --password=[REDACTED:SECRET] -u root"));
        assert_eq!(out.summary.count, 5);
    }

    #[test]
    fn skips_comments_empty_values_and_placeholders() {
        let input = "# DB_PASSWORD=commented_secret\n\
                     DB_PASSWORD=\n\
                     API_KEY=\"<your_api_key>\"\n\
                     SECRET=${APP_SECRET}\n\
                     AUTH_TOKEN=***\n\
                     CLIENT_SECRET=null\n\
                     PRIVATE_KEY_PATH=/home/ubuntu/.ssh/id_ed25519\n\
                     PASSWORD_AUTH_ENABLED=true";
        let out = redact_text(input);
        assert_eq!(out.text, input);
        assert!(!out.summary.redacted);
        assert_eq!(out.summary.count, 0);
    }

    #[test]
    fn zero_false_positives_on_normal_ops_outputs() {
        let ls_out = "total 48\ndrwxr-xr-x 5 ubuntu ubuntu 4096 Dec  7 10:00 .\n-rw-r--r-- 1 ubuntu ubuntu 1204 Dec  7 10:00 nginx.conf\n";
        let docker_ps = "CONTAINER ID   IMAGE          COMMAND                  STATUS          PORTS                  NAMES\n9f86d081884c   nginx:1.25     \"/docker-entrypoint.…\"   Up 3 days       0.0.0.0:80->80/tcp     web-proxy\n";
        let json_log = "{\"level\":\"info\",\"ts\":\"2026-12-07T10:00:00Z\",\"msg\":\"request completed\",\"status\":200,\"latency_ms\":14.2,\"request_id\":\"req-0192837465\"}\n";
        for sample in [ls_out, docker_ps, json_log] {
            let out = redact_text(sample);
            assert_eq!(out.text, sample);
            assert!(!out.summary.redacted);
            assert_eq!(out.summary.count, 0);
        }
    }

    #[test]
    fn streaming_redactor_handles_pem_split_across_chunks() {
        let mut redactor = StreamingRedactor::new();
        let mut collected = String::new();

        let (c1, s1) = redactor.push("header line\n-----BEGIN RSA ");
        collected.push_str(&c1);
        assert_eq!(c1, "header line\n");
        assert!(!s1.redacted);

        let (c2, _) = redactor.push("PRIVATE KEY-----\nMIIEpAIBAAKCAQEA");
        collected.push_str(&c2);
        assert_eq!(c2, "");

        let (c3, _) = redactor.push("1234567890\n-----END RSA ");
        collected.push_str(&c3);
        assert_eq!(c3, "");

        let (c4, s4) = redactor.push("PRIVATE KEY-----\ntail\n");
        collected.push_str(&c4);
        assert!(s4.redacted);

        let (c5, _) = redactor.finish();
        collected.push_str(&c5);

        assert_eq!(collected, "header line\n[REDACTED:PRIVATE_KEY]\ntail\n");
        assert_eq!(redactor.summary().count, 1);
    }

    #[test]
    fn streaming_redactor_handles_token_split_across_chunks() {
        let mut redactor = StreamingRedactor::new();
        let (c1, _) = redactor.push("OPENAI_API_KEY=sk-proj-AbCdEf");
        assert_eq!(c1, "");
        let (c2, s2) = redactor.push("1234567890GhIjKlMnOpQr\n");
        assert!(s2.redacted);
        assert!(!c2.contains("1234567890"));
        assert!(c2.contains("OPENAI_API_KEY=[REDACTED:API_TOKEN]\n"));
        let (c3, _) = redactor.finish();
        assert_eq!(c3, "");
    }

    #[test]
    fn streaming_redactor_caps_unterminated_pem_at_16kib() {
        let mut redactor = StreamingRedactor::new();
        let big = format!("-----BEGIN PRIVATE KEY-----\n{}", "A".repeat(17 * 1024));
        let (c1, s1) = redactor.push(&big);
        assert_eq!(c1, "[REDACTED:PRIVATE_KEY]");
        assert!(s1.redacted);
        assert_eq!(s1.count, 1);
    }

    #[test]
    fn streaming_redactor_flushes_long_single_line_safely() {
        let mut redactor = StreamingRedactor::new();
        let line = format!("{} token=sk-proj-AbCdEf1234567890GhIjKlMnOpQr", "x ".repeat(200));
        let (c1, _) = redactor.push(&line);
        let (c2, _) = redactor.finish();
        let full = format!("{c1}{c2}");
        assert!(!full.contains("sk-proj-"));
        assert!(full.contains("[REDACTED:API_TOKEN]"));
    }

    #[test]
    fn does_not_double_count_url_inside_sensitive_kv() {
        let input = "DB_PASSWORD_URL=postgres://u:secretpass@10.0.0.1/db";
        let out = redact_text(input);
        assert_eq!(out.text, "DB_PASSWORD_URL=postgres://u:[REDACTED:URL_SECRET]@10.0.0.1/db");
        assert_eq!(out.summary.count, 1);
    }
}
