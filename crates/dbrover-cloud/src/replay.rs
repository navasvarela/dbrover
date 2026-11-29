//! A server on the loopback address that answers AWS's SDK with exchanges from a file, in their
//! order, and checks that each request is the one the file expects (`docs/cloud-data.md`, C3's
//! and C7's Testing without an account).
//!
//! A file is `{"exchanges": [...]}`, each exchange naming the operation the request asks for,
//! the parts of its body that matter, and the status and body to answer with. An exchange
//! marked `"repeat": true` answers every request it matches until one matches the exchange
//! after it, for polls whose number depends on timing.
//!
//! It reads AWS's two protocols over HTTP 1.1: JSON (`awsJson1_1`: Athena, Redshift Serverless,
//! the Redshift Data API), whose operation is `X-Amz-Target: <service>.<operation>` and whose
//! answer is the exchange's `response`; and query (`awsQuery`: Redshift), a form whose
//! operation is its `Action`, read as a JSON object of its fields' text, and whose answer is the
//! exchange's `xml`.

// It stands in for AWS in tests, so it panics on a file it can't read or a port it can't
// take, as a test assertion does (`dbrover_core::conformance` does the same).
#![allow(clippy::expect_used)]

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Debug, Clone)]
struct Exchange {
    operation: String,
    request: Value,
    status: u16,
    response: Body,
    repeat: bool,
}

/// What an exchange answers with, in its request's protocol.
#[derive(Debug, Clone)]
enum Body {
    Json(Value),
    Xml(String),
}

impl Body {
    fn content_type(&self) -> &'static str {
        match self {
            Self::Json(_) => "application/x-amz-json-1.1",
            Self::Xml(_) => "text/xml",
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Json(value) => value.to_string(),
            Self::Xml(text) => text.clone(),
        }
    }
}

/// Which of AWS's protocols a request came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Protocol {
    Json,
    Query,
}

impl Exchange {
    fn read(value: &Value) -> Self {
        Self {
            operation: value["operation"]
                .as_str()
                .expect("an exchange names its operation")
                .to_owned(),
            request: value.get("request").cloned().unwrap_or(Value::Null),
            status: value
                .get("status")
                .and_then(Value::as_u64)
                .map_or(200, |status| u16::try_from(status).expect("an HTTP status")),
            response: match value.get("xml").and_then(Value::as_str) {
                Some(xml) => Body::Xml(xml.to_owned()),
                None => Body::Json(value.get("response").cloned().unwrap_or(Value::Null)),
            },
            repeat: value
                .get("repeat")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    fn matches(&self, operation: &str, body: &Value) -> bool {
        self.operation == operation && contains(body, &self.request)
    }
}

/// What an exchange's request says for a value it expects but can't know, such as a token the
/// client makes up for each request: any value, as long as there is one.
const ANY_VALUE: &str = "*";

/// Whether `actual` holds everything `expected` says: each key of an object, recursively, and
/// anything else as it is. `null` expects nothing, and [`ANY_VALUE`] anything.
fn contains(actual: &Value, expected: &Value) -> bool {
    match expected {
        Value::Null => true,
        Value::String(any) if any == ANY_VALUE => true,
        Value::Object(fields) => fields
            .iter()
            .all(|(key, value)| actual.get(key).is_some_and(|found| contains(found, value))),
        other => actual == other,
    }
}

#[derive(Default)]
struct State {
    remaining: VecDeque<Exchange>,
    /// Requests that didn't match the file, which fail the test in [`Replay::finish`].
    mismatches: Vec<String>,
}

impl State {
    /// The answer to a request for `operation` with `body`.
    fn answer(&mut self, protocol: Protocol, operation: &str, body: &Value) -> (u16, Body) {
        if let Some(head) = self.remaining.front()
            && head.repeat
            && !head.matches(operation, body)
            && self
                .remaining
                .get(1)
                .is_some_and(|next| next.matches(operation, body))
        {
            self.remaining.pop_front();
        }
        match self.remaining.front() {
            Some(head) if head.matches(operation, body) => {
                let answer = (head.status, head.response.clone());
                if !head.repeat {
                    self.remaining.pop_front();
                }
                answer
            }
            head => {
                let expected = head.map_or("nothing more".to_owned(), |head| {
                    format!("{} {}", head.operation, head.request)
                });
                self.mismatches
                    .push(format!("got {operation} {body}, expected {expected}"));
                let message = format!("the replay expected {expected}");
                let answer = match protocol {
                    Protocol::Json => Body::Json(serde_json::json!({
                        "__type": "ReplayMismatch",
                        "Message": message,
                    })),
                    Protocol::Query => Body::Xml(format!(
                        "<ErrorResponse><Error><Type>Sender</Type><Code>ReplayMismatch</Code>\
                         <Message>{}</Message></Error></ErrorResponse>",
                        escape_xml(&message)
                    )),
                };
                (400, answer)
            }
        }
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// What a replay does before it answers a request, where its caller gives one: what real
/// Athena would have done as a side effect, which is writing the files an `UNLOAD` was asked
/// for (RS7f). It is awaited before the answer goes out, as Athena's own job finishes before
/// it reports `SUCCEEDED`.
pub type Hook =
    Arc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// A running replay: where it listens, and what is left of its file.
pub struct Replay {
    /// `http://127.0.0.1:<port>`, the data source's endpoint.
    pub endpoint: String,
    state: Arc<Mutex<State>>,
}

impl Replay {
    /// Starts answering with the exchanges of `file`, a file's JSON text.
    pub async fn start(file: &str) -> Self {
        Self::start_with(file, None).await
    }

    /// [`Replay::start`], with `hook` run on each request before its answer goes out.
    pub async fn start_with(file: &str, hook: Option<Hook>) -> Self {
        let file: Value = serde_json::from_str(file).expect("an exchanges file is JSON");
        let remaining = file["exchanges"]
            .as_array()
            .expect("an exchanges file has its exchanges")
            .iter()
            .map(Exchange::read)
            .collect();
        let state = Arc::new(Mutex::new(State {
            remaining,
            mismatches: Vec::new(),
        }));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let endpoint = format!("http://{}", listener.local_addr().expect("its address"));
        let serving = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, Arc::clone(&serving), hook.clone()));
            }
        });
        Self { endpoint, state }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the replay's state")
    }

    /// Checks that every request matched and every exchange was used, past any that repeat
    /// at the end.
    pub fn finish(&self) {
        let state = self.state();
        assert!(state.mismatches.is_empty(), "{:#?}", state.mismatches);
        let unused: Vec<&Exchange> = state.remaining.iter().filter(|left| !left.repeat).collect();
        assert!(unused.is_empty(), "exchanges never asked for: {unused:#?}");
    }
}

/// What a stand-in that works out its answers gives for a JSON request's operation and body:
/// the status and the JSON body to answer with.
pub type Answerer =
    Arc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = (u16, Value)> + Send>> + Send + Sync>;

/// Starts a server that answers AWS's JSON requests with what `answer` gives, rather than from
/// a file: a stand-in that runs what it is asked, as C7f's Data API on PostgreSQL does.
/// Answers its address, `http://127.0.0.1:<port>`.
pub async fn answer_with(answer: Answerer) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let endpoint = format!("http://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let answer = Arc::clone(&answer);
            tokio::spawn(async move {
                while let Some((_, operation, body)) = read_request(&mut stream).await {
                    let (status, response) = answer(operation, body).await;
                    if write_answer(&mut stream, status, &Body::Json(response))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            });
        }
    });
    endpoint
}

async fn write_answer(stream: &mut TcpStream, status: u16, body: &Body) -> std::io::Result<()> {
    let text = body.text();
    let answer = format!(
        "HTTP/1.1 {status} Replayed\r\ncontent-type: {}\r\ncontent-length: {}\r\n\r\n{text}",
        body.content_type(),
        text.len()
    );
    stream.write_all(answer.as_bytes()).await
}

/// Answers the requests of one connection, which the SDK keeps open between them.
async fn serve(mut stream: TcpStream, state: Arc<Mutex<State>>, hook: Option<Hook>) {
    while let Some((protocol, operation, body)) = read_request(&mut stream).await {
        if let Some(hook) = &hook {
            hook(operation.clone(), body.clone()).await;
        }
        let (status, response) = state
            .lock()
            .expect("the replay's state")
            .answer(protocol, &operation, &body);
        if write_answer(&mut stream, status, &response).await.is_err() {
            return;
        }
    }
}

/// One request's protocol, operation and body, a query's form read as a JSON object; `None`
/// once the connection is closed.
async fn read_request(stream: &mut TcpStream) -> Option<(Protocol, String, Value)> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let (head_end, length) = loop {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
            break (
                end + 4,
                header(&head, "content-length")?.parse::<usize>().ok()?,
            );
        }
    };
    while bytes.len() < head_end + length {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let body = &bytes[head_end..head_end + length];
    if let Some(target) = header(&head, "x-amz-target") {
        let operation = target.rsplit('.').next()?.to_owned();
        return Some((
            Protocol::Json,
            operation,
            serde_json::from_slice(body).ok()?,
        ));
    }
    let form: serde_json::Map<String, Value> = form_urlencoded::parse(body)
        .map(|(key, value)| (key.into_owned(), Value::String(value.into_owned())))
        .collect();
    let operation = form.get("Action")?.as_str()?.to_owned();
    Some((Protocol::Query, operation, Value::Object(form)))
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}
