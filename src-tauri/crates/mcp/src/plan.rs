//! What a call is going to do, known before it does it: enough to decide whether it may, and to
//! explain it to the user who has to approve it.

use std::fmt;

use flymail_core::agents::{Area, Details, Level};
use flymail_store::agents::ProfileRow;
use futures_util::future::BoxFuture;

use crate::error::{Code, ToolError, ToolResult};

/// A level needed on an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    pub account: i64,
    pub area: Area,
    pub level: Level,
}

impl Need {
    /// What stops a profile from having this, if anything does.
    pub fn check(self, profile: &ProfileRow) -> ToolResult<()> {
        let has = profile.settings.level_for(self.account, self.area);
        if has == Level::None {
            return Err(ToolError::not_found("That"));
        }
        if has < self.level {
            return Err(ToolError::new(
                Code::PermissionDenied,
                format!(
                    "The profile \"{}\" has the level \"{}\" for the {} of this account: this \
                     needs \"{}\". The user can change it in Flymail, in Settings > Agents.",
                    profile.settings.name,
                    has.as_str(),
                    self.area.as_str(),
                    self.level.as_str()
                ),
            ));
        }
        Ok(())
    }
}

/// Which limit a call counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit {
    Sends,
    Changes,
}

pub type Run = Box<dyn FnOnce() -> BoxFuture<'static, ToolResult<Reply>> + Send>;

pub struct Plan {
    /// Empty for what concerns no account in particular.
    pub needs: Vec<Need>,
    /// Deletes for good.
    pub permanent: bool,
    /// Needs the user's approval at the level "with confirmation".
    pub sensitive: bool,
    /// Objects it changes: many need approval too.
    pub count: usize,
    pub limit: Option<Limit>,
    /// What it touches, for the activity.
    pub targets: Vec<String>,
    /// For the user, in Italian: "Inviare «Re: esame» a prof@polito.it".
    pub summary: String,
    pub details: Details,
    pub run: Run,
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("needs", &self.needs)
            .field("sensitive", &self.sensitive)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl Plan {
    pub fn new<F>(run: impl FnOnce() -> F + Send + 'static) -> Self
    where
        F: Future<Output = ToolResult<Reply>> + Send + 'static,
    {
        Self {
            needs: Vec::new(),
            permanent: false,
            sensitive: false,
            count: 0,
            limit: None,
            targets: Vec::new(),
            summary: String::new(),
            details: Details::default(),
            run: Box::new(move || Box::pin(run())),
        }
    }

    #[must_use]
    pub fn need(mut self, account: i64, area: Area, level: Level) -> Self {
        let need = Need {
            account,
            area,
            level,
        };
        if !self.needs.contains(&need) {
            self.needs.push(need);
        }
        self
    }

    #[must_use]
    pub fn touching(mut self, targets: Vec<String>) -> Self {
        self.targets = targets;
        self
    }

    #[must_use]
    pub fn about(mut self, summary: impl Into<String>, details: Details) -> Self {
        self.summary = summary.into();
        self.details = details;
        self
    }

    #[must_use]
    pub fn sensitive(mut self, limit: Limit) -> Self {
        self.sensitive = true;
        self.limit = Some(limit);
        self
    }
}

/// A piece of a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Text(String),
    Image {
        mime: String,
        data: Vec<u8>,
    },
    File {
        name: String,
        mime: String,
        data: Vec<u8>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub blocks: Vec<Block>,
    /// What it made, besides what the plan knew.
    pub targets: Vec<String>,
    /// Operations the user can take back from the activity.
    pub undo: Vec<i64>,
}

impl Reply {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            blocks: vec![Block::Text(text.into())],
            ..Self::default()
        }
    }
}
