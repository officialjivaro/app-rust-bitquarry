//! BitTorrent Message Stream Encryption (MSE/PE) interoperability.
//!
//! This is legacy traffic obfuscation, not authenticated encryption. It can
//! make BitTorrent traffic less obvious to passive classifiers, but it does
//! not provide anonymity and is not a substitute for a VPN.

use std::{
    collections::HashMap,
    io,
    pin::Pin,
    task::{Context, Poll},
};

use anyhow::{Context as _, bail};
use librqbit_core::hash_id::Id20;
use num_bigint::BigUint;
use rand::{TryRng, rngs::SysRng};
use rc4::{KeyInit, Rc4, StreamCipher};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::{
    type_aliases::{BoxAsyncReadVectored, BoxAsyncWrite},
    vectored_traits::AsyncReadVectoredIntoCompat,
};

const DH_BYTES: usize = 96;
const HASH_BYTES: usize = 20;
const VC_BYTES: usize = 8;
const MAX_PADDING: usize = 512;
const MAX_INITIAL_PAYLOAD: usize = 4096;
const RC4_DROP_BYTES: usize = 1024;
const CRYPTO_PLAINTEXT: u32 = 0x01;
const CRYPTO_RC4: u32 = 0x02;
const WRITE_CHUNK: usize = 16 * 1024;
const BITTORRENT_PREFIX: &[u8; 20] = b"\x13BitTorrent protocol";

// The 768-bit Oakley Group 1 prime mandated by the MSE specification.
const DH_PRIME_HEX: &str = concat!(
    "ffffffffffffffffc90fdaa22168c234c4c6628b80dc1cd1",
    "29024e088a67cc74020bbea63b139b22514a08798e3404dd",
    "ef9519b3cd3a431b302b0a6df25f14374fe1356d6d51c24",
    "5e485b576625e7ec6f44c42e9a63a36210000000000090563",
);

/// Controls which BitTorrent peer-wire encryption handshakes are accepted.
#[derive(Debug, Default, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolEncryptionMode {
    /// Only plaintext peer-wire connections are used.
    #[default]
    Disabled,
    /// Try MSE/PE first, then reconnect once in plaintext when needed.
    Prefer,
    /// Require MSE/PE and reject every plaintext connection.
    Require,
}

pub(crate) struct IncomingNegotiated {
    pub reader: BoxAsyncReadVectored,
    pub writer: BoxAsyncWrite,
    pub info_hash: Option<Id20>,
    pub encrypted: bool,
}

pub(crate) struct OutgoingNegotiated {
    pub reader: BoxAsyncReadVectored,
    pub writer: BoxAsyncWrite,
}

fn sha1(parts: &[&[u8]]) -> [u8; HASH_BYTES] {
    let mut digest = Sha1::new();
    for part in parts {
        digest.update(part);
    }
    digest.finalize().into()
}

pub(crate) fn torrent_key(info_hash: &Id20) -> [u8; HASH_BYTES] {
    sha1(&[b"req2", &info_hash.0])
}

fn fixed_width(value: &BigUint) -> anyhow::Result<[u8; DH_BYTES]> {
    let bytes = value.to_bytes_be();
    if bytes.len() > DH_BYTES {
        bail!("MSE Diffie-Hellman value is too large");
    }
    let mut out = [0u8; DH_BYTES];
    out[DH_BYTES - bytes.len()..].copy_from_slice(&bytes);
    Ok(out)
}

fn dh_prime() -> BigUint {
    BigUint::parse_bytes(DH_PRIME_HEX.as_bytes(), 16).expect("the MSE DH prime is valid hex")
}

fn generate_dh() -> anyhow::Result<(BigUint, [u8; DH_BYTES])> {
    let mut secret_bytes = [0u8; HASH_BYTES];
    SysRng
        .try_fill_bytes(&mut secret_bytes)
        .context("operating-system randomness unavailable")?;
    // A zero exponent is invalid. Setting the low bit also avoids a retry loop.
    secret_bytes[HASH_BYTES - 1] |= 1;
    let secret = BigUint::from_bytes_be(&secret_bytes);
    let prime = dh_prime();
    let public = BigUint::from(2u8).modpow(&secret, &prime);
    Ok((secret, fixed_width(&public)?))
}

fn shared_secret(peer_public: &[u8; DH_BYTES], secret: &BigUint) -> anyhow::Result<[u8; DH_BYTES]> {
    let prime = dh_prime();
    let peer = BigUint::from_bytes_be(peer_public);
    if peer < BigUint::from(2u8) || peer > &prime - BigUint::from(2u8) {
        bail!("invalid MSE Diffie-Hellman public value");
    }
    fixed_width(&peer.modpow(secret, &prime))
}

fn derive_key(label: &[u8], shared: &[u8; DH_BYTES], info_hash: &Id20) -> [u8; HASH_BYTES] {
    sha1(&[label, shared, &info_hash.0])
}

fn new_cipher(key: &[u8; HASH_BYTES]) -> Rc4 {
    let mut cipher = Rc4::new_from_slice(key).expect("MSE SHA-1 keys are valid RC4 keys");
    let mut discard = [0u8; RC4_DROP_BYTES];
    cipher.apply_keystream(&mut discard);
    cipher
}

async fn find_marker<R: AsyncRead + Unpin + ?Sized>(
    reader: &mut R,
    marker: &[u8],
) -> anyhow::Result<()> {
    let mut window = Vec::with_capacity(marker.len());
    for _ in 0..MAX_PADDING + marker.len() {
        let byte = reader
            .read_u8()
            .await
            .context("reading MSE synchronization")?;
        if window.len() == marker.len() {
            window.remove(0);
        }
        window.push(byte);
        if window == marker {
            return Ok(());
        }
    }
    bail!("MSE synchronization marker not found within padding limit")
}

async fn read_encrypted<R: AsyncRead + Unpin + ?Sized>(
    reader: &mut R,
    cipher: &mut Rc4,
    output: &mut [u8],
) -> anyhow::Result<()> {
    reader
        .read_exact(output)
        .await
        .context("reading encrypted MSE data")?;
    cipher.apply_keystream(output);
    Ok(())
}

async fn write_encrypted<W: AsyncWrite + Unpin + ?Sized>(
    writer: &mut W,
    cipher: &mut Rc4,
    plaintext: &[u8],
) -> anyhow::Result<()> {
    let mut encrypted = plaintext.to_vec();
    cipher.apply_keystream(&mut encrypted);
    writer
        .write_all(&encrypted)
        .await
        .context("writing encrypted MSE data")
}

pub(crate) async fn negotiate_outgoing(
    mut reader: BoxAsyncReadVectored,
    mut writer: BoxAsyncWrite,
    info_hash: Id20,
) -> anyhow::Result<OutgoingNegotiated> {
    let (secret, public) = generate_dh()?;
    writer
        .write_all(&public)
        .await
        .context("writing MSE public value")?;
    writer.flush().await.context("flushing MSE public value")?;

    let mut peer_public = [0u8; DH_BYTES];
    reader
        .read_exact(&mut peer_public)
        .await
        .context("reading MSE peer public value")?;
    let shared = shared_secret(&peer_public, &secret)?;

    let req1 = sha1(&[b"req1", &shared]);
    let req2 = sha1(&[b"req2", &info_hash.0]);
    let req3 = sha1(&[b"req3", &shared]);
    let mut obfuscated_hash = [0u8; HASH_BYTES];
    for (output, (left, right)) in obfuscated_hash.iter_mut().zip(req2.into_iter().zip(req3)) {
        *output = left ^ right;
    }
    writer
        .write_all(&req1)
        .await
        .context("writing MSE request marker")?;
    writer
        .write_all(&obfuscated_hash)
        .await
        .context("writing MSE obfuscated info hash")?;

    let key_a = derive_key(b"keyA", &shared, &info_hash);
    let key_b = derive_key(b"keyB", &shared, &info_hash);
    let mut encrypt = new_cipher(&key_a);
    let mut request = Vec::with_capacity(VC_BYTES + 10);
    request.extend_from_slice(&[0u8; VC_BYTES]);
    request.extend_from_slice(&CRYPTO_RC4.to_be_bytes());
    request.extend_from_slice(&0u16.to_be_bytes()); // PadC
    request.extend_from_slice(&0u16.to_be_bytes()); // Initial payload
    write_encrypted(&mut writer, &mut encrypt, &request).await?;
    writer.flush().await.context("flushing MSE negotiation")?;

    let mut decrypt = new_cipher(&key_b);
    let mut encrypted_vc = [0u8; VC_BYTES];
    decrypt.apply_keystream(&mut encrypted_vc);
    find_marker(&mut reader, &encrypted_vc).await?;

    let mut response = [0u8; 6];
    read_encrypted(&mut reader, &mut decrypt, &mut response).await?;
    let selected = u32::from_be_bytes(response[..4].try_into().expect("fixed MSE response"));
    if selected != CRYPTO_RC4 {
        bail!("peer selected unsupported MSE crypto mode 0x{selected:08x}");
    }
    let padding_len = usize::from(u16::from_be_bytes(
        response[4..].try_into().expect("fixed MSE response"),
    ));
    if padding_len > MAX_PADDING {
        bail!("peer MSE PadD exceeds {MAX_PADDING} bytes");
    }
    let mut padding = vec![0u8; padding_len];
    read_encrypted(&mut reader, &mut decrypt, &mut padding).await?;

    Ok(OutgoingNegotiated {
        reader: Box::new(CipherRead::new(reader, decrypt).into_vectored_compat()),
        writer: Box::new(CipherWrite::new(writer, encrypt)),
    })
}

pub(crate) async fn negotiate_incoming(
    mut reader: BoxAsyncReadVectored,
    mut writer: BoxAsyncWrite,
    mode: ProtocolEncryptionMode,
    known_hashes: &HashMap<[u8; HASH_BYTES], Id20>,
) -> anyhow::Result<IncomingNegotiated> {
    let mut prefix = [0u8; HASH_BYTES];
    reader
        .read_exact(&mut prefix)
        .await
        .context("reading incoming peer protocol prefix")?;

    if &prefix == BITTORRENT_PREFIX {
        if mode == ProtocolEncryptionMode::Require {
            bail!("plaintext peer rejected because protocol encryption is required");
        }
        return Ok(IncomingNegotiated {
            reader: Box::new(PrefixRead::new(prefix.to_vec(), reader).into_vectored_compat()),
            writer,
            info_hash: None,
            encrypted: false,
        });
    }
    if mode == ProtocolEncryptionMode::Disabled {
        bail!("encrypted peer rejected because protocol encryption is disabled");
    }

    let mut peer_public = [0u8; DH_BYTES];
    peer_public[..HASH_BYTES].copy_from_slice(&prefix);
    reader
        .read_exact(&mut peer_public[HASH_BYTES..])
        .await
        .context("reading incoming MSE public value")?;
    let (secret, public) = generate_dh()?;
    let shared = shared_secret(&peer_public, &secret)?;
    writer
        .write_all(&public)
        .await
        .context("writing MSE public value")?;
    writer.flush().await.context("flushing MSE public value")?;

    let req1 = sha1(&[b"req1", &shared]);
    find_marker(&mut reader, &req1).await?;
    let mut obfuscated_hash = [0u8; HASH_BYTES];
    reader
        .read_exact(&mut obfuscated_hash)
        .await
        .context("reading MSE obfuscated info hash")?;
    let req3 = sha1(&[b"req3", &shared]);
    let mut req2 = [0u8; HASH_BYTES];
    for (output, (left, right)) in req2.iter_mut().zip(obfuscated_hash.into_iter().zip(req3)) {
        *output = left ^ right;
    }
    let info_hash = known_hashes
        .get(&req2)
        .copied()
        .context("MSE request does not match an active torrent")?;

    let key_a = derive_key(b"keyA", &shared, &info_hash);
    let key_b = derive_key(b"keyB", &shared, &info_hash);
    let mut decrypt = new_cipher(&key_a);
    let mut request = [0u8; VC_BYTES + 6];
    read_encrypted(&mut reader, &mut decrypt, &mut request).await?;
    if request[..VC_BYTES] != [0u8; VC_BYTES] {
        bail!("invalid MSE verification constant");
    }
    let provided = u32::from_be_bytes(
        request[VC_BYTES..VC_BYTES + 4]
            .try_into()
            .expect("fixed MSE request"),
    );
    if provided & CRYPTO_RC4 == 0 {
        let offered_plaintext = provided & CRYPTO_PLAINTEXT != 0;
        bail!("peer did not offer RC4 MSE (plaintext offered: {offered_plaintext})");
    }
    let padding_len = usize::from(u16::from_be_bytes(
        request[VC_BYTES + 4..]
            .try_into()
            .expect("fixed MSE request"),
    ));
    if padding_len > MAX_PADDING {
        bail!("peer MSE PadC exceeds {MAX_PADDING} bytes");
    }
    let mut padding = vec![0u8; padding_len];
    read_encrypted(&mut reader, &mut decrypt, &mut padding).await?;
    let mut initial_len = [0u8; 2];
    read_encrypted(&mut reader, &mut decrypt, &mut initial_len).await?;
    let initial_len = usize::from(u16::from_be_bytes(initial_len));
    if initial_len > MAX_INITIAL_PAYLOAD {
        bail!("peer MSE initial payload exceeds {MAX_INITIAL_PAYLOAD} bytes");
    }
    let mut initial_payload = vec![0u8; initial_len];
    read_encrypted(&mut reader, &mut decrypt, &mut initial_payload).await?;

    let mut encrypt = new_cipher(&key_b);
    let mut response = Vec::with_capacity(VC_BYTES + 6);
    response.extend_from_slice(&[0u8; VC_BYTES]);
    response.extend_from_slice(&CRYPTO_RC4.to_be_bytes());
    response.extend_from_slice(&0u16.to_be_bytes()); // PadD
    write_encrypted(&mut writer, &mut encrypt, &response).await?;
    writer.flush().await.context("flushing MSE response")?;

    let decrypted = CipherRead::new(reader, decrypt);
    Ok(IncomingNegotiated {
        reader: Box::new(PrefixRead::new(initial_payload, decrypted).into_vectored_compat()),
        writer: Box::new(CipherWrite::new(writer, encrypt)),
        info_hash: Some(info_hash),
        encrypted: true,
    })
}

struct PrefixRead<R> {
    prefix: Vec<u8>,
    offset: usize,
    inner: R,
}

impl<R> PrefixRead<R> {
    fn new(prefix: Vec<u8>, inner: R) -> Self {
        Self {
            prefix,
            offset: 0,
            inner,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for PrefixRead<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.offset < self.prefix.len() && buf.remaining() > 0 {
            let count = (self.prefix.len() - self.offset).min(buf.remaining());
            let end = self.offset + count;
            buf.put_slice(&self.prefix[self.offset..end]);
            self.offset = end;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

struct CipherRead<R> {
    inner: R,
    cipher: Rc4,
}

impl<R> CipherRead<R> {
    fn new(inner: R, cipher: Rc4) -> Self {
        Self { inner, cipher }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for CipherRead<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let start = buf.filled().len();
        match Pin::new(&mut self.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                self.cipher.apply_keystream(&mut buf.filled_mut()[start..]);
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

struct CipherWrite<W> {
    inner: W,
    cipher: Rc4,
    pending: Vec<u8>,
    pending_offset: usize,
    pending_plain_len: usize,
}

impl<W> CipherWrite<W> {
    fn new(inner: W, cipher: Rc4) -> Self {
        Self {
            inner,
            cipher,
            pending: Vec::new(),
            pending_offset: 0,
            pending_plain_len: 0,
        }
    }

    fn clear_pending(&mut self) {
        self.pending.clear();
        self.pending_offset = 0;
        self.pending_plain_len = 0;
    }
}

impl<W: AsyncWrite + Unpin> CipherWrite<W> {
    fn poll_drain_pending(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.pending_offset < self.pending.len() {
            match Pin::new(&mut self.inner).poll_write(cx, &self.pending[self.pending_offset..]) {
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "failed to write encrypted peer data",
                    )));
                }
                Poll::Ready(Ok(written)) => self.pending_offset += written,
                Poll::Ready(Err(error)) => return Poll::Ready(Err(error)),
                Poll::Pending => return Poll::Pending,
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for CipherWrite<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.pending.is_empty() {
            let count = buf.len().min(WRITE_CHUNK);
            if count == 0 {
                return Poll::Ready(Ok(0));
            }
            self.pending.extend_from_slice(&buf[..count]);
            let this = &mut *self;
            this.cipher.apply_keystream(&mut this.pending);
            self.pending_plain_len = count;
        }

        match self.poll_drain_pending(cx) {
            Poll::Ready(Ok(())) => {
                let written = self.pending_plain_len;
                self.clear_pending();
                Poll::Ready(Ok(written))
            }
            other => other.map_ok(|()| 0),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.poll_drain_pending(cx) {
            Poll::Ready(Ok(())) => {
                self.clear_pending();
                Pin::new(&mut self.inner).poll_flush(cx)
            }
            other => other,
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.poll_drain_pending(cx) {
            Poll::Ready(Ok(())) => {
                self.clear_pending();
                Pin::new(&mut self.inner).poll_shutdown(cx)
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use librqbit_core::hash_id::Id20;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use crate::vectored_traits::AsyncReadVectoredIntoCompat;

    use super::{
        DH_BYTES, ProtocolEncryptionMode, find_marker, negotiate_incoming, negotiate_outgoing,
        sha1, shared_secret,
    };
    use num_bigint::BigUint;

    fn split_duplex(
        stream: tokio::io::DuplexStream,
    ) -> (
        crate::type_aliases::BoxAsyncReadVectored,
        crate::type_aliases::BoxAsyncWrite,
    ) {
        let (read, write) = tokio::io::split(stream);
        (Box::new(read.into_vectored_compat()), Box::new(write))
    }

    #[tokio::test]
    async fn encrypted_streams_interoperate_bidirectionally() {
        let info_hash = Id20::new([0x42; 20]);
        let mut known = HashMap::new();
        known.insert(sha1(&[b"req2", &info_hash.0]), info_hash);
        let (initiator_stream, responder_stream) = tokio::io::duplex(64 * 1024);
        let (initiator_read, initiator_write) = split_duplex(initiator_stream);
        let (responder_read, responder_write) = split_duplex(responder_stream);

        let responder = tokio::spawn(async move {
            negotiate_incoming(
                responder_read,
                responder_write,
                ProtocolEncryptionMode::Require,
                &known,
            )
            .await
            .unwrap()
        });
        let mut initiator = negotiate_outgoing(initiator_read, initiator_write, info_hash)
            .await
            .unwrap();
        let mut responder = responder.await.unwrap();

        assert!(responder.encrypted);
        assert_eq!(responder.info_hash, Some(info_hash));
        initiator.writer.write_all(b"from initiator").await.unwrap();
        let mut received = [0u8; 14];
        responder.reader.read_exact(&mut received).await.unwrap();
        assert_eq!(&received, b"from initiator");

        responder.writer.write_all(b"from responder").await.unwrap();
        let mut received = [0u8; 14];
        initiator.reader.read_exact(&mut received).await.unwrap();
        assert_eq!(&received, b"from responder");
    }

    #[tokio::test]
    async fn plaintext_is_replayed_in_prefer_mode_and_rejected_in_require_mode() {
        for (mode, should_succeed) in [
            (ProtocolEncryptionMode::Prefer, true),
            (ProtocolEncryptionMode::Require, false),
        ] {
            let (client, server) = tokio::io::duplex(1024);
            let (server_read, server_write) = split_duplex(server);
            let task = tokio::spawn(async move {
                negotiate_incoming(server_read, server_write, mode, &HashMap::new()).await
            });
            let (_client_read, mut client_write) = tokio::io::split(client);
            client_write
                .write_all(b"\x13BitTorrent protocolremaining")
                .await
                .unwrap();
            drop(client_write);
            let result = task.await.unwrap();
            if should_succeed {
                let mut negotiated = result.unwrap();
                let mut all = [0u8; 29];
                negotiated.reader.read_exact(&mut all).await.unwrap();
                assert_eq!(&all, b"\x13BitTorrent protocolremaining");
                assert!(!negotiated.encrypted);
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn invalid_diffie_hellman_public_values_are_rejected() {
        assert!(shared_secret(&[0u8; DH_BYTES], &BigUint::from(3u8)).is_err());
        let mut one = [0u8; DH_BYTES];
        one[DH_BYTES - 1] = 1;
        assert!(shared_secret(&one, &BigUint::from(3u8)).is_err());
    }

    #[tokio::test]
    async fn synchronization_scan_stops_at_the_padding_limit() {
        let (mut sender, mut receiver) = tokio::io::duplex(1024);
        let send = tokio::spawn(async move {
            sender.write_all(&vec![0u8; 512 + 20]).await.unwrap();
        });
        let error = find_marker(&mut receiver, &[0xff; 20])
            .await
            .expect_err("oversized padding must be rejected");
        assert!(error.to_string().contains("padding limit"));
        send.await.unwrap();
    }

    #[tokio::test]
    async fn unknown_torrent_is_rejected_without_completing_encryption() {
        let info_hash = Id20::new([0x24; 20]);
        let (initiator_stream, responder_stream) = tokio::io::duplex(64 * 1024);
        let (initiator_read, initiator_write) = split_duplex(initiator_stream);
        let (responder_read, responder_write) = split_duplex(responder_stream);
        let responder = tokio::spawn(async move {
            negotiate_incoming(
                responder_read,
                responder_write,
                ProtocolEncryptionMode::Require,
                &HashMap::new(),
            )
            .await
        });

        let outgoing = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            negotiate_outgoing(initiator_read, initiator_write, info_hash),
        )
        .await
        .expect("outgoing negotiation hung");
        assert!(outgoing.is_err());
        assert!(responder.await.unwrap().is_err());
    }
}
