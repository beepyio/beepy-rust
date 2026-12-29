// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

use std::env;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::HeaderValue;
use reqwest::{Method, Url};

use crate::http::{Call, Network, raw_method, raw_path};
use crate::resources::{Asks, Channels, Key, Posts, Runs};
use crate::time::Clock;
use crate::{Error, RawRequest, RawResponse};

const DEFAULT_BASE_URL: &str = "https://api.beepy.io";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const DEFAULT_MAX_TRIES: u32 = 3;
/// How long a connection without a call is kept. A server closes one after a while, and a runtime that rests between two
/// calls does not notice: the next call would lose a try on it.
const LONGEST_IDLE: Duration = Duration::from_secs(30);
/// How many connections without a call are kept. They can die without a sign, as after a change of the network, and each
/// dead one costs a try: one fewer than [`DEFAULT_MAX_TRIES`] leaves the last try a new connection.
const MOST_IDLE: usize = 2;

const ENV_API_KEY: &str = "BEEPY_API_KEY";
const ENV_BASE_URL: &str = "BEEPY_API_URL";

const OWN_USER_AGENT: &str =
    concat!("beepy-sdk-rust/", env!("CARGO_PKG_VERSION"), " rust/", env!("BEEPY_RUST_VERSION"));

type OnRetry = Box<dyn Fn(&Error, Duration, u32) + Send + Sync>;

/// Calls the Beepy API with one API key.
#[derive(Clone)]
pub struct Beepy {
    core: Arc<Core>,
}

/// What the resources share.
pub(crate) struct Core {
    pub(crate) network: Network,
    pub(crate) authorization: HeaderValue,
    pub(crate) user_agent: HeaderValue,
    /// Without a slash at its end.
    pub(crate) base_url: String,
    /// Scheme and host of `base_url`, for errors.
    pub(crate) origin: String,
    pub(crate) timeout: Duration,
    pub(crate) max_tries: u32,
    pub(crate) on_retry: Option<OnRetry>,
    pub(crate) clock: Clock,
}

impl Beepy {
    /// Makes a client. It reads nothing from the environment; [`Beepy::from_env`] does.
    ///
    /// # Errors
    /// [`Error::Config`] when the API key is empty or holds a character no key has.
    pub fn new(api_key: impl Into<String>) -> Result<Self, Error> {
        Self::builder(api_key).build()
    }

    /// Makes a client with options of your own.
    pub fn builder(api_key: impl Into<String>) -> BeepyBuilder {
        BeepyBuilder {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: DEFAULT_TIMEOUT,
            max_tries: DEFAULT_MAX_TRIES,
            user_agent: String::new(),
            on_retry: None,
            clock: Clock::real(),
            #[cfg(beepy_kit)]
            root_certificate: None,
        }
    }

    /// Makes a client with the API key in `BEEPY_API_KEY` and, when it is set, the API address in `BEEPY_API_URL`.
    ///
    /// # Errors
    /// [`Error::Config`] when `BEEPY_API_KEY` is missing or empty, or when one of the two is not valid.
    pub fn from_env() -> Result<Self, Error> {
        let api_key = variable(ENV_API_KEY)
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| Error::config(format!("the environment variable {ENV_API_KEY} is missing or empty")))?;
        let builder = Self::builder(api_key);
        match variable(ENV_BASE_URL).filter(|address| !address.is_empty()) {
            Some(address) => builder.base_url(&address).build(),
            None => builder.build(),
        }
    }

    /// The API key itself.
    #[must_use]
    pub fn key(&self) -> Key {
        Key { core: Arc::clone(&self.core) }
    }

    /// Posts.
    #[must_use]
    pub fn posts(&self) -> Posts {
        Posts { core: Arc::clone(&self.core) }
    }

    /// Asks and their answers.
    #[must_use]
    pub fn asks(&self) -> Asks {
        Asks { core: Arc::clone(&self.core) }
    }

    /// The progress of jobs.
    #[must_use]
    pub fn runs(&self) -> Runs {
        Runs { core: Arc::clone(&self.core) }
    }

    /// The channels the API key can reach.
    #[must_use]
    pub fn channels(&self) -> Channels {
        Channels { core: Arc::clone(&self.core) }
    }

    /// Calls an operation of the API that has no method here, with the same API key, errors and retries.
    ///
    /// The method is written in capital letters. The path starts with `/v1/` and is sent as it is, so percent-encode an
    /// ID in it; the query goes into the request. A `GET` or `DELETE` is tried again when another try can help, any
    /// other method only when the request has an idempotency key.
    ///
    /// # Errors
    /// [`Error::Config`] for a method or a path that is not valid, or an idempotency key that a header cannot carry,
    /// [`Error::Api`] or [`Error::Network`].
    pub async fn request(&self, method: &str, path: &str, request: RawRequest) -> Result<RawResponse, Error> {
        let method = raw_method(method)?;
        let has_no_key = request.idempotency_key.is_none();
        let once = has_no_key && !matches!(method, Method::GET | Method::DELETE);
        let mut call = Call::new(method, raw_path(path)?);
        for (name, value) in &request.query {
            call.add_to_query(name, value);
        }
        if !request.json.is_null() {
            call = call.json(&request.json)?;
        }
        if !has_no_key {
            call = call.idempotent(request.idempotency_key.as_deref())?;
        }
        call.once = once;
        self.core.send(call).await?.raw()
    }
}

/// Shows the API address only, never the API key.
impl fmt::Debug for Beepy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Beepy").field("base_url", &self.core.base_url).finish_non_exhaustive()
    }
}

/// Shows the API address only, never the API key. The resources print it.
impl fmt::Debug for Core {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Core").field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

/// The options of a [`Beepy`] client, from [`Beepy::builder`].
#[must_use = "a builder makes no client before `build`"]
pub struct BeepyBuilder {
    api_key: String,
    base_url: String,
    timeout: Duration,
    max_tries: u32,
    user_agent: String,
    on_retry: Option<OnRetry>,
    pub(crate) clock: Clock,
    #[cfg(beepy_kit)]
    pub(crate) root_certificate: Option<reqwest::Certificate>,
}

impl BeepyBuilder {
    /// Sets the API address. The default is `https://api.beepy.io`.
    pub fn base_url(mut self, address: &str) -> Self {
        address.clone_into(&mut self.base_url);
        self
    }

    /// Sets the time limit of one try of a call, from the connection to the last byte of the answer. The default is 15
    /// seconds.
    pub fn timeout(mut self, limit: Duration) -> Self {
        self.timeout = limit;
        self
    }

    /// Sets how many times a call is tried in all. The default is 3; 1 means no retry.
    pub fn max_tries(mut self, tries: u32) -> Self {
        self.max_tries = tries;
        self
    }

    /// Puts a product token, such as `my-app/1.2`, in front of the `User-Agent` of the SDK.
    pub fn user_agent(mut self, product: &str) -> Self {
        product.clone_into(&mut self.user_agent);
        self
    }

    /// Sets a function that hears of each retry before its wait: the error of the last try, the wait, and the number of
    /// the next try. Calls from several tasks may run it at the same time.
    pub fn on_retry(mut self, hear: impl Fn(&Error, Duration, u32) + Send + Sync + 'static) -> Self {
        self.on_retry = Some(Box::new(hear));
        self
    }

    /// Makes the client.
    ///
    /// # Errors
    /// [`Error::Config`] when the API key or an option is not valid.
    pub fn build(self) -> Result<Beepy, Error> {
        self.build_with(Self::real_network)
    }

    /// Makes a client whose network and clock are those of a fake.
    #[cfg(feature = "testing")]
    pub(crate) fn build_fake(mut self, script: Arc<crate::testing::Script>) -> Result<Beepy, Error> {
        self.clock = Clock::Fake(Arc::clone(&script));
        self.build_with(|_, _| Ok(Network::Fake(script)))
    }

    fn build_with(self, network: impl FnOnce(&Self, &Url) -> Result<Network, Error>) -> Result<Beepy, Error> {
        let authorization = authorization(&self.api_key)?;
        let base = checked_base_url(&self.base_url)?;
        if self.timeout.is_zero() {
            return Err(Error::config("timeout: the time limit must be above 0"));
        }
        let user_agent = user_agent(&self.user_agent)?;
        let network = network(&self, &base)?;
        Ok(Beepy {
            core: Arc::new(Core {
                network,
                authorization,
                user_agent,
                origin: base.origin().ascii_serialization(),
                base_url: base.as_str().trim_end_matches('/').to_owned(),
                timeout: self.timeout,
                max_tries: self.max_tries.max(1),
                on_retry: self.on_retry,
                clock: self.clock,
            }),
        })
    }

    fn real_network(&self, base: &Url) -> Result<Network, Error> {
        // The key must go to no other address, and one try must be one request.
        let mut http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .pool_idle_timeout(LONGEST_IDLE)
            .pool_max_idle_per_host(MOST_IDLE);
        if is_this_machine(base) {
            http = http.no_proxy(); // such a call may be plain HTTP, and a proxy could read the key
        }
        #[cfg(beepy_kit)]
        if let Some(certificate) = &self.root_certificate {
            http = http.tls_certs_merge([certificate.clone()]);
        }
        http.build().map(Network::Real).map_err(|_| Error::config("this platform gives no HTTP client with TLS"))
    }
}

/// Shows no option: the address may hold a password as long as nobody checked it.
impl fmt::Debug for BeepyBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BeepyBuilder").finish_non_exhaustive()
    }
}

/// A variable that is no Unicode comes back with a character neither a key nor an address may hold.
fn variable(name: &str) -> Option<String> {
    env::var_os(name).map(|value| value.to_string_lossy().into_owned())
}

/// Cuts white space at both ends of the key. Its errors never quote the key.
fn authorization(api_key: &str) -> Result<HeaderValue, Error> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(Error::config("the API key is empty"));
    }
    if !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::config("the API key holds a character that is not visible ASCII"));
    }
    let mut value = HeaderValue::from_str(&format!("Bearer {key}"))
        .map_err(|_| Error::config("the API key holds a character a header cannot carry"))?;
    value.set_sensitive(true);
    Ok(value)
}

/// Its errors never quote the address, which may hold a password.
fn checked_base_url(address: &str) -> Result<Url, Error> {
    let base = Url::parse(address).map_err(|_| Error::config("base_url: the API address is not a URL"))?;
    let problem = if !base.username().is_empty() || base.password().is_some() {
        "must not hold a user name or a password"
    } else if base.query().is_some() || base.fragment().is_some() {
        "must not hold a query or a fragment"
    } else if base.scheme() != "https" && !(base.scheme() == "http" && is_this_machine(&base)) {
        "must use https; plain http is only for 127.0.0.1, localhost and [::1]"
    } else {
        return Ok(base);
    };
    Err(Error::config(format!("base_url: the API address {problem}")))
}

fn is_this_machine(address: &Url) -> bool {
    matches!(address.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

fn user_agent(product: &str) -> Result<HeaderValue, Error> {
    if product.is_empty() {
        return Ok(HeaderValue::from_static(OWN_USER_AGENT));
    }
    header_text(product)
        .and_then(|_| header_text(&format!("{} {OWN_USER_AGENT}", product.trim())))
        .ok_or_else(|| Error::config("user_agent: the product token is only white space or holds a control character"))
}

/// The text as a header, or `None` when a header cannot carry it.
pub(crate) fn header_text(text: &str) -> Option<HeaderValue> {
    if text.trim().is_empty() || text.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    HeaderValue::from_bytes(text.as_bytes()).ok()
}
