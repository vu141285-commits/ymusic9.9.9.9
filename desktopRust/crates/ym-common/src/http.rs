use std::time::Duration;

#[cfg(target_os = "windows")]
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, OnceLock},
};

#[cfg(target_os = "windows")]
use hickory_resolver::{
    Resolver,
    config::{NameServerConfigGroup, ResolverConfig, ResolverOpts},
    name_server::TokioConnectionProvider,
};

/// Deadline until the response head when a request sets none.
pub const DEFAULT_EXECUTE_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// The app's HTTP clients, sharing one configuration. reqwest fixes the redirect policy per
/// client, so following and non-following requests each get their own.
#[derive(Clone)]
pub struct HttpClients {
    pub following: reqwest::Client,
    pub not_following: reqwest::Client,
    /// No redirects and no transparent gzip, with TLS details on each response: the engine's HTTP
    /// cache stores bodies as they arrive and follows redirects hop by hop itself.
    pub raw: reqwest::Client,
}

impl HttpClients {
    /// No cookie store: the engine bundle cooks every request's `Cookie` header itself.
    pub fn new() -> reqwest::Result<Self> {
        Ok(Self {
            following: builder().redirect(reqwest::redirect::Policy::limited(20)).build()?,
            not_following: builder().redirect(reqwest::redirect::Policy::none()).build()?,
            raw: builder().redirect(reqwest::redirect::Policy::none()).no_gzip().tls_info(true).build()?,
        })
    }

    pub fn pick(&self, follow_redirects: bool) -> &reqwest::Client {
        if follow_redirects { &self.following } else { &self.not_following }
    }
}

fn builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT);
    #[cfg(target_os = "windows")]
    let builder = builder.dns_resolver(google_dns_resolver());
    builder
}

#[cfg(target_os = "windows")]
fn google_dns_resolver() -> Arc<dyn reqwest::dns::Resolve> {
    static RESOLVER: OnceLock<Arc<GoogleDnsResolver>> = OnceLock::new();
    RESOLVER.get_or_init(|| Arc::new(GoogleDnsResolver::new())).clone()
}

#[cfg(target_os = "windows")]
struct GoogleDnsResolver(Arc<Resolver<TokioConnectionProvider>>);

#[cfg(target_os = "windows")]
impl GoogleDnsResolver {
    fn new() -> Self {
        let nameservers = NameServerConfigGroup::from_ips_clear(
            &[IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), IpAddr::V4(Ipv4Addr::new(8, 8, 4, 4))],
            53,
            false,
        );
        let config = ResolverConfig::from_parts(None, Vec::new(), nameservers.into_inner());
        Self(Arc::new(
            Resolver::builder_with_config(config, TokioConnectionProvider::default())
                .with_options(ResolverOpts::default())
                .build(),
        ))
    }
}

#[cfg(target_os = "windows")]
impl reqwest::dns::Resolve for GoogleDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let resolver = self.0.clone();
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let lookup = resolver.lookup_ip(host.as_str()).await?;
            let addresses = lookup.iter().map(|ip| SocketAddr::new(ip, 0)).collect::<Vec<_>>();
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
