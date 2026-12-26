//! The folder of the user's devices on an IMAP server.

use std::collections::HashMap;

use mail_parser::MessageParser;

use super::sync::ImapSync;
use super::{Client, encode_utf7, folders};
use crate::devices::{FOLDER, HEADER, Shelf};
use crate::sync::SyncError;

/// The number of the folder and that of the message in it: together they never change meaning.
fn id_of(validity: u32, uid: u32) -> String {
    format!("{validity}-{uid}")
}

fn uid_of(id: &str, validity: u32) -> Option<u32> {
    let (v, uid) = id.split_once('-')?;
    (v.parse() == Ok(validity)).then(|| uid.parse().ok())?
}

/// Path of the folder, and whether it is there.
async fn place(imap: &mut Client) -> Result<(String, bool), SyncError> {
    let listed = imap.list().await?;
    let path = format!("{}{}", folders::prefix(&listed), encode_utf7(FOLDER));
    let there = listed.iter().any(|l| l.raw_name == path);
    Ok((path, there))
}

/// The UIDs of `ids` in the open folder.
fn uids(ids: &[String], validity: u32) -> Vec<u32> {
    ids.iter().filter_map(|id| uid_of(id, validity)).collect()
}

impl Shelf for ImapSync {
    async fn list(&self) -> Result<Vec<String>, SyncError> {
        let mut imap = self.side().await?;
        let (path, there) = place(&mut imap).await?;
        if !there {
            return Ok(Vec::new());
        }
        let opened = imap.examine(&path).await?;
        if opened.exists == 0 {
            return Ok(Vec::new());
        }
        Ok(imap
            .uid_search("UNDELETED")
            .await?
            .into_iter()
            .map(|uid| id_of(opened.uid_validity, uid))
            .collect())
    }

    async fn names(&self, ids: &[String]) -> Result<HashMap<String, String>, SyncError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut imap = self.side().await?;
        let (path, _) = place(&mut imap).await?;
        let validity = imap.examine(&path).await?.uid_validity;
        let items = format!("UID BODY.PEEK[HEADER.FIELDS ({HEADER})]");
        Ok(imap
            .uid_fetch(&uids(ids, validity), &items)
            .await?
            .iter()
            .filter_map(|f| {
                let headers = MessageParser::default().parse_headers(f.header_fields()?)?;
                let name = headers.header_raw(HEADER)?.trim().to_owned();
                Some((id_of(validity, f.uid), name))
            })
            .collect())
    }

    async fn read(&self, id: &str) -> Result<Option<Vec<u8>>, SyncError> {
        let mut imap = self.side().await?;
        let (path, _) = place(&mut imap).await?;
        let validity = imap.examine(&path).await?.uid_validity;
        let Some(uid) = uid_of(id, validity) else {
            return Ok(None);
        };
        Ok(imap
            .uid_fetch(&[uid], "UID BODY.PEEK[]")
            .await?
            .first()
            .and_then(|f| f.section("").map(<[u8]>::to_vec)))
    }

    async fn add(&self, mime: &[u8]) -> Result<(), SyncError> {
        let mut imap = self.side().await?;
        let (path, there) = place(&mut imap).await?;
        if !there {
            imap.create(&path).await?;
        }
        imap.append(&path, "\\Seen", mime).await?;
        Ok(())
    }

    async fn remove(&self, ids: &[String]) -> Result<(), SyncError> {
        let mut imap = self.side().await?;
        let (path, there) = place(&mut imap).await?;
        if !there {
            return Ok(());
        }
        let validity = imap.examine(&path).await?.uid_validity;
        imap.select(&path).await?;
        Ok(imap.erase(&uids(ids, validity)).await?)
    }
}
