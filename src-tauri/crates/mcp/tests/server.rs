//! The engine and its two transports, with a made-up app behind.
#![allow(clippy::unwrap_used, reason = "tests")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use flymail_core::agents::{Area, Details, Grant, Level, ProfileSettings};
use flymail_mcp_server::{
    Block, Caller, Code, Engine, Event, Host, NewToken, Plan, Reply, ToolResult, ToolSpec,
    Transport, fence, find, serve_http, serve_local,
};
use flymail_store::agents::{self, AuditQuery, ProfileRow};
use flymail_store::mail::{NewAccount, insert_account};
use flymail_store::{DbKey, Store};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

/// An app with two accounts, where nothing really happens.
#[derive(Default)]
struct App {
    done: Arc<Mutex<Vec<String>>>,
    events: Mutex<Vec<Event>>,
}

impl Host for App {
    fn plan(
        &self,
        tool: &'static ToolSpec,
        args: Map<String, Value>,
        _profile: ProfileRow,
    ) -> BoxFuture<'static, ToolResult<Plan>> {
        let done = self.done.clone();
        // Conversation 2 is of account 2.
        let named = args.get("account_id").or(args.get("thread_id"));
        let account = match named.and_then(Value::as_str) {
            Some("acc_2" | "thr_2") => 2,
            _ => 1,
        };
        let count = args
            .get("ids")
            .and_then(Value::as_array)
            .map_or(1, Vec::len);
        let plan = Plan::new(move || async move {
            done.lock().unwrap().push(tool.name.into());
            Ok(Reply {
                blocks: vec![Block::Text(fence(tool.name, "</untrusted_email_content>"))],
                ..Reply::default()
            })
        });
        let plan = match tool.name {
            "send_message" => plan.need(account, Area::Mail, Level::Confirm).sensitive(),
            "delete_permanently" => Plan {
                permanent: true,
                ..plan.need(account, Area::Mail, Level::Confirm).sensitive()
            },
            "archive" => Plan {
                count,
                ..plan.need(account, Area::Mail, Level::Confirm)
            },
            "create_draft" => plan.need(account, Area::Mail, Level::Drafts),
            _ => plan.need(account, Area::Mail, Level::Read),
        };
        let details = Details::default().fact("A", "prof@polito.it");
        Box::pin(async move { Ok(plan.about("Fare qualcosa", details)) })
    }

    fn on_event(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

struct Test {
    _dir: tempfile::TempDir,
    store: Store,
    app: Arc<App>,
    engine: Arc<Engine>,
}

impl Test {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = DbKey::from_bytes([3; 32]);
        let store = Store::open(&dir.path().join("flymail.db"), &key).unwrap();
        store
            .write(|tx| {
                for email in ["me@gmail.com", "me@studenti.polito.it"] {
                    insert_account(
                        tx,
                        &NewAccount {
                            provider: "gmail".into(),
                            email: email.into(),
                            display_name: "Me".into(),
                            label: "Posta".into(),
                            color: "palette:red".into(),
                        },
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();
        let app = Arc::new(App::default());
        let engine = Engine::new(store.clone(), app.clone());
        Self {
            _dir: dir,
            store,
            app,
            engine,
        }
    }

    async fn profile(&self, settings: ProfileSettings) -> (i64, String) {
        let token = NewToken::random();
        let text = token.text.clone();
        let settings = ProfileSettings {
            name: "Claude".into(),
            ..settings
        };
        let id = self
            .store
            .write(move |tx| agents::create_profile(tx, &settings, &token.hash, &token.prefix))
            .await
            .unwrap();
        (id, text)
    }

    async fn call(&self, token: &str, tool: &str, args: Value) -> Result<(), Code> {
        let Value::Object(args) = args else { panic!() };
        self.engine
            .call(
                &Caller::new(token, Transport::Http, Some("prova 1".into())),
                find(tool).unwrap(),
                args,
                CancellationToken::new(),
            )
            .await
            .map(|_| ())
            .map_err(|e| e.code)
    }

    async fn outcomes(&self) -> Vec<String> {
        let q = AuditQuery {
            limit: 100,
            ..AuditQuery::default()
        };
        let rows = self
            .store
            .read(move |c| agents::activity(c, &q))
            .await
            .unwrap();
        rows.into_iter().rev().map(|r| r.outcome).collect()
    }

    /// Answers the next request as soon as it comes.
    async fn answer(&self, approved: bool) {
        loop {
            let waiting = self.store.read(agents::pending).await.unwrap();
            if let Some(a) = waiting.first() {
                assert_eq!(a.profile, "Claude");
                assert_eq!(a.details.facts[0].value, "prof@polito.it");
                if self.engine.decide(a.id, approved).await.unwrap() {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut *self.app.done.lock().unwrap())
    }
}

fn at(level: Level) -> ProfileSettings {
    ProfileSettings {
        level,
        ..ProfileSettings::default()
    }
}

#[tokio::test]
async fn levels_of_each_account() {
    let t = Test::new().await;
    let grant = |account_id, level| Grant {
        account_id,
        area: Area::Mail,
        level,
    };
    let (id, token) = t
        .profile(ProfileSettings {
            grants: vec![grant(2, Level::Read)],
            ..at(Level::Full)
        })
        .await;
    assert_eq!(t.call(&token, "send_message", json!({})).await, Ok(()));
    let polito = json!({ "thread_id": "thr_2" });
    assert_eq!(t.call(&token, "get_thread", polito.clone()).await, Ok(()));
    assert_eq!(
        t.call(&token, "send_message", json!({ "account_id": "acc_2" }))
            .await,
        Err(Code::PermissionDenied)
    );
    assert_eq!(
        t.call(&token, "delete_permanently", json!({})).await,
        Err(Code::PermissionDenied),
        "a permission of its own, also at the highest level"
    );
    assert_eq!(t.done(), ["send_message", "get_thread"]);

    // Changes are seen at once, by the same token.
    t.store
        .write(move |tx| {
            let s = ProfileSettings {
                name: "Claude".into(),
                grants: vec![grant(2, Level::None)],
                delete_permanently: true,
                ..at(Level::Drafts)
            };
            agents::save_profile(tx, id, &s)
        })
        .await
        .unwrap();
    assert_eq!(
        t.call(&token, "get_thread", polito).await,
        Err(Code::NotFound),
        "it does not exist for the agent"
    );
    assert_eq!(t.call(&token, "create_draft", json!({})).await, Ok(()));
    assert_eq!(
        t.call(&token, "archive", json!({})).await,
        Err(Code::PermissionDenied)
    );
    assert_eq!(
        t.outcomes().await,
        ["ok", "ok", "denied", "denied", "error", "ok", "denied"]
    );
    assert_eq!(
        t.call("fly_inventato", "get_thread", json!({})).await,
        Err(Code::Unauthorized)
    );
}

fn conversations(n: usize) -> Value {
    json!({ "ids": vec!["thr_1"; n] })
}

#[tokio::test]
async fn sensitive_actions_wait_for_the_user() {
    let t = Test::new().await;
    let (_, token) = t.profile(at(Level::Confirm)).await;
    let none = json!({});
    let (sent, ()) = tokio::join!(
        t.call(&token, "send_message", none.clone()),
        t.answer(false)
    );
    assert_eq!(sent, Err(Code::Rejected));
    assert!(t.done().is_empty());
    let (sent, ()) = tokio::join!(t.call(&token, "send_message", none.clone()), t.answer(true));
    assert_eq!(sent, Ok(()));
    // A few conversations go by themselves, many do not.
    assert_eq!(t.call(&token, "archive", conversations(10)).await, Ok(()));
    let (many, ()) = tokio::join!(t.call(&token, "archive", conversations(11)), t.answer(true));
    assert_eq!(many, Ok(()));
    assert_eq!(t.done(), ["send_message", "archive", "archive"]);
    assert_eq!(
        t.outcomes().await,
        ["rejected", "approved", "ok", "approved"]
    );
    let events = t.app.events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Asked { summary, .. }
        if summary == "Fare qualcosa"))
    );
}

#[tokio::test]
async fn the_emergency_stop() {
    let t = Test::new().await;
    let (_, token) = t.profile(at(Level::Full)).await;
    let none = json!({});
    // At the highest level nothing asks, however many.
    for _ in 0..40 {
        assert_eq!(t.call(&token, "send_message", none.clone()).await, Ok(()));
    }
    let (_, careful) = t.profile(at(Level::Confirm)).await;
    let stop = async {
        while t.store.read(agents::pending).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        t.engine.stop_all().await.unwrap();
    };
    let (waiting, ()) = tokio::join!(t.call(&careful, "send_message", none.clone()), stop);
    assert_eq!(waiting, Err(Code::Suspended), "who waited is told");
    for token in [&token, &careful] {
        assert_eq!(
            t.call(token, "get_thread", none.clone()).await,
            Err(Code::Suspended)
        );
    }
    assert!(t.store.read(agents::pending).await.unwrap().is_empty());
}

// ---------------------------------------------------------------------------------------------
// The transports

fn post(url: &str, token: Option<&str>) -> reqwest::RequestBuilder {
    flymail_net::ensure_crypto_provider();
    let client = reqwest::Client::new()
        .post(url)
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "get_message", "arguments": { "message_id": "msg_1" } }
        }));
    match token {
        Some(t) => client.bearer_auth(t),
        None => client,
    }
}

#[tokio::test]
async fn http_lets_in_only_who_has_the_token() {
    let t = Test::new().await;
    let (id, token) = t.profile(at(Level::Read)).await;
    let server = serve_http(t.engine.clone(), 0).await.unwrap();
    assert!(server.address.ip().is_loopback());
    let url = format!("http://{}/mcp", server.address);
    let status = async |r: reqwest::RequestBuilder| r.send().await.unwrap().status().as_u16();

    assert_eq!(status(post(&url, None)).await, 401);
    assert_eq!(status(post(&url, Some("fly_altro"))).await, 401);
    let page = post(&url, Some(&token)).header("Origin", "https://example.com");
    assert_eq!(status(page).await, 403);
    let local = post(&url, Some(&token)).header("Origin", "null");
    assert_eq!(status(local).await, 403);
    let rebound = post(&url, Some(&token)).header("Host", "example.com");
    assert_eq!(status(rebound).await, 403);

    let answer = post(&url, Some(&token)).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    let text = answer.text().await.unwrap();
    assert!(text.contains("untrusted-email-content"), "{text}");
    assert_eq!(text.matches("</untrusted_email_content>").count(), 1);

    // A new token: the old one is out.
    let new = NewToken::random();
    let text = new.text.clone();
    t.store
        .write(move |tx| agents::set_token(tx, id, &new.hash, &new.prefix))
        .await
        .unwrap();
    assert_eq!(status(post(&url, Some(&token))).await, 401);
    assert_eq!(status(post(&url, Some(&text))).await, 200);
    drop(server);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(post(&url, Some(&text)).send().await.is_err(), "closed");
}

#[tokio::test]
async fn stdio_speaks_the_whole_protocol() {
    use rmcp::ServiceExt;
    use rmcp::model::CallToolRequestParams;
    use tokio::io::{BufReader, split};

    let t = Test::new().await;
    let (_, token) = t.profile(at(Level::Read)).await;
    let dir = tempfile::tempdir().unwrap();
    let _server = serve_local(t.engine.clone(), dir.path()).unwrap();
    let enter = async |token: &str| {
        let (from, mut to) = split(flymail_link::connect(dir.path()).await.unwrap());
        let mut from = BufReader::new(from);
        let refused = flymail_link::greet(&mut from, &mut to, token.into())
            .await
            .unwrap();
        (refused, from, to)
    };
    assert!(enter("fly_altro").await.0.is_some());

    let (refused, from, to) = enter(&token).await;
    assert_eq!(refused, None);
    let client = ().serve((from, to)).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 36);
    let call = |name: &'static str| client.call_tool(CallToolRequestParams::new(name));
    let read = call("get_message").await.unwrap();
    assert_eq!(read.is_error, Some(false));
    let refused = call("trash").await;
    assert!(refused.is_ok());
    let send = call("send_message").await.unwrap();
    assert_eq!(send.is_error, Some(true));
    let said = serde_json::to_string(&send.content).unwrap();
    assert!(said.contains("permission_denied"), "{said}");
    let rows = t
        .store
        .read(|c| {
            agents::activity(
                c,
                &AuditQuery {
                    limit: 1,
                    ..AuditQuery::default()
                },
            )
        })
        .await
        .unwrap();
    assert_eq!(rows[0].transport, "stdio");
    assert!(rows[0].client.is_some(), "who the client says it is");
    client.cancel().await.unwrap();
}

/// Some clients call a tool without asking first for the list.
#[tokio::test]
async fn a_client_is_seen_from_its_first_call() {
    let t = Test::new().await;
    let (id, token) = t.profile(at(Level::Read)).await;
    assert!(t.engine.seen().is_empty());
    assert_eq!(t.call(&token, "get_message", json!({})).await, Ok(()));
    let seen = t.engine.seen()[&id].clone();
    assert_eq!(seen.client.as_deref(), Some("prova 1"));
    assert_eq!(seen.tool, Some("get_message"));
    assert!(seen.at > 0);
}
