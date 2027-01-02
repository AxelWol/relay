//! A throw-away server with example people and conversations, for looking around:
//! `cargo run -p relay-client --example demo`. Needs PostgreSQL, see `RELAY_TEST_DATABASE_URL`.
//!
//! It listens on this computer only and forgets everything when it stops. Never use these
//! accounts on a real server: everybody can read their password here.

use relay_client::*;
use relay_proto::*;
use relay_server::testing::TestServer;
use serde_json::json;
use std::sync::Arc;

/// Name to sign in with, name to show, role on the server.
const PEOPLE: [(&str, &str, ServerRole); 4] = [
    ("anna", "Anna Berger", ServerRole::Admin),
    ("ben", "Ben Okafor", ServerRole::Member),
    ("carla", "Carla Rossi", ServerRole::Member),
    ("david", "David Lind", ServerRole::Member),
];
const PASSWORD: &str = "korrekt pferd batterie";

fn channel(name: &str, topic: &str, visibility: Visibility, level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: topic.into(), visibility, level, federated: false, newcomers: false, intro: String::new(), keys_stay: false, members: vec![] }
}
fn pdf(text: &str) -> Vec<u8> {
    let body = format!("BT /F 24 Tf 40 320 Td ({text}) Tj ET");
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".into(), "<</Type/Pages/Count 1/Kids[4 0 R]>>".into(), "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 400]/Resources<</Font<</F 3 0 R>>>>/Contents 5 0 R>>".to_owned(), format!("<</Length {}>>stream\n{body}\nendstream", body.len()),
    ];
    let (mut out, mut at) = (String::from("%PDF-1.7\n"), String::new());
    for (i, o) in objects.iter().enumerate() {
        at += &format!("{:010} 00000 n \n", out.len());
        out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let x = out.len();
    (out + &format!("xref\n0 6\n0000000000 65535 f \n{at}trailer<</Size 6/Root 1 0 R>>\nstartxref\n{x}\n%%EOF")).into_bytes()
}

async fn fill(s: &TestServer) -> Result<()> {
    let mut people = vec![];
    for (name, shown, role) in PEOPLE {
        let (invite, _) = s.app.store.create_invite("demo", role, None, None, 1, 1).await.expect("invitation");
        let r = Register { username: name.into(), display_name: shown.into(), password: PASSWORD.into(), invite: Some(invite), language: None, device_name: "Example".into(), allow_org_recovery: false, cookie: false };
        people.push(Client::register(&s.url, Arc::new(MemoryStorage::default()), r).await?.client);
    }
    let [anna, ben, carla, david] = &people[..] else { unreachable!() };
    let catch_up = async |c: &Client| -> Result<()> {
        while c.poll(0).await? {}
        Ok(())
    };
    // Goes through the conversation in order, so that everybody knows what was said before.
    let say = async |c: &Client, id: ChannelId, text: &str| -> Result<EventId> {
        catch_up(c).await?;
        c.send(id, Content::text(text)).await
    };

    let team = anna.api("POST", "/v1/teams", &json!({ "name": "Garden project", "description": "Everybody who plans and digs" })).await?;
    let team_id: TeamId = team["id"].as_str().and_then(|t| t.parse().ok()).expect("team");
    for (name, ..) in &PEOPLE[1..3] {
        anna.api("PUT", &format!("/v1/teams/{team_id}/members"), &json!({ "username": name, "role": "member" })).await?;
    }

    let news = anna.create_channel(channel("news", "What everybody should know", Visibility::Public, SecurityLevel::Open)).await?;
    let plan = anna.create_channel(CreateChannel { team: Some(team_id), ..channel("planning", "Beds, pond and shed", Visibility::Private, SecurityLevel::Protected) }).await?;
    let money = anna.create_channel(channel("budget", "Only for Anna and Ben", Visibility::Private, SecurityLevel::Confidential)).await?;
    for (id, members) in [(news, &people[1..]), (plan, &people[1..3]), (money, &people[1..2])] {
        for m in members {
            anna.add_member(id, &m.me().await, Role::Member).await?;
        }
    }

    say(anna, news, "# Welcome to Relay\nThis channel is a **postcard**: the server can read it and search it.\n\n## First steps\n1. Write something. The buttons below the field make it *bold* or a list.\n2. Type `/help` for everything else.").await?;
    say(david, news, "Hello everybody. Is there a list of the next dates?").await?;
    say(ben, news, "Saturday at 10, we build the raised beds 🌱 Please bring:\n- gloves\n- a spade\n- something to eat").await?;

    let question = say(ben, plan, "Did you see the new plan for the garden?").await?;
    let picture = include_bytes!("../../../docs/images/preview.png").to_vec();
    let files = vec![
        ben.upload(plan, "plan.png", "image/png", Some("Screenshot of the garden plan with beds, shed and pond".into()), picture, false).await?,
        ben.upload(plan, "offer.pdf", "application/pdf", None, pdf("Offer: 12 fruit trees"), false).await?,
    ];
    ben.send(plan, Content::Text { body: "Here it is, with the offer.".into(), reply_to: None, mentions: vec![], attachments: files }).await?;
    catch_up(carla).await?;
    carla.send(plan, Content::Reaction { target: question, emoji: "👍".into(), remove: false }).await?;
    carla.send(plan, Content::Text { body: "Yes! The pond is in the right place now.".into(), reply_to: Some(question), mentions: vec![], attachments: vec![] }).await?;

    say(anna, money, "We have 1,200 euros left for this year.").await?;
    say(ben, money, "Then the fruit trees fit in.").await?;

    let direct = CreateChannel { members: vec![carla.me().await], kind: ChannelKind::Direct, ..channel("", "", Visibility::Private, SecurityLevel::Protected) };
    let talk = anna.create_channel(direct).await?;
    say(anna, talk, "Hi Carla, can you bring the drill on Saturday?").await?;
    say(carla, talk, "Of course. See you at 10!").await?;
    // Only Ben is in here, so that the others have something to find and join.
    let tools = ben.create_channel(channel("tool_shed", "Who has which tool", Visibility::Public, SecurityLevel::Open)).await?;
    say(ben, tools, "I have the wheelbarrow until Sunday.").await?;
    for p in &people {
        catch_up(p).await?;
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let s = TestServer::with("relay.test", |c| {
        c.listen = std::env::var("RELAY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
        c.display_name = "Relay Demo".into();
    }).await;
    if let Err(e) = fill(&s).await {
        s.stop().await;
        panic!("could not create the examples: {e}");
    }
    println!("Relay at {}\nPassword of everybody: {PASSWORD}", s.url);
    for (name, shown, role) in PEOPLE {
        println!("  {name:6} {shown}, {role:?}");
    }
    let _ = tokio::signal::ctrl_c().await;
    s.stop().await;
}
