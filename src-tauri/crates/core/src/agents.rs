//! What the agents connected through MCP may do (`docs/SECURITY.md` §5).

use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

/// Each level includes the ones before it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type, Default,
)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// The account does not exist for the agent.
    #[default]
    None,
    Read,
    /// Reads, and writes drafts.
    Drafts,
    /// Everything; what matters waits for the user's approval.
    Confirm,
    /// Everything, without asking.
    Full,
}

impl Level {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Read => "read",
            Self::Drafts => "drafts",
            Self::Confirm => "confirm",
            Self::Full => "full",
        }
    }

    /// An unknown level gives no access.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "read" => Self::Read,
            "drafts" => Self::Drafts,
            "confirm" => Self::Confirm,
            "full" => Self::Full,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Area {
    Mail,
    Calendar,
    Contacts,
}

impl Area {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Calendar => "calendar",
            Self::Contacts => "contacts",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "mail" => Self::Mail,
            "calendar" => Self::Calendar,
            "contacts" => Self::Contacts,
            _ => return None,
        })
    }
}

/// An exception to the level of a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    #[specta(type = Number)]
    pub account_id: i64,
    pub area: Area,
    pub level: Level,
}

/// What the user decides about an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSettings {
    pub name: String,
    pub level: Level,
    pub grants: Vec<Grant>,
    /// Deleting for good needs this too, at every level.
    pub delete_permanently: bool,
    pub sends_per_minute: u32,
    /// Trashing, deleting and changes to many objects.
    pub changes_per_minute: u32,
    /// A change to more objects than this needs approval at the level "with confirmation".
    pub bulk: u32,
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            name: String::new(),
            level: Level::Confirm,
            grants: Vec::new(),
            delete_permanently: false,
            sends_per_minute: 5,
            changes_per_minute: 30,
            bulk: 10,
        }
    }
}

impl ProfileSettings {
    #[must_use]
    pub fn level_for(&self, account: i64, area: Area) -> Level {
        self.grants
            .iter()
            .find(|g| g.account_id == account && g.area == area)
            .map_or(self.level, |g| g.level)
    }

    /// Clean values, or `None` without a name.
    #[must_use]
    pub fn validated(mut self) -> Option<Self> {
        self.name = self.name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.name = self.name.chars().take(60).collect();
        self.sends_per_minute = self.sends_per_minute.clamp(1, 60);
        self.changes_per_minute = self.changes_per_minute.clamp(1, 600);
        self.bulk = self.bulk.clamp(1, 1000);
        // Drafts exist only for mail.
        for g in &mut self.grants {
            if g.area != Area::Mail && g.level == Level::Drafts {
                g.level = Level::Read;
            }
        }
        (!self.name.is_empty()).then_some(self)
    }
}

/// A line of what an agent wants to do, for the user who has to approve it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub label: String,
    pub value: String,
}

/// Everything about what an agent wants to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Details {
    pub facts: Vec<Fact>,
    /// The text of a message.
    pub text: Option<String>,
    /// The conversations involved.
    pub items: Vec<String>,
}

impl Details {
    #[must_use]
    pub fn fact(mut self, label: &str, value: impl Into<String>) -> Self {
        let value = value.into();
        if !value.is_empty() {
            self.facts.push(Fact {
                label: label.into(),
                value,
            });
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exceptions_win_over_the_level_of_the_profile() {
        let p = ProfileSettings {
            name: "  Claude \n Desktop ".into(),
            level: Level::Full,
            grants: vec![
                Grant {
                    account_id: 2,
                    area: Area::Mail,
                    level: Level::Read,
                },
                Grant {
                    account_id: 2,
                    area: Area::Calendar,
                    level: Level::Drafts,
                },
            ],
            sends_per_minute: 0,
            ..ProfileSettings::default()
        }
        .validated()
        .unwrap();
        assert_eq!(p.name, "Claude Desktop");
        assert_eq!(p.sends_per_minute, 1);
        assert_eq!(p.level_for(1, Area::Mail), Level::Full);
        assert_eq!(p.level_for(2, Area::Mail), Level::Read);
        assert_eq!(p.level_for(2, Area::Contacts), Level::Full);
        assert_eq!(
            p.level_for(2, Area::Calendar),
            Level::Read,
            "no drafts of events"
        );
        assert!(ProfileSettings::default().validated().is_none());
        assert!(Level::None < Level::Read && Level::Drafts < Level::Confirm);
        assert_eq!(Level::parse("qualcosa"), Level::None);
    }
}
