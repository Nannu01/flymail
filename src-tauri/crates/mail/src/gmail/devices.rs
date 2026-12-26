//! The folder of the user's devices as a hidden label.

use std::collections::HashMap;

use futures_util::{StreamExt as _, TryStreamExt as _, stream};

use super::api::GmailError;
use super::sync::GmailSync;
use crate::devices::{FOLDER, HEADER, Shelf};
use crate::sync::SyncError;

impl GmailSync {
    async fn devices_label(&self) -> Result<Option<String>, SyncError> {
        Ok(self
            .client
            .labels()
            .await?
            .into_iter()
            .find(|l| l.name == FOLDER)
            .map(|l| l.id))
    }
}

impl Shelf for GmailSync {
    async fn list(&self) -> Result<Vec<String>, SyncError> {
        match self.devices_label().await? {
            Some(label) => Ok(self.client.labeled(&label).await?),
            None => Ok(Vec::new()),
        }
    }

    async fn names(&self, ids: &[String]) -> Result<HashMap<String, String>, SyncError> {
        let found: Vec<Option<(String, String)>> = stream::iter(ids.to_vec())
            .map(|id| async move {
                match self.client.message_header(&id, HEADER).await {
                    Ok(name) => Ok(name.map(|n| (id, n))),
                    Err(GmailError::NotFound) => Ok(None),
                    Err(e) => Err(e),
                }
            })
            .buffer_unordered(4)
            .try_collect()
            .await?;
        Ok(found.into_iter().flatten().collect())
    }

    async fn read(&self, id: &str) -> Result<Option<Vec<u8>>, SyncError> {
        match self.client.message_raw(id).await {
            Ok(mime) => Ok(Some(mime)),
            Err(GmailError::NotFound) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    async fn add(&self, mime: &[u8]) -> Result<(), SyncError> {
        let label = match self.devices_label().await? {
            Some(label) => label,
            None => self.client.create_hidden_label(FOLDER).await?,
        };
        Ok(self.client.insert(mime, &label).await?)
    }

    async fn remove(&self, ids: &[String]) -> Result<(), SyncError> {
        for id in ids {
            match self.client.delete_message(id).await {
                Ok(()) | Err(GmailError::NotFound) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}
