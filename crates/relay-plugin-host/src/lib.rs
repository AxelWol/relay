//! Runs plugins.
//!
//! A plugin is one WebAssembly file. It cannot reach files, the network, the clock or other
//! plugins: the host offers it no functions at all. It receives JSON and answers with a list of
//! requested actions, which the server checks before it carries them out.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

pub const MAX_MODULE: usize = 4 * 1024 * 1024;
const MAX_MEMORY: usize = 16 * 1024 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;
const MAX_ACTIONS: usize = 10;
/// Roughly a tenth of a second of work.
const FUEL: u64 = 50_000_000;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("not a valid plugin: {0}")]
    Invalid(String),
    #[error("the plugin failed: {0}")]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    /// Slash commands the plugin answers, without the slash.
    #[serde(default)]
    pub commands: Vec<Command>,
    /// Also receive ordinary messages of open channels. Administrators see this before enabling.
    #[serde(default)]
    pub reads_messages: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    pub help: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Input {
    Command { command: String, args: String, channel: String, user: String, state: Map<String, Value> },
    Message { body: String, channel: String, user: String, state: Map<String, Value> },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Post in the channel the event came from. There is no way to name another channel.
    Post { body: String },
    /// Remember something. `null` forgets it.
    Set { key: String, value: Value },
}

pub struct Plugin {
    pub manifest: Manifest,
    engine: Engine,
    module: Module,
}

impl Plugin {
    pub fn load(wasm: &[u8]) -> Result<Self, PluginError> {
        let invalid = |m: String| PluginError::Invalid(m);
        if wasm.len() > MAX_MODULE {
            return Err(invalid("the file is too large".into()));
        }
        let mut config = Config::default();
        config.consume_fuel(true).set_max_recursion_depth(256).allow_start_fn(false);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|e| invalid(e.to_string()))?;
        if let Some(i) = module.imports().next() {
            return Err(invalid(format!("it asks for '{}.{}', but plugins cannot use outside functions", i.module(), i.name())));
        }
        let mut p = Self { manifest: Manifest { name: String::new(), version: String::new(), description: String::new(), commands: vec![], reads_messages: false }, engine, module };
        p.manifest = serde_json::from_slice(&p.call("relay_manifest", None)?).map_err(|e| invalid(e.to_string()))?;
        let simple = |s: &str| (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !simple(&p.manifest.name) || !p.manifest.commands.iter().all(|c| simple(&c.name) && c.help.len() <= 200) || p.manifest.description.len() > 500 {
            return Err(invalid("name or commands are not acceptable".into()));
        }
        Ok(p)
    }

    pub fn handle(&self, input: &Input) -> Result<Vec<Action>, PluginError> {
        let bytes = serde_json::to_vec(input).map_err(|e| PluginError::Failed(e.to_string()))?;
        let out = self.call("relay_handle", Some(&bytes))?;
        let actions: Vec<Action> = serde_json::from_slice(&out).map_err(|e| PluginError::Failed(e.to_string()))?;
        if actions.len() > MAX_ACTIONS {
            return Err(PluginError::Failed("it asked for too many actions at once".into()));
        }
        Ok(actions)
    }

    /// Every call gets a fresh instance, so nothing leaks from one conversation to the next.
    fn call(&self, function: &str, input: Option<&[u8]>) -> Result<Vec<u8>, PluginError> {
        let failed = |e: String| PluginError::Failed(e);
        let limits: StoreLimits = StoreLimitsBuilder::new().memory_size(MAX_MEMORY).instances(1).memories(1).tables(4).table_elements(20_000).trap_on_grow_failure(true).build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|l| l);
        store.set_fuel(FUEL).map_err(|e| failed(e.to_string()))?;
        let instance = Linker::<StoreLimits>::new(&self.engine).instantiate_and_start(&mut store, &self.module).map_err(|e| failed(e.to_string()))?;
        let memory = instance.get_memory(&store, "memory").ok_or_else(|| failed("no memory".into()))?;
        let packed: u64 = match input {
            None => instance.get_typed_func::<(), u64>(&store, function).and_then(|f| f.call(&mut store, ())),
            Some(bytes) => {
                let len = u32::try_from(bytes.len()).map_err(|_| failed("the input is too large".into()))?;
                let ptr = instance.get_typed_func::<u32, u32>(&store, "relay_alloc").and_then(|f| f.call(&mut store, len)).map_err(|e| failed(e.to_string()))?;
                memory.write(&mut store, ptr as usize, bytes).map_err(|e| failed(e.to_string()))?;
                instance.get_typed_func::<(u32, u32), u64>(&store, function).and_then(|f| f.call(&mut store, (ptr, len)))
            }
        }.map_err(|e| failed(e.to_string()))?;
        let (ptr, len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        if len > MAX_OUTPUT {
            return Err(failed("the answer is too large".into()));
        }
        let mut out = vec![0; len];
        memory.read(&store, ptr, &mut out).map_err(|e| failed(e.to_string()))?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{\"name\":\"t\",\"version\":\"1\",\"description\":\"\"}"#;
    fn module(handle: &str, extra: &str) -> Vec<u8> {
        let len = MANIFEST.replace('\\', "").len();
        wat::parse_str(format!(r#"(module {extra} (memory (export "memory") 1) (data (i32.const 8) "{MANIFEST}") (data (i32.const 500) "[]")
            (func (export "relay_manifest") (result i64) (i64.or (i64.shl (i64.const 8) (i64.const 32)) (i64.const {len})))
            (func (export "relay_alloc") (param i32) (result i32) (i32.const 1024))
            (func (export "relay_handle") (param i32 i32) (result i64) {handle}))"#)).unwrap()
    }
    fn run(handle: &str) -> Result<Vec<Action>, PluginError> {
        Plugin::load(&module(handle, "")).unwrap().handle(&Input::Message { body: "x".into(), channel: "c".into(), user: "u".into(), state: Map::new() })
    }

    #[test]
    fn well_behaved_plugin_runs() {
        assert_eq!(run("(i64.or (i64.shl (i64.const 500) (i64.const 32)) (i64.const 2))").unwrap(), vec![]);
    }
    #[test]
    fn misbehaving_plugins_are_stopped() {
        for bad in [
            "(loop (br 0)) (i64.const 0)",                             // never ends
            "(drop (memory.grow (i32.const 60000))) (i64.const 0)",    // wants all memory
            "(unreachable)",
            "(i64.const -1)",                                          // answer outside its memory
            "(i64.or (i64.shl (i64.const 8) (i64.const 32)) (i64.const 5))", // broken JSON
        ] {
            assert!(run(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn plugins_cannot_ask_for_outside_functions() {
        let m = module("(i64.const 0)", r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32)))"#);
        assert!(matches!(Plugin::load(&m), Err(PluginError::Invalid(m)) if m.contains("fd_write")));
        assert!(Plugin::load(b"not wasm").is_err());
    }
}
