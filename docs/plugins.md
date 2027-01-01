# Plugins, webhooks and bots

All of them work only where people can see them.

People find the commands of all plugins when they type `/` in an open channel, and with `/help`. The name `help` belongs to Relay, so choose another one. In the conversation with the [welcome bot](user-guide.md#the-welcome-bot) only its own commands work, and plugins see nothing of it.

## Webhook: a service posts into a channel

*Details → Connect a web service* in an open channel gives a secret address. Whoever knows it can post, so remove it there if it became known.

```bash
curl -X POST https://chat.example.org/hooks/SECRET -H 'content-type: application/json' -d '{"text":"Build finished"}'
```

## Plugin: commands in open channels

A plugin is one WebAssembly file. With the SDK:

```rust
use relay_plugin_sdk::*;

fn manifest() -> Manifest {
    Manifest::new("hello", "1.0.0", "Says hello").command("hello", "Greets you")
}
fn handle(input: Input) -> Vec<Action> {
    match input {
        Input::Command { user, .. } => vec![Action::post(format!("Hello {user}!"))],
        _ => vec![],
    }
}
plugin!(manifest, handle);
```

```bash
cargo build --release --target wasm32-unknown-unknown
relay-admin plugin install /plugins/own/hello.wasm
relay-admin plugin enable hello
```

* `Action::post` writes into the channel from which the call came. There is no way to name another one.
* `Action::set(key, value)` remembers something; the next call gets it as `state`. `null` forgets it.
* `.reads_messages()` asks for all messages of open channels. Administrators see that before they enable it.
* There is no network, no file, no clock and no random numbers. A call that takes too long is ended.

[plugins/poll](../plugins/poll/src/lib.rs) is a complete example with tests.

## Bot: a member with its own keys

A bot is an account with the role `bot` that uses the library `relay-client`. In a protected channel a member has to add it, everybody sees it, and it can read what members can read. It cannot be in sealed letters.

People talk to a bot by mentioning it, such as `@robo`, or in a conversation with it. A message names the mentioned accounts in `mentions`, so a bot does not have to search the text. A bot also sees messages that begin with `/` in its channels and can answer them, but the message field does not suggest such commands.

`relay-admin invite --role bot` creates the invitation. `crates/relay-client/tests/client.rs` shows how to register, read and write. A bot in another language can use the [API](api.md) directly.
