//! Blocking JNI transport for the interoperability probe. One connection per test worker.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JString},
    sys::{jbyteArray, jint},
};
use quinn::{
    ClientConfig, Connection, Endpoint, RecvStream, SendStream, crypto::rustls::QuicClientConfig,
    rustls,
};
use std::{cell::RefCell, io, sync::Arc, time::Duration};
use tokio::{runtime::Runtime, time::timeout};

const DEADLINE: Duration = Duration::from_secs(5);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Probe {
    runtime: Runtime,
    endpoint: Endpoint,
    connection: Connection,
    stream: Option<(SendStream, RecvStream)>,
}
thread_local! { static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) }; }

fn call<T: Default>(mut env: JNIEnv, run: impl FnOnce(&mut JNIEnv) -> Result<T>) -> T {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut env)));
    let message = match result {
        Ok(Ok(value)) => return value,
        Ok(Err(e)) => e.to_string(),
        Err(_) => "QUIC worker panicked".to_owned(),
    };
    let _ = env.throw_new("java/io/IOException", message);
    T::default()
}

fn with_probe<T>(f: impl FnOnce(&mut Probe) -> Result<T>) -> Result<T> {
    PROBE.with_borrow_mut(|slot| {
        f(slot
            .as_mut()
            .ok_or("QUIC connection not open on this worker")?)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_bitdan_alula_platform_QuinnProbe_connect(
    env: JNIEnv,
    _: JObject,
    host: JString,
    port: jint,
    cert: JByteArray,
) {
    call(env, |env| {
        if PROBE.with_borrow(Option::is_some) {
            return Err("connection already open".into());
        }
        let host: String = env.get_string(&host)?.into();
        let remote = (host.parse::<std::net::Ipv4Addr>()?, u16::try_from(port)?).into();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(env.convert_byte_array(cert)?.into())?;
        // Use the same ring backend as Quinn's rustls-ring feature.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(roots)
            .with_no_client_auth();
        tls.alpn_protocols = vec![b"alula-remote-probe/1".to_vec()];
        let config = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (endpoint, connection) = runtime.block_on(async {
            let endpoint = Endpoint::client("0.0.0.0:0".parse()?)?;
            let pending = endpoint.connect_with(config, remote, "localhost")?;
            Ok::<_, Box<dyn std::error::Error>>((endpoint, timeout(DEADLINE, pending).await??))
        })?;
        PROBE.set(Some(Probe {
            runtime,
            endpoint,
            connection,
            stream: None,
        }));
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_bitdan_alula_platform_QuinnProbe_open(
    env: JNIEnv,
    _: JObject,
) {
    call(env, |_| {
        with_probe(|p| {
            p.stream = Some(
                p.runtime
                    .block_on(async { timeout(DEADLINE, p.connection.open_bi()).await })??,
            );
            Ok(())
        })
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_bitdan_alula_platform_QuinnProbe_write(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
) {
    call(env, |env| {
        with_probe(|p| {
            let (tx, _) = p.stream.as_mut().ok_or("no stream")?;
            let data = env.convert_byte_array(bytes)?;
            p.runtime
                .block_on(async { timeout(DEADLINE, tx.write_all(&data)).await })??;
            Ok(())
        })
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_bitdan_alula_platform_QuinnProbe_read(
    env: JNIEnv,
    _: JObject,
    count: jint,
) -> jbyteArray {
    call(env, |env| {
        with_probe(|p| {
            let (_, rx) = p.stream.as_mut().ok_or("no stream")?;
            let mut data = vec![0; usize::from(u16::try_from(count)?)];
            p.runtime
                .block_on(async { timeout(DEADLINE, rx.read_exact(&mut data)).await })??;
            Ok(env.byte_array_from_slice(&data)?.into_raw())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_bitdan_alula_platform_QuinnProbe_close(
    env: JNIEnv,
    _: JObject,
) {
    call(env, |_| {
        if let Some(mut p) = PROBE.take() {
            p.stream.take();
            p.connection.close(0u32.into(), b"done");
            p.runtime
                .block_on(async { timeout(DEADLINE, p.endpoint.wait_idle()).await })
                .map_err(io::Error::other)?;
        }
        Ok(())
    });
}
