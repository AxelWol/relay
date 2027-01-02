// Keys and encryption live in this worker, away from everything that draws the page. It also keeps
// the page responsive during the deliberately slow password check.
import init, * as core from './wasm/relay.js';

export interface Request { id: number; fn: string; args: unknown[] }
export interface Failure { code: string; message: string }
export type Reply =
  | { id: number; value: unknown } | { id: number; error: Failure }
  | { event: 'changed' | 'signed_out' } | { event: 'online'; online: boolean };

const ready = init();
let client: core.RelayClient | undefined;
const send = (r: Reply) => postMessage(r);
const failure = (e: unknown): Failure => {
  const x = e as { code?: unknown; message?: unknown };
  return { code: typeof x?.code === 'string' ? x.code : 'unknown', message: typeof x?.message === 'string' ? x.message : String(e) };
};
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

async function follow(c: core.RelayClient) {
  let pause = 1000;
  let online = true;
  const tell = (now: boolean) => { if (now !== online) { online = now; send({ event: 'online', online }); } };
  while (client === c) {
    try {
      const changed = await c.poll(25);
      tell(true);
      pause = 1000;
      if (changed) send({ event: 'changed' });
    } catch (e) {
      if (client !== c || failure(e).code === 'moved') return;
      if (failure(e).code === 'unauthorized') {
        client = undefined;
        await c.logout().catch(() => {});
        send({ event: 'signed_out' });
        return;
      }
      tell(false);
      await sleep(pause);
      pause = Math.min(pause * 2, 30_000);
    }
  }
}
function start(c: core.RelayClient | undefined) {
  client = c;
  if (c) void follow(c);
  return !!c;
}

type Fn = (...a: unknown[]) => unknown;
const special: Record<string, Fn> = {
  resume: async () => start(await core.RelayClient.resume()),
  login: async (...a) => start(await core.RelayClient.login(...(a as Parameters<typeof core.RelayClient.login>))),
  register: async (...a) => {
    const [c, code] = await core.RelayClient.register(...(a as Parameters<typeof core.RelayClient.register>)) as [core.RelayClient, string];
    start(c);
    return code;
  },
  reset_account: async (...a) => {
    const [c, code] = await core.RelayClient.reset_account(...(a as Parameters<typeof core.RelayClient.reset_account>)) as [core.RelayClient, string];
    start(c);
    return code;
  },
  new_identity: async (...a) => {
    if (!client) throw { code: 'unauthorized', message: 'not signed in' };
    const [c, code] = await client.new_identity(...(a as Parameters<core.RelayClient['new_identity']>)) as [core.RelayClient, string];
    start(c);
    return code;
  },
  logout: async () => { const c = client; client = undefined; await c?.logout(); },
  erase_account: async (...a) => { const c = client; await c?.erase_account(...(a as [string, unknown])); client = undefined; },
  server_info: (b) => core.server_info(b as string),
  can_clean: (d) => core.can_clean(d as Uint8Array),
  make_lock: (c) => core.make_lock(c as string),
  check_lock: (k, c) => core.check_lock(k as string, c as string),
  lock_pause: (n) => core.lock_pause(n as number),
  read_key_file: (x, p) => core.read_key_file(x as string, p as string | undefined),
  request_password_code: (b, u) => core.request_password_code(b as string, u as string),
  sign_in_methods: (b, u) => core.sign_in_methods(b as string, u as string),
};

addEventListener('message', async (m: MessageEvent<Request>) => {
  const { id, fn, args } = m.data;
  try {
    await ready;
    const own = special[fn];
    if (own) return send({ id, value: await own(...args) });
    if (!client) throw { code: 'unauthorized', message: 'not signed in' };
    const f = (client as unknown as Record<string, Fn>)[fn];
    if (typeof f !== 'function') throw { code: 'unknown', message: fn };
    send({ id, value: await f.apply(client, args) });
  } catch (e) {
    send({ id, error: failure(e) });
  }
});
