use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::settings::RequestSettings;

/// Default User-Agent header sent by Blitz HTTP/gRPC requests.
pub const BLITZ_USER_AGENT: &str = concat!("Blitz/", env!("CARGO_PKG_VERSION"));

/// Workbench request protocol (local clients — not Postman Cloud).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RequestProtocol {
    #[default]
    Http,
    WebSocket,
    Grpc,
    Mqtt,
    Mcp,
    SocketIo,
    Sse,
    GraphqlWs,
}

impl RequestProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::WebSocket => "WebSocket",
            Self::Grpc => "gRPC",
            Self::Mqtt => "MQTT",
            Self::Mcp => "MCP",
            Self::SocketIo => "Socket.IO",
            Self::Sse => "SSE",
            Self::GraphqlWs => "GraphQL-WS",
        }
    }

    pub fn all() -> &'static [RequestProtocol] {
        &[
            Self::Http,
            Self::WebSocket,
            Self::Grpc,
            Self::Mqtt,
            Self::Mcp,
            Self::SocketIo,
            Self::Sse,
            Self::GraphqlWs,
        ]
    }

    /// Short compact label for sidebar and tab badges (e.g. WS, gRPC, MQTT).
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::WebSocket => "WS",
            Self::Grpc => "gRPC",
            Self::Mqtt => "MQTT",
            Self::Mcp => "MCP",
            Self::SocketIo => "SIO",
            Self::Sse => "SSE",
            Self::GraphqlWs => "GQL",
        }
    }

    /// CSS class name for styling the badge.
    pub fn badge_class(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::WebSocket => "ws",
            Self::Grpc => "grpc",
            Self::Mqtt => "mqtt",
            Self::Mcp => "mcp",
            Self::SocketIo => "sio",
            Self::Sse => "sse",
            Self::GraphqlWs => "gql",
        }
    }

    /// Auto-generated system headers for this protocol (e.g. Postman WebSocket handshake headers).
    pub fn auto_generated_headers(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::WebSocket => &[
                ("Host", "<calculated at runtime>"),
                ("Connection", "Upgrade"),
                ("Upgrade", "websocket"),
                ("Sec-WebSocket-Key", "<calculated at runtime>"),
                ("Sec-WebSocket-Version", "13"),
                ("Sec-WebSocket-Extensions", "permessage-deflate; client_max_window_bits"),
            ],
            Self::Grpc => &[
                ("Content-Type", "application/grpc"),
                ("TE", "trailers"),
                ("User-Agent", BLITZ_USER_AGENT),
            ],
            Self::Sse => &[
                ("Accept", "text/event-stream"),
                ("Cache-Control", "no-cache"),
                ("Connection", "keep-alive"),
            ],
            Self::GraphqlWs => &[
                ("Host", "<calculated at runtime>"),
                ("Connection", "Upgrade"),
                ("Upgrade", "websocket"),
                ("Sec-WebSocket-Protocol", "graphql-transport-ws"),
                ("Sec-WebSocket-Key", "<calculated at runtime>"),
                ("Sec-WebSocket-Version", "13"),
            ],
            Self::SocketIo => &[
                ("Accept", "*/*"),
                ("Connection", "keep-alive"),
            ],
            Self::Mqtt | Self::Mcp => &[],
            Self::Http => &[
                ("User-Agent", BLITZ_USER_AGENT),
                ("Accept", "*/*"),
                ("Accept-Encoding", "gzip, deflate, br"),
                ("Connection", "keep-alive"),
                ("Cache-Control", "no-cache"),
                ("Postman-Token", "<calculated at runtime>"),
            ],
        }
    }

    /// Default standard headers required or recommended for this protocol (e.g. Postman WebSocket handshake headers).
    #[allow(dead_code)]
    pub fn default_headers(self) -> Vec<KeyValue> {
        self.auto_generated_headers()
            .iter()
            .map(|(k, v)| KeyValue::new(*k, *v))
            .collect()
    }
}

impl std::fmt::Display for RequestProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    pub fn all() -> &'static [HttpMethod] {
        &[
            Self::Get,
            Self::Post,
            Self::Put,
            Self::Patch,
            Self::Delete,
            Self::Head,
            Self::Options,
        ]
    }
}

impl std::fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KeyValue {
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BodyMode {
    #[default]
    None,
    Raw,
    Urlencoded,
    /// Multipart form-data (text + file-by-path).
    FormData,
    /// GraphQL over HTTP (query + variables JSON).
    Graphql,
    /// Raw file bytes from `binary_path`.
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthType {
    #[default]
    Inherit,
    NoAuth,
    Bearer,
    Basic,
    ApiKey,
    /// HTTP Digest (RFC 2617 MD5) via challenge/response.
    Digest,
    /// OAuth 2.0 (client_credentials or authorization_code).
    Oauth2,
    Oauth1,
    Hawk,
    Ntlm,
    AwsSigV4,
    EdgeGrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OAuth2Grant {
    #[default]
    ClientCredentials,
    AuthorizationCode,
    DeviceCode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OAuth2Config {
    #[serde(default)]
    pub grant: OAuth2Grant,
    #[serde(default)]
    pub auth_url: String,
    #[serde(default)]
    pub token_url: String,
    #[serde(default)]
    pub device_auth_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub scope: String,
    /// Loopback redirect, e.g. http://127.0.0.1:8765/callback
    #[serde(default)]
    pub redirect_uri: String,
    /// Use PKCE (S256 code_challenge / code_verifier) for Authorization Code flow.
    #[serde(default)]
    pub use_pkce: bool,
    /// Cached access token after Get Token.
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// Unix epoch seconds when access_token expires (if `expires_in` was returned).
    #[serde(default)]
    pub expires_at_epoch_s: Option<u64>,
}

/// Saved response example (mocks / docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedExample {
    pub id: Uuid,
    pub name: String,
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl SavedExample {
    pub fn from_response(name: impl Into<String>, view: &ResponseView) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            status: view.status,
            status_text: view.status_text.clone(),
            headers: view.headers.clone(),
            body: cap_persisted_str(&view.body, PERSISTED_BODY_CAP),
        }
    }
}

fn default_true() -> bool {
    true
}

/// Saved WebSocket message preset (Socket Deck mode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WsPreset {
    pub id: Uuid,
    pub name: String,
    pub message: String,
}

impl WsPreset {
    pub fn new(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            message: message.into(),
        }
    }
}

/// Form-data row: text value, or local file path when `is_file`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormDataField {
    pub key: String,
    pub value: String,
    pub enabled: bool,
    /// When true, `value` is a local filesystem path uploaded as a file part.
    #[serde(default)]
    pub is_file: bool,
    /// Optional MIME Content-Type override for this part (e.g. `image/png`, `text/html`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
}

impl FormDataField {
    pub fn text(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled: true,
            is_file: false,
            content_type: None,
        }
    }
}

impl Default for FormDataField {
    fn default() -> Self {
        Self::text("", "")
    }
}

/// Extra fields for OAuth1 / Hawk / AWS / EdgeGrid / NTLM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthExtra {
    /// OAuth1 consumer key / Hawk id / EdgeGrid client token / AWS access key.
    #[serde(default)]
    pub key: String,
    /// OAuth1 consumer secret / Hawk key / EdgeGrid client secret / AWS secret key.
    #[serde(default)]
    pub secret: String,
    /// OAuth1 token / EdgeGrid access token / AWS session token.
    #[serde(default)]
    pub token: String,
    /// OAuth1 token secret / EdgeGrid host (base URL host).
    #[serde(default)]
    pub token_secret: String,
    /// OAuth1 signature method (HMAC-SHA1 / HMAC-SHA256 / PLAINTEXT).
    #[serde(default)]
    pub signature_method: String,
    /// AWS region (default us-east-1).
    #[serde(default)]
    pub region: String,
    /// AWS service name (default execute-api).
    #[serde(default)]
    pub service: String,
    /// Hawk algorithm (sha256 / sha1).
    #[serde(default)]
    pub algorithm: String,
    /// Hawk ext / optional.
    #[serde(default)]
    pub ext: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthConfig {
    #[serde(default)]
    pub auth_type: AuthType,
    /// Bearer token or API key. Plaintext, or `secret://{id}` / `secret://{id}/{account}`.
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub api_key_header: String,
    #[serde(default)]
    pub oauth2: OAuth2Config,
    #[serde(default)]
    pub extra: AuthExtra,
}

/// Approximate timing phases (ms). DNS/connect/TTFB approximated when not available from reqwest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TimingBreakdown {
    pub dns_ms: u128,
    pub connect_ms: u128,
    pub tls_ms: u128,
    pub ttfb_ms: u128,
    pub download_ms: u128,
    pub total_ms: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestDraft {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub protocol: RequestProtocol,
    #[serde(default)]
    pub method: HttpMethod,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub params: Vec<KeyValue>,
    /// Path parameters (e.g. `:cabinetID` in `/cabinets/:cabinetID/stats`).
    #[serde(default)]
    pub path_params: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub body_mode: BodyMode,
    #[serde(default)]
    pub body: String,
    /// Local file path when `body_mode == Binary`.
    #[serde(default)]
    pub binary_path: String,
    /// Manual sibling order (lower first). Used by DnD reorder.
    #[serde(default)]
    pub sort_key: i64,
    /// Used when `body_mode == Urlencoded`.
    #[serde(default)]
    pub body_urlencoded: Vec<KeyValue>,
    /// Used when `body_mode == FormData` (text fields; file = path when is_file).
    #[serde(default)]
    pub body_formdata: Vec<FormDataField>,
    /// GraphQL query (when body_mode == Graphql).
    #[serde(default)]
    pub graphql_query: String,
    /// GraphQL variables JSON object string.
    #[serde(default)]
    pub graphql_variables: String,
    #[serde(default)]
    pub auth: AuthConfig,
    /// Pre-request script (boa JS sandbox + helpers).
    #[serde(default)]
    pub pre_request_script: String,
    /// Post-response / test script (boa JS sandbox).
    #[serde(default)]
    pub test_script: String,
    #[serde(default)]
    pub settings: RequestSettings,
    /// Saved response examples for local mocks.
    #[serde(default)]
    pub examples: Vec<SavedExample>,
    /// WebSocket outbound message draft.
    #[serde(default)]
    pub ws_message: String,
    /// Saved WebSocket message presets (Deck mode).
    #[serde(default)]
    pub ws_presets: Vec<WsPreset>,
    /// WebSocket interface mode: true = Socket Deck, false = Classic Postman.
    #[serde(default = "default_true")]
    pub ws_deck_mode: bool,
    /// gRPC method path, e.g. `helloworld.Greeter/SayHello`.
    #[serde(default)]
    pub grpc_method: String,
    /// MQTT topic for subscribe/publish.
    #[serde(default)]
    pub mqtt_topic: String,
    #[serde(default)]
    pub mqtt_client_id: String,
    /// MCP STDIO command (executable).
    #[serde(default)]
    pub mcp_command: String,
    /// MCP args (whitespace-separated).
    #[serde(default)]
    pub mcp_args: String,
    #[serde(default)]
    pub mcp_tool_name: String,
    #[serde(default)]
    pub mcp_tool_args_json: String,
    /// Socket.IO event name to emit / listen.
    #[serde(default)]
    pub socketio_event: String,
    /// GraphQL-WS subscription query (when protocol == GraphqlWs).
    #[serde(default)]
    pub graphql_ws_query: String,
    /// Mock scenario: match example by this request header name (optional).
    #[serde(default)]
    pub mock_match_header: String,
    /// Mock scenario: match example by name substring (optional).
    #[serde(default)]
    pub mock_match_name: String,
    /// No-code response assertions (compiled to a test script at send time).
    #[serde(default)]
    pub assertions: Vec<super::assertions::Assertion>,
    /// Declarative response variable captures (auto-chaining into env scope).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captures: Vec<super::captures::Capture>,
}

impl Default for RequestDraft {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Untitled Request".into(),
            description: String::new(),
            protocol: RequestProtocol::Http,
            method: HttpMethod::Get,
            url: "https://httpbin.org/get".into(),
            params: vec![KeyValue::new("", "")],
            path_params: Vec::new(),
            headers: vec![
                KeyValue::new("User-Agent", BLITZ_USER_AGENT),
                KeyValue::new("Accept", "*/*"),
                KeyValue::new("Accept-Encoding", "gzip, deflate, br"),
                KeyValue::new("Connection", "keep-alive"),
                KeyValue::new("", ""),
            ],
            body_mode: BodyMode::None,
            body: String::new(),
            binary_path: String::new(),
            sort_key: 0,
            body_urlencoded: vec![KeyValue::new("", "")],
            body_formdata: vec![FormDataField::default()],
            graphql_query: String::new(),
            graphql_variables: "{}".into(),
            auth: AuthConfig::default(),
            pre_request_script: String::new(),
            test_script: String::new(),
            settings: RequestSettings::default(),
            examples: vec![],
            ws_message: String::new(),
            ws_presets: vec![
                WsPreset {
                    id: Uuid::from_u128(1),
                    name: "Ping".into(),
                    message: "{\"type\": \"ping\"}".into(),
                },
                WsPreset {
                    id: Uuid::from_u128(2),
                    name: "Subscribe".into(),
                    message: "{\"action\": \"subscribe\", \"channel\": \"default\"}".into(),
                },
            ],
            ws_deck_mode: true,
            grpc_method: "helloworld.Greeter/SayHello".into(),
            mqtt_topic: "test/topic".into(),
            mqtt_client_id: "blitz".into(),
            mcp_command: String::new(),
            mcp_args: String::new(),
            mcp_tool_name: String::new(),
            mcp_tool_args_json: "{}".into(),
            socketio_event: "message".into(),
            graphql_ws_query: String::new(),
            mock_match_header: String::new(),
            mock_match_name: String::new(),
            assertions: Vec::new(),
            captures: Vec::new(),
        }
    }
}

impl RequestDraft {
    /// Switch protocol and strip stale HTTP boilerplate so non-HTTP protocols remain clean.
    pub fn apply_protocol_defaults(&mut self, proto: RequestProtocol) {
        self.protocol = proto;
        if proto != RequestProtocol::Http {
            // Strip HTTP default headers so they do not pollute non-HTTP protocols
            self.headers.retain(|h| {
                let k = h.key.trim();
                let v = h.value.trim();
                !(
                    (k.eq_ignore_ascii_case("User-Agent") && (v == BLITZ_USER_AGENT || v == "PostmanRuntime/7.43.0"))
                    || (k.eq_ignore_ascii_case("Accept-Encoding") && v == "gzip, deflate, br")
                    || (k.eq_ignore_ascii_case("Connection") && v == "keep-alive")
                    || (k.eq_ignore_ascii_case("Cache-Control") && v == "no-cache")
                    || (k.eq_ignore_ascii_case("Postman-Token") && v == "<calculated at runtime>")
                    || (k.eq_ignore_ascii_case("Accept") && v == "*/*" && proto == RequestProtocol::WebSocket)
                )
            });
            // Also strip any literal <calculated at runtime> rows that match auto_generated headers
            let auto = proto.auto_generated_headers();
            self.headers.retain(|h| {
                let k = h.key.trim();
                let v = h.value.trim();
                !auto.iter().any(|(ak, av)| ak.eq_ignore_ascii_case(k) && av.eq_ignore_ascii_case(v))
            });
        }
    }

    /// Detect if this request belongs to a non-HTTP protocol based on URL, headers, or parent folder/item name,
    /// and upgrade the protocol if currently HTTP.
    pub fn auto_detect_protocol(&mut self, context_hint: Option<&str>) {
        if self.protocol != RequestProtocol::Http {
            return;
        }
        let url_lower = self.url.to_lowercase();
        let hint_lower = context_hint.map(|s| s.to_lowercase()).unwrap_or_default();
        let name_lower = self.name.to_lowercase();
        // Short tokens hide inside ordinary words ("News", "Assertion"), so match them whole.
        let has_word = |text: &str, word: &str| {
            text.split(|c: char| !c.is_alphanumeric()).any(|w| w == word)
        };

        let is_ws = url_lower.starts_with("ws://")
            || url_lower.starts_with("wss://")
            || url_lower.contains("socket_endpoint")
            || url_lower.contains("websocket")
            || hint_lower.contains("websocket")
            || has_word(&hint_lower, "ws")
            || has_word(&hint_lower, "wss")
            || name_lower.contains("websocket")
            || self.headers.iter().any(|h| {
                h.key.eq_ignore_ascii_case("Upgrade") && h.value.to_lowercase().contains("websocket")
                    || h.key.to_lowercase().starts_with("sec-websocket")
            });

        let is_grpc = url_lower.starts_with("grpc://")
            || url_lower.starts_with("grpcs://")
            || hint_lower.contains("grpc")
            || name_lower.contains("grpc")
            || self.headers.iter().any(|h| h.value.contains("application/grpc"));

        let is_mqtt = url_lower.starts_with("mqtt://")
            || url_lower.starts_with("mqtts://")
            || hint_lower.contains("mqtt")
            || name_lower.contains("mqtt");

        let is_sse = url_lower.starts_with("sse://")
            || has_word(&hint_lower, "sse")
            || has_word(&name_lower, "sse")
            || self.headers.iter().any(|h| h.value.contains("text/event-stream"));

        let is_sio = hint_lower.contains("socket.io")
            || hint_lower.contains("socketio")
            || url_lower.contains("socket.io")
            || name_lower.contains("socket.io");

        let is_gql_ws = hint_lower.contains("graphql-ws")
            || self.headers.iter().any(|h| h.value.contains("graphql-transport-ws"));

        if is_ws {
            self.apply_protocol_defaults(RequestProtocol::WebSocket);
        } else if is_grpc {
            self.apply_protocol_defaults(RequestProtocol::Grpc);
        } else if is_mqtt {
            self.apply_protocol_defaults(RequestProtocol::Mqtt);
        } else if is_sse {
            self.apply_protocol_defaults(RequestProtocol::Sse);
        } else if is_sio {
            self.apply_protocol_defaults(RequestProtocol::SocketIo);
        } else if is_gql_ws {
            self.apply_protocol_defaults(RequestProtocol::GraphqlWs);
        }
    }

    /// Apply environment-specific overrides to this request draft.
    /// Returns a new RequestDraft with overrides applied.
    pub fn apply_env_override(&self, override_: &crate::core::collection::RequestEnvOverride) -> Self {
        let mut resolved = self.clone();
        if let Some(url) = &override_.url {
            resolved.url = url.clone();
        }
        if let Some(method) = override_.method {
            resolved.method = method;
        }
        if !override_.headers.is_empty() {
            resolved.headers = override_.headers.clone();
        }
        if let Some(body_mode) = override_.body_mode {
            resolved.body_mode = body_mode;
        }
        if !override_.body_raw.is_empty() {
            resolved.body = override_.body_raw.clone();
        }
        if !override_.body_content_type.is_empty() {
            // Content-Type is stored in headers, update or add it
            let ct_key = "Content-Type";
            if let Some(h) = resolved.headers.iter_mut().find(|h| h.key.eq_ignore_ascii_case(ct_key)) {
                h.value = override_.body_content_type.clone();
            } else {
                resolved.headers.push(KeyValue::new(ct_key, override_.body_content_type.clone()));
            }
        }
        if !override_.body_urlencoded.is_empty() {
            resolved.body_urlencoded = override_.body_urlencoded.clone();
        }
        if !override_.body_formdata.is_empty() {
            resolved.body_formdata = override_.body_formdata.clone();
        }
        if !override_.graphql_query.is_empty() {
            resolved.graphql_query = override_.graphql_query.clone();
        }
        if !override_.graphql_variables.is_empty() {
            resolved.graphql_variables = override_.graphql_variables.clone();
        }
        if !override_.binary_path.is_empty() {
            resolved.binary_path = override_.binary_path.clone();
        }
        if let Some(auth) = &override_.auth {
            resolved.auth = auth.clone();
        }
        if !override_.pre_request_script.is_empty() {
            resolved.pre_request_script = override_.pre_request_script.clone();
        }
        if !override_.test_script.is_empty() {
            resolved.test_script = override_.test_script.clone();
        }
        resolved
    }

    /// Lower-cased blob of every string that makes this request identifiable
    /// (name + URL + method + params + headers + body + scripts + …).
    /// Used by the sidebar search box to match request *content*, not just the
    /// request's display name.
    pub fn search_text(&self) -> String {
        let cap = self.name.len() + self.url.len() + 256;
        let mut s = String::with_capacity(cap);
        s.push_str(&self.name.to_ascii_lowercase());
        s.push(' ');
        s.push_str(&self.url.to_ascii_lowercase());
        s.push(' ');
        s.push_str(self.method.as_str().to_ascii_lowercase().as_str());
        s.push(' ');
        if self.protocol != RequestProtocol::Http {
            s.push_str(self.protocol.as_str().to_ascii_lowercase().as_str());
            s.push(' ');
            s.push_str(self.protocol.badge_label().to_ascii_lowercase().as_str());
            s.push(' ');
        }
        for kv in &self.params {
            s.push_str(&kv.key.to_ascii_lowercase());
            s.push(' ');
            s.push_str(&kv.value.to_ascii_lowercase());
            s.push(' ');
        }
        for kv in &self.headers {
            s.push_str(&kv.key.to_ascii_lowercase());
            s.push(' ');
            s.push_str(&kv.value.to_ascii_lowercase());
            s.push(' ');
        }
        // Cap payload/scripts to 2048 bytes each to prevent UI freezes on massive payloads
        const MAX_PAYLOAD_SEARCH: usize = 2048;
        for text in [
            &self.body,
            &self.description,
            &self.pre_request_script,
            &self.test_script,
            &self.graphql_query,
            &self.graphql_variables,
            &self.ws_message,
            &self.grpc_method,
            &self.mqtt_topic,
            &self.mcp_command,
            &self.socketio_event,
            &self.graphql_ws_query,
        ] {
            if !text.is_empty() {
                let slice = if text.len() > MAX_PAYLOAD_SEARCH {
                    &text[..text.floor_char_boundary(MAX_PAYLOAD_SEARCH)]
                } else {
                    text.as_str()
                };
                s.push_str(&slice.to_ascii_lowercase());
                s.push(' ');
            }
        }
        s
    }
}

/// Test assertion result from `pm.test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseView {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub elapsed_ms: u128,
    pub error: Option<String>,
    /// Pipeline stage notes (stubs that ran).
    pub pipeline_log: Vec<String>,
    /// Console-oriented script / pipeline messages.
    #[serde(default)]
    pub console_messages: Vec<String>,
    /// Test Results panel (stub entries when scripts present but not executed).
    #[serde(default)]
    pub test_results: Vec<TestResult>,
    /// Resolved URL actually requested.
    #[serde(default)]
    pub resolved_url: String,
    /// Timing waterfall (approximated when fine-grained phases unavailable).
    #[serde(default)]
    pub timing: TimingBreakdown,
    /// Visualizer HTML from `blitz.visualizer.set` or HTML response body.
    #[serde(default)]
    pub visualizer_html: String,
    /// Exact headers sent over the wire (including auth, system headers, cookies).
    #[serde(default)]
    pub sent_headers: Vec<(String, String)>,
    /// Exact request body sent over the wire.
    #[serde(default)]
    pub sent_body: Option<String>,
    /// A pre-request or test script threw. The response itself may be fine.
    #[serde(default)]
    pub script_error: Option<String>,
}

/// Body bytes kept in `snapshot.json`. Full body stays in memory for the session.
pub const PERSISTED_BODY_CAP: usize = 256 * 1024;

fn cap_persisted_str(s: &str, cap: usize) -> String {
    if s.len() <= cap {
        return s.to_string();
    }
    let mut end = cap;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = s[..end].to_string();
    out.push_str("\n…[truncated on save]");
    out
}

/// Shrink a response before it hits disk. Drops pipeline/console logs (duplicated in the live console).
pub fn compact_response_for_disk(view: &ResponseView) -> ResponseView {
    ResponseView {
        status: view.status,
        status_text: view.status_text.clone(),
        headers: view.headers.clone(),
        body: cap_persisted_str(&view.body, PERSISTED_BODY_CAP),
        elapsed_ms: view.elapsed_ms,
        error: view.error.clone(),
        pipeline_log: Vec::new(),
        console_messages: Vec::new(),
        test_results: view.test_results.clone(),
        resolved_url: view.resolved_url.clone(),
        timing: view.timing.clone(),
        visualizer_html: if view.visualizer_html.len() > PERSISTED_BODY_CAP {
            String::new()
        } else {
            view.visualizer_html.clone()
        },
        sent_headers: view
            .sent_headers
            .iter()
            .map(|(k, v)| {
                if k.eq_ignore_ascii_case("authorization")
                    || k.eq_ignore_ascii_case("proxy-authorization")
                    || k.eq_ignore_ascii_case("cookie")
                    || k.eq_ignore_ascii_case("x-api-key")
                {
                    (k.clone(), "[REDACTED]".to_string())
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect(),
        sent_body: view
            .sent_body
            .as_ref()
            .filter(|b| b.len() <= 64 * 1024)
            .cloned(),
        script_error: view.script_error.clone(),
    }
}

impl ResponseView {
    pub fn size_bytes(&self) -> usize {
        self.body.len()
    }

    pub fn error(msg: impl Into<String>, log: Vec<String>) -> Self {
        Self {
            status: 0,
            status_text: "ERROR".into(),
            headers: vec![],
            body: String::new(),
            elapsed_ms: 0,
            error: Some(msg.into()),
            pipeline_log: log.clone(),
            console_messages: log,
            test_results: vec![],
            resolved_url: String::new(),
            timing: TimingBreakdown::default(),
            visualizer_html: String::new(),
            sent_headers: vec![],
            sent_body: None,
            script_error: None,
        }
    }
}

/// Split URL at '?' into base URL (preserving any `#fragment`) and parsed KeyValue query parameters.
pub fn extract_url_query_params(url: &str) -> (String, Vec<KeyValue>) {
    let (no_frag, frag) = match url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (url, None),
    };
    if let Some((base, query)) = no_frag.split_once('?') {
        let mut params = Vec::new();
        for part in query.split('&') {
            if part.is_empty() {
                continue;
            }
            if let Some((k, v)) = part.split_once('=') {
                params.push(KeyValue {
                    key: k.to_string(),
                    value: v.to_string(),
                    enabled: true,
                });
            } else {
                params.push(KeyValue {
                    key: part.to_string(),
                    value: String::new(),
                    enabled: true,
                });
            }
        }
        let full_base = match frag {
            Some(f) => format!("{base}#{f}"),
            None => base.to_string(),
        };
        (full_base, params)
    } else {
        (url.to_string(), Vec::new())
    }
}

/// Rebuild URL with enabled KeyValue query parameters, keeping any `#fragment` after query string.
pub fn build_url_with_params(base_url: &str, params: &[KeyValue]) -> String {
    let (no_frag, frag) = match base_url.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (base_url, None),
    };
    let clean_base = if let Some((base, _)) = no_frag.split_once('?') {
        base
    } else {
        no_frag
    };
    let enabled_parts: Vec<String> = params
        .iter()
        .filter(|p| p.enabled && (!p.key.is_empty() || !p.value.is_empty()))
        .map(|p| {
            if p.value.is_empty() {
                p.key.clone()
            } else {
                format!("{}={}", p.key, p.value)
            }
        })
        .collect();

    let mut out = if enabled_parts.is_empty() {
        clean_base.to_string()
    } else {
        format!("{}?{}", clean_base, enabled_parts.join("&"))
    };
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Regex matching path variable tokens like `:subscriberID`, `:key_param`, `:user-id` at segment start.
/// Matches `:name` after `/` or start-of-path, never matching port digits (`:8080`).
pub(crate) fn path_param_regex() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"(?:^|/)(?P<token>:(?P<name>[a-zA-Z_][a-zA-Z0-9_-]*))").unwrap()
    })
}

/// Compute `(path_start, path_end)` byte offsets in `url` covering only the URL path portion
/// (after `scheme://host:port`, before `?query` and `#fragment`).
pub(crate) fn url_path_byte_range(url: &str) -> (usize, usize) {
    let end = match (url.find('?'), url.find('#')) {
        (Some(q), Some(h)) => q.min(h),
        (Some(q), None) => q,
        (None, Some(h)) => h,
        (None, None) => url.len(),
    };
    let head = &url[..end];
    let start = if let Some(pos) = head.find("://") {
        let after_scheme = &head[pos + 3..];
        if let Some(slash_pos) = after_scheme.find('/') {
            pos + 3 + slash_pos
        } else {
            end
        }
    } else if head.starts_with(':') {
        0
    } else if let Some(slash_pos) = head.find('/') {
        slash_pos
    } else {
        end
    };
    (start, end)
}

/// Extract path variable keys from a URL (e.g. `/cabinets/:cabinetID/stats` -> `["cabinetID"]`).
/// Ignores `{{...}}` template variables, port numbers, query strings, and fragments.
pub fn extract_path_param_keys(url: &str) -> Vec<String> {
    let (start, end) = url_path_byte_range(url);
    if start >= end {
        return Vec::new();
    }
    let path = &url[start..end];
    let template_spans: Vec<(usize, usize)> = super::variables::iter_var_spans(path)
        .map(|s| (s.start, s.end))
        .collect();
    let re = path_param_regex();
    let mut keys = Vec::new();
    for cap in re.captures_iter(path) {
        if let (Some(tok), Some(m)) = (cap.name("token"), cap.name("name")) {
            let inside_template = template_spans
                .iter()
                .any(|(ts, te)| tok.start() >= *ts && tok.start() < *te);
            if inside_template {
                continue;
            }
            let key = m.as_str().to_string();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// Synchronize a list of path parameter key-values with the path variables found in the URL.
/// Preserves existing values and enabled flags for matching keys.
pub fn sync_path_params(url: &str, existing: &[KeyValue]) -> Vec<KeyValue> {
    let keys = extract_path_param_keys(url);
    keys.into_iter()
        .map(|k| {
            if let Some(found) = existing.iter().find(|e| e.key == k) {
                found.clone()
            } else {
                KeyValue::new(k, "")
            }
        })
        .collect()
}

/// Substitute path parameter values into the URL path portion only, matching exact segment names
/// (e.g. `/cabinets/:cabinetID/stats` -> `/cabinets/123/stats`).
/// Never modifies `:id` prefixes of longer names (`:identity`), query strings, or fragments.
pub fn substitute_path_params(url: &str, path_params: &[KeyValue]) -> String {
    if path_params.is_empty() {
        return url.to_string();
    }
    let (start, end) = url_path_byte_range(url);
    if start >= end {
        return url.to_string();
    }
    let path = &url[start..end];
    let re = path_param_regex();
    let template_spans: Vec<(usize, usize)> = super::variables::iter_var_spans(path)
        .map(|s| (s.start, s.end))
        .collect();

    let mut out = String::with_capacity(url.len() + 16);
    out.push_str(&url[..start]);
    let mut cursor = 0;
    let mut changed = false;
    for cap in re.captures_iter(path) {
        let (Some(tok), Some(name_m)) = (cap.name("token"), cap.name("name")) else {
            continue;
        };
        let inside_template = template_spans
            .iter()
            .any(|(ts, te)| tok.start() >= *ts && tok.start() < *te);
        if inside_template {
            continue;
        }
        let name = name_m.as_str();
        if let Some(p) = path_params
            .iter()
            .find(|p| p.enabled && p.key.trim() == name && !p.value.trim().is_empty())
        {
            out.push_str(&path[cursor..tok.start()]);
            out.push_str(p.value.trim());
            cursor = tok.end();
            changed = true;
        }
    }
    if !changed {
        return url.to_string();
    }
    out.push_str(&path[cursor..]);
    out.push_str(&url[end..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_detection_matches_short_tokens_as_whole_words() {
        let detect = |name: &str, folder: &str| {
            let mut r = RequestDraft {
                name: name.into(),
                url: "https://api.example.com/items".into(),
                ..Default::default()
            };
            r.auto_detect_protocol(Some(folder));
            r.protocol
        };
        for (name, folder) in [
            ("Failing assertion", "Checks"),
            ("List", "Assets"),
            ("List", "News"),
            ("Get", "Reviews/Windows"),
        ] {
            assert_eq!(detect(name, folder), RequestProtocol::Http, "{name} in {folder}");
        }
        assert_eq!(detect("Echo", "WS tests"), RequestProtocol::WebSocket);
        assert_eq!(detect("SSE-stream", ""), RequestProtocol::Sse);
        assert_eq!(detect("Events", "demo_sse"), RequestProtocol::Sse);
    }

    #[test]
    fn compact_response_caps_body_and_drops_logs() {
        let mut view = ResponseView::error("nope", vec!["pipeline".into()]);
        view.body = "x".repeat(PERSISTED_BODY_CAP + 100);
        view.console_messages = vec!["console".into()];
        view.sent_body = Some("y".repeat(70 * 1024));
        let disk = compact_response_for_disk(&view);
        assert!(disk.body.len() < view.body.len());
        assert!(disk.body.contains("truncated on save"));
        assert!(disk.pipeline_log.is_empty());
        assert!(disk.console_messages.is_empty());
        assert!(disk.sent_body.is_none());
        assert_eq!(view.body.len(), PERSISTED_BODY_CAP + 100);
    }

    #[test]
    fn test_extract_and_build_query_params() {
        let url = "https://api.example.com/v1/users?role=admin&active=true&empty";
        let (base, params) = extract_url_query_params(url);
        assert_eq!(base, "https://api.example.com/v1/users");
        assert_eq!(params.len(), 3);
        assert_eq!(params[0].key, "role");
        assert_eq!(params[0].value, "admin");
        assert_eq!(params[1].key, "active");
        assert_eq!(params[1].value, "true");
        assert_eq!(params[2].key, "empty");
        assert_eq!(params[2].value, "");

        let rebuilt = build_url_with_params(&base, &params);
        assert_eq!(rebuilt, url);

        // Test with disabled param
        let mut modified = params.clone();
        modified[1].enabled = false;
        let rebuilt2 = build_url_with_params(&base, &modified);
        assert_eq!(rebuilt2, "https://api.example.com/v1/users?role=admin&empty");
    }

    #[test]
    fn test_extract_url_without_query() {
        let url = "https://api.example.com/v1/users";
        let (base, params) = extract_url_query_params(url);
        assert_eq!(base, url);
        assert!(params.is_empty());
        assert_eq!(build_url_with_params(&base, &params), url);
    }

    #[test]
    fn test_query_params_preserve_fragment() {
        let url = "https://api.example.com/v1/users?a=1&b=2#details";
        let (base, params) = extract_url_query_params(url);
        assert_eq!(base, "https://api.example.com/v1/users#details");
        assert_eq!(params.len(), 2);
        assert_eq!(params[1].key, "b");
        assert_eq!(params[1].value, "2");
        assert_eq!(build_url_with_params(&base, &params), url);
        assert_eq!(
            build_url_with_params(&base, &[]),
            "https://api.example.com/v1/users#details"
        );
    }

    #[test]
    fn test_path_params_lifecycle() {
        let url = "https://api.example.com:8080/cabinets/:cabinetID/stats";
        let keys = extract_path_param_keys(url);
        assert_eq!(keys, vec!["cabinetID"]);

        let synced = sync_path_params(url, &[]);
        assert_eq!(synced.len(), 1);
        assert_eq!(synced[0].key, "cabinetID");
        assert_eq!(synced[0].value, "");

        let populated = vec![KeyValue::new("cabinetID", "123")];
        let substituted = substitute_path_params(url, &populated);
        assert_eq!(
            substituted,
            "https://api.example.com:8080/cabinets/123/stats"
        );

        // Multiple path params
        let url2 = "/api/:version/users/:userId/posts/:postId?sort=desc";
        let keys2 = extract_path_param_keys(url2);
        assert_eq!(keys2, vec!["version", "userId", "postId"]);

        let populated2 = vec![
            KeyValue::new("version", "v1"),
            KeyValue::new("userId", "42"),
            KeyValue::new("postId", "999"),
        ];
        let sub2 = substitute_path_params(url2, &populated2);
        assert_eq!(sub2, "/api/v1/users/42/posts/999?sort=desc");
    }

    #[test]
    fn test_path_params_boundaries_and_template_prefix() {
        // Template variable prefix + :subscriberID
        let url = "{{endpoint_fttx_portal}}/subscribers/comments/:subscriberID";
        assert_eq!(extract_path_param_keys(url), vec!["subscriberID"]);
        assert_eq!(
            substitute_path_params(url, &[KeyValue::new("subscriberID", "sub-99")]),
            "{{endpoint_fttx_portal}}/subscribers/comments/sub-99"
        );

        // Prefix safety: :id must NOT corrupt :identity, and query/fragment must stay untouched
        let url2 = "https://api.example.com/:id/:identity/:key_param/:user-id?next=/x/:id#sec/:id";
        assert_eq!(
            extract_path_param_keys(url2),
            vec!["id", "identity", "key_param", "user-id"]
        );
        let sub = substitute_path_params(
            url2,
            &[
                KeyValue::new("id", "7"),
                KeyValue::new("identity", "abc"),
                KeyValue::new("key_param", "k1"),
                KeyValue::new("user-id", "u2"),
            ],
        );
        assert_eq!(
            sub,
            "https://api.example.com/7/abc/k1/u2?next=/x/:id#sec/:id"
        );

        // Leading :param without slash
        assert_eq!(extract_path_param_keys(":tenant/items"), vec!["tenant"]);
        assert_eq!(
            substitute_path_params(":tenant/items", &[KeyValue::new("tenant", "acme")]),
            "acme/items"
        );

        // Disabled or empty path params stay intact
        let mut disabled = KeyValue::new("id", "42");
        disabled.enabled = false;
        assert_eq!(
            substitute_path_params("/items/:id", &[disabled]),
            "/items/:id"
        );
        assert_eq!(
            substitute_path_params("/items/:id", &[KeyValue::new("id", "")]),
            "/items/:id"
        );
    }
}
