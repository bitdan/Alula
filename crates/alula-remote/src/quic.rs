//! 只在回环地址上验证 protocol/quic.md，不启动正式服务。

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::time::Duration;

use quinn::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig, rustls};
use tokio::time::timeout;

use crate::limits::SEGMENT_BODY;
use crate::noise::{Channel, Frame, Identity, builder};

const CHAT: u8 = 0;
const FILES: u8 = 1;

async fn send(tx: &mut SendStream, bytes: &[u8]) -> io::Result<()> {
    let len = u16::try_from(bytes.len()).map_err(|_| ErrorKind::InvalidInput)?;
    if len == 0 {
        return Err(ErrorKind::InvalidInput.into());
    }
    tx.write_all(&len.to_be_bytes()).await?;
    tx.write_all(bytes).await?;
    Ok(())
}

async fn receive(rx: &mut RecvStream) -> io::Result<Vec<u8>> {
    let mut header = [0; 2];
    rx.read_exact(&mut header).await.map_err(io::Error::other)?;
    let len = u16::from_be_bytes(header);
    if len == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; usize::from(len)];
    rx.read_exact(&mut bytes).await.map_err(io::Error::other)?;
    Ok(bytes)
}

struct Stream {
    tx: SendStream,
    rx: RecvStream,
    noise: Channel,
}

async fn open(
    client: &Connection,
    server: &Connection,
    phone: &Identity,
    desktop: &Identity,
    kind: u8,
) -> (Stream, Stream) {
    let (mut tx, mut rx) = client.open_bi().await.unwrap();
    tx.write_all(&[kind]).await.unwrap();
    let mut state = builder()
        .unwrap()
        .local_private_key(phone.private())
        .unwrap()
        .remote_public_key(&desktop.public)
        .unwrap()
        .build_initiator()
        .unwrap();
    let mut first = [0; 1024];
    let len = state.write_message(&[], &mut first).unwrap();
    send(&mut tx, &first[..len]).await.unwrap();

    let (mut reply, mut request) = server.accept_bi().await.unwrap();
    let mut tag = [0];
    request.read_exact(&mut tag).await.unwrap();
    assert_eq!(tag, [kind]);
    let (answer, noise, peer) = desktop
        .respond(&receive(&mut request).await.unwrap())
        .unwrap();
    assert_eq!(peer, phone.public);
    send(&mut reply, &answer).await.unwrap();
    assert_eq!(
        state.read_message(&receive(&mut rx).await.unwrap(), &mut first),
        Ok(0)
    );
    (
        Stream {
            tx,
            rx,
            noise: Channel::new(state).unwrap(),
        },
        Stream {
            tx: reply,
            rx: request,
            noise,
        },
    )
}

/// One local client, with the ephemeral certificate passed to the mobile test out of band.
#[test]
#[ignore = "requires a mobile client; see protocol/quic.md"]
fn mobile_interop() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            timeout(Duration::from_secs(90), serve_mobile())
                .await
                .unwrap();
        });
}

async fn serve_mobile() {
    let cert = rcgen::generate_simple_self_signed(vec![
        "localhost".into(),
        "127.0.0.1".into(),
        "10.0.2.2".into(),
    ])
    .unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    // Match Quinn's rustls-ring provider for this loopback-only interoperability test.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut tls = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key.into())
        .unwrap();
    tls.alpn_protocols = vec![b"alula-remote-probe/1".to_vec()];
    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls).unwrap();
    let config = ServerConfig::with_crypto(Arc::new(crypto));
    let server = Endpoint::server(config, "127.0.0.1:0".parse().unwrap()).unwrap();
    let desktop = Identity::generate().unwrap();
    let mut phone = None;
    println!(
        "ALULA_QUIC_KEY={}",
        data_encoding::BASE64.encode(&desktop.public)
    );
    println!("ALULA_QUIC_PORT={}", server.local_addr().unwrap().port());
    println!(
        "ALULA_QUIC_CERT={}",
        data_encoding::BASE64.encode(cert.cert.der())
    );
    let connection = server.accept().await.unwrap().await.unwrap();
    for tag in [CHAT, FILES] {
        let (mut tx, mut rx) = connection.accept_bi().await.unwrap();
        let mut kind = [0];
        rx.read_exact(&mut kind).await.unwrap();
        assert_eq!(kind, [tag]);
        let (answer, mut channel, peer) =
            desktop.respond(&receive(&mut rx).await.unwrap()).unwrap();
        send(&mut tx, &answer).await.unwrap();
        let frame = receive(&mut rx).await.unwrap();
        let reply = if tag == CHAT {
            assert_eq!(channel.open(&frame, 1024).unwrap(), Some(b"{}".to_vec()));
            phone = Some(peer);
            channel.seal(b"{}", 0).unwrap().0
        } else {
            let mut buffer = Vec::new();
            let Frame::Bytes(body) = channel.open_frame(&frame, 1024, &mut buffer).unwrap() else {
                panic!("expected file data");
            };
            assert_eq!(phone, Some(peer));
            assert_eq!(body, vec![1; SEGMENT_BODY]);
            channel.seal_have(body.len() as u64).unwrap()
        };
        send(&mut tx, &reply).await.unwrap();
        tx.finish().unwrap();
    }
    // A peer can signal a normal shutdown at either the transport or application layer.
    match connection.closed().await {
        quinn::ConnectionError::ApplicationClosed(close) => {
            assert_eq!(close.error_code, 0_u32.into())
        }
        quinn::ConnectionError::ConnectionClosed(close) => {
            assert_eq!(close.error_code, quinn::TransportErrorCode::NO_ERROR)
        }
        error => panic!("unexpected QUIC shutdown: {error:?}"),
    }
}

fn endpoints() -> (Endpoint, Endpoint) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.cert.der().clone()).unwrap();
    let mut config = ServerConfig::with_single_cert(vec![cert.cert.into()], key.into()).unwrap();
    let mut transport = quinn::TransportConfig::default();
    transport
        .stream_receive_window((96_u32 * 1024).into())
        .receive_window((512_u32 * 1024).into());
    config.transport_config(Arc::new(transport));
    let addr = "127.0.0.1:0".parse().unwrap();
    let server = Endpoint::server(config, addr).unwrap();
    let mut client = Endpoint::client(addr).unwrap();
    client
        .set_default_client_config(ClientConfig::with_root_certificates(Arc::new(roots)).unwrap());
    (client, server)
}

async fn message(from: &mut Stream, to: &mut Stream, json: &[u8]) {
    let (sealed, next) = from.noise.seal(json, 0).unwrap();
    assert!(next.is_none());
    send(&mut from.tx, &sealed).await.unwrap();
    let bytes = receive(&mut to.rx).await.unwrap();
    assert_eq!(to.noise.open(&bytes, 1024).unwrap().as_deref(), Some(json));
}

async fn probe() {
    let (client, server) = endpoints();
    let connecting = client
        .connect(server.local_addr().unwrap(), "localhost")
        .unwrap();
    let incoming = server.accept().await.unwrap();
    let accepting = tokio::spawn(incoming.into_future());
    let client_conn = connecting.await.unwrap();
    let server_conn = accepting.await.unwrap().unwrap();
    let phone = Identity::generate().unwrap();
    let desktop = Identity::generate().unwrap();
    let (mut chat, mut remote) = open(&client_conn, &server_conn, &phone, &desktop, CHAT).await;
    let (mut upload, mut files) = open(&client_conn, &server_conn, &phone, &desktop, FILES).await;

    // 两帧超过单流窗口。保留写任务，超时检查不能取消写到一半的帧。
    let mut writing = tokio::spawn(async move {
        for value in [42, 43] {
            let sealed = upload
                .noise
                .seal_bytes(&mut vec![value; SEGMENT_BODY + 1])
                .unwrap();
            send(&mut upload.tx, &sealed).await.unwrap();
        }
        upload.tx.finish().unwrap();
    });
    assert!(
        timeout(Duration::from_millis(100), &mut writing)
            .await
            .is_err()
    );
    message(&mut chat, &mut remote, br#"{"id":"1","op":"hello"}"#).await;
    message(&mut remote, &mut chat, br#"{"id":"1","ok":true}"#).await;
    assert!(!writing.is_finished());
    for value in [42, 43] {
        let sealed = receive(&mut files.rx).await.unwrap();
        let mut buffer = Vec::new();
        let Frame::Bytes(body) = files.noise.open_frame(&sealed, 1024, &mut buffer).unwrap() else {
            panic!("expected file data");
        };
        assert_eq!(body, vec![value; SEGMENT_BODY]);
    }
    writing.await.unwrap();
    chat.tx.write_all(&[0, 0]).await.unwrap();
    assert_eq!(
        receive(&mut remote.rx).await.unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn chat_progresses_while_file_stream_is_blocked() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            timeout(Duration::from_secs(10), probe()).await.unwrap();
        });
}
