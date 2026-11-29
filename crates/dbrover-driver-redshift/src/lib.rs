//! Amazon Redshift through the Redshift Data API, on AWS's own SDK (`docs/cloud-data.md`, C7f):
//! for a cluster or workgroup in a private network, which the Data API reaches over AWS's
//! HTTPS with the AWS sign-in alone, where PostgreSQL's protocol would need an SSH tunnel.
//!
//! A data source on this path is still a PostgreSQL one whose AWS IAM sign-in says
//! `connect_through = "data-api"`: its cluster or workgroup is read as C7b's sign-in reads it,
//! and its catalog is the one the network path lists, by the same queries
//! (`dbrover_driver_postgres::redshift`). Each statement is a Data API statement run as C0's
//! job ([`api`]), in a session the connection keeps, its values shown as text.

mod api;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
mod transaction;
mod values;

use std::sync::Arc;

use async_trait::async_trait;
use dbrover_cloud::aws::AwsSignIn;
use dbrover_core::{
    CancelHandle, CatalogMatches, CatalogNode, CatalogPath, CatalogSearch, CloudSignIn, Connection,
    ConnectionConfig, DriverError, Jobs, ManagedService, PostgresConfig, ProgressHandle,
    RedshiftUser, Rejection, RelationName, ResultCursor, ServerInfo, TableConstraints,
    TableDescription, TableName, TransactionStatus,
};
use dbrover_driver_postgres::redshift;

use crate::api::{DataApi, Place};
use crate::transaction::Outcome;

/// What Test connection calls the server.
const PRODUCT: &str = "Amazon Redshift";
/// In place of a version, which only a statement would ask for.
const VERSION: &str = "through the Data API";

/// Signs in as the data source's AWS IAM sign-in says, for its cluster or workgroup. Nothing
/// is sent yet: the session opens with the first statement, since every statement Redshift
/// Serverless runs is billed for a minute at least.
///
/// # Errors
///
/// [`DriverError::Connect`] when the data source doesn't go through the Data API, names no
/// cluster or workgroup, or its AWS sign-in can't be used.
pub async fn connect(config: &PostgresConfig) -> Result<RedshiftDataConnection, DriverError> {
    let connect_error = |message: String| DriverError::Connect(message.into());
    let data_source = ConnectionConfig::Postgres(config.clone());
    let redshift = data_source.redshift_data_api().ok_or_else(|| {
        connect_error("the data source doesn't go through the Redshift Data API".to_owned())
    })?;
    let Some(CloudSignIn::Aws {
        profile, region, ..
    }) = &config.server.cloud_sign_in
    else {
        return Err(connect_error(
            "the Redshift Data API signs in only with AWS IAM".to_owned(),
        ));
    };
    let server = &config.server;
    let endpoint = redshift
        .endpoint(&server.host)
        .map_err(|error| connect_error(error.to_string()))?;
    let region = match (region.as_str(), &endpoint.region) {
        ("", Some(from_host)) => from_host.as_str(),
        (region, _) => region,
    };
    let sdk_config =
        AwsSignIn::from_settings(redshift.credentials, profile, region, &redshift.endpoint)
            .sdk_config()
            .await
            .map_err(|error| DriverError::Connect(Box::new(error)))?;
    let place = Place {
        target: endpoint.target,
        database: server.database.clone(),
        database_user: match redshift.user {
            RedshiftUser::IamIdentity => None,
            RedshiftUser::DatabaseUser { .. } => Some(server.user.clone()),
        },
    };
    let api = Arc::new(DataApi::new(
        aws_sdk_redshiftdata::Client::new(&sdk_config),
        place,
        config.stop_after,
    ));
    Ok(RedshiftDataConnection {
        jobs: Jobs::new(Arc::clone(&api) as Arc<dyn dbrover_core::JobService>),
        api,
        server_info: ServerInfo::new(PRODUCT, VERSION).on_service(Some(ManagedService::Redshift)),
        transaction: TransactionStatus::Idle,
    })
}

/// A console's or the explorer's connection to Redshift through the Data API: one session.
pub struct RedshiftDataConnection {
    api: Arc<DataApi>,
    jobs: Arc<Jobs>,
    server_info: ServerInfo,
    transaction: TransactionStatus,
}

#[async_trait]
impl Connection for RedshiftDataConnection {
    fn server_info(&self) -> &ServerInfo {
        &self.server_info
    }

    async fn ping(&mut self) -> Result<(), DriverError> {
        let cursor = self.jobs.execute("SELECT 1").await?;
        cursor.finish().await.map(drop)
    }

    async fn children(&mut self, path: &CatalogPath) -> Result<Vec<CatalogNode>, DriverError> {
        redshift::children(&*self.api, path).await
    }

    async fn search_catalog(
        &mut self,
        search: &CatalogSearch,
    ) -> Result<Option<CatalogMatches>, DriverError> {
        redshift::search(&*self.api, search).await.map(Some)
    }

    async fn definition(&mut self, path: &CatalogPath) -> Result<String, DriverError> {
        redshift::definition(&*self.api, path).await
    }

    async fn execute(&mut self, sql: &str) -> Result<Box<dyn ResultCursor>, DriverError> {
        let result = self.jobs.execute(sql).await;
        let outcome = match &result {
            Ok(_) => Outcome::Succeeded,
            Err(_) => Outcome::Failed,
        };
        self.transaction = transaction::after(self.transaction, sql, outcome);
        result
    }

    /// Read from the catalog the explorer shows, a schema or a table at a time (W16g).
    async fn searchable_tables(
        &mut self,
        tables: &dbrover_core::TablesToSearch,
    ) -> Result<Vec<dbrover_core::SearchableTable>, DriverError> {
        dbrover_core::searchable_tables_from_catalog(self, tables).await
    }

    /// `None`, so rows open read-only, as over the network: Redshift doesn't enforce its keys.
    async fn describe_table(
        &mut self,
        _table: &RelationName,
    ) -> Result<Option<TableDescription>, DriverError> {
        Ok(None)
    }

    async fn describe_constraints(
        &mut self,
        _table: &TableName,
    ) -> Result<TableConstraints, DriverError> {
        Ok(TableConstraints::default())
    }

    /// `None`, always: checking a statement would run one, billed on Serverless, each time
    /// the console pauses. Redshift's own errors show when the statement runs.
    async fn validate(&mut self, _sql: &str) -> Result<Option<Rejection>, DriverError> {
        Ok(None)
    }

    async fn transaction_status(&mut self) -> Result<TransactionStatus, DriverError> {
        Ok(self.transaction)
    }

    fn cancel_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::clone(&self.jobs) as Arc<dyn CancelHandle>
    }

    fn progress_handle(&self) -> Option<Arc<dyn ProgressHandle>> {
        Some(Arc::clone(&self.jobs) as Arc<dyn ProgressHandle>)
    }

    /// Nothing to close: the Data API has no call that ends a session, which Redshift ends
    /// itself an hour after its last statement.
    async fn close(self: Box<Self>) -> Result<(), DriverError> {
        Ok(())
    }
}
