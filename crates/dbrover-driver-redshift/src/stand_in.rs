//! A Redshift Data API on the loopback address that runs each statement it is sent on a
//! PostgreSQL server, in a schema of views imitating Redshift's system views
//! (`dbrover_driver_postgres::redshift::STAND_IN_SQL`): how the Data API path's catalog and
//! sessions are tried without an account (`docs/cloud-data.md`, Testing C7 without an
//! account). Here and in `dbrover-engine`'s exit test.
//!
//! It keeps a PostgreSQL connection per session, so what a statement sets lasts to the next,
//! runs a statement before it answers `ExecuteStatement`, so every `DescribeStatement` finds it
//! finished, and pages results two rows at a time, so paging is tried too. Every value answers
//! as a string, as PostgreSQL's simple protocol gives it; the replayed exchanges try the API's
//! other kinds of value.

// It stands in for the Data API in tests, so it panics on a server it can't reach or a port it
// can't take, as a test assertion does.
#![allow(clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use dbrover_cloud::replay::{self, Answerer};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_postgres::{Client, NoTls, SimpleQueryMessage};

/// How many rows a page of a result holds: few, so a short result is paged too.
const PAGE_ROWS: usize = 2;

/// Where each session finds the stand-in views first, as Redshift's are in `pg_catalog`.
const SEARCH_PATH: &str = "SET search_path TO dbrover_redshift_stand_in, pg_catalog, public";

/// A statement the stand-in ran: its result, or the server's error.
struct Ran {
    columns: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
    has_result: bool,
    affected: u64,
    error: Option<String>,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Arc<Client>>,
    statements: HashMap<String, Ran>,
    made: u64,
}

impl State {
    fn next_id(&mut self, what: &str) -> String {
        self.made += 1;
        format!("{what}-{}", self.made)
    }
}

/// A running stand-in: where it listens.
pub struct DataApiOnPostgres {
    /// `http://127.0.0.1:<port>`, the data source's Redshift endpoint.
    pub endpoint: String,
}

impl DataApiOnPostgres {
    /// Starts answering, with a connection to `postgres_url` for each session.
    pub async fn start(postgres_url: &str) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let url = postgres_url.to_owned();
        let answer: Answerer = Arc::new(move |operation, body| {
            let state = Arc::clone(&state);
            let url = url.clone();
            Box::pin(async move { answer(&state, &url, &operation, &body).await })
        });
        Self {
            endpoint: replay::answer_with(answer).await,
        }
    }
}

async fn answer(state: &Mutex<State>, url: &str, operation: &str, body: &Value) -> (u16, Value) {
    let id = body["Id"].as_str().unwrap_or_default();
    match operation {
        "ExecuteStatement" => execute(state, url, body).await,
        "DescribeStatement" => match state.lock().await.statements.get(id) {
            Some(ran) => (200, described(id, ran)),
            None => refused(&format!("no statement {id}")),
        },
        "GetStatementResult" => match state.lock().await.statements.get(id) {
            Some(ran) => (200, page(ran, body["NextToken"].as_str())),
            None => refused(&format!("no statement {id}")),
        },
        "CancelStatement" => (200, json!({ "Status": true })),
        other => refused(&format!("the stand-in doesn't answer {other}")),
    }
}

fn refused(message: &str) -> (u16, Value) {
    (
        400,
        json!({ "__type": "ValidationException", "message": message }),
    )
}

async fn execute(state: &Mutex<State>, url: &str, body: &Value) -> (u16, Value) {
    let sql = with_parameters(
        body["Sql"].as_str().unwrap_or_default(),
        &body["Parameters"],
    );
    let session = match body["SessionId"].as_str() {
        Some(session) => match state.lock().await.sessions.get(session) {
            Some(client) => (session.to_owned(), Arc::clone(client)),
            None => return refused(&format!("Session {session} is not available")),
        },
        None => {
            let client = Arc::new(open(url).await);
            let mut state = state.lock().await;
            let session = state.next_id("session");
            if body.get("SessionKeepAliveSeconds").is_some() {
                state.sessions.insert(session.clone(), Arc::clone(&client));
            }
            (session, client)
        }
    };
    let ran = run(&session.1, &sql).await;
    let mut state = state.lock().await;
    let id = state.next_id("statement");
    state.statements.insert(id.clone(), ran);
    (200, json!({ "Id": id, "SessionId": session.0 }))
}

async fn open(url: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(url, NoTls)
        .await
        .expect("the stand-in reaches the PostgreSQL test server");
    tokio::spawn(connection);
    client
        .batch_execute(SEARCH_PATH)
        .await
        .expect("the stand-in's search path");
    client
}

/// `sql` with each `:name` the parameters give written as a string literal, longest names
/// first so that `:p1` doesn't take the start of `:p10`.
fn with_parameters(sql: &str, parameters: &Value) -> String {
    let mut named: Vec<(&str, &str)> = parameters
        .as_array()
        .map(|parameters| {
            parameters
                .iter()
                .filter_map(|parameter| {
                    Some((parameter["name"].as_str()?, parameter["value"].as_str()?))
                })
                .collect()
        })
        .unwrap_or_default();
    named.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    named.iter().fold(sql.to_owned(), |sql, (name, value)| {
        sql.replace(
            &format!(":{name}"),
            &format!("'{}'", value.replace('\'', "''")),
        )
    })
}

async fn run(client: &Client, sql: &str) -> Ran {
    let mut ran = Ran {
        columns: Vec::new(),
        rows: Vec::new(),
        has_result: false,
        affected: 0,
        error: None,
    };
    match client.simple_query(sql).await {
        Ok(messages) => {
            for message in messages {
                match message {
                    SimpleQueryMessage::RowDescription(columns) => {
                        ran.has_result = true;
                        ran.columns = columns.iter().map(|c| c.name().to_owned()).collect();
                    }
                    SimpleQueryMessage::Row(row) => ran.rows.push(
                        (0..row.len())
                            .map(|column| row.get(column).map(str::to_owned))
                            .collect(),
                    ),
                    SimpleQueryMessage::CommandComplete(rows) => ran.affected = rows,
                    _ => {}
                }
            }
        }
        Err(error) => {
            ran.error = Some(match error.as_db_error() {
                Some(db_error) => format!("ERROR: {}", db_error.message()),
                None => error.to_string(),
            });
        }
    }
    ran
}

fn described(id: &str, ran: &Ran) -> Value {
    match &ran.error {
        Some(error) => json!({ "Id": id, "Status": "FAILED", "Error": error }),
        None => json!({
            "Id": id,
            "Status": "FINISHED",
            "HasResultSet": ran.has_result,
            "ResultRows": if ran.has_result { ran.rows.len() as u64 } else { ran.affected },
        }),
    }
}

fn page(ran: &Ran, after: Option<&str>) -> Value {
    let start: usize = after.and_then(|after| after.parse().ok()).unwrap_or(0);
    let end = (start + PAGE_ROWS).min(ran.rows.len());
    let records: Vec<Value> = ran.rows[start.min(end)..end]
        .iter()
        .map(|row| {
            row.iter()
                .map(|value| match value {
                    Some(text) => json!({ "stringValue": text }),
                    None => json!({ "isNull": true }),
                })
                .collect()
        })
        .collect();
    let columns: Vec<Value> = ran
        .columns
        .iter()
        .map(|name| json!({ "name": name, "typeName": "varchar" }))
        .collect();
    let mut answer = json!({
        "ColumnMetadata": columns,
        "Records": records,
        "TotalNumRows": ran.rows.len(),
    });
    if end < ran.rows.len() {
        answer["NextToken"] = json!(end.to_string());
    }
    answer
}
