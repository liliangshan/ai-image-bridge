//! Tencent COS v5 signing for private regional buckets.
use super::{Failure, Objects, Profile, ResultOf};
use reqwest::{Client, Method, Url};
use ring::{digest, hmac};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub struct Cos {
    client: Client,
    base: Url,
    prefix: String,
    id: Zeroizing<String>,
    secret: Zeroizing<String>,
    #[cfg(test)]
    mock: Option<Url>,
}

fn hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(data.len() * 2);
    for byte in data {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}
fn mac(key: &[u8], text: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key);
    hex(hmac::sign(&key, text.as_bytes()).as_ref())
}
#[cfg(test)]
mod tests;

fn seconds(t: SystemTime) -> ResultOf<u64> {
    Ok(t.duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::Invalid)?
        .as_secs())
}
impl Objects for Cos {
    async fn upload(&self, key: &str, data: &[u8], mime: &str) -> ResultOf<()> {
        self.upload_version(key, data, mime).await.map(|_| ())
    }
    async fn upload_version(&self, key: &str, data: &[u8], mime: &str) -> ResultOf<Option<String>> {
        let now = seconds(SystemTime::now())?;
        let url = self.signed(&Method::PUT, key, now, now + 300)?;
        let response = Self::send(
            self.request(Method::PUT, url)?
                .header("content-type", mime)
                .body(data.to_vec()),
        )
        .await?;
        Ok(super::version(response.headers(), "x-cos-version-id"))
    }
    async fn head(&self, key: &str) -> ResultOf<Option<super::Metadata>> {
        let now = seconds(SystemTime::now())?;
        let url = self.signed(&Method::HEAD, key, now, now + 300)?;
        let response = Self::send(self.request(Method::HEAD, url)?).await?;
        super::Metadata::parse(response.headers(), "x-cos-version-id").map(Some)
    }
    fn sign(&self, key: &str, expiry: SystemTime) -> ResultOf<Url> {
        self.signed(
            &Method::GET,
            key,
            seconds(SystemTime::now())?,
            seconds(expiry)?,
        )
    }
    async fn verify_digest(&self, url: Url, size: usize, expected: &str) -> ResultOf<()> {
        super::check_digest(
            Self::send(self.request(Method::GET, url)?).await?,
            size,
            expected,
        )
        .await
    }
    async fn verify(&self, url: Url, expected: &[u8]) -> ResultOf<()> {
        let mut response = Self::send(self.request(Method::GET, url)?).await?;
        let mut remaining = expected;
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Transport)? {
            remaining = remaining
                .strip_prefix(chunk.as_ref())
                .ok_or(Failure::Transport)?;
        }
        if !remaining.is_empty() {
            return Err(Failure::Transport);
        }
        Ok(())
    }
    async fn delete(&self, key: &str) -> ResultOf<()> {
        let now = seconds(SystemTime::now())?;
        let url = self.signed(&Method::DELETE, key, now, now + 300)?;
        Self::send(self.request(Method::DELETE, url)?).await?;
        Ok(())
    }
}
impl Cos {
    fn request(&self, method: Method, url: Url) -> ResultOf<reqwest::RequestBuilder> {
        if url.origin() != self.base.origin()
            || !url.path()[1..].starts_with(&self.prefix)
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Failure::Invalid);
        }
        #[cfg(test)]
        if let Some(mock) = &self.mock {
            let mut dst = mock.clone();
            dst.set_path(url.path());
            dst.set_query(url.query());
            return Ok(self
                .client
                .request(method, dst)
                .header("host", url.authority()));
        }
        Ok(self.client.request(method, url))
    }
    async fn send(request: reqwest::RequestBuilder) -> ResultOf<reqwest::Response> {
        let res = request.send().await.map_err(|e| {
            if e.is_timeout() {
                Failure::Timeout
            } else {
                Failure::Transport
            }
        })?;
        if res.status().is_success() {
            Ok(res)
        } else {
            Err(super::http_failure(res.status()))
        }
    }
    pub fn new(profile: &Profile, credentials: &[u8]) -> ResultOf<Self> {
        #[derive(serde::Deserialize)]
        struct Keys<'a> {
            #[serde(alias = "access_key")]
            secret_id: &'a str,
            secret_key: &'a str,
        }
        profile.validate()?;
        let keys: Keys = serde_json::from_slice(credentials).map_err(|_| Failure::Invalid)?;
        if profile.kind != "tencent-cos"
            || keys.secret_id.is_empty()
            || !keys.secret_id.bytes().all(|b| b.is_ascii_alphanumeric())
            || keys.secret_key.is_empty()
        {
            return Err(Failure::Invalid);
        }
        let base = Url::parse(&format!(
            "https://{}.cos.{}.myqcloud.com/",
            profile.bucket, profile.region
        ))
        .map_err(|_| Failure::Invalid)?;
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| Failure::Transport)?;
        Ok(Self {
            client,
            base,
            prefix: profile.prefix.clone(),
            id: Zeroizing::new(keys.secret_id.into()),
            secret: Zeroizing::new(keys.secret_key.into()),
            #[cfg(test)]
            mock: None,
        })
    }
    fn signed(&self, method: &Method, key: &str, start: u64, end: u64) -> ResultOf<Url> {
        if end <= start
            || end - start > 86400
            || !key.starts_with(&self.prefix)
            || key.len() > 1024
            || key.split('/').any(|s| {
                matches!(s, "" | "." | "..")
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
            })
        {
            return Err(Failure::Invalid);
        }
        let mut url = self.base.join(key).map_err(|_| Failure::Invalid)?;
        let period = format!("{start};{end}");
        let canonical = format!(
            "{}\n{}\n\nhost={}\n",
            method.as_str().to_ascii_lowercase(),
            url.path(),
            url.authority()
        );
        let hash =
            hex(digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, canonical.as_bytes()).as_ref());
        let signing = Zeroizing::new(mac(self.secret.as_bytes(), &period));
        let signature = mac(signing.as_bytes(), &format!("sha1\n{period}\n{hash}\n"));
        url.query_pairs_mut()
            .append_pair("q-sign-algorithm", "sha1")
            .append_pair("q-ak", &self.id)
            .append_pair("q-sign-time", &period)
            .append_pair("q-key-time", &period)
            .append_pair("q-header-list", "host")
            .append_pair("q-url-param-list", "")
            .append_pair("q-signature", &signature);
        Ok(url)
    }
}
