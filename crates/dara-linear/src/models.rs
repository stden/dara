//! Typed domain models for Linear GraphQL queries and mutations.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! id_newtype {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Borrow the underlying Linear identifier string.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_newtype!(
    UserId,
    "Linear user UUID identifier (`#[serde(transparent)]`)."
);
id_newtype!(
    TeamId,
    "Linear team UUID identifier (`#[serde(transparent)]`)."
);
id_newtype!(
    StateId,
    "Linear workflow state UUID identifier (`#[serde(transparent)]`)."
);
id_newtype!(
    IssueId,
    "Linear issue ID or key identifier (`#[serde(transparent)]`)."
);
id_newtype!(
    CommentId,
    "Linear comment UUID identifier (`#[serde(transparent)]`)."
);

/// Numeric issue priority in Linear (`0` none, `1` urgent .. `4` low).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum IssuePriority {
    #[default]
    None = 0,
    Urgent = 1,
    High = 2,
    Normal = 3,
    Low = 4,
}

impl IssuePriority {
    /// Convert from Linear's integer priority representation (`0..=4`).
    #[must_use]
    pub const fn from_i32(raw: i32) -> Self {
        match raw {
            1 => Self::Urgent,
            2 => Self::High,
            3 => Self::Normal,
            4 => Self::Low,
            _ => Self::None,
        }
    }

    /// Return Linear's integer priority representation (`0..=4`).
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

impl Serialize for IssuePriority {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.as_i32())
    }
}

impl<'de> Deserialize<'de> for IssuePriority {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = i32::deserialize(deserializer)?;
        Ok(Self::from_i32(raw))
    }
}

/// Lifecycle category of a Linear workflow state.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkflowStateKind {
    Triage,
    Backlog,
    Unstarted,
    Started,
    Completed,
    Canceled,
    Other(String),
}

impl WorkflowStateKind {
    /// Wire string representation of this workflow state category.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Triage => "triage",
            Self::Backlog => "backlog",
            Self::Unstarted => "unstarted",
            Self::Started => "started",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Parse a Linear workflow state `type` string.
    #[must_use]
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "triage" => Self::Triage,
            "backlog" => Self::Backlog,
            "unstarted" => Self::Unstarted,
            "started" => Self::Started,
            "completed" => Self::Completed,
            "canceled" => Self::Canceled,
            other => Self::Other(other.to_string()),
        }
    }
}

impl Serialize for WorkflowStateKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkflowStateKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_str_lossy(&raw))
    }
}

/// Authenticated or assigned Linear user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearUser {
    pub id: UserId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default)]
    pub active: bool,
}

/// Linear team metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearTeam {
    pub id: TeamId,
    pub key: String,
    pub name: String,
}

/// Workflow state within a Linear team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowState {
    pub id: StateId,
    pub name: String,
    #[serde(rename = "type")]
    pub state_type: WorkflowStateKind,
}

/// Linear issue summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearIssue {
    pub id: IssueId,
    pub identifier: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: IssuePriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<WorkflowState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<LinearUser>,
}

/// Comment posted on a Linear issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearComment {
    pub id: CommentId,
    pub body: String,
}

/// Relay cursor pagination metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

/// Paginated issue list response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueConnection {
    pub nodes: Vec<LinearIssue>,
    pub page_info: PageInfo,
}

/// Optional filter and pagination arguments for listing issues.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueFilter {
    pub team_id: Option<TeamId>,
    pub state_name: Option<String>,
    pub first: u32,
    pub after: Option<String>,
}

impl IssueFilter {
    /// Construct an [`IssueFilter`] defaulting to `first = 25`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            team_id: None,
            state_name: None,
            first: 25,
            after: None,
        }
    }

    /// Filter by [`TeamId`].
    #[must_use]
    pub fn with_team_id(mut self, team_id: impl Into<TeamId>) -> Self {
        self.team_id = Some(team_id.into());
        self
    }

    /// Filter by workflow `state_name`.
    #[must_use]
    pub fn with_state_name(mut self, state_name: impl Into<String>) -> Self {
        self.state_name = Some(state_name.into());
        self
    }

    /// Limit page size (`1..=250`).
    #[must_use]
    pub fn with_first(mut self, first: u32) -> Self {
        self.first = first.clamp(1, 250);
        self
    }

    /// Set Relay pagination cursor.
    #[must_use]
    pub fn with_after(mut self, cursor: impl Into<String>) -> Self {
        self.after = Some(cursor.into());
        self
    }
}

/// Input payload for creating a Linear issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueCreateInput {
    pub team_id: TeamId,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_id: Option<StateId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee_id: Option<UserId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<IssuePriority>,
}

impl IssueCreateInput {
    /// Construct a minimal issue creation input for `team_id` and `title`.
    #[must_use]
    pub fn new(team_id: impl Into<TeamId>, title: impl Into<String>) -> Self {
        Self {
            team_id: team_id.into(),
            title: title.into(),
            description: None,
            state_id: None,
            assignee_id: None,
            priority: None,
        }
    }

    /// Attach a Markdown description.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Set [`IssuePriority`] (`None`..=`Low`).
    #[must_use]
    pub const fn with_priority(mut self, priority: IssuePriority) -> Self {
        self.priority = Some(priority);
        self
    }
}

/// Input payload for updating an existing Linear issue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueUpdateInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_id: Option<StateId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<IssuePriority>,
}
