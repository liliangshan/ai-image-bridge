//! Validate the complete request before exposing any upload work.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub type Hash = [u8; 32];
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    TooLarge,
    InvalidLink,
}
pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: String,
}
pub struct Plan<'a> {
    original: &'a [u8],
    groups: BTreeMap<Hash, Image>,
    slots: Vec<(std::ops::Range<usize>, Hash, bool)>,
}

fn decode(mime: &str, data: &str, max: usize) -> Result<Vec<u8>, Error> {
    if data.is_empty() || !data.len().is_multiple_of(4) {
        return Err(Error::Invalid);
    }
    let padding = if data.ends_with("==") {
        2
    } else if data.ends_with('=') {
        1
    } else {
        0
    };
    if data.len() / 4 * 3 - padding > max {
        return Err(Error::TooLarge);
    }
    let b = STANDARD.decode(data).map_err(|_| Error::Invalid)?;
    let valid = match mime {
        "image/png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => b.starts_with(&[255, 216, 255]),
        "image/gif" => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
        "image/webp" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"),
        _ => false,
    };
    valid.then_some(b).ok_or(Error::Invalid)
}

// Borrow raw tokens from the original body. Unrelated numbers never pass through f64.
type Object<'a> = BTreeMap<String, &'a RawValue>;
fn object(raw: &RawValue) -> Result<Object<'_>, Error> {
    if !raw.get().starts_with('{') {
        return Ok(Object::new());
    }
    serde_json::from_str(raw.get()).map_err(|_| Error::Invalid)
}
fn array<'a>(obj: &Object<'a>, field: &str) -> Result<Vec<&'a RawValue>, Error> {
    let Some(raw) = obj.get(field).filter(|v| v.get().starts_with('[')) else {
        return Ok(Vec::new());
    };
    serde_json::from_str(raw.get()).map_err(|_| Error::Invalid)
}
fn text(obj: &Object<'_>, field: &str) -> Option<String> {
    serde_json::from_str(obj.get(field)?.get()).ok()
}
pub(crate) fn valid_object(bytes: &[u8]) -> bool {
    serde_json::from_slice::<&RawValue>(bytes).is_ok_and(|raw| raw.get().starts_with('{'))
}
impl<'a> Plan<'a> {
    pub fn scan(route: &str, original: &'a [u8], max: usize) -> Result<Self, Error> {
        let root: Object = serde_json::from_slice(original).map_err(|_| Error::Invalid)?;
        let collection = match route {
            "/v1/messages" | "/v1/chat/completions" => "messages",
            "/v1/responses" => "input",
            _ => return Err(Error::Invalid),
        };
        let mut plan = Self {
            original,
            groups: BTreeMap::new(),
            slots: Vec::new(),
        };
        for item in array(&root, collection)? {
            let msg = object(item)?;
            let field = if collection == "input"
                && text(&msg, "type").as_deref() == Some("function_call_output")
            {
                "output"
            } else {
                "content"
            };
            for raw in array(&msg, field)? {
                let block = object(raw)?;
                match (route, text(&block, "type").as_deref()) {
                    ("/v1/messages", Some("tool_result")) => {
                        for nested in array(&block, "content")? {
                            plan.message_image(&object(nested)?, max)?;
                        }
                    }
                    ("/v1/messages", Some("image")) => plan.message_image(&block, max)?,
                    ("/v1/chat/completions", Some("image_url")) => {
                        if let Some(raw) = block.get("image_url") {
                            plan.uri(&object(raw)?, "url", max)?;
                        }
                    }
                    ("/v1/responses", Some("input_image")) => plan.uri(&block, "image_url", max)?,
                    _ => {}
                }
            }
        }
        Ok(plan)
    }
    fn message_image(&mut self, block: &Object<'a>, max: usize) -> Result<(), Error> {
        if text(block, "type").as_deref() != Some("image") {
            return Ok(());
        }
        let Some(raw) = block.get("source") else {
            return Ok(());
        };
        let source = object(raw)?;
        if text(&source, "type").as_deref() == Some("base64") {
            self.add(
                raw,
                &text(&source, "media_type").ok_or(Error::Invalid)?,
                &text(&source, "data").ok_or(Error::Invalid)?,
                max,
                true,
            )?;
        }
        Ok(())
    }
    fn uri(&mut self, block: &Object<'a>, field: &str, max: usize) -> Result<(), Error> {
        let Some(uri) = text(block, field) else {
            return Ok(());
        };
        if !uri.starts_with("data:image/") {
            return Ok(());
        }
        let (mime, data) = uri[5..].split_once(";base64,").ok_or(Error::Invalid)?;
        self.add(block[field], mime, data, max, false)
    }
    fn add(
        &mut self,
        raw: &'a RawValue,
        mime: &str,
        data: &str,
        max: usize,
        source: bool,
    ) -> Result<(), Error> {
        let bytes = decode(mime, data, max)?;
        let hash: Hash = Sha256::digest(&bytes).into();
        self.groups.entry(hash).or_insert_with(|| Image {
            bytes,
            mime: mime.into(),
        });
        let token = raw.get().as_bytes();
        let start = (token.as_ptr() as usize)
            .checked_sub(self.original.as_ptr() as usize)
            .ok_or(Error::Invalid)?;
        let end = start.checked_add(token.len()).ok_or(Error::Invalid)?;
        if end > self.original.len() || self.slots.last().is_some_and(|(r, _, _)| r.end > start) {
            return Err(Error::Invalid);
        }
        self.slots.push((start..end, hash, source));
        Ok(())
    }
    pub(crate) fn count(&self) -> usize {
        self.slots.len()
    }
    pub fn images(&self) -> &BTreeMap<Hash, Image> {
        &self.groups
    }
    pub fn replace(self, links: &BTreeMap<Hash, String>) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut cursor = 0;
        for (range, key, source) in self.slots {
            let link = links.get(&key).ok_or(Error::InvalidLink)?;
            let url = tauri::Url::parse(link).map_err(|_| Error::InvalidLink)?;
            if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
                return Err(Error::InvalidLink);
            }
            out.extend_from_slice(&self.original[cursor..range.start]);
            if source {
                out.extend_from_slice(br#"{"type":"url","url":"#);
            }
            serde_json::to_writer(&mut out, link).map_err(|_| Error::InvalidLink)?;
            if source {
                out.push(b'}');
            }
            cursor = range.end;
        }
        out.extend_from_slice(&self.original[cursor..]);
        Ok(out)
    }
}
