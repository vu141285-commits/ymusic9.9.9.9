use std::collections::HashMap;
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Settings key controlling Cloudflare `1.1.1.1` DNS-over-HTTPS resolution (enabled by default).
pub const CLOUDFLARE_DNS_KEY: &str = "network.cloudflareDns";

/// Deadline until the response head when a request sets none.
pub const DEFAULT_EXECUTE_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const DOH_TIMEOUT: Duration = Duration::from_secs(4);
const DOH_ENDPOINTS: &[&str] = &["https://1.1.1.1/dns-query", "https://1.0.0.1/dns-query"];
const MIN_CACHE_TTL: Duration = Duration::from_secs(30);
const MAX_CACHE_TTL: Duration = Duration::from_secs(300);

type BoxError = Box<dyn Error + Send + Sync>;

struct CachedDns {
    addrs: Vec<SocketAddr>,
    expires_at: Instant,
}

struct CloudflareDnsResolver {
    doh_client: reqwest::Client,
    cache: Arc<RwLock<HashMap<String, CachedDns>>>,
    enabled: Arc<AtomicBool>,
}

impl CloudflareDnsResolver {
    fn new(enabled: Arc<AtomicBool>) -> reqwest::Result<Self> {
        let doh_client = reqwest::Client::builder()
            .connect_timeout(DOH_TIMEOUT)
            .read_timeout(DOH_TIMEOUT)
            .build()?;
        Ok(Self { doh_client, cache: Arc::new(RwLock::new(HashMap::new())), enabled })
    }

    fn clear_cache(&self) {
        if let Ok(mut guard) = self.cache.write() {
            guard.clear();
        }
    }
}

fn read_cache(cache: &RwLock<HashMap<String, CachedDns>>, host: &str) -> Option<Vec<SocketAddr>> {
    let now = Instant::now();
    let guard = cache.read().ok()?;
    let entry = guard.get(host)?;
    (now < entry.expires_at && !entry.addrs.is_empty()).then(|| entry.addrs.clone())
}

fn write_cache(cache: &RwLock<HashMap<String, CachedDns>>, host: String, addrs: Vec<SocketAddr>, ttl_secs: u64) {
    if addrs.is_empty() {
        return;
    }
    let ttl = Duration::from_secs(ttl_secs).clamp(MIN_CACHE_TTL, MAX_CACHE_TTL);
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 2048 {
            let now = Instant::now();
            guard.retain(|_, entry| now < entry.expires_at);
        }
        guard.insert(host, CachedDns { addrs, expires_at: Instant::now() + ttl });
    }
}

impl Resolve for CloudflareDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        let enabled = self.enabled.clone();
        let doh_client = self.doh_client.clone();
        let cache = self.cache.clone();
        Box::pin(async move {
            if host.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "empty hostname",
                )) as BoxError);
            }
            if let Ok(ip) = host.parse::<IpAddr>() {
                let list = vec![SocketAddr::new(ip, 0)];
                return Ok(Box::new(list.into_iter()) as Addrs);
            }
            if host == "localhost" {
                let list = vec![
                    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                    SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 0),
                ];
                return Ok(Box::new(list.into_iter()) as Addrs);
            }
            if enabled.load(Ordering::Relaxed) {
                if let Some(addrs) = read_cache(&cache, &host) {
                    return Ok(Box::new(addrs.into_iter()) as Addrs);
                }
                if is_valid_dns_label(&host)
                    && let Some((addrs, ttl)) = resolve_via_cloudflare_doh(&doh_client, &host).await
                {
                    write_cache(&cache, host, addrs.clone(), ttl);
                    return Ok(Box::new(addrs.into_iter()) as Addrs);
                }
            }
            system_lookup(&host).await
        })
    }
}

fn is_valid_dns_label(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

async fn resolve_via_cloudflare_doh(client: &reqwest::Client, host: &str) -> Option<(Vec<SocketAddr>, u64)> {
    for endpoint in DOH_ENDPOINTS {
        let (v4_res, v6_res) = tokio::join!(
            query_doh_record(client, endpoint, host, 1, "A"),
            query_doh_record(client, endpoint, host, 28, "AAAA"),
        );
        let mut addrs = Vec::new();
        let mut min_ttl = u64::MAX;
        if let Some((ips, ttl)) = v4_res {
            for ip in ips {
                addrs.push(SocketAddr::new(ip, 0));
            }
            min_ttl = min_ttl.min(ttl);
        }
        if let Some((ips, ttl)) = v6_res {
            for ip in ips {
                addrs.push(SocketAddr::new(ip, 0));
            }
            min_ttl = min_ttl.min(ttl);
        }
        if !addrs.is_empty() {
            let ttl = if min_ttl == u64::MAX { 60 } else { min_ttl };
            return Some((addrs, ttl));
        }
    }
    None
}

async fn query_doh_record(
    client: &reqwest::Client,
    endpoint: &str,
    host: &str,
    expected_type: u64,
    rr_type: &str,
) -> Option<(Vec<IpAddr>, u64)> {
    let url = format!("{endpoint}?name={host}&type={rr_type}");
    let resp = client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/dns-json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    parse_doh_answers(&json, expected_type)
}

fn parse_doh_answers(json: &serde_json::Value, expected_type: u64) -> Option<(Vec<IpAddr>, u64)> {
    if json.get("Status").and_then(|s| s.as_u64()) != Some(0) {
        return None;
    }
    let answers = json.get("Answer")?.as_array()?;
    let mut ips = Vec::new();
    let mut min_ttl = u64::MAX;
    for ans in answers {
        if ans.get("type").and_then(|t| t.as_u64()) != Some(expected_type) {
            continue;
        }
        let Some(data) = ans.get("data").and_then(|d| d.as_str()) else {
            continue;
        };
        let parsed_ip = match expected_type {
            1 => data.parse::<Ipv4Addr>().ok().map(IpAddr::V4),
            28 => data.parse::<Ipv6Addr>().ok().map(IpAddr::V6),
            _ => None,
        };
        if let Some(ip) = parsed_ip {
            ips.push(ip);
            if let Some(ttl) = ans.get("TTL").and_then(|t| t.as_u64()) {
                min_ttl = min_ttl.min(ttl);
            }
        }
    }
    (!ips.is_empty()).then_some((ips, if min_ttl == u64::MAX { 60 } else { min_ttl }))
}

async fn system_lookup(host: &str) -> Result<Addrs, BoxError> {
    let host = host.to_owned();
    let addrs = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<SocketAddr>> {
        let iter = (host.as_str(), 0u16).to_socket_addrs()?;
        Ok(iter.collect())
    })
    .await
    .map_err(|err| Box::new(err) as BoxError)?
    .map_err(|err| Box::new(err) as BoxError)?;
    if addrs.is_empty() {
        return Err(Box::new(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no addresses resolved",
        )) as BoxError);
    }
    Ok(Box::new(addrs.into_iter()) as Addrs)
}

/// The app's HTTP clients, sharing one configuration and Cloudflare `1.1.1.1` DoH DNS resolver.
#[derive(Clone)]
pub struct HttpClients {
    pub following: reqwest::Client,
    pub not_following: reqwest::Client,
    /// No redirects and no transparent gzip, with TLS details on each response: the engine's HTTP
    /// cache stores bodies as they arrive and follows redirects hop by hop itself.
    pub raw: reqwest::Client,
    dns_enabled: Arc<AtomicBool>,
    resolver: Arc<CloudflareDnsResolver>,
}

impl HttpClients {
    /// No cookie store: the engine bundle cooks every request's `Cookie` header itself.
    pub fn new() -> reqwest::Result<Self> {
        let dns_enabled = Arc::new(AtomicBool::new(true));
        let resolver = Arc::new(CloudflareDnsResolver::new(dns_enabled.clone())?);
        Ok(Self {
            following: builder(&resolver).redirect(reqwest::redirect::Policy::limited(20)).build()?,
            not_following: builder(&resolver).redirect(reqwest::redirect::Policy::none()).build()?,
            raw: builder(&resolver).redirect(reqwest::redirect::Policy::none()).no_gzip().tls_info(true).build()?,
            dns_enabled,
            resolver,
        })
    }

    pub fn pick(&self, follow_redirects: bool) -> &reqwest::Client {
        if follow_redirects { &self.following } else { &self.not_following }
    }

    pub fn cloudflare_dns_enabled(&self) -> bool {
        self.dns_enabled.load(Ordering::Relaxed)
    }

    pub fn set_cloudflare_dns_enabled(&self, enabled: bool) {
        self.dns_enabled.store(enabled, Ordering::Relaxed);
        self.resolver.clear_cache();
    }
}

fn builder(resolver: &Arc<CloudflareDnsResolver>) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .dns_resolver(resolver.clone())
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cloudflare_doh_a_and_aaaa_answers() {
        let a_json = serde_json::json!({
            "Status": 0,
            "Answer": [
                { "name": "youtube.com.", "type": 5, "TTL": 120, "data": "alias.example.com." },
                { "name": "youtube.com.", "type": 1, "TTL": 45, "data": "142.250.199.78" },
                { "name": "youtube.com.", "type": 1, "TTL": 90, "data": "142.250.199.110" }
            ]
        });
        let (ips, ttl) = parse_doh_answers(&a_json, 1).expect("expected A records");
        assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::new(142, 250, 199, 78)), IpAddr::V4(Ipv4Addr::new(142, 250, 199, 110))]);
        assert_eq!(ttl, 45);

        let aaaa_json = serde_json::json!({
            "Status": 0,
            "Answer": [
                { "name": "cloudflare.com.", "type": 28, "TTL": 180, "data": "2606:4700::6810:84e5" }
            ]
        });
        let (v6_ips, v6_ttl) = parse_doh_answers(&aaaa_json, 28).expect("expected AAAA records");
        assert_eq!(v6_ips.len(), 1);
        assert!(v6_ips[0].is_ipv6());
        assert_eq!(v6_ttl, 180);

        let nxdomain = serde_json::json!({ "Status": 3, "Answer": [] });
        assert!(parse_doh_answers(&nxdomain, 1).is_none());
    }

    #[test]
    fn validates_dns_labels_and_toggles_flag() {
        assert!(is_valid_dns_label("music.youtube.com"));
        assert!(!is_valid_dns_label(""));
        assert!(!is_valid_dns_label("bad host/path"));

        let clients = HttpClients::new().expect("http clients");
        assert!(clients.cloudflare_dns_enabled());
        clients.set_cloudflare_dns_enabled(false);
        assert!(!clients.cloudflare_dns_enabled());
        clients.set_cloudflare_dns_enabled(true);
        assert!(clients.cloudflare_dns_enabled());
    }
}

