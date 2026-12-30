//! 读 `transfer.` 开头的请求。

use winc_config::Json;

use super::{Ask, Lost, Place};
use crate::limits::{ID_LEN, PATH_LEN, TRANSFER_TEXT};
use crate::message::{Code, Failure, bad, whole};

pub(crate) fn parse(op: &str, args: &Json) -> Result<Ask, Failure> {
    requests::request(op, &Fields(args))?.ok_or_else(|| Failure::new(Code::UnknownOp, "unknown op"))
}

#[path = "requests.rs"]
mod requests;

struct Fields<'a>(&'a Json);

impl Fields<'_> {
    fn text(&self, key: &str) -> Result<String, Failure> {
        self.0
            .get(key)
            .and_then(Json::as_str)
            .map(str::to_owned)
            .ok_or_else(|| bad(&format!("missing {key}")))
    }
    fn id(&self, key: &str) -> Result<String, Failure> {
        self.optional_id(key)?
            .ok_or_else(|| bad(&format!("missing {key}")))
    }
    fn optional_id(&self, key: &str) -> Result<Option<String>, Failure> {
        if matches!(self.0.get(key), None | Some(Json::Null)) {
            return Ok(None);
        }
        let value = self.text(key)?;
        if !(1..=ID_LEN).contains(&value.len()) {
            return Err(bad("wrong id"));
        }
        Ok(Some(value))
    }
    fn destination(&self, key: &str) -> Result<Place, Failure> {
        place(self.0.get(key))
    }
    fn peer(&self, key: &str) -> Result<Option<Place>, Failure> {
        match self.0.get(key) {
            None | Some(Json::Null) => Ok(None),
            _ => self.destination(key).map(Some),
        }
    }
    fn loss(&self, key: &str) -> Result<Option<Lost>, Failure> {
        match self.0.get(key) {
            None | Some(Json::Null) => Ok(None),
            _ => Ok(Some(Lost::parse(&self.text(key)?))),
        }
    }
    fn number(&self, key: &str) -> Result<u64, Failure> {
        whole(self.0.get(key)).ok_or_else(|| bad(&format!("missing {key}")))
    }
    fn flag(&self, key: &str) -> Result<bool, Failure> {
        match self.0.get(key) {
            None | Some(Json::Null) => Ok(false),
            Some(value) => value.as_bool().ok_or_else(|| bad("wrong flag")),
        }
    }
    fn message(&self, key: &str) -> Result<String, Failure> {
        let text = self.text(key)?;
        if text.trim().is_empty() {
            return Err(bad("empty text"));
        }
        if text.len() > TRANSFER_TEXT {
            return Err(bad("text is too long"));
        }
        Ok(text)
    }
    fn filename(&self, key: &str) -> Result<String, Failure> {
        let name = self.text(key)?;
        if name.len() > PATH_LEN {
            return Err(bad("name is too long"));
        }
        Ok(name)
    }
    fn digest(&self, key: &str) -> Result<String, Failure> {
        let digest = self.text(key)?;
        if !is_sha256(&digest) {
            return Err(bad("wrong sha256"));
        }
        Ok(digest)
    }
}

fn place(json: Option<&Json>) -> Result<Place, Failure> {
    let text = |key: &str| json?.get(key)?.as_str();
    match (text("kind"), text("device")) {
        (Some("computer"), _) => Ok(Place::Computer),
        (Some("device"), Some(id)) if (1..=ID_LEN).contains(&id.len()) => Ok(Place::Device {
            id: id.to_owned(),
            name: String::new(),
        }),
        _ => Err(bad("wrong place")),
    }
}

/// 只收小写的：两边拿它当文字比。
fn is_sha256(text: &str) -> bool {
    text.len() == 64 && (text.bytes()).all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
