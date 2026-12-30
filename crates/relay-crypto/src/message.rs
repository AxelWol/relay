//! Sealing what people write.

use crate::{CryptoError, Key, Result, group::Device, identity::verify_certificate, primitives::{open, seal}, suite::Suite};
use relay_proto::{B64, ChannelId, Content, DeviceCertificate, EncryptedPayload, EpochLinkPayload, EventId};
use serde::{Deserialize, Serialize};

/// Ciphertext length reveals only which multiple of this a message fits into.
const PAD: usize = 256;

#[derive(Serialize, Deserialize)]
struct Envelope {
    /// The content exactly as signed.
    content: String,
    certificate: DeviceCertificate,
    signature: B64,
}

fn context(channel: ChannelId, epoch: u64, id: EventId) -> [Vec<u8>; 4] {
    [b"message".to_vec(), channel.0.as_bytes().to_vec(), epoch.to_be_bytes().to_vec(), id.0.as_bytes().to_vec()]
}

/// Signs with the device key, then encrypts signature and content together, so the server cannot
/// see who signed what.
pub fn seal_content(device: &Device, epoch_key: &Key, channel: ChannelId, epoch: u64, id: EventId, content: &Content) -> Result<EncryptedPayload> {
    let content = serde_json::to_string(content).map_err(|_| CryptoError::Malformed("content"))?;
    let ctx = context(channel, epoch, id);
    let ctx: Vec<&[u8]> = ctx.iter().map(Vec::as_slice).collect();
    let mut tbs = ctx.clone();
    tbs.push(content.as_bytes());
    let signature = device.sign("message", &tbs)?.into();
    let env = Envelope { content, certificate: device.certificate.clone(), signature };
    let mut plain = serde_json::to_vec(&env).map_err(|_| CryptoError::Malformed("content"))?;
    // JSON ignores trailing spaces, so they serve as padding.
    plain.resize(plain.len().next_multiple_of(PAD), b' ');
    Ok(EncryptedPayload { epoch, ciphertext: seal(epoch_key, &ctx, &plain).into() })
}

/// Decrypts and checks the signature. Returns the certificate so that the caller can compare the
/// identity with the one it knows for this person.
pub fn open_content(suite: Suite, epoch_key: &Key, channel: ChannelId, id: EventId, p: &EncryptedPayload) -> Result<(Content, DeviceCertificate)> {
    let ctx = context(channel, p.epoch, id);
    let ctx: Vec<&[u8]> = ctx.iter().map(Vec::as_slice).collect();
    let plain = open(epoch_key, &ctx, &p.ciphertext.0)?;
    let env: Envelope = serde_json::from_slice(&plain).map_err(|_| CryptoError::Malformed("envelope"))?;
    verify_certificate(suite, &env.certificate)?;
    let mut tbs = ctx.clone();
    tbs.push(env.content.as_bytes());
    suite.verify("message", &tbs, &env.certificate.device_key.0, &env.signature.0)?;
    let content: Content = serde_json::from_str(&env.content).map_err(|_| CryptoError::Malformed("content"))?;
    content.validate().map_err(CryptoError::Malformed)?;
    Ok((content, env.certificate))
}

/// Lets everyone who has the key of `epoch` read `epoch - 1` as well.
pub fn seal_link(channel: ChannelId, epoch: u64, key: &Key, previous: &Key) -> B64 {
    seal(key, &[b"link", channel.0.as_bytes(), &epoch.to_be_bytes()], previous.as_bytes()).into()
}
pub fn open_link(channel: ChannelId, key: &Key, link: &EpochLinkPayload) -> Result<Key> {
    Key::from_slice(&open(key, &[b"link", channel.0.as_bytes(), &link.epoch.to_be_bytes()], &link.sealed.0)?)
}
