// Based on the test runner of aidoku-rs (MIT, see LICENSE-aidoku-rs), changed for Paneltrail.
use ureq::http::{HeaderMap, StatusCode};
use url::Url;

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Head,
    Delete,
    Patch,
    Options,
    Connect,
    Trace,
}

impl HttpMethod {
    pub fn as_http(self) -> ureq::http::Method {
        use ureq::http::Method;
        match self {
            Self::Get => Method::GET,
            Self::Post => Method::POST,
            Self::Put => Method::PUT,
            Self::Head => Method::HEAD,
            Self::Delete => Method::DELETE,
            Self::Patch => Method::PATCH,
            Self::Options => Method::OPTIONS,
            Self::Connect => Method::CONNECT,
            Self::Trace => Method::TRACE,
        }
    }
}

#[derive(Debug)]
pub struct NetResponse {
    pub url: Url,
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub struct NetRequest {
    pub method: HttpMethod,
    pub url: Option<Url>,
    pub headers: HeaderMap,
    pub body: Option<Vec<u8>>,
    pub timeout: Option<f64>,
    pub response: Option<NetResponse>,
}

impl NetRequest {
    pub fn new(method: HttpMethod) -> Self {
        Self {
            method,
            url: None,
            headers: HeaderMap::new(),
            body: None,
            timeout: None,
            response: None,
        }
    }

    /// Sends the request and keeps what came back.
    pub fn send(&mut self) -> Result<(), String> {
        use ureq::RequestExt;
        use ureq::ResponseExt;
        let url = self.url.as_ref().ok_or("No address")?;
        let mut builder = ureq::http::Request::builder()
            .method(self.method.as_http())
            .uri(url.as_str());
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        let body = self.body.take().unwrap_or_default();
        let request = builder.body(body).map_err(|e| e.to_string())?;
        let mut config = request.with_agent(agent()).configure();
        if let Some(timeout) = self.timeout.take().filter(|t| t.is_finite() && *t > 0.0) {
            config = config.timeout_global(Some(std::time::Duration::from_secs_f64(timeout)));
        }
        let mut response = config.build().run().map_err(|e| e.to_string())?;
        let url = Url::parse(&response.get_uri().to_string()).unwrap_or_else(|_| url.clone());
        let status = response.status();
        let headers = response.headers().clone();
        let data = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        self.response = Some(NetResponse {
            url,
            status,
            headers,
            data,
        });
        Ok(())
    }
}

/// The largest answer read, enough for any page picture.
const BODY_LIMIT: u64 = 200 * 1024 * 1024;

/// What sources are sent as when they do not say otherwise, the same as in Aidoku.
pub const DEFAULT_USER_AGENT: &str = "Aidoku/1 CFNetwork/3826.500.131 Darwin/24.5.0";

/// One agent for all sources, so that the cookies a site sets are sent back to it.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(60)))
            .user_agent(DEFAULT_USER_AGENT)
            .build()
            .into()
    })
}
