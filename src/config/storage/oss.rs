//! Regional Alibaba Cloud OSS V4 object operations.
use super::{Failure, Objects, Profile, ResultOf};
use reqwest::{Client, Method, Url};
use ring::{digest, hmac};
use std::time::{Duration, SystemTime};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

pub struct Oss {
    client: Client,
    base: Url,
    bucket: String,
    region: String,
    prefix: String,
    id: Zeroizing<String>,
    secret: Zeroizing<String>,
    #[cfg(test)]
    mock: Option<Url>,
}
fn hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(data.len() * 2);
    for byte in data {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}
impl Objects for Oss {
    async fn upload(&self, key: &str, data: &[u8], mime: &str) -> ResultOf<()> {
        self.upload_version(key, data, mime).await.map(|_| ())
    }
    async fn upload_version(&self, key: &str, data: &[u8], mime: &str) -> ResultOf<Option<String>> {
        let url = self.signed(&Method::PUT, key, Some(mime), SystemTime::now(), 300)?;
        let response = self.send(Method::PUT, url, Some((data, mime))).await?;
        Ok(super::version(response.headers(), "x-oss-version-id"))
    }
    async fn head(&self, key: &str) -> ResultOf<Option<super::Metadata>> {
        let url = self.signed(&Method::HEAD, key, None, SystemTime::now(), 300)?;
        let response = self.send(Method::HEAD, url, None).await?;
        super::Metadata::parse(response.headers(), "x-oss-version-id").map(Some)
    }
    fn sign(&self, key: &str, expiry: SystemTime) -> ResultOf<Url> {
        let now = SystemTime::now();
        let ttl = expiry.duration_since(now).map_err(|_| Failure::Invalid)?;
        self.signed(&Method::GET, key, None, now, ttl.as_secs())
    }
    async fn verify_digest(&self, url: Url, size: usize, expected: &str) -> ResultOf<()> {
        super::check_digest(self.send(Method::GET, url, None).await?, size, expected).await
    }
    async fn verify(&self, url: Url, expected: &[u8]) -> ResultOf<()> {
        let mut response = self.send(Method::GET, url, None).await?;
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
        let url = self.signed(&Method::DELETE, key, None, SystemTime::now(), 300)?;
        self.send(Method::DELETE, url, None).await?;
        Ok(())
    }
}
impl Oss {
    fn signed(
        &self,
        method: &Method,
        key: &str,
        mime: Option<&str>,
        now: SystemTime,
        ttl: u64,
    ) -> ResultOf<Url> {
        if !(1..=604800).contains(&ttl)
            || !key.starts_with(&self.prefix)
            || key.len() > 1023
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
        let scope = format!("{date}/{}/oss/aliyun_v4_request", self.region);
        url.query_pairs_mut()
            .append_pair("x-oss-credential", &format!("{}/{scope}", self.id.as_str()))
            .append_pair("x-oss-date", &stamp)
            .append_pair("x-oss-expires", &ttl.to_string())
            .append_pair("x-oss-signature-version", "OSS4-HMAC-SHA256");
        let headers = mime
            .map(|m| format!("content-type:{m}\n"))
            .unwrap_or_default();
        // The bucket is included in the canonical URI, but not the HTTP path.
        let canonical = format!(
            "{method}\n/{}/{key}\n{}\n{headers}\n\nUNSIGNED-PAYLOAD",
            self.bucket,
            url.query().ok_or(Failure::Invalid)?
        );
        let hash = hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref());
        let message = format!("OSS4-HMAC-SHA256\n{stamp}\n{scope}\n{hash}");
        let seed = Zeroizing::new(format!("aliyun_v4{}", self.secret.as_str()));
        let mut signing = hmac::Key::new(hmac::HMAC_SHA256, seed.as_bytes());
        for part in scope.split('/') {
            signing = hmac::Key::new(
                hmac::HMAC_SHA256,
                hmac::sign(&signing, part.as_bytes()).as_ref(),
            );
        }
        let tag = hmac::sign(&signing, message.as_bytes());
        url.query_pairs_mut()
            .append_pair("x-oss-signature", &hex(tag.as_ref()));
        Ok(url)
    }
    async fn send(
        &self,
        method: Method,
        url: Url,
        upload: Option<(&[u8], &str)>,
    ) -> ResultOf<reqwest::Response> {
        if url.origin() != self.base.origin()
            || !url.path()[1..].starts_with(&self.prefix)
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Failure::Invalid);
        }
        let host = url.authority().to_owned();
        #[cfg(test)]
        let url = if let Some(mock) = &self.mock {
            let mut dst = mock.clone();
            dst.set_path(url.path());
            dst.set_query(url.query());
            dst
        } else {
            url
        };
        let mut request = self.client.request(method, url).header("host", host);
        if let Some((data, mime)) = upload {
            request = request.header("content-type", mime).body(data.to_vec());
        }
        let response = request.send().await.map_err(|e| {
            if e.is_timeout() {
                Failure::Timeout
            } else {
                Failure::Transport
            }
        })?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(super::http_failure(response.status()))
        }
    }
    pub fn new(p: &Profile, credentials: &[u8]) -> ResultOf<Self> {
        #[derive(serde::Deserialize)]
        struct Keys<'a> {
            #[serde(alias = "access_key")]
            access_key_id: &'a str,
            #[serde(alias = "secret_key")]
            access_key_secret: &'a str,
        }
        p.validate()?;
        let keys: Keys = serde_json::from_slice(credentials).map_err(|_| Failure::Invalid)?;
        if p.kind != "aliyun-oss"
            || keys.access_key_id.is_empty()
            || !keys
                .access_key_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric())
            || keys.access_key_secret.is_empty()
        {
            return Err(Failure::Invalid);
        }
        let base = Url::parse(&format!("https://{}.{}.aliyuncs.com/", p.bucket, p.region))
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
            bucket: p.bucket.clone(),
            region: p
                .region
                .strip_prefix("oss-")
                .ok_or(Failure::Invalid)?
                .into(),
            prefix: p.prefix.clone(),
            id: Zeroizing::new(keys.access_key_id.into()),
            secret: Zeroizing::new(keys.access_key_secret.into()),
            #[cfg(test)]
            mock: None,
        })
    }
}
