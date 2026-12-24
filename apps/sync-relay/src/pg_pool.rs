use parking_lot::Mutex;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_postgres::{Client, NoTls};

pub struct PgPool {
    database_url: String,
    idle: Arc<Mutex<Vec<Client>>>,
    permits: Arc<Semaphore>,
}

pub struct PgConn {
    client: Option<Client>,
    idle: Arc<Mutex<Vec<Client>>>,
    _permit: OwnedSemaphorePermit,
}

impl Deref for PgConn {
    type Target = Client;

    fn deref(&self) -> &Self::Target {
        self.client.as_ref().expect("pg conn held until drop")
    }
}

impl DerefMut for PgConn {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.client.as_mut().expect("pg conn held until drop")
    }
}

impl Drop for PgConn {
    fn drop(&mut self) {
        if let Some(client) = self.client.take()
            && !client.is_closed()
        {
            self.idle.lock().push(client);
        }
    }
}

impl PgPool {
    pub fn new(database_url: String, max_connections: usize) -> Self {
        PgPool {
            database_url,
            idle: Arc::new(Mutex::new(Vec::new())),
            permits: Arc::new(Semaphore::new(max_connections.max(1))),
        }
    }

    pub async fn get(&self) -> Result<PgConn, tokio_postgres::Error> {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .expect("pg pool semaphore open");
        while let Some(client) = self.idle.lock().pop() {
            if !client.is_closed() {
                return Ok(PgConn {
                    client: Some(client),
                    idle: Arc::clone(&self.idle),
                    _permit: permit,
                });
            }
        }
        let (client, connection) = tokio_postgres::connect(&self.database_url, NoTls).await?;
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                tracing::warn!("postgres connection closed: {err}");
            }
        });
        Ok(PgConn {
            client: Some(client),
            idle: Arc::clone(&self.idle),
            _permit: permit,
        })
    }
}
