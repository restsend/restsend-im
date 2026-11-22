//! Outbound request hardening (SSRF protection).
//!
//! The default policy only allows absolute `http(s)` URLs whose host is not a
//! loopback, private, link-local, multicast or otherwise reserved address.
//! DNS is resolved before the request, every resolved address is checked, and
//! the request is pinned to those addresses. Redirects are disabled by
//! default so a public URL cannot hop to an internal address.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Url};

const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 4096;

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Allow loopback/private/link-local destinations. Only use for trusted
    /// operator-configured targets (for example global webhooks).
    pub allow_private: bool,
    /// Hosts that may resolve to internal addresses. Supports exact hosts,
    /// `*.example.com` and `.example.com`.
    pub allowed_hosts: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum NetguardError {
    #[error("outbound url not allowed")]
    UrlNotAllowed,
    #[error("invalid url")]
    InvalidUrl,
    #[error("dns resolution failed: {0}")]
    Dns(String),
    #[error("http client build failed: {0}")]
    Client(String),
}

impl Options {
    fn allows(&self, host: &str) -> bool {
        if self.allow_private {
            return true;
        }
        host_allowed(host, &self.allowed_hosts)
    }

    pub fn from_config(allowed_hosts: &str, allow_private: bool) -> Self {
        Self {
            allow_private,
            allowed_hosts: allowed_hosts
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect(),
        }
    }
}

fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn host_allowed(host: &str, allowed: &[String]) -> bool {
    let host = normalize_host(host);
    allowed.iter().any(|entry| {
        let entry = normalize_host(entry);
        if entry.is_empty() {
            return false;
        }
        if entry == host {
            return true;
        }
        if let Some(suffix) = entry.strip_prefix("*.") {
            let suffix = format!(".{suffix}");
            return host.ends_with(&suffix) && host.len() > suffix.len();
        }
        entry.starts_with('.') && host.ends_with(&entry) && host.len() > entry.len()
    })
}

fn is_numeric_host(host: &str) -> bool {
    !host.is_empty() && host.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub fn is_forbidden_hostname(host: &str) -> bool {
    let host = normalize_host(host);
    if matches!(
        host.as_str(),
        "localhost"
            | "localhost.localdomain"
            | "metadata"
            | "metadata.google.internal"
            | "metadata.goog"
            | "instance-data"
            | "instance-data.ec2.internal"
    ) {
        return true;
    }
    if host.ends_with(".localhost") || host.ends_with(".local") || host.ends_with(".internal") {
        return true;
    }
    // Reject non-standard numeric forms such as 2130706433 (127.0.0.1),
    // 0177.0.0.1 and 0x7f000001 which some resolvers interpret as IPv4.
    if is_numeric_host(&host) && host.parse::<IpAddr>().is_err() {
        return true;
    }
    false
}

pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_forbidden_v4(ip),
        IpAddr::V6(ip) => {
            if ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
            {
                return true;
            }
            // IPv4-compatible (deprecated ::a.b.c.d) and IPv4-mapped
            // (::ffff:a.b.c.d) addresses may be interpreted as IPv4.
            if let Some(v4) = ip.to_ipv4() {
                return is_forbidden_v4(v4);
            }
            // ::a.b.c.d form (to_ipv4 may return None on some toolchains).
            if ip.segments()[..6].iter().all(|v| *v == 0) {
                return true;
            }
            false
        }
    }
}

fn is_forbidden_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 0
        || o[0] == 10
        || o[0] == 127
        || (o[0] == 169 && o[1] == 254)
        || (o[0] == 172 && (16..=31).contains(&o[1]))
        || (o[0] == 192 && o[1] == 168)
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 224
}

fn normalized_url_host(url: &Url) -> Result<String, NetguardError> {
    let host = url.host_str().ok_or(NetguardError::UrlNotAllowed)?;
    let host = normalize_host(host);
    if host.is_empty() {
        return Err(NetguardError::UrlNotAllowed);
    }
    Ok(host)
}

/// Validate an absolute URL before making an outbound request.
pub fn validate_url(raw: &str, opts: &Options) -> Result<Url, NetguardError> {
    let url = Url::parse(raw.trim()).map_err(|_| NetguardError::InvalidUrl)?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(NetguardError::UrlNotAllowed);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(NetguardError::UrlNotAllowed);
    }
    let host = normalized_url_host(&url)?;
    if opts.allows(&host) {
        return Ok(url);
    }
    if is_forbidden_hostname(&host) {
        return Err(NetguardError::UrlNotAllowed);
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(NetguardError::UrlNotAllowed);
        }
    }
    Ok(url)
}

async fn resolve_and_validate(url: &Url, opts: &Options) -> Result<Vec<IpAddr>, NetguardError> {
    let host = normalized_url_host(url)?;
    let ips = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![ip]
    } else {
        let mut addrs = tokio::net::lookup_host((host.as_str(), 0))
            .await
            .map_err(|err| NetguardError::Dns(err.to_string()))?;
        let ips: Vec<IpAddr> = addrs.by_ref().map(|addr| addr.ip()).collect();
        if ips.is_empty() {
            return Err(NetguardError::Dns("no addresses".to_string()));
        }
        ips
    };

    if !opts.allows(&host) {
        for ip in &ips {
            if is_forbidden_ip(*ip) {
                return Err(NetguardError::UrlNotAllowed);
            }
        }
    }
    Ok(ips)
}

/// Resolver that only returns the addresses validated for the current request.
struct PinnedResolver {
    hosts: HashMap<String, Vec<IpAddr>>,
}

impl Resolve for PinnedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = normalize_host(name.as_str());
        let ips = self.hosts.get(&host).cloned();
        Box::pin(async move {
            match ips {
                Some(ips) if !ips.is_empty() => {
                    let addrs: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
                    Ok(addrs)
                }
                _ => Err(std::io::Error::other("host not validated").into()),
            }
        })
    }
}

/// Build a client for one validated URL. The client is pinned to the resolved
/// addresses and does not follow redirects or environment proxies.
pub async fn client_for_url(
    url: &Url,
    opts: &Options,
    timeout: Duration,
) -> Result<Client, NetguardError> {
    let host = normalized_url_host(url)?;
    let ips = resolve_and_validate(url, opts).await?;
    let mut hosts = HashMap::new();
    hosts.insert(host, ips);

    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(5).min(timeout))
        .dns_resolver(Arc::new(PinnedResolver { hosts }))
        .build()
        .map_err(|err| NetguardError::Client(err.to_string()))
}

/// Fetch a remote image with a bounded body and image validation. Returns a
/// normalized PNG so arbitrary internal response bodies are never forwarded.
pub async fn fetch_image(
    url: &Url,
    opts: &Options,
    timeout: Duration,
) -> Result<Vec<u8>, NetguardError> {
    let client = client_for_url(url, opts, timeout).await?;
    let resp = client
        .get(url.clone())
        .send()
        .await
        .map_err(|err| NetguardError::Dns(err.to_string()))?;
    if !resp.status().is_success() {
        return Err(NetguardError::UrlNotAllowed);
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_IMAGE_BYTES {
            return Err(NetguardError::UrlNotAllowed);
        }
    }

    use futures_util::StreamExt;
    let mut stream = resp.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| NetguardError::Dns(err.to_string()))?;
        if body.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
            return Err(NetguardError::UrlNotAllowed);
        }
        body.extend_from_slice(&chunk);
    }

    normalize_image(&body).ok_or(NetguardError::UrlNotAllowed)
}

/// Decode and re-encode an image, enforcing a maximum source dimension.
pub fn normalize_image(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::{ImageFormat, ImageReader};
    use std::io::Cursor;

    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?;
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_internal_urls() {
        let opts = Options::default();
        for raw in [
            "http://127.0.0.1/",
            "http://localhost/",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://[fc00::1]/",
            "file:///etc/passwd",
            "gopher://example.com/",
            "http://2130706433/",
        ] {
            assert!(validate_url(raw, &opts).is_err(), "{raw}");
        }
    }

    #[test]
    fn allows_public_urls_and_allowlist() {
        let opts = Options::default();
        assert!(validate_url("https://example.com/avatar.png", &opts).is_ok());
        assert!(validate_url("https://8.8.8.8/", &opts).is_ok());

        let opts = Options {
            allow_private: false,
            allowed_hosts: vec!["127.0.0.1".to_string(), "*.internal.example".to_string()],
        };
        assert!(validate_url("http://127.0.0.1:8080/hook", &opts).is_ok());
        assert!(validate_url("http://api.internal.example/hook", &opts).is_ok());
        assert!(validate_url("http://10.0.0.1/hook", &opts).is_err());
    }

    #[test]
    fn detects_private_ip_ranges() {
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.1.1",
            "192.168.0.1",
            "100.64.0.1",
            "224.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(is_forbidden_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2001:4860:4860::8888"] {
            assert!(!is_forbidden_ip(ip.parse().unwrap()), "{ip}");
        }
    }
}
