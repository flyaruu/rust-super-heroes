use std::{env, result::Result, str::FromStr};

use location::{
    DeleteAllLocationsResponse, HelloReply, LocationsList,
    locations_server::{Locations, LocationsServer},
};
use log::info;
use sqlx::{
    Pool, Sqlite, query, query_as, query_scalar,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use superhero_types::location::SqlLocation;
use tonic::{Request, Response, Status, transport::Server};

const LOCATIONS_SQL: &str =
    include_str!("../../../database/locations-db/init/initialize-tables.sql");

pub const LISTEN_HOST: &str = "[::]";
pub const LISTEN_PORT: u16 = 50051;

pub mod location {
    tonic::include_proto!("io.quarkus.sample.superheroes.location.v1");
}

pub struct MyLocations {
    pub pool: Pool<Sqlite>,
}

#[tonic::async_trait]
impl Locations for MyLocations {
    #[allow(
        mismatched_lifetime_syntaxes,
        clippy::type_complexity,
        clippy::type_repetition_in_bounds
    )]
    async fn get_random_location(
        &self,
        _request: Request<location::RandomLocationRequest>,
    ) -> Result<tonic::Response<location::Location>, tonic::Status> {
        let random = get_random_location(&self.pool)
            .await
            .map_err(|e| Status::from_error(Box::new(e)))?;
        Ok(Response::new(random.into()))
    }

    async fn delete_all_locations(
        &self,
        _request: tonic::Request<location::DeleteAllLocationsRequest>,
    ) -> Result<tonic::Response<location::DeleteAllLocationsResponse>, tonic::Status> {
        delete_all_locations(&self.pool)
            .await
            .map_err(|e| Status::from_error(Box::new(e)))?;
        Ok(Response::new(DeleteAllLocationsResponse {}))
    }

    async fn get_location_by_name(
        &self,
        request: tonic::Request<location::GetLocationRequest>,
    ) -> Result<tonic::Response<location::Location>, tonic::Status> {
        let location = get_location_by_name(&self.pool, &request.into_inner().name)
            .await
            .map_err(|e| Status::from_error(Box::new(e)))?
            .ok_or_else(|| tonic::Status::not_found("Can't find location"))?;
        Ok(Response::new(location.into()))
    }

    async fn replace_all_locations(
        &self,
        _request: tonic::Request<location::LocationsList>,
    ) -> Result<tonic::Response<location::ReplaceAllLocationsResponse>, tonic::Status> {
        todo!()
    }

    async fn hello(
        &self,
        _request: tonic::Request<location::HelloRequest>,
    ) -> Result<tonic::Response<location::HelloReply>, tonic::Status> {
        Ok(Response::new(HelloReply::default()))
    }

    async fn get_all_locations(
        &self,
        _request: tonic::Request<location::AllLocationsRequest>,
    ) -> Result<tonic::Response<LocationsList>, tonic::Status> {
        let all = get_all_locations(&self.pool)
            .await
            .map_err(|e| tonic::Status::from_error(Box::new(e)))?;
        let items: Vec<location::Location> = all.into_iter().map(|item| item.into()).collect();
        Ok(Response::new(LocationsList { locations: items }))
    }
}

impl From<SqlLocation> for location::Location {
    fn from(value: SqlLocation) -> Self {
        Self {
            name: value.name,
            description: value.description,
            picture: value.picture,
            r#type: 0,
        }
    }
}

impl From<location::Location> for SqlLocation {
    fn from(value: location::Location) -> Self {
        SqlLocation {
            description: value.description,
            name: value.name,
            picture: value.picture,
        }
    }
}

pub async fn get_random_location(pool: &Pool<Sqlite>) -> Result<SqlLocation, sqlx::Error> {
    query_as("select * from locations order by random() limit 1")
        .fetch_one(pool)
        .await
}

pub async fn get_all_locations(pool: &Pool<Sqlite>) -> Result<Vec<SqlLocation>, sqlx::Error> {
    query_as("select * from locations").fetch_all(pool).await
}

pub async fn get_location_by_name(
    pool: &Pool<Sqlite>,
    name: &str,
) -> Result<Option<SqlLocation>, sqlx::Error> {
    query_as("select * from locations where name=? limit 1")
        .bind(name)
        .fetch_optional(pool)
        .await
}

pub async fn delete_all_locations(pool: &Pool<Sqlite>) -> Result<(), sqlx::Error> {
    query("delete from locations").execute(pool).await?;
    Ok(())
}

const DEFAULT_DATABASE_URL: &str = "sqlite:///tmp/db/locations.db";

pub async fn initialize() -> MyLocations {
    let database_url =
        env::var("LOCATIONS_DATABASE_URL").unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned());
    let options = SqliteConnectOptions::from_str(&database_url)
        .unwrap()
        .create_if_missing(true);

    let pool_options = if database_url == "sqlite::memory:" {
        SqlitePoolOptions::new().max_connections(1)
    } else {
        SqlitePoolOptions::new()
    };
    let pool = pool_options.connect_with(options).await.unwrap();
    initialize_locations(&pool).await;

    MyLocations { pool }
}

pub async fn run_server(core: MyLocations) {
    let listen_address = format!("{}:{}", LISTEN_HOST, LISTEN_PORT);
    info!(
        "SQLite locations database initialized, starting gRPC locations service on host={} port={}",
        LISTEN_HOST, LISTEN_PORT
    );
    let addr = listen_address.parse().unwrap();
    Server::builder()
        .add_service(LocationsServer::new(core))
        .serve(addr)
        .await
        .unwrap();
}

async fn initialize_locations(pool: &Pool<Sqlite>) {
    sqlx::raw_sql(
        r#"
        CREATE TABLE IF NOT EXISTS locations (
          id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
          description TEXT,
          name TEXT NOT NULL UNIQUE,
          picture TEXT,
          type TEXT NOT NULL
        );
        "#,
    )
    .execute(pool)
    .await
    .unwrap();

    let location_count: i64 = query_scalar("SELECT COUNT(*) FROM locations")
        .fetch_one(pool)
        .await
        .unwrap();
    if location_count == 0 {
        for statement in LOCATIONS_SQL.split(';') {
            let Some(insert_start) = statement.find("INSERT INTO") else {
                continue;
            };
            let statement = statement[insert_start..].trim();
            sqlx::query(statement).execute(pool).await.unwrap();
        }
    }
}
