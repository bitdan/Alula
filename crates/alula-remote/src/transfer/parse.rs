//! 读 `transfer.` 开头的请求。

use winc_config::Json;

use super::{Ask, Goods, Lost, Parcel, Place};
use crate::limits::{ID_LEN, PATH_LEN, TRANSFER_TEXT};
use crate::message::{Code, Failure, bad, whole};

pub(crate) fn parse(op: &str, args: &Json) -> Result<Ask, Failure> {
    let text = |key: &str| {
        (args.get(key).and_then(Json::as_str)).ok_or_else(|| bad(&format!("missing {key}")))
    };
    let id = |key: &str| match text(key)? {
        id if (1..=ID_LEN).contains(&id.len()) => Ok(id.to_owned()),
        _ => Err(bad(&format!("wrong {key}"))),
    };
    let given = |key: &str| !matches!(args.get(key), None | Some(Json::Null));
    let number = |key: &str| whole(args.get(key)).ok_or_else(|| bad(&format!("missing {key}")));
    let parcel = |goods| {
        Ok::<_, Failure>(Ask::Offer(Parcel {
            id: id("item")?,
            to: place(args.get("to"))?,
            goods,
        }))
    };
    Ok(match op {
        "transfer.list" => Ask::List {
            peer: match given("peer") {
                true => Some(place(args.get("peer"))?),
                false => None,
            },
            before: match given("before") {
                true => Some(id("before")?),
                false => None,
            },
        },
        "transfer.text" => match text("text")? {
            text if text.trim().is_empty() => return Err(bad("empty text")),
            text if text.len() > TRANSFER_TEXT => return Err(bad("text is too long")),
            text => parcel(Goods::Text(text.to_owned()))?,
        },
        "transfer.offer" => {
            let name = text("name")?;
            let sha256 = text("sha256")?;
            if name.len() > PATH_LEN {
                return Err(bad("name is too long"));
            }
            if !is_sha256(sha256) {
                return Err(bad("wrong sha256"));
            }
            parcel(Goods::File {
                name: name.to_owned(),
                size: number("size")?,
                sha256: sha256.to_owned(),
            })?
        }
        "transfer.cancel" => Ask::Cancel { item: id("item")? },
        "transfer.finish" => Ask::Finish {
            item: id("item")?,
            lost: match given("why") {
                true => Some(Lost::parse(text("why")?)),
                false => None,
            },
        },
        "transfer.put" => Ask::Put { item: id("item")? },
        "transfer.get" => Ask::Get {
            item: id("item")?,
            at: number("at")?,
        },
        _ => return Err(Failure::new(Code::UnknownOp, "unknown op")),
    })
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
