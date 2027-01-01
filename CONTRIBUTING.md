# Contributing

Thank you for helping. Reports about things that confuse people are as welcome as code.

## Report something

* **A weakness in security:** never in a public issue. See [SECURITY.md](SECURITY.md).
* **A mistake:** say what you did, what you expected and what happened, with version, browser or system. Remove names, messages and addresses of servers from logs and pictures.
* **A barrier:** name the assistive technology and its version. Barriers count as mistakes, not as wishes.
* **An idea:** describe the problem before the solution. For anything larger, please open an issue before you write code. That saves you work if it does not fit.

## What fits

Relay has a few principles that decide most questions:

1. **A novice must be able to use it.** If a feature needs an explanation of keys, it is not finished.
2. **Promises are kept.** Nothing may make a channel look safer than it is, or weaken a level later.
3. **The server gets as little as possible.** New data on the server needs a purpose, a period and a line in [data protection](docs/privacy/gdpr.md).
4. **Everybody can use it.** WCAG 2.2 AA is a condition, not an improvement for later.
5. **One place for each thing.** Both clients share cryptography, rules, texts and styles.

The [critique](docs/critique.md) lists open weaknesses, and the [roadmap](README.md#roadmap) what is missing. Both are good places to start.

## Set up

You need Rust 1.94 or newer, Node.js 26, PostgreSQL 18, `wasm-bindgen-cli` 0.2.131 and `dioxus-cli` 0.7.10. [Development](docs/development.md) shows how to start server and clients.

```bash
git clone https://github.com/axelwol/relay.git
cd relay
rustup target add wasm32-unknown-unknown
cargo test
cd clients/web && npm ci && npm run wasm && npm run check && npm test
```

## Change something

1. Fork the repository and create a branch, such as `fix-reply-focus`.
2. Make one change at a time. Keep unrelated clean-up out of it.
3. Add a test that fails without your change.
4. Run the checks below.
5. Open a pull request. Say what people notice and why it is right. Pictures help for the interface.

### Checks

GitHub runs them for every pull request; running them before saves time.

```bash
cargo clippy --workspace --exclude relay-app --exclude relay-android --all-targets --all-features -- -D warnings
cargo clippy -p relay-app --features web --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace --exclude relay-android
cd clients/web
npm run check && npm test
npm run build && npm run rust-app
npm run e2e && RELAY_CLIENT=rust npm run e2e
```

`deploy/test.sh` tests the containers and is needed only for changes in `deploy`.

### Rules for code

* Cryptography only in `relay-crypto`, rights only in `relay-proto::policy`. `unsafe` only in `relay-android` and in one function of `relay-plugin-sdk`.
* A change visible in one client belongs into the other too, with the same labels. The browser tests are shared.
* Each text goes into **every** language file in `locales/`, in short and plain words. If you do not speak one of the languages, write a draft and say so. Do you speak Danish, Dutch, French, Italian, Polish, Portuguese or Spanish? Please read our texts; they were translated by machine.
* Clients of other people rely on [the API](docs/api.md). A new or changed request, field or value belongs into that document; a test notices when something is missing. A change that existing clients do not understand needs a new protocol version.
* No requests to other servers, and no fonts, scripts or statistics from outside.
* New dependencies need a reason, and a licence that is compatible with MIT.
* Match the style around you. Comments say why, not what. The Rust code is not formatted with `rustfmt`; please do not reformat files.

### Cryptography

Changes in `relay-crypto` need a description of the attack they are about, a test with wrong or altered data, and an update of [cryptography](docs/security/cryptography.md). Data that is already stored must stay readable. Please do not add new constructions where a standard exists.

### Commits

Short, in the present tense, about the effect: *Keep the focus after a reply*. Do not commit keys, `.env` files, messages of real people or generated files.

## Written with AI

Allowed. You are responsible for it as for your own work: understand it, test it and say so in the pull request.

## Behave well

Be kind, assume good intentions and criticise things, not people. Harassment and insults are not tolerated; maintainers may remove such posts and exclude people.

## Licence

By contributing you agree that your work is published under the [MIT licence](LICENSE.md), and you confirm that you may do so.
