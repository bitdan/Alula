//! Device-scoped write-ahead records for message.send. No user content is stored.
use std::collections::{HashMap, VecDeque};
use std::io;
use std::time::SystemTime;

use winc_config::Json;

use crate::device::{Paired, decode, encode_key};
use crate::limits::{HISTORY_AGE, HISTORY_MAX, HISTORY_MIN};
use crate::message::{Code, Failure, failure, success};
use crate::noise::PublicKey;
use crate::write::Object;

#[derive(Default)]
pub(crate) struct Receipts(HashMap<PublicKey, VecDeque<Record>>);

struct Record {
    id: String,
    at: u64,
    result: String,
    // Only this process can still complete the request.
    active: bool,
}

fn accepted(result: &str) -> bool {
    matches!(result, "sent" | "held" | "queued" | "steered" | "done")
}

fn error(result: &str) -> Option<Code> {
    Code::ALL.into_iter().find(|code| code.name() == result)
}

impl Receipts {
    pub(crate) fn read(text: Option<&str>, devices: &[Paired]) -> io::Result<Self> {
        let mut receipts = Self::default();
        let Some(text) = text else {
            return Ok(receipts);
        };
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid message receipts");
        let json = Json::parse(text).ok_or_else(bad)?;
        for row in json
            .get("messages")
            .and_then(Json::as_array)
            .ok_or_else(bad)?
        {
            let string = |name| row.get(name).and_then(Json::as_str).ok_or_else(bad);
            let key = decode(string("device")?).ok_or_else(bad)?;
            if !devices.iter().any(|d| d.key == key) {
                continue;
            }
            let result = string("result")?;
            if result != "pending" && !accepted(result) && error(result).is_none() {
                return Err(bad());
            }
            let at = string("at")?.parse().map_err(|_| bad())?;
            receipts.0.entry(key).or_default().push_back(Record {
                id: string("id")?.to_owned(),
                at,
                result: result.to_owned(),
                active: false,
            });
        }
        Ok(receipts)
    }

    pub(crate) fn write(&self) -> String {
        let rows = self.0.iter().flat_map(|(key, records)| {
            let device = encode_key(key);
            records.iter().map(move |r| {
                Object::new()
                    .text("device", &device)
                    .text("id", &r.id)
                    .text("at", &r.at.to_string())
                    .text("result", &r.result)
                    .done()
            })
        });
        Object::new().list("messages", rows).done()
    }

    pub(crate) fn forget(&mut self, key: &PublicKey) {
        self.0.remove(key);
    }

    pub(crate) fn start(&mut self, key: PublicKey, id: &str) {
        let records = self.0.entry(key).or_default();
        let now = crate::utc::millis(SystemTime::now());
        records.push_back(Record {
            id: id.to_owned(),
            at: now,
            result: "pending".to_owned(),
            active: true,
        });
    }

    pub(crate) fn remove(&mut self, key: &PublicKey, id: &str) {
        if let Some(records) = self.0.get_mut(key) {
            records.retain(|r| r.id != id);
        }
    }

    pub(crate) fn finish(&mut self, key: &PublicKey, id: &str, result: &str) {
        if let Some(records) = self.0.get_mut(key)
            && let Some(index) = records.iter().position(|r| r.id == id)
            && let Some(mut record) = records.remove(index)
        {
            record.result = result.to_owned();
            record.active = false;
            record.at = crate::utc::millis(SystemTime::now());
            let now = record.at;
            records.push_back(record);
            let mut left = records.iter().filter(|r| !r.active).count();
            records.retain(|r| {
                if r.active || left <= HISTORY_MIN {
                    return true;
                }
                let expired = now.saturating_sub(r.at) >= HISTORY_AGE.as_secs() * 1000;
                if expired || left > HISTORY_MAX {
                    left -= 1;
                    return false;
                }
                true
            });
        }
    }

    pub(crate) fn recall(&self, key: &PublicKey, id: &str) -> Option<String> {
        let record = self.0.get(key)?.iter().rev().find(|r| r.id == id)?;
        let result = &record.result;
        Some(if accepted(result) {
            let data = Object::new()
                .maybe_text("as", (result != "done").then_some(result))
                .done();
            success(id, &data)
        } else {
            let code = error(result).unwrap_or(Code::AlreadyHandled);
            failure(id, &Failure::new(code, "previous message request"))
        })
    }

    pub(crate) fn greet(&self, key: &PublicKey, greeting: Object) -> Object {
        let Some(records) = self.0.get(key) else {
            return greeting;
        };
        let recent = records.iter().rev().filter(|r| !r.active).take(HISTORY_MIN);
        greeting
            .texts(
                "accepted",
                recent
                    .clone()
                    .filter(|r| accepted(&r.result))
                    .map(|r| r.id.as_str()),
            )
            .texts(
                "rejected",
                recent
                    .filter(|r| error(&r.result).is_some())
                    .map(|r| r.id.as_str()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiring_results_skips_live_requests_and_keeps_the_latest() {
        let mut receipts = Receipts::default();
        let key = [1; 32];
        receipts.start(key, "live");
        for i in 0..HISTORY_MIN {
            let id = i.to_string();
            receipts.start(key, &id);
            receipts.finish(&key, &id, "sent");
        }
        for row in receipts.0.get_mut(&key).unwrap() {
            row.at = 0;
        }
        receipts.start(key, "last");
        receipts.finish(&key, "last", "queued");
        assert!(receipts.recall(&key, "0").is_none());
        assert!(receipts.recall(&key, "1").is_some());
        assert!(receipts.recall(&key, "live").is_some());
        assert_eq!(receipts.0[&key].len(), HISTORY_MIN + 1);
        receipts.forget(&key);
        assert!(receipts.recall(&key, "last").is_none());
    }
}
