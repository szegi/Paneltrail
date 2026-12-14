use std::sync::OnceLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(180);

/// Shared HTTP agent. HTTP error statuses are returned as responses (not errors)
/// so callers can read API error bodies and report them.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(TIMEOUT))
            .user_agent(if cfg!(test) {
                "comic-reader-test/1.0"
            } else {
                concat!("paneltrail/", env!("CARGO_PKG_VERSION"))
            })
            .build()
            .into()
    })
}
