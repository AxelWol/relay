//! Sealing what people write.

use crate::{CryptoError, Key, Result, group::Device, identity::verify_certificate, primitives::{open, seal}, suite::Suite};
use relay_proto::{B64, ChannelId, Content, Deletion, DeviceCertificate, EncryptedPayload, EpochLinkPayload, EventId, Log};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Ciphertext length reveals only which multiple of this a message fits into.
const PAD: usize = 256;

#[derive(Serialize, Deserialize)]
struct Envelope {
    /// The content exactly as signed.
    content: String,
    certificate: DeviceCertificate,
    signature: B64,
}

fn context(purpose: &str, channel: ChannelId, epoch: u64, id: EventId) -> [Vec<u8>; 4] {
    [purpose.as_bytes().to_vec(), channel.0.as_bytes().to_vec(), epoch.to_be_bytes().to_vec(), id.0.as_bytes().to_vec()]
}

/// The content with `log` as one more field. Clients that do not know it read the message as before.
#[derive(Serialize)]
struct Signed<'a> {
    #[serde(flatten)]
    content: &'a Content,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<&'a Log>,
}
#[derive(Deserialize)]
struct Extra {
    #[serde(default)]
    log: Option<Log>,
}
/// A message that somebody in the channel really wrote.
#[derive(Debug, Clone)]
pub struct Opened {
    pub content: Content,
    /// Missing in messages of older clients.
    pub log: Option<Log>,
    pub by: DeviceCertificate,
}

/// Signs with the device key, then encrypts signature and content together, so the server cannot
/// see who signed what.
pub fn seal_content(device: &Device, epoch_key: &Key, channel: ChannelId, epoch: u64, id: EventId, content: &Content, log: Option<&Log>) -> Result<EncryptedPayload> {
    seal_signed(device, "message", epoch_key, channel, epoch, id, &Signed { content, log })
}
/// Proves who deleted a message.
pub fn seal_deletion(device: &Device, epoch_key: &Key, channel: ChannelId, epoch: u64, d: &Deletion) -> Result<EncryptedPayload> {
    seal_signed(device, "deletion", epoch_key, channel, epoch, d.target, d)
}
fn seal_signed(device: &Device, purpose: &str, epoch_key: &Key, channel: ChannelId, epoch: u64, id: EventId, content: &impl Serialize) -> Result<EncryptedPayload> {
    let content = serde_json::to_string(content).map_err(|_| CryptoError::Malformed("content"))?;
    let ctx = context(purpose, channel, epoch, id);
    let ctx: Vec<&[u8]> = ctx.iter().map(Vec::as_slice).collect();
    let mut tbs = ctx.clone();
    tbs.push(content.as_bytes());
    let signature = device.sign(purpose, &tbs)?.into();
    let env = Envelope { content, certificate: device.certificate.clone(), signature };
    let mut plain = serde_json::to_vec(&env).map_err(|_| CryptoError::Malformed("content"))?;
    // JSON ignores trailing spaces, so they serve as padding.
    plain.resize(plain.len().next_multiple_of(PAD), b' ');
    Ok(EncryptedPayload { epoch, ciphertext: seal(epoch_key, &ctx, &plain).into() })
}

/// Decrypts and checks the signature. Returns the certificate so that the caller can compare the
/// identity with the one it knows for this person.
pub fn open_content(suite: Suite, epoch_key: &Key, channel: ChannelId, id: EventId, p: &EncryptedPayload) -> Result<Opened> {
    let (text, by) = open_signed(suite, "message", epoch_key, channel, id, p)?;
    let (content, extra): (Content, Extra) = (parse(&text)?, parse(&text)?);
    content.validate().map_err(CryptoError::Malformed)?;
    Ok(Opened { content, log: extra.log, by })
}
/// Who deleted `target`, and what they say about it.
pub fn open_deletion(suite: Suite, epoch_key: &Key, channel: ChannelId, target: EventId, p: &EncryptedPayload) -> Result<(Deletion, DeviceCertificate)> {
    let (text, by) = open_signed(suite, "deletion", epoch_key, channel, target, p)?;
    let d: Deletion = parse(&text)?;
    if d.target != target { return Err(CryptoError::Malformed("deletion")); }
    Ok((d, by))
}
fn parse<T: DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|_| CryptoError::Malformed("content"))
}
fn open_signed(suite: Suite, purpose: &str, epoch_key: &Key, channel: ChannelId, id: EventId, p: &EncryptedPayload) -> Result<(String, DeviceCertificate)> {
    let ctx = context(purpose, channel, p.epoch, id);
    let ctx: Vec<&[u8]> = ctx.iter().map(Vec::as_slice).collect();
    let plain = open(epoch_key, &ctx, &p.ciphertext.0)?;
    let env: Envelope = serde_json::from_slice(&plain).map_err(|_| CryptoError::Malformed("envelope"))?;
    verify_certificate(suite, &env.certificate)?;
    let mut tbs = ctx.clone();
    tbs.push(env.content.as_bytes());
    suite.verify(purpose, &tbs, &env.certificate.device_key.0, &env.signature.0)?;
    Ok((env.content, env.certificate))
}

/// Lets everyone who has the key of `epoch` read `epoch - 1` as well.
pub fn seal_link(channel: ChannelId, epoch: u64, key: &Key, previous: &Key) -> B64 {
    seal(key, &[b"link", channel.0.as_bytes(), &epoch.to_be_bytes()], previous.as_bytes()).into()
}
pub fn open_link(channel: ChannelId, key: &Key, link: &EpochLinkPayload) -> Result<Key> {
    Key::from_slice(&open(key, &[b"link", channel.0.as_bytes(), &link.epoch.to_be_bytes()], &link.sealed.0)?)
}
