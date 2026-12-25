//! Google People API v1: the contacts, and the addresses Google remembers by itself.

use flymail_auth::api::{ApiError, GoogleApi};
use flymail_core::mail::Address;
use flymail_core::pim::{ContactFields, Labeled};
use flymail_store::contacts::{ContactRecord, Photo};
use reqwest::Method;
use serde_json::{Map, Value, json};
use url::Url;

const FIELDS: &str = "names,nicknames,organizations,emailAddresses,phoneNumbers,addresses,\
                      birthdays,biographies,photos,clientData,metadata";
/// Marks the contacts made here, to recognize one whose creation got no answer.
const MARK: &str = "flymail";

#[derive(Debug, Clone)]
pub struct People {
    api: GoogleApi,
    base: Url,
}

#[derive(Debug)]
pub enum Item {
    Contact {
        record: Box<ContactRecord>,
        /// The name it had here before Google gave it one.
        mark: Option<String>,
    },
    Gone(String),
}

#[derive(Debug, Default)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_page: Option<String>,
    pub sync_token: Option<String>,
}

fn all<'a>(p: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    p[key].as_array().into_iter().flatten()
}

/// Written in the contact, and not taken from the person's own Google profile.
fn is_own(v: &Value) -> bool {
    let kind = &v["metadata"]["source"]["type"];
    kind.is_null() || kind == "CONTACT"
}

fn first<'a>(p: &'a Value, key: &str) -> &'a Value {
    all(p, key)
        .find(|v| is_own(v))
        .or_else(|| all(p, key).next())
        .unwrap_or(&Value::Null)
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_owned()
}

fn labeled(p: &Value, key: &str, value: &str) -> Vec<Labeled> {
    all(p, key)
        .map(|v| Labeled {
            label: match v["type"].as_str().unwrap_or_default() {
                "homeFax" | "workFax" | "otherFax" => "fax".into(),
                other => other.to_owned(),
            },
            value: text(v, value),
        })
        .filter(|l| !l.value.is_empty())
        .collect()
}

fn birthday(person: &Value) -> String {
    let date = &first(person, "birthdays")["date"];
    let part = |key: &str| date[key].as_u64().unwrap_or(0);
    match (part("year"), part("month"), part("day")) {
        (_, 0, _) | (_, _, 0) => String::new(),
        (0, month, day) => format!("--{month:02}-{day:02}"),
        (year, month, day) => format!("{year:04}-{month:02}-{day:02}"),
    }
}

#[must_use]
pub fn read_fields(p: &Value) -> ContactFields {
    let name = first(p, "names");
    let job = first(p, "organizations");
    let given = [text(name, "givenName"), text(name, "middleName")].join(" ");
    ContactFields {
        given_name: given.trim().to_owned(),
        family_name: text(name, "familyName"),
        nickname: text(first(p, "nicknames"), "value"),
        organization: text(job, "name"),
        job_title: text(job, "title"),
        emails: labeled(p, "emailAddresses", "value"),
        phones: labeled(p, "phoneNumbers", "value"),
        addresses: labeled(p, "addresses", "formattedValue"),
        birthday: birthday(p),
        notes: text(first(p, "biographies"), "value"),
    }
}

fn read(p: &Value) -> Option<Item> {
    let id = p["resourceName"].as_str()?.to_owned();
    if p["metadata"]["deleted"] == true {
        return Some(Item::Gone(id));
    }
    let photo = all(p, "photos")
        .find(|v| v["default"] != true)
        .and_then(|v| v["url"].as_str());
    Some(Item::Contact {
        mark: all(p, "clientData")
            .find(|d| d["key"] == MARK)
            .and_then(|d| d["value"].as_str().map(str::to_owned)),
        record: Box::new(ContactRecord {
            remote_id: id,
            etag: p["etag"].as_str().map(str::to_owned),
            raw: None,
            fields: read_fields(p),
            photo: photo.map_or(Photo::None, |u| Photo::Url(u.to_owned())),
        }),
    })
}

/// A list with the changes of the user: what stays keeps everything Google knows about it.
fn write_list(p: &Value, key: &str, value: &str, new: &[Labeled]) -> Value {
    let out: Vec<Value> = new
        .iter()
        .filter(|l| !l.value.trim().is_empty())
        .map(|l| {
            let known = all(p, key).find(|v| is_own(v) && text(v, value) == l.value);
            let mut v = known.cloned().unwrap_or_else(|| json!({ value: l.value }));
            let same =
                v["type"] == l.label || (l.label == "fax" && text(&v, "type").ends_with("Fax"));
            if !same {
                v["type"] = json!(if l.label == "fax" {
                    "homeFax"
                } else {
                    &l.label
                });
                if let Some(o) = v.as_object_mut() {
                    o.remove("formattedType");
                }
            }
            v
        })
        .collect();
    json!(out)
}

/// The fields that differ, as the API wants them. `p` is the contact on the server.
fn write(p: &Value, old: &ContactFields, new: &ContactFields) -> Map<String, Value> {
    let mut out = Map::new();
    let one = |key: &str, value: &str| {
        if value.trim().is_empty() {
            json!([])
        } else {
            json!([{ key: value.trim() }])
        }
    };
    if (&old.given_name, &old.family_name) != (&new.given_name, &new.family_name) {
        let mut name = first(p, "names").clone();
        if !name.is_object() || !is_own(&name) {
            name = json!({});
        }
        for gone in [
            "middleName",
            "displayName",
            "displayNameLastFirst",
            "unstructuredName",
        ] {
            if let Some(o) = name.as_object_mut() {
                o.remove(gone);
            }
        }
        name["givenName"] = json!(new.given_name.trim());
        name["familyName"] = json!(new.family_name.trim());
        out.insert("names".into(), json!([name]));
    }
    if (&old.organization, &old.job_title) != (&new.organization, &new.job_title) {
        let mut jobs: Vec<Value> = all(p, "organizations")
            .filter(|v| is_own(v))
            .cloned()
            .collect();
        if jobs.is_empty() {
            jobs.push(json!({}));
        }
        jobs[0]["name"] = json!(new.organization.trim());
        jobs[0]["title"] = json!(new.job_title.trim());
        if new.organization.trim().is_empty() && new.job_title.trim().is_empty() {
            jobs.remove(0);
        }
        out.insert("organizations".into(), json!(jobs));
    }
    if old.nickname != new.nickname {
        out.insert("nicknames".into(), one("value", &new.nickname));
    }
    if old.notes != new.notes {
        out.insert("biographies".into(), one("value", &new.notes));
    }
    if old.birthday != new.birthday {
        let mut parts = new.birthday.trim_start_matches("--").rsplit('-');
        let mut next = || parts.next().and_then(|s| s.parse::<u32>().ok());
        let (day, month, year) = (next(), next(), next());
        let date = match (day, month) {
            (Some(d), Some(m)) => {
                json!([{ "date": { "year": year.unwrap_or(0), "month": m, "day": d } }])
            }
            _ => json!([]),
        };
        out.insert("birthdays".into(), date);
    }
    for (key, value, a, b) in [
        ("emailAddresses", "value", &old.emails, &new.emails),
        ("phoneNumbers", "value", &old.phones, &new.phones),
        (
            "addresses",
            "formattedValue",
            &old.addresses,
            &new.addresses,
        ),
    ] {
        if a != b {
            out.insert(key.into(), write_list(p, key, value, b));
        }
    }
    out
}

impl People {
    #[must_use]
    pub fn new(api: GoogleApi) -> Self {
        let base = Url::parse("https://people.googleapis.com/v1/").expect("static URL");
        Self::with_base(api, base)
    }

    #[must_use]
    pub fn with_base(api: GoogleApi, base: Url) -> Self {
        Self { api, base }
    }

    #[must_use]
    pub fn api(&self) -> &GoogleApi {
        &self.api
    }

    fn url(&self, path: &str, query: &[(&str, &str)]) -> Url {
        // Resource names ("people/c123") are paths; the verb comes after a colon.
        let mut url = self.base.clone();
        url.set_path(&format!("{}{path}", self.base.path()));
        url.query_pairs_mut().extend_pairs(query);
        url
    }

    pub async fn changes(
        &self,
        token: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page<Item>, ApiError> {
        let mut query = vec![
            ("personFields", FIELDS),
            ("pageSize", "1000"),
            ("requestSyncToken", "true"),
        ];
        query.extend(token.map(|t| ("syncToken", t)));
        query.extend(page.map(|p| ("pageToken", p)));
        let answer: Value = self
            .api
            .get(self.url("people/me/connections", &query))
            .await?;
        Ok(Page {
            items: all(&answer, "connections").filter_map(read).collect(),
            next_page: answer["nextPageToken"].as_str().map(str::to_owned),
            sync_token: answer["nextSyncToken"].as_str().map(str::to_owned),
        })
    }

    /// People the user has written to, whom Google remembers without a contact.
    pub async fn others(
        &self,
        token: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page<Address>, ApiError> {
        let mut query = vec![
            ("readMask", "names,emailAddresses"),
            ("pageSize", "1000"),
            ("requestSyncToken", "true"),
        ];
        query.extend(token.map(|t| ("syncToken", t)));
        query.extend(page.map(|p| ("pageToken", p)));
        let answer: Value = self.api.get(self.url("otherContacts", &query)).await?;
        let items = all(&answer, "otherContacts")
            .flat_map(|p| {
                let name = first(p, "names")["displayName"].as_str().map(str::to_owned);
                all(p, "emailAddresses").filter_map(move |e| {
                    Some(Address {
                        name: name.clone(),
                        email: e["value"].as_str()?.to_owned(),
                    })
                })
            })
            .collect();
        Ok(Page {
            items,
            next_page: answer["nextPageToken"].as_str().map(str::to_owned),
            sync_token: answer["nextSyncToken"].as_str().map(str::to_owned),
        })
    }

    pub async fn get(&self, id: &str) -> Result<Option<Item>, ApiError> {
        match self
            .api
            .get::<Value>(self.url(id, &[("personFields", FIELDS)]))
            .await
        {
            Ok(p) => Ok(read(&p)),
            Err(ApiError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn create(
        &self,
        mark: &str,
        fields: &ContactFields,
    ) -> Result<Option<Item>, ApiError> {
        let mut body = write(&Value::Null, &ContactFields::default(), fields);
        body.insert("clientData".into(), json!([{ "key": MARK, "value": mark }]));
        let url = self.url("people:createContact", &[("personFields", FIELDS)]);
        let made: Value = self
            .api
            .send_once(Method::POST, url, Some(&Value::Object(body)))
            .await?;
        Ok(read(&made))
    }

    pub async fn update(
        &self,
        id: &str,
        old: &ContactFields,
        new: &ContactFields,
    ) -> Result<Option<Item>, ApiError> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let current: Value = self
                .api
                .get(self.url(id, &[("personFields", FIELDS)]))
                .await?;
            let mut body = write(&current, old, new);
            if body.is_empty() {
                return Ok(read(&current));
            }
            let fields = body.keys().cloned().collect::<Vec<_>>().join(",");
            body.insert("etag".into(), current["etag"].clone());
            let url = self.url(
                &format!("{id}:updateContact"),
                &[("updatePersonFields", &fields), ("personFields", FIELDS)],
            );
            match self
                .api
                .send::<Value>(Method::PATCH, url, Some(&Value::Object(body)))
                .await
            {
                Ok(p) => return Ok(read(&p)),
                Err(ApiError::Changed) if attempt < 3 => {}
                Err(e) => return Err(e),
            }
        }
    }

    pub async fn delete(&self, id: &str) -> Result<(), ApiError> {
        let url = self.url(&format!("{id}:deleteContact"), &[]);
        match self.api.send::<Value>(Method::DELETE, url, None).await {
            Ok(_) | Err(ApiError::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person() -> Value {
        json!({
            "resourceName": "people/c1", "etag": "%E",
            "names": [
                {"metadata": {"source": {"type": "PROFILE"}}, "givenName": "Annina"},
                {"metadata": {"source": {"type": "CONTACT"}}, "givenName": "Anna",
                 "middleName": "Maria", "familyName": "Rossi", "honorificPrefix": "Dott."},
            ],
            "emailAddresses": [{"value": "anna@x.it", "type": "home", "displayName": "A"}],
            "birthdays": [{"date": {"month": 5, "day": 3}}],
            "photos": [{"url": "https://lh3/x", "default": true}],
        })
    }

    #[test]
    fn reads_a_person() {
        let p = person();
        let f = read_fields(&p);
        assert_eq!(f.display_name(), "Anna Maria Rossi");
        assert_eq!(f.birthday, "--05-03");
        let Some(Item::Contact { record, .. }) = read(&p) else {
            panic!()
        };
        assert_eq!(record.photo, Photo::None);
        assert!(matches!(
            read(&json!({"resourceName": "people/c2", "metadata": {"deleted": true}})),
            Some(Item::Gone(_))
        ));
    }

    #[test]
    fn writes_only_what_changed() {
        let p = person();
        let old = read_fields(&p);
        let mut new = old.clone();
        new.family_name = "Bruni".into();
        new.emails.push(Labeled {
            label: "work".into(),
            value: "a@y.it".into(),
        });
        new.birthday = "1990-05-03".into();
        let body = write(&p, &old, &new);
        assert_eq!(body.len(), 3);
        assert_eq!(body["names"][0]["honorificPrefix"], "Dott.");
        assert_eq!(body["names"][0]["familyName"], "Bruni");
        assert!(body["names"][0].get("middleName").is_none());
        assert_eq!(body["emailAddresses"][0]["displayName"], "A");
        assert_eq!(body["emailAddresses"][1]["type"], "work");
        assert_eq!(body["birthdays"][0]["date"]["year"], 1990);
    }
}
