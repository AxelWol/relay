use crate::Shared;
use relay_plugin_host::{Action, Input, Plugin};
use relay_proto::*;
use relay_store::Store;
use serde_json::Value;
use std::{collections::HashMap, sync::{Arc, Mutex, RwLock}};

#[derive(Default)]
pub struct Plugins(RwLock<Arc<Vec<Arc<Loaded>>>>);

pub struct Loaded {
    plugin: Plugin,
    /// One call at a time, so that two votes at the same moment both count.
    turn: tokio::sync::Mutex<()>,
    /// Who waits for their turn, and how often.
    queue: Arc<Queue>,
}
/// So many calls may wait for one plugin: of one person, and of everybody together.
const WAITING: (usize, usize) = (10, 100);
#[derive(Default)]
struct Queue(Mutex<HashMap<String, usize>>);
/// A place in the queue. It becomes free when this goes away, whatever happens to the call.
struct Place(Arc<Queue>, String);
impl Queue {
    fn place(self: &Arc<Self>, user: &str) -> Option<Place> {
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if w.values().sum::<usize>() >= WAITING.1 || w.get(user).is_some_and(|n| *n >= WAITING.0) { return None; }
        *w.entry(user.to_owned()).or_default() += 1;
        Some(Place(self.clone(), user.to_owned()))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let mut w = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = w.get_mut(&self.1) { *n -= 1; }
        w.retain(|_, n| *n > 0);
    }
}

#[test]
fn nobody_fills_the_queue_alone() {
    let q = Arc::new(Queue::default());
    let take = |who: &str, n: usize| (0..n).filter_map(|_| q.place(who)).collect::<Vec<_>>();
    let mut mine = take("anna", 30);
    assert_eq!(mine.len(), 10);
    let others: Vec<_> = (0..20).flat_map(|i| take(&format!("person {i}"), 9)).collect();
    assert_eq!(others.len(), 90, "everybody together");
    mine.pop();
    assert_eq!((take("anna", 2).len(), q.0.lock().unwrap().values().sum::<usize>()), (1, 100));
    drop((mine, others));
    assert!(q.0.lock().unwrap().is_empty());
}

impl Plugins {
    pub async fn reload(&self, store: &Store) -> relay_store::Result<()> {
        let mut v = vec![];
        for p in store.plugins().await?.into_iter().filter(|p| p.enabled) {
            // One broken plugin must not keep the server from starting.
            match Plugin::load(&p.module) {
                Ok(x) => v.push(Arc::new(Loaded { plugin: x, turn: Default::default(), queue: Default::default() })),
                Err(e) => tracing::error!(plugin = p.name, error = %e, "plugin not loaded"),
            }
        }
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(v);
        Ok(())
    }
    fn all(&self) -> Arc<Vec<Arc<Loaded>>> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn commands(&self) -> Vec<Value> {
        self.all().iter().flat_map(|p| p.plugin.manifest.commands.iter().map(|c| serde_json::json!({"name": c.name, "help": c.help, "plugin": p.plugin.manifest.name}))).collect()
    }

    /// Hands a message from an open channel to the plugins concerned. Runs after the message was
    /// stored, so a slow or broken plugin never holds anybody up.
    pub fn notify(&self, app: &Shared, channel: ChannelId, user: &UserAddr, content: &Content) {
        let Content::Text { body, .. } = content else { return };
        let command = body.strip_prefix('/').map(|b| b.split_once(char::is_whitespace).unwrap_or((b, "")));
        for p in self.all().iter() {
            let (name, args) = match command {
                Some((c, a)) if p.plugin.manifest.commands.iter().any(|x| x.name == c) => (Some(c.to_owned()), a.to_owned()),
                Some(_) => continue,
                None if p.plugin.manifest.reads_messages => (None, body.clone()),
                None => continue,
            };
            let (app, p, user) = (app.clone(), p.clone(), user.to_string());
            let Some(place) = p.queue.place(&user) else {
                tracing::warn!(plugin = p.plugin.manifest.name, user, "too many calls are waiting; this one is left out");
                continue;
            };
            tokio::spawn(async move {
                let _place = place;
                if let Err(e) = run(&app, p.clone(), channel, name, args, user).await {
                    tracing::warn!(plugin = p.plugin.manifest.name, error = %e, "plugin failed");
                }
            });
        }
    }
}

async fn run(app: &Shared, p: Arc<Loaded>, channel: ChannelId, command: Option<String>, args: String, user: String) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let name = p.plugin.manifest.name.clone();
    let _turn = p.turn.lock().await;
    let state = app.store.plugin_state(&name).await?;
    let channel_name = channel.to_string();
    let input = match command {
        Some(command) => Input::Command { command, args, channel: channel_name, user, state },
        None => Input::Message { body: args, channel: channel_name, user, state },
    };
    let q = p.clone();
    let actions = tokio::task::spawn_blocking(move || q.plugin.handle(&input)).await??;
    for a in actions {
        match a {
            Action::Post { body } => { app.store.post_as_integration(channel, &name, &body).await?; }
            Action::Set { key, value } if key.len() <= 200 && value.to_string().len() <= 32 * 1024 => {
                app.store.set_plugin_state(&name, &key, (!value.is_null()).then_some(&value)).await?;
            }
            Action::Set { .. } => return Err("it wanted to store too much".into()),
        }
    }
    Ok(())
}
