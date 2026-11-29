//! The Redshift Data API's calls as C0's jobs (C7f): `ExecuteStatement` with DbRover's own
//! `ClientToken`, `DescribeStatement` polled, `GetStatementResult` paged, `CancelStatement`.
//!
//! Each connection keeps one Data API session, so that `SET`, temporary tables and
//! transactions last between a console's statements as they do over the network: its first
//! statement names the cluster or workgroup, the database and the user, and asks for a session
//! (`SessionKeepAliveSeconds`); every later one names only the session it was given. A session
//! runs one statement at a time, as a console does. Where the data source has a time limit, the
//! session's first statement is its `SET statement_timeout`.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use aws_sdk_redshiftdata::Client;
use aws_sdk_redshiftdata::error::{DisplayErrorContext, ProvideErrorMetadata, SdkError};
use aws_sdk_redshiftdata::operation::describe_statement::DescribeStatementOutput;
use aws_sdk_redshiftdata::types::{SqlParameter, StatusString};
use dbrover_core::{
    ColumnInfo, DriverError, JobFailure, JobId, JobPage, JobProgress, JobService, JobState,
    PageToken, RedshiftTarget, Row, TimeLimit,
};
use dbrover_driver_postgres::redshift::{CatalogQueries, TextRow};
use dbrover_driver_postgres::time_limit::{StoppedAtLimit, set_statement};

use crate::values;

/// How long a session waits for its next statement before Redshift ends it: an hour, renewed
/// by every statement. The statement after a session has ended is refused, and the connection
/// is then lost and opened again, in a new session.
const SESSION_KEEP_ALIVE_SECONDS: i32 = 3600;

/// What a message says stopped a statement.
const SERVER: &str = "Redshift";

/// The first pause between two polls of a catalog query, doubled to the longest: the same as
/// C0's jobs.
const FIRST_POLL_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_POLL_PAUSE: Duration = Duration::from_secs(2);

/// Where a data source's statements run, as the session's first statement names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) target: RedshiftTarget,
    pub(crate) database: String,
    /// A provisioned cluster's database user (`DbUser`); `None` for the IAM identity.
    pub(crate) database_user: Option<String>,
}

/// One connection's Data API session.
pub(crate) struct DataApi {
    client: Client,
    place: Place,
    limit: Option<TimeLimit>,
    session: Mutex<Option<String>>,
    /// When each running statement was submitted, to tell a statement Redshift stopped at
    /// the limit from one a user cancelled: Redshift's words are the same.
    started: Mutex<HashMap<JobId, Instant>>,
    /// Whether each finished statement has rows to page through.
    has_result: Mutex<HashMap<JobId, bool>>,
}

/// What the Data API or the SDK said, as one line.
fn refused<E, R>(error: &SdkError<E, R>) -> String
where
    E: ProvideErrorMetadata + std::error::Error + 'static,
    R: std::fmt::Debug,
{
    match error.as_service_error() {
        Some(service) => match (service.code(), service.message()) {
            (Some(code), Some(message)) => format!("{code}: {message}"),
            (Some(code), None) => code.to_owned(),
            _ => DisplayErrorContext(error).to_string(),
        },
        None => DisplayErrorContext(error).to_string(),
    }
}

/// Whether a submission naming a session was refused because the session is over: the API
/// answers `ValidationException` naming the session (*to check* live).
fn session_is_over<E, R>(error: &SdkError<E, R>) -> bool
where
    E: ProvideErrorMetadata + std::error::Error + 'static,
    R: std::fmt::Debug,
{
    error.as_service_error().is_some_and(|service| {
        service.code() == Some("ValidationException")
            && service
                .message()
                .is_some_and(|message| message.to_ascii_lowercase().contains("session"))
    })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `$1`, `$2`… of a catalog query as the Data API's named parameters, `:p1`, `:p2`…, highest
/// first so that `$1` doesn't take the start of `$10`.
fn named_parameters(
    sql: &str,
    params: &[&str],
) -> Result<(String, Vec<SqlParameter>), DriverError> {
    let mut named = sql.to_owned();
    for index in (1..=params.len()).rev() {
        named = named.replace(&format!("${index}"), &format!(":p{index}"));
    }
    let parameters = params
        .iter()
        .enumerate()
        .map(|(index, value)| {
            SqlParameter::builder()
                .name(format!("p{}", index + 1))
                .value(*value)
                .build()
                .map_err(|error| DriverError::Connection(Box::new(error)))
        })
        .collect::<Result<_, _>>()?;
    Ok((named, parameters))
}

impl DataApi {
    pub(crate) fn new(client: Client, place: Place, limit: Option<TimeLimit>) -> Self {
        Self {
            client,
            place,
            limit,
            session: Mutex::new(None),
            started: Mutex::new(HashMap::new()),
            has_result: Mutex::new(HashMap::new()),
        }
    }

    /// Submits `sql` in the connection's session, opening the session first if it has none.
    async fn submit_with(&self, sql: &str, params: &[&str]) -> Result<JobId, DriverError> {
        if lock(&self.session).is_none() {
            self.open_session().await?;
        }
        let (sql, parameters) = named_parameters(sql, params)?;
        let session = lock(&self.session).clone();
        let mut request = self
            .client
            .execute_statement()
            .sql(&sql)
            .client_token(uuid::Uuid::new_v4().to_string())
            .session_keep_alive_seconds(SESSION_KEEP_ALIVE_SECONDS)
            .set_parameters((!parameters.is_empty()).then_some(parameters));
        request = match &session {
            Some(session) => request.session_id(session),
            None => self.placed(request),
        };
        let answer = match request.send().await {
            Ok(answer) => answer,
            Err(error) if session.is_some() && session_is_over(&error) => {
                *lock(&self.session) = None;
                return Err(DriverError::Lost(refused(&error).into()));
            }
            Err(error) => {
                return Err(DriverError::Statement {
                    source: refused(&error).into(),
                    position: None,
                    sqlstate: None,
                });
            }
        };
        if session.is_none() {
            *lock(&self.session) = answer.session_id().map(str::to_owned);
        }
        let job = answer.id().map(JobId::new).ok_or_else(|| {
            DriverError::Connection("the Data API took the statement without naming it".into())
        })?;
        lock(&self.started).insert(job.clone(), Instant::now());
        Ok(job)
    }

    /// The first statement of a session names where it runs, and who as.
    fn placed(
        &self,
        request: aws_sdk_redshiftdata::operation::execute_statement::builders::ExecuteStatementFluentBuilder,
    ) -> aws_sdk_redshiftdata::operation::execute_statement::builders::ExecuteStatementFluentBuilder
    {
        let request = request
            .database(&self.place.database)
            .set_db_user(self.place.database_user.clone());
        match &self.place.target {
            RedshiftTarget::Cluster(cluster) => request.cluster_identifier(cluster),
            RedshiftTarget::Workgroup(workgroup) => request.workgroup_name(workgroup),
        }
    }

    /// Opens the connection's session with its time limit, the session's first statement, and
    /// waits for it: a session runs one statement at a time. Without a limit, the first
    /// statement it is asked for opens it.
    async fn open_session(&self) -> Result<(), DriverError> {
        let Some(limit) = self.limit else {
            return Ok(());
        };
        let answer = self
            .placed(
                self.client
                    .execute_statement()
                    .sql(set_statement(limit))
                    .client_token(uuid::Uuid::new_v4().to_string())
                    .session_keep_alive_seconds(SESSION_KEEP_ALIVE_SECONDS),
            )
            .send()
            .await
            .map_err(|error| DriverError::Connect(refused(&error).into()))?;
        let job = answer.id().map(JobId::new).ok_or_else(|| {
            DriverError::Connect("the Data API took the time limit without naming it".into())
        })?;
        *lock(&self.session) = answer.session_id().map(str::to_owned);
        self.wait(&job).await.map_err(|error| match error {
            DriverError::Statement { source, .. } => DriverError::Connect(source),
            other => other,
        })
    }

    async fn describe(&self, job: &JobId) -> Result<DescribeStatementOutput, DriverError> {
        self.client
            .describe_statement()
            .id(job.as_str())
            .send()
            .await
            .map_err(|error| DriverError::Connection(refused(&error).into()))
    }

    /// Why a statement failed, saying so when Redshift stopped it at the data source's limit.
    fn failure(&self, job: &JobId, described: &DescribeStatementOutput) -> JobFailure {
        let message = described
            .error()
            .unwrap_or("Redshift gave no reason")
            .to_owned();
        let started = lock(&self.started).remove(job);
        let stopped = self.limit.filter(|limit| {
            let was_cancel = matches!(described.status(), Some(StatusString::Aborted))
                || message.contains("cancel");
            was_cancel && started.is_some_and(|started| started.elapsed() >= limit.duration())
        });
        match stopped {
            Some(limit) => JobFailure::new(StoppedAtLimit::new(message, SERVER, limit).to_string()),
            None => JobFailure::new(message),
        }
    }

    /// Polls `job` until it ends, for the statements DbRover runs itself.
    async fn wait(&self, job: &JobId) -> Result<(), DriverError> {
        let mut pause = FIRST_POLL_PAUSE;
        loop {
            match self.poll(job).await? {
                JobState::Running(_) => {}
                JobState::Done { .. } => return Ok(()),
                JobState::Failed(failure) => {
                    return Err(DriverError::Statement {
                        source: failure.message.into(),
                        position: failure.position,
                        sqlstate: None,
                    });
                }
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(LONGEST_POLL_PAUSE);
        }
    }
}

#[async_trait]
impl JobService for DataApi {
    async fn submit(&self, statement: &str) -> Result<JobId, DriverError> {
        self.submit_with(statement, &[]).await
    }

    async fn poll(&self, job: &JobId) -> Result<JobState, DriverError> {
        let described = self.describe(job).await?;
        Ok(match described.status() {
            Some(StatusString::Finished) => {
                lock(&self.started).remove(job);
                let has_result = described.has_result_set().unwrap_or(false);
                lock(&self.has_result).insert(job.clone(), has_result);
                JobState::Done {
                    progress: JobProgress::default(),
                    rows_changed: (!has_result)
                        .then(|| u64::try_from(described.result_rows()).ok())
                        .flatten(),
                }
            }
            Some(StatusString::Failed | StatusString::Aborted) => {
                JobState::Failed(self.failure(job, &described))
            }
            // Submitted, picked, started, and any state the API adds later.
            _ => JobState::Running(JobProgress::default()),
        })
    }

    /// A page of the result as the API pages it, whatever `max_rows` asks: its pages are cut
    /// by size, not by rows.
    async fn page(
        &self,
        job: &JobId,
        after: Option<&PageToken>,
        _max_rows: usize,
    ) -> Result<JobPage, DriverError> {
        let has_result = lock(&self.has_result).get(job).copied().unwrap_or(true);
        if !has_result {
            return Ok(JobPage {
                columns: Vec::new(),
                rows: Vec::new(),
                next: None,
                rows_changed: None,
            });
        }
        let answer = self
            .client
            .get_statement_result()
            .id(job.as_str())
            .set_next_token(after.map(|token| token.as_str().to_owned()))
            .send()
            .await
            .map_err(|error| DriverError::Connection(refused(&error).into()))?;
        let columns = answer
            .column_metadata()
            .iter()
            .map(|column| ColumnInfo {
                name: column.name().or(column.label()).unwrap_or("").to_owned(),
                type_name: column.type_name().map(str::to_owned),
            })
            .collect();
        let rows = answer
            .records()
            .iter()
            .map(|record| record.iter().map(values::text).collect::<Result<Row, _>>())
            .collect::<Result<Vec<Row>, DriverError>>()?;
        Ok(JobPage {
            columns,
            rows,
            next: answer.next_token().map(PageToken::new),
            rows_changed: None,
        })
    }

    async fn cancel(&self, job: &JobId) -> Result<(), DriverError> {
        self.client
            .cancel_statement()
            .id(job.as_str())
            .send()
            .await
            .map(drop)
            .map_err(|error| DriverError::Connection(refused(&error).into()))
    }
}

/// Redshift's catalog queries, sent through the session as statements of DbRover's own.
#[async_trait]
impl CatalogQueries for DataApi {
    async fn text_rows(&self, sql: &str, params: &[&str]) -> Result<Vec<TextRow>, DriverError> {
        let job = self.submit_with(sql, params).await?;
        self.wait(&job).await?;
        let mut rows = Vec::new();
        let mut after = None;
        loop {
            let page = self.page(&job, after.as_ref(), usize::MAX).await?;
            rows.extend(page.rows);
            match page.next {
                Some(next) => after = Some(next),
                None => return Ok(rows),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalog_querys_parameters_are_named_as_the_data_api_takes_them() {
        let (sql, parameters) = named_parameters(
            "SELECT 1 WHERE a = $1 AND b = $2 AND c = $10",
            &["x", "y", "", "", "", "", "", "", "", "z"],
        )
        .unwrap();
        assert_eq!(sql, "SELECT 1 WHERE a = :p1 AND b = :p2 AND c = :p10");
        let names: Vec<_> = parameters.iter().map(SqlParameter::name).collect();
        assert_eq!(names.len(), 10);
        assert_eq!((names[0], names[9]), ("p1", "p10"));
    }
}
