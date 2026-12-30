//! Noticing that a session's connection is gone, whichever request, cursor or ping found out,
//! and answering what was asked of a connection that is gone.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use dbrover_core::{
    CancelHandle, CatalogMatches, CatalogNode, CatalogPath, CatalogSearch, Cell, ChildrenPage,
    ChildrenQuery, ColumnInfo, Connection, CostEstimate, DriverError, JobProgress, KeptInGrid,
    PrincipalDescription, ProgressHandle, Rejection, RelationName, ResultCursor, ResultShape,
    RoleDescription, Row, SchemaDescription, SearchableTable, ServerActivity, ServerInfo,
    SessionId, SessionStop, StopOutcome, TableConstraints, TableDescription, TableDetail,
    TableName, TablesToSearch, TransactionStatus, UserManagement, describe_error,
};

use super::{SessionContext, SessionOwner, SessionRequest};
use crate::driver_panic::caught;
use crate::{
    DdlFailure, DescribedTable, EditFailure, Event, ExportAll, ImportFailure, RunOutcome,
    SearchEnd, StatementCheck, StatementFailure, TableExport,
};

/// Why the connection was lost, once a call has reported [`DriverError::Lost`]. Shared with
/// the cursors the connection hands out, since a cursor may be what finds out.
#[derive(Debug, Clone, Default)]
pub(super) struct Loss(Arc<Mutex<Option<String>>>);

impl Loss {
    pub(super) fn reason(&self) -> Option<String> {
        self.lock().clone()
    }

    /// Passes on what `call` gives, noting the first loss it reports. The reason is the driver's own
    /// error, without `DriverError::Lost`'s "the connection was lost", which whoever shows
    /// the reason says in their own words.
    ///
    /// A call that panics loses the connection too: what it left behind can't be trusted.
    async fn watch<T>(
        &self,
        call: impl Future<Output = Result<T, DriverError>>,
    ) -> Result<T, DriverError> {
        let result = caught(call)
            .await
            .unwrap_or_else(|panic| Err(DriverError::Lost(Box::new(panic))));
        if let Err(DriverError::Lost(source)) = &result {
            self.lock()
                .get_or_insert_with(|| describe_error(source.as_ref()));
        }
        result
    }

    /// A panic while holding the lock can't leave an `Option` half-written.
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A session's connection, reporting every loss to its [`Loss`].
pub(super) struct Watched {
    connection: Box<dyn Connection>,
    loss: Loss,
}

impl Watched {
    pub(super) fn new(connection: Box<dyn Connection>, loss: Loss) -> Self {
        Self { connection, loss }
    }
}

#[async_trait]
impl Connection for Watched {
    fn server_info(&self) -> &ServerInfo {
        self.connection.server_info()
    }

    async fn ping(&mut self) -> Result<(), DriverError> {
        self.loss.watch(self.connection.ping()).await
    }

    async fn children(&mut self, path: &CatalogPath) -> Result<Vec<CatalogNode>, DriverError> {
        self.loss.watch(self.connection.children(path)).await
    }

    async fn children_page(
        &mut self,
        path: &CatalogPath,
        query: &ChildrenQuery,
    ) -> Result<ChildrenPage, DriverError> {
        self.loss
            .watch(self.connection.children_page(path, query))
            .await
    }

    async fn search_catalog(
        &mut self,
        search: &CatalogSearch,
    ) -> Result<Option<CatalogMatches>, DriverError> {
        self.loss
            .watch(self.connection.search_catalog(search))
            .await
    }

    async fn definition(&mut self, path: &CatalogPath) -> Result<String, DriverError> {
        self.loss.watch(self.connection.definition(path)).await
    }

    async fn execute(&mut self, sql: &str) -> Result<Box<dyn ResultCursor>, DriverError> {
        let cursor = self.loss.watch(self.connection.execute(sql)).await?;
        Ok(Box::new(WatchedCursor {
            cursor,
            loss: self.loss.clone(),
        }))
    }

    async fn execute_bound(
        &mut self,
        sql: &str,
        values: &[Cell],
    ) -> Result<Box<dyn ResultCursor>, DriverError> {
        let cursor = self
            .loss
            .watch(self.connection.execute_bound(sql, values))
            .await?;
        Ok(Box::new(WatchedCursor {
            cursor,
            loss: self.loss.clone(),
        }))
    }

    async fn describe_table(
        &mut self,
        table: &RelationName,
    ) -> Result<Option<TableDescription>, DriverError> {
        self.loss.watch(self.connection.describe_table(table)).await
    }

    async fn describe_constraints(
        &mut self,
        table: &TableName,
    ) -> Result<TableConstraints, DriverError> {
        self.loss
            .watch(self.connection.describe_constraints(table))
            .await
    }

    async fn describe_role(&mut self, path: &CatalogPath) -> Result<RoleDescription, DriverError> {
        self.loss.watch(self.connection.describe_role(path)).await
    }

    async fn user_management(&mut self) -> Result<UserManagement, DriverError> {
        self.loss.watch(self.connection.user_management()).await
    }

    async fn describe_principal(
        &mut self,
        path: &CatalogPath,
    ) -> Result<PrincipalDescription, DriverError> {
        self.loss
            .watch(self.connection.describe_principal(path))
            .await
    }

    async fn describe_table_detail(
        &mut self,
        table: &TableName,
    ) -> Result<TableDetail, DriverError> {
        self.loss
            .watch(self.connection.describe_table_detail(table))
            .await
    }

    async fn describe_schema(
        &mut self,
        schema: &str,
    ) -> Result<Option<SchemaDescription>, DriverError> {
        self.loss
            .watch(self.connection.describe_schema(schema))
            .await
    }

    async fn searchable_tables(
        &mut self,
        tables: &TablesToSearch,
    ) -> Result<Vec<SearchableTable>, DriverError> {
        self.loss
            .watch(self.connection.searchable_tables(tables))
            .await
    }

    async fn server_activity(&mut self) -> Result<ServerActivity, DriverError> {
        self.loss.watch(self.connection.server_activity()).await
    }

    async fn stop_session(&mut self, stop: &SessionStop) -> Result<StopOutcome, DriverError> {
        self.loss.watch(self.connection.stop_session(stop)).await
    }

    async fn own_session(&mut self) -> Result<Option<SessionId>, DriverError> {
        self.loss.watch(self.connection.own_session()).await
    }

    async fn validate(&mut self, sql: &str) -> Result<Option<Rejection>, DriverError> {
        self.loss.watch(self.connection.validate(sql)).await
    }

    async fn estimate_cost(
        &mut self,
        statement: &str,
    ) -> Result<Option<CostEstimate>, DriverError> {
        self.loss
            .watch(self.connection.estimate_cost(statement))
            .await
    }

    fn allow_next_past_limit(&mut self) {
        self.connection.allow_next_past_limit();
    }

    fn keep_in_grid(&mut self, kept: KeptInGrid) {
        self.connection.keep_in_grid(kept);
    }

    async fn transaction_status(&mut self) -> Result<TransactionStatus, DriverError> {
        self.loss.watch(self.connection.transaction_status()).await
    }

    fn cancel_handle(&self) -> Arc<dyn CancelHandle> {
        self.connection.cancel_handle()
    }

    fn progress_handle(&self) -> Option<Arc<dyn ProgressHandle>> {
        self.connection.progress_handle()
    }

    async fn close(self: Box<Self>) -> Result<(), DriverError> {
        self.loss.watch(self.connection.close()).await
    }
}

struct WatchedCursor {
    cursor: Box<dyn ResultCursor>,
    loss: Loss,
}

#[async_trait]
impl ResultCursor for WatchedCursor {
    fn columns(&self) -> &[ColumnInfo] {
        self.cursor.columns()
    }

    fn shape(&self) -> ResultShape {
        self.cursor.shape()
    }

    async fn next_page(&mut self, max_rows: usize) -> Result<Vec<Row>, DriverError> {
        self.loss.watch(self.cursor.next_page(max_rows)).await
    }

    fn is_exhausted(&self) -> bool {
        self.cursor.is_exhausted()
    }

    fn progress(&self) -> Option<JobProgress> {
        self.cursor.progress()
    }

    async fn finish(self: Box<Self>) -> Result<Option<u64>, DriverError> {
        let Self { cursor, loss } = *self;
        loss.watch(cursor.finish()).await
    }
}

/// Answers a request the lost connection can't serve, so the UI isn't left waiting.
pub(super) fn refuse(context: &SessionContext, request: SessionRequest, reason: &str) {
    let message = format!("the connection was lost ({reason}); reconnect to go on");
    let console = match context.owner {
        SessionOwner::Console(console) => Some(console),
        SessionOwner::Explorer(_) | SessionOwner::Activity(_) | SessionOwner::DataSearch(_) => None,
    };
    let id = context.data_source.id;
    let event = match (request, console) {
        (SessionRequest::Execute(script), _) => {
            context.send(Event::StatementFinished {
                run: script.run,
                statement: 0,
                result: Err(StatementFailure {
                    message,
                    position: None,
                }),
            });
            Event::RunFinished {
                run: script.run,
                outcome: RunOutcome::Failed,
                elapsed: std::time::Duration::ZERO,
            }
        }
        (SessionRequest::EndTransaction(_), Some(console)) => Event::TransactionEnded {
            console,
            result: Err(message),
        },
        (SessionRequest::ApplyEdits(_), Some(console)) => Event::EditsApplied {
            console,
            result: Err(EditFailure {
                statement: None,
                message,
            }),
        },
        (SessionRequest::ExportAll(ExportAll { path, .. }), _)
        | (SessionRequest::ExportTable(TableExport { path, .. }), _) => Event::ExportFinished {
            exporter: context.owner.exporter(),
            path,
            result: Err(message),
        },
        (SessionRequest::Validate(statements), Some(console)) => Event::StatementsValidated {
            console,
            results: statements
                .into_iter()
                .map(|sql| (sql, StatementCheck::Skipped))
                .collect(),
        },
        (SessionRequest::Children(path, query), _) => Event::ChildrenLoaded {
            id,
            path,
            query,
            result: Err(message),
        },
        (SessionRequest::Search(search), _) => Event::CatalogSearched {
            id,
            search,
            result: Err(message),
        },
        (SessionRequest::Definition(path), _) => Event::DefinitionLoaded {
            id,
            path,
            result: Err(message),
        },
        (SessionRequest::DescribeTable(table), _) => Event::TableDescribed {
            data_source: id,
            table,
            result: Err(message),
        },
        (SessionRequest::DescribeTables(tables), _) => Event::TablesDescribed {
            data_source: id,
            tables: tables
                .into_iter()
                .map(|table| DescribedTable {
                    table,
                    result: Err(message.clone()),
                })
                .collect(),
        },
        (SessionRequest::ReadValue(read, _), _) => Event::ValueRead {
            read,
            result: Err(message),
        },
        (SessionRequest::DescribeRole(path), _) => Event::RoleDescribed {
            data_source: id,
            path,
            result: Err(message),
        },
        (SessionRequest::DescribePrincipal(path), _) => Event::PrincipalDescribed {
            data_source: id,
            path,
            result: Err(message),
        },
        (SessionRequest::LoadUserManagement, _) => Event::UserManagementLoaded {
            data_source: id,
            result: Err(message),
        },
        (SessionRequest::ApplyDdl(_), _) => Event::DdlApplied {
            data_source: id,
            result: Err(DdlFailure {
                statement: None,
                message,
                applied: 0,
            }),
        },
        (SessionRequest::ImportRows(_), _) => Event::RowsImported {
            data_source: id,
            result: Err(ImportFailure {
                lines: None,
                message,
            }),
        },
        (SessionRequest::Ddl(path, _), _) => Event::DdlLoaded {
            data_source: id,
            path,
            result: Err(message),
            left_out: None,
        },
        (SessionRequest::LoadDdlScope(path), _) => Event::DdlScopeLoaded {
            data_source: id,
            path,
            result: Err(message),
        },
        (SessionRequest::LoadTable(path), _) => Event::TableLoaded {
            data_source: id,
            path,
            result: Err(message),
        },
        (SessionRequest::DescribeSchema(schema), _) => Event::SchemaDescribed {
            data_source: id,
            schema,
            result: Err(message),
        },
        (SessionRequest::SaveSchemaSnapshot { schema, path }, _) => Event::SchemaSnapshotSaved {
            data_source: id,
            schema,
            path,
            result: Err(message),
        },
        (SessionRequest::ReadActivity, _) => Event::ActivityRead {
            data_source: id,
            result: Err(message),
        },
        (SessionRequest::StopSession(session, kind), _) => Event::SessionStopped {
            data_source: id,
            session,
            kind,
            result: Err(message),
        },
        (SessionRequest::PlanSearch { run, .. }, _) => Event::DataSearchPlanned {
            data_source: id,
            run,
            result: Err(message),
        },
        (SessionRequest::ListSearchTables(_), _) => Event::SearchTablesListed {
            data_source: id,
            result: Err(message),
        },
        (SessionRequest::RunSearch(run), _) => Event::DataSearchEnded {
            data_source: id,
            run,
            end: SearchEnd::Failed(message),
        },
        // Rows to fetch were the lost connection's; the explorer never edits or ends a
        // transaction.
        (
            SessionRequest::FetchMore(_)
            | SessionRequest::EndTransaction(_)
            | SessionRequest::ApplyEdits(_)
            | SessionRequest::Validate(_),
            _,
        ) => return,
    };
    context.send(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cursor whose driver panics on the first page, as on a value it can't write.
    struct Panicking;

    #[async_trait]
    impl ResultCursor for Panicking {
        fn columns(&self) -> &[ColumnInfo] {
            &[]
        }

        async fn next_page(&mut self, _max_rows: usize) -> Result<Vec<Row>, DriverError> {
            panic!("no such day")
        }

        fn is_exhausted(&self) -> bool {
            false
        }

        async fn finish(self: Box<Self>) -> Result<Option<u64>, DriverError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn a_driver_that_panics_loses_the_connection() {
        let loss = Loss::default();
        let mut cursor = WatchedCursor {
            cursor: Box::new(Panicking),
            loss: loss.clone(),
        };
        let failure = cursor.next_page(10).await.unwrap_err();
        let reason = "DbRover failed on what the server sent: no such day";
        assert_eq!(
            describe_error(&failure),
            format!("the connection was lost: {reason}")
        );
        assert_eq!(loss.reason().as_deref(), Some(reason));
    }
}
