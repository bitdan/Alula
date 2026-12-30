//! 加密（约定第 2 节）：电脑的身份、握手，以及把一条 JSON 分段加密。

use std::io;

use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::{Builder, HandshakeState, TransportState};
use zeroize::Zeroizing;

use crate::limits::{NOISE_MESSAGE, NOISE_TAG, SEGMENT_BODY};

/// 用到的算法。
pub(crate) const PATTERN: &str = "Noise_IK_25519_ChaChaPoly_SHA256";
/// 序言：两边不一致时握手失败。
pub(crate) const PROLOGUE: &[u8] = b"alula-remote/1";

/// 一条 JSON 的最后一段。
const LAST: u8 = 0;
/// 后面还有。
const MORE: u8 = 1;
/// 文件的一段内容，只在文件的连接上有。
const BYTES: u8 = 2;
/// 收方有了文件开头的多少字节，8 个字节，高位在前；只在文件的连接上有。
const HAVE: u8 = 3;

/// 32 字节的公钥。设备的身份就是它。
pub(crate) type PublicKey = [u8; 32];

/// 连接上的加密出错：解密失败、格式不对或超过上限，只能断开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Broken;

fn failed(what: &str) -> io::Error {
    io::Error::other(format!("noise: {what}"))
}

pub(crate) fn builder<'a>() -> Result<Builder<'a>, snow::Error> {
    Builder::new(PATTERN.parse()?).prologue(PROLOGUE)
}

/// 用系统随机源填满 `N` 个字节。
///
/// # Errors
///
/// 系统随机源不可用时返回错误。
pub(crate) fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| failed("no system randomness"))?;
    Ok(bytes)
}

/// 电脑的静态密钥。`Debug` 只有公钥。
pub(crate) struct Identity {
    private: Zeroizing<[u8; 32]>,
    pub(crate) public: PublicKey,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("public", &crate::device::encode_key(&self.public))
            .finish_non_exhaustive()
    }
}

impl Identity {
    /// 新的密钥，来自系统随机源。
    pub(crate) fn generate() -> io::Result<Self> {
        Self::from_private(&*Zeroizing::new(random::<32>()?))
    }

    /// 从存着的私钥算出公钥；长度不对时返回错误。
    pub(crate) fn from_private(private: &[u8]) -> io::Result<Self> {
        let private = <[u8; 32]>::try_from(private).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "private key is not 32 bytes")
        })?;
        let private = Zeroizing::new(private);
        let mut dh = (DefaultResolver.resolve_dh(&DHChoice::Curve25519))
            .ok_or_else(|| failed("no curve25519"))?;
        dh.set(&*private);
        let public = PublicKey::try_from(dh.pubkey()).map_err(|_| failed("bad public key"))?;
        Ok(Self { private, public })
    }

    pub(crate) fn private(&self) -> &[u8] {
        &*self.private
    }

    /// 答复第一条握手消息，返回要发回去的、握手完的状态和对方的公钥。
    ///
    /// 第一条握手消息可以被重放，这里成功**不说明**对方真的有那把私钥：收到第一条能解密的传输消息
    /// 以后才说明。
    pub(crate) fn respond(&self, first: &[u8]) -> Result<(Vec<u8>, Channel, PublicKey), Broken> {
        let state = (builder().and_then(|b| b.local_private_key(&*self.private)))
            .and_then(|b| b.build_responder())
            .map_err(|_| Broken)?;
        respond_with(state, first)
    }
}

/// 同 [`Identity::respond`]，`state` 由调用方准备好（示例要用固定的临时密钥）。
pub(crate) fn respond_with(
    mut state: HandshakeState,
    first: &[u8],
) -> Result<(Vec<u8>, Channel, PublicKey), Broken> {
    let mut payload = [0; NOISE_MESSAGE];
    // 约定里握手消息的载荷是空的。
    if state.read_message(first, &mut payload) != Ok(0) {
        return Err(Broken);
    }
    let remote = (state.get_remote_static())
        .and_then(|key| PublicKey::try_from(key).ok())
        .ok_or(Broken)?;
    let mut reply = vec![0; NOISE_MESSAGE];
    let len = state.write_message(&[], &mut reply).map_err(|_| Broken)?;
    reply.truncate(len);
    Ok((reply, Channel::new(state)?, remote))
}

/// 文件的连接上解出来的一段。
pub(crate) enum Frame<'a> {
    /// JSON 的一段；凑齐了一条时有内容。
    Json(Option<Vec<u8>>),
    /// 借用接收缓冲区中的文件内容，不含帧标志。
    Bytes(&'a [u8]),
    /// 收方有了开头的多少字节。
    Have(u64),
}

/// 握手完的连接：加密要发的、解密并拼起收到的。
pub(crate) struct Channel {
    state: TransportState,
    /// 已经收到的段。
    partial: Vec<u8>,
}

impl Channel {
    pub(crate) fn new(state: HandshakeState) -> Result<Self, Broken> {
        Ok(Self {
            state: state.into_transport_mode().map_err(|_| Broken)?,
            partial: Vec::new(),
        })
    }

    /// 加密 `json` 从第 `from` 字节起的一段，返回密文和下一段从哪里开始；没有下一段时为 `None`。
    pub(crate) fn seal(
        &mut self,
        json: &[u8],
        from: usize,
    ) -> Result<(Vec<u8>, Option<usize>), Broken> {
        self.seal_some(json, from, SEGMENT_BODY)
    }

    /// 同 [`Channel::seal`]，一段最多 `most` 个字节。
    pub(crate) fn seal_some(
        &mut self,
        json: &[u8],
        from: usize,
        most: usize,
    ) -> Result<(Vec<u8>, Option<usize>), Broken> {
        let rest = json.get(from..).ok_or(Broken)?;
        let body = &rest[..rest.len().min(most)];
        let next = (body.len() < rest.len()).then_some(from + body.len());
        let mut plain = Vec::with_capacity(body.len() + 1);
        plain.push(if next.is_some() { MORE } else { LAST });
        plain.extend_from_slice(body);
        Ok((self.encrypt(&plain)?, next))
    }

    fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, Broken> {
        let mut sealed = vec![0; plain.len() + NOISE_TAG];
        let len = (self.state.write_message(plain, &mut sealed)).map_err(|_| Broken)?;
        sealed.truncate(len);
        Ok(sealed)
    }

    /// 加密文件的一段内容。`plain` 的第一个字节留给标志，后面最多 [`SEGMENT_BODY`] 个字节。
    pub(crate) fn seal_bytes(&mut self, plain: &mut [u8]) -> Result<Vec<u8>, Broken> {
        *plain.first_mut().ok_or(Broken)? = BYTES;
        self.encrypt(plain)
    }

    /// 告诉对方有了开头的多少字节。
    pub(crate) fn seal_have(&mut self, have: u64) -> Result<Vec<u8>, Broken> {
        let mut plain = [HAVE; 9];
        plain[1..].copy_from_slice(&have.to_be_bytes());
        self.encrypt(&plain)
    }

    /// 同 [`Channel::open`]，文件的连接上用：也收内容和进度。它们不能插在一条 JSON 的中间。
    pub(crate) fn open_frame<'a>(
        &mut self,
        sealed: &[u8],
        limit: usize,
        buffer: &'a mut Vec<u8>,
    ) -> Result<Frame<'a>, Broken> {
        if buffer.len() < sealed.len() {
            buffer.resize(sealed.len(), 0);
        }
        let len = self
            .state
            .read_message(sealed, buffer)
            .map_err(|_| Broken)?;
        let plain = &buffer[..len];
        match plain.split_first() {
            Some((&BYTES, body)) if self.partial.is_empty() && !body.is_empty() => {
                Ok(Frame::Bytes(body))
            }
            Some((&HAVE, have)) if self.partial.is_empty() => {
                let have = have.try_into().map_err(|_| Broken)?;
                Ok(Frame::Have(u64::from_be_bytes(have)))
            }
            _ => self.join(plain, limit).map(Frame::Json),
        }
    }

    fn decrypt(&mut self, sealed: &[u8]) -> Result<Vec<u8>, Broken> {
        let mut plain = vec![0; sealed.len()];
        let len = (self.state.read_message(sealed, &mut plain)).map_err(|_| Broken)?;
        plain.truncate(len);
        Ok(plain)
    }

    /// 解密一段。凑齐一条 JSON 时返回它；加起来超过 `limit` 字节时出错。
    pub(crate) fn open(&mut self, sealed: &[u8], limit: usize) -> Result<Option<Vec<u8>>, Broken> {
        let plain = self.decrypt(sealed)?;
        self.join(&plain, limit)
    }

    /// 拼起一段 JSON，`plain` 是解密后的。
    fn join(&mut self, plain: &[u8], limit: usize) -> Result<Option<Vec<u8>>, Broken> {
        let (&flag, body) = plain.split_first().ok_or(Broken)?;
        if self.partial.len() + body.len() > limit {
            return Err(Broken);
        }
        match flag {
            LAST if self.partial.is_empty() => Ok(Some(body.to_vec())),
            LAST => {
                self.partial.extend_from_slice(body);
                Ok(Some(std::mem::take(&mut self.partial)))
            }
            // 空的中间段没有用处，只能用来一直占着连接。
            MORE if !body.is_empty() => {
                self.partial.extend_from_slice(body);
                Ok(None)
            }
            _ => Err(Broken),
        }
    }
}
