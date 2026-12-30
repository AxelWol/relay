//! `/poll Lunch? | Pizza | Salad` starts a poll, `/vote 2` votes, `/results` shows the result.

use relay_plugin_sdk::*;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn manifest() -> Manifest {
    Manifest::new("poll", env!("CARGO_PKG_VERSION"), "Simple polls in open channels")
        .command("poll", "Start a poll: /poll Question | Answer 1 | Answer 2")
        .command("vote", "Vote in the current poll: /vote 1")
        .command("results", "Show the current result")
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn handle(input: Input) -> Vec<Action> {
    let Input::Command { command, args, channel, user, state } = input else { return vec![] };
    let current = state.get(&channel);
    match command.as_str() {
        "poll" => {
            let mut parts = args.split('|').map(str::trim).filter(|s| !s.is_empty());
            let question = parts.next().unwrap_or_default().to_owned();
            let options: Vec<&str> = parts.collect();
            if options.len() < 2 || options.len() > 10 {
                return vec![Action::post("A poll needs a question and 2 to 10 answers: /poll Lunch? | Pizza | Salad")];
            }
            let list: String = options.iter().enumerate().map(|(i, o)| format!("\n{}. {o}", i + 1)).collect();
            vec![
                Action::set(&channel, json!({ "question": question, "options": options, "votes": {} })),
                Action::post(format!("Poll: {question}{list}\nVote with /vote and the number.")),
            ]
        }
        "vote" => {
            let Some(mut poll) = current.cloned() else { return vec![Action::post("There is no poll in this channel.")] };
            let n = poll["options"].as_array().map_or(0, Vec::len);
            match args.trim().parse::<usize>() {
                Ok(v) if (1..=n).contains(&v) => {
                    // One vote per person; voting again changes it.
                    poll["votes"][user] = json!(v);
                    let text = results(&poll);
                    vec![Action::set(channel, poll), Action::post(text)]
                }
                _ => vec![Action::post(format!("Please vote with a number from 1 to {n}."))],
            }
        }
        _ => vec![Action::post(current.map_or("There is no poll in this channel.".into(), results))],
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn results(poll: &Value) -> String {
    let votes: Vec<u64> = poll["votes"].as_object().map(|m| m.values().filter_map(Value::as_u64).collect()).unwrap_or_default();
    let mut s = format!("Result for: {}", poll["question"].as_str().unwrap_or_default());
    for (i, o) in poll["options"].as_array().into_iter().flatten().enumerate() {
        let n = votes.iter().filter(|v| **v == i as u64 + 1).count();
        s += &format!("\n{}. {}: {n}", i + 1, o.as_str().unwrap_or_default());
    }
    s
}

plugin!(manifest, handle);

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str, args: &str, user: &str, state: &mut Map<String, Value>) -> String {
        let mut text = String::new();
        for a in handle(Input::Command { command: command.into(), args: args.into(), channel: "c".into(), user: user.into(), state: state.clone() }) {
            match a {
                Action::Post { body } => text = body,
                Action::Set { key, value } => { state.insert(key, value); }
            }
        }
        text
    }

    #[test]
    fn a_whole_poll() {
        assert_eq!(manifest().commands.len(), 3);
        let s = &mut Map::new();
        assert!(run("vote", "1", "@a:x", s).contains("no poll"));
        assert!(run("poll", "Only a question", "@a:x", s).contains("needs"));
        assert!(run("poll", "Lunch? | Pizza | Salad", "@a:x", s).contains("2. Salad"));
        run("vote", "1", "@a:x", s);
        assert!(run("vote", "3", "@b:x", s).contains("1 to 2"));
        run("vote", "2", "@b:x", s);
        assert_eq!(run("vote", "2", "@a:x", s), "Result for: Lunch?\n1. Pizza: 0\n2. Salad: 2");
    }
}
