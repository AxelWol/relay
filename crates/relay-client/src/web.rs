//! Storage in browsers: IndexedDB, encrypted with a key that scripts can use but never read out.

use crate::Storage;
use async_trait::async_trait;
use js_sys::Uint8Array;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen(inline_js = r#"
const open = () => new Promise((ok, no) => {
  const r = indexedDB.open('relay', 1);
  r.onupgradeneeded = () => r.result.createObjectStore('kv');
  r.onsuccess = () => ok(r.result);
  r.onerror = () => no(r.error);
});
const run = async (mode, f) => {
  const db = await open();
  try {
    return await new Promise((ok, no) => {
      const t = db.transaction('kv', mode, { durability: 'strict' });
      const r = f(t.objectStore('kv'));
      t.oncomplete = () => ok(r.result);
      t.onerror = t.onabort = () => no(t.error);
    });
  } finally { db.close(); }
};
export async function relay_load(name) {
  const [key, data] = [await run('readonly', s => s.get('key')), await run('readonly', s => s.get(name))];
  if (!key || !data) return undefined;
  return new Uint8Array(await crypto.subtle.decrypt({ name: 'AES-GCM', iv: data.iv }, key, data.body));
}
export async function relay_save(name, bytes) {
  let key = await run('readonly', s => s.get('key'));
  if (!key) {
    key = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
    await run('readwrite', s => s.put(key, 'key'));
    // Ask the browser not to clear this under disk pressure.
    navigator.storage?.persist?.().catch(() => {});
  }
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const body = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, bytes);
  await run('readwrite', s => s.put({ iv, body }, name));
}
export async function relay_clear() {
  await run('readwrite', s => s.clear());
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn relay_load(name: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn relay_save(name: &str, bytes: Uint8Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn relay_clear() -> Result<JsValue, JsValue>;
}

pub struct WebStorage;

fn text(e: JsValue) -> String {
    js_sys::Error::from(e).message().into()
}

#[async_trait(?Send)]
impl Storage for WebStorage {
    async fn load(&self) -> Result<Option<Vec<u8>>, String> {
        let v = relay_load("state").await.map_err(text)?;
        Ok((!v.is_undefined()).then(|| Uint8Array::new(&v).to_vec()))
    }
    async fn save(&self, data: &[u8]) -> Result<(), String> {
        relay_save("state", Uint8Array::from(data)).await.map(|_| ()).map_err(text)
    }
    async fn clear(&self) -> Result<(), String> {
        relay_clear().await.map(|_| ()).map_err(text)
    }
}
