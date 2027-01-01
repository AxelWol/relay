use async_trait::async_trait;
use std::sync::Mutex;

/// Where a device keeps its state between starts. The data contains keys, so implementations
/// must encrypt it or rely on storage that only this user can read.
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
pub trait Storage: Send + Sync {
    async fn load(&self) -> Result<Option<Vec<u8>>, String>;
    async fn save(&self, data: &[u8]) -> Result<(), String>;
    async fn clear(&self) -> Result<(), String>;
}

/// Forgets everything when the program ends. For tests and for "do not remember me".
#[derive(Default)]
pub struct MemoryStorage(Mutex<Option<Vec<u8>>>);

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl Storage for MemoryStorage {
    async fn load(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
    async fn save(&self, data: &[u8]) -> Result<(), String> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.to_vec());
        Ok(())
    }
    async fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
}

/// One file, encrypted with a key that the caller keeps in the keychain of the operating system.
#[cfg(not(target_arch = "wasm32"))]
pub struct FileStorage {
    pub path: std::path::PathBuf,
    pub key: relay_crypto::Key,
}
#[cfg(not(target_arch = "wasm32"))]
impl FileStorage {
    /// Whether this key opens what such a file contains.
    pub fn fits(key: &relay_crypto::Key, sealed: &[u8]) -> bool {
        relay_crypto::primitives::open(key, &[b"client state"], sealed).is_ok()
    }
}
#[cfg(not(target_arch = "wasm32"))]
#[async_trait]
impl Storage for FileStorage {
    async fn load(&self) -> Result<Option<Vec<u8>>, String> {
        match tokio::fs::read(&self.path).await {
            Ok(b) => relay_crypto::primitives::open(&self.key, &[b"client state"], &b).map(|z| Some(z.to_vec())).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    async fn save(&self, data: &[u8]) -> Result<(), String> {
        let sealed = relay_crypto::primitives::seal(&self.key, &[b"client state"], data);
        // Replace in one step: losing power must not cost anybody their keys.
        let tmp = self.path.with_extension("new");
        let go = async {
            if let Some(d) = self.path.parent() {
                tokio::fs::create_dir_all(d).await?;
            }
            tokio::fs::write(&tmp, sealed).await?;
            tokio::fs::rename(&tmp, &self.path).await
        };
        go.await.map_err(|e: std::io::Error| e.to_string())
    }
    async fn clear(&self) -> Result<(), String> {
        match tokio::fs::remove_file(&self.path).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}
