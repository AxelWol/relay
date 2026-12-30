// Passkeys do more than sign in here: their PRF output opens the account key, so the server
// never gets anything that could.

const b64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const url = (b: Uint8Array) => b64(b).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
export const bytes = (s: string) => Uint8Array.from(atob(s.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));

const no = (code: string) => ({ code, message: '' });
const prf = (c: PublicKeyCredential | null): Uint8Array | undefined => {
  const r = c?.getClientExtensionResults() as { prf?: { results?: { first?: BufferSource } } } | undefined;
  const f = r?.prf?.results?.first;
  return f ? (ArrayBuffer.isView(f) ? new Uint8Array(f.buffer, f.byteOffset, f.byteLength).slice() : new Uint8Array(f)) : undefined;
};
async function ask(p: Promise<Credential | null>) {
  try {
    return await p as PublicKeyCredential | null;
  } catch (e) {
    throw no((e as DOMException).name === 'NotSupportedError' ? 'passkey_unsupported' : 'passkey_cancelled');
  }
}
export const supported = () => typeof PublicKeyCredential !== 'undefined';

async function evaluate(allow: { id: string; salt: Uint8Array<ArrayBuffer> }[]) {
  // The server does not check this answer: opening the account key is the proof.
  const c = await ask(navigator.credentials.get({ publicKey: {
    challenge: crypto.getRandomValues(new Uint8Array(32)), userVerification: 'required', timeout: 120_000,
    allowCredentials: allow.map((a) => ({ type: 'public-key', id: bytes(a.id) })),
    extensions: { prf: { evalByCredential: Object.fromEntries(allow.map((a) => [a.id, { first: a.salt }])) } } as AuthenticationExtensionsClientInputs,
  } }));
  const out = prf(c);
  if (!out) throw no('passkey_unsupported');
  return out;
}

export async function create(user: string, name: string) {
  const salt = crypto.getRandomValues(new Uint8Array(32));
  const c = await ask(navigator.credentials.create({ publicKey: {
    challenge: crypto.getRandomValues(new Uint8Array(32)), rp: { name: 'Relay' },
    user: { id: crypto.getRandomValues(new Uint8Array(32)), name: user, displayName: name },
    pubKeyCredParams: [{ type: 'public-key', alg: -7 }, { type: 'public-key', alg: -35 }, { type: 'public-key', alg: -257 }],
    authenticatorSelection: { residentKey: 'preferred', userVerification: 'required' }, timeout: 120_000,
    extensions: { prf: { eval: { first: salt } } } as AuthenticationExtensionsClientInputs,
  } }));
  if (!c) throw no('passkey_cancelled');
  const id = url(new Uint8Array(c.rawId));
  // Many authenticators only answer when the key is used, not when it is created.
  return { id, salt, prf: prf(c) ?? await evaluate([{ id, salt }]) };
}
export const use = (methods: { label: string; salt: string }[]) => evaluate(methods.map((m) => ({ id: m.label, salt: bytes(m.salt) })));
