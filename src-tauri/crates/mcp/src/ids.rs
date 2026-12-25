//! Ids for the agents: `thr_812`, `msg_9921`. The prefix catches one used in the wrong place.

use std::fmt;

use crate::error::{ToolError, ToolResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    Account,
    Folder,
    Thread,
    Message,
    Attachment,
    Draft,
    Template,
    Calendar,
    Event,
    Book,
    Contact,
}

impl Prefix {
    fn as_str(self) -> &'static str {
        match self {
            Self::Account => "acc",
            Self::Folder => "fld",
            Self::Thread => "thr",
            Self::Message => "msg",
            Self::Attachment => "att",
            Self::Draft => "drf",
            Self::Template => "tpl",
            Self::Calendar => "cal",
            Self::Event => "evt",
            Self::Book => "bok",
            Self::Contact => "con",
        }
    }

    #[must_use]
    pub fn id(self, id: i64) -> String {
        format!("{}_{id}", self.as_str())
    }

    /// The number of an id of this kind.
    pub fn parse(self, text: &str) -> ToolResult<i64> {
        self.try_parse(text).ok_or_else(|| {
            ToolError::invalid(format!(
                "\"{text}\" is not a valid id here: expected one like {}_123",
                self.as_str()
            ))
        })
    }

    #[must_use]
    pub fn try_parse(self, text: &str) -> Option<i64> {
        text.trim()
            .strip_prefix(self.as_str())?
            .strip_prefix('_')?
            .parse()
            .ok()
    }
}

/// An event, or one occurrence of a repeating one (`evt_44@1767000000000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    pub id: i64,
    pub at: Option<i64>,
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&Prefix::Event.id(self.id))?;
        self.at.map_or(Ok(()), |at| write!(f, "@{at}"))
    }
}

impl Handle {
    pub fn parse(text: &str) -> ToolResult<Self> {
        let (id, at) = match text.split_once('@') {
            Some((id, at)) => {
                let at = at.trim().parse();
                (
                    id,
                    Some(at.map_err(|_| ToolError::invalid("not a valid event id"))?),
                )
            }
            None => (text, None),
        };
        Ok(Self {
            id: Prefix::Event.parse(id)?,
            at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_go_and_come_back() {
        assert_eq!(Prefix::Thread.id(812), "thr_812");
        assert_eq!(Prefix::Thread.parse("thr_812").unwrap(), 812);
        assert!(Prefix::Message.parse("thr_812").is_err());
        assert!(Prefix::Message.parse("812").is_err());
        let one = Handle {
            id: 4,
            at: Some(-5),
        };
        assert_eq!(Handle::parse(&one.to_string()).unwrap(), one);
        assert_eq!(Handle::parse("evt_4").unwrap(), Handle { id: 4, at: None });
        assert!(Handle::parse("evt_4@ieri").is_err());
    }
}
