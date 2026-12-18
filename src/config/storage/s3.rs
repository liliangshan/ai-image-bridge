//! S3 SigV4 presigned requests for native and compatible stores.
use super::{Failure, Objects, Profile, ResultOf};
use reqwest::{Client, Method, Url};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

pub struct S3 {
    client: Client,
    base: Url,
    region: String,
    prefix: String,
    access: Zeroizing<String>,
    secret: Zeroizing<String>,
    #[cfg(test)]
    mock: Option<Url>,
}
impl Objects for S3 {
    async fn upload(&self, key: &str, bytes: &[u8], mime: &str) -> ResultOf<()> {
        self.upload_version(key, bytes, mime).await.map(|_| ())
    }
    async fn upload_version(
        &self,
        key: &str,
        bytes: &[u8],
        mime: &str,
    ) -> ResultOf<Option<String>> {
        let url = self.presign(Method::PUT, key, SystemTime::now(), 300)?;
        let response = Self::send(
            self.request(Method::PUT, url)?
                .header("content-type", mime)
                .body(bytes.to_vec()),
        )
        .await?;
        Ok(super::version(response.headers(), "x-amz-version-id"))
    }
    async fn head(&self, key: &str) -> ResultOf<Option<super::Metadata>> {
        let url = self.presign(Method::HEAD, key, SystemTime::now(), 300)?;
        let response = Self::send(self.request(Method::HEAD, url)?).await?;
        super::Metadata::parse(response.headers(), "x-amz-version-id").map(Some)
    }
    fn sign(&self, key: &str, expiry: SystemTime) -> ResultOf<Url> {
        let now = SystemTime::now();
        let ttl = expiry.duration_since(now).map_err(|_| Failure::Invalid)?;
        self.presign(Method::GET, key, now, ttl.as_secs())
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
        if remaining.is_empty() {
            Ok(())
        } else {
            Err(Failure::Transport)
        }
    }
    async fn delete(&self, key: &str) -> ResultOf<()> {
        let url = self.presign(Method::DELETE, key, SystemTime::now(), 300)?;
        Self::send(self.request(Method::DELETE, url)?).await?;
        Ok(())
    }
}
impl S3 {
    fn request(&self, method: Method, url: Url) -> ResultOf<reqwest::RequestBuilder> {
        if url.origin() != self.base.origin() || !url.path().starts_with(self.base.path()) {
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
    fn presign(&self, method: Method, key: &str, now: SystemTime, ttl: u64) -> ResultOf<Url> {
        if !(1..=604800).contains(&ttl)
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
        let t = time::OffsetDateTime::from(now);
        let date = format!("{:04}{:02}{:02}", t.year(), u8::from(t.month()), t.day());
        let stamp = format!("{date}T{:02}{:02}{:02}Z", t.hour(), t.minute(), t.second());
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        url.query_pairs_mut()
            .append_pair("X-Amz-Algorithm", "AWS4-HMAC-SHA256")
            .append_pair(
                "X-Amz-Credential",
                &format!("{}/{scope}", self.access.as_str()),
            )
            .append_pair("X-Amz-Date", &stamp)
            .append_pair("X-Amz-Expires", &ttl.to_string())
            .append_pair("X-Amz-SignedHeaders", "host");
        let canonical = format!(
            "{method}\n{}\n{}\nhost:{}\n\nhost\nUNSIGNED-PAYLOAD",
            url.path(),
            url.query().unwrap(),
            url.authority()
        );
        let mut hash = String::with_capacity(64);
        for byte in Sha256::digest(canonical.as_bytes()) {
            write!(hash, "{byte:02x}").unwrap();
        }
        let message = format!("AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{hash}");
        let seed = Zeroizing::new(format!("AWS4{}", self.secret.as_str()));
        let mut signing = hmac::Key::new(hmac::HMAC_SHA256, seed.as_bytes());
        for part in scope.split('/') {
            signing = hmac::Key::new(
                hmac::HMAC_SHA256,
                hmac::sign(&signing, part.as_bytes()).as_ref(),
            );
        }
        let tag = hmac::sign(&signing, message.as_bytes());
        use std::fmt::Write;
        let mut signature = String::with_capacity(64);
        for byte in tag.as_ref() {
            write!(signature, "{byte:02x}").unwrap();
        }
        url.query_pairs_mut()
            .append_pair("X-Amz-Signature", &signature);
        Ok(url)
    }
    /// Keychain JSON contains access_key and secret_key.
    pub fn new(p: &Profile, credentials: &[u8]) -> ResultOf<Self> {
        #[derive(serde::Deserialize)]
        struct Keys<'a> {
            access_key: &'a str,
            secret_key: &'a str,
        }
        p.validate()?;
        let keys: Keys = serde_json::from_slice(credentials).map_err(|_| Failure::Invalid)?;
        if keys.access_key.is_empty()
            || !keys
                .access_key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            || keys.secret_key.is_empty()
        {
            return Err(Failure::Invalid);
        }
        let (origin, path_style) = match p.kind.as_str() {
            "aws-s3" => (
                format!(
                    "https://s3.{}.amazonaws.com{}",
                    p.region,
                    if p.region.starts_with("cn-") {
                        ".cn"
                    } else {
                        ""
                    }
                ),
                p.bucket.contains('.'),
            ),
            "s3-compatible" => (
                p.endpoint.clone().ok_or(Failure::Invalid)?,
                p.addressing_style.as_deref() == Some("path-style"),
            ),
            _ => return Err(Failure::Invalid),
        };
        let mut base = Url::parse(&origin).map_err(|_| Failure::Invalid)?;
        if base.path() != "/" {
            return Err(Failure::Invalid);
        }
        if path_style {
            base.set_path(&format!("/{}/", p.bucket));
        } else {
            if p.bucket.contains('.') {
                return Err(Failure::Invalid);
            }
            let host = format!("{}.{}", p.bucket, base.domain().ok_or(Failure::Invalid)?);
            base.set_host(Some(&host)).map_err(|_| Failure::Invalid)?;
        }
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
            region: p.region.clone(),
            prefix: p.prefix.clone(),
            access: Zeroizing::new(keys.access_key.into()),
            secret: Zeroizing::new(keys.secret_key.into()),
            #[cfg(test)]
            mock: None,
        })
    }
}
