use super::*;

#[test]
fn agrees_with_protoc_and_zstd_vectors() {
    let vectors = Json::parse(include_str!("../../protocol/examples/stream.json")).unwrap();
    for sample in vectors.as_array().unwrap() {
        let frame = data_encoding::HEXLOWER
            .decode(sample.get("frame").unwrap().as_str().unwrap().as_bytes())
            .unwrap();
        let body = match frame[1] {
            1 => frame[2..].to_vec(),
            _ => zstd::bulk::decompress(&frame[2..], 4096).unwrap(),
        };
        let expected = sample.get("expected").unwrap();
        if frame[1] == 2 {
            assert_eq!(
                &Json::parse(std::str::from_utf8(&body).unwrap()).unwrap(),
                expected
            );
            continue;
        }
        let text = expected
            .get("data")
            .unwrap()
            .get("append")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .get("text")
            .unwrap()
            .as_str()
            .unwrap();
        let encoded = TextAppend {
            session: "s1",
            r#gen: "g1",
            rev: 16384,
            id: "e1",
            base: 127,
            entry_rev: 128,
            text,
        }
        .encode()
        .unwrap();
        assert_eq!(&encoded[..2], &[255, 1]);
        assert_eq!(encoded[2..], body);
        let caps = Capabilities::negotiate(Some(
            &Json::parse(r#"{"protobufAppend":true,"zstd":true}"#).unwrap(),
        ));
        let sent = caps.append_frame(encoded);
        assert_eq!(sent[..2], frame[..2]);
        if sent[1] == 3 {
            assert_eq!(zstd::bulk::decompress(&sent[2..], 4096).unwrap(), body);
        }
    }
}

#[test]
fn compression_is_independent_and_requires_savings() {
    let caps = Capabilities::negotiate(Some(&Json::parse(r#"{"zstd":true}"#).unwrap()));
    assert!(!caps.append);
    let body = "x".repeat(1024);
    assert!(Capabilities::negotiate(None).json_frame(&body).is_none());
    assert!(caps.json_frame(&body[..1023]).is_none());
    let frame = caps.json_frame(&body).unwrap();
    assert_eq!(&frame[..2], &[255, 2]);
    assert_eq!(
        zstd::bulk::decompress(&frame[2..], 1024).unwrap(),
        body.as_bytes()
    );
    let mut seed = 1_u32;
    let noise: Vec<_> = (0..1024)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect();
    assert!(compress(&noise, 3).is_none());
}
