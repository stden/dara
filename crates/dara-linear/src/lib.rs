#![forbid(unsafe_code)]
//! Typed async client for the Linear GraphQL API.

pub mod client;
pub mod models;

pub use client::{LinearApiKey, LinearClient, LinearError, DEFAULT_LINEAR_GRAPHQL_URL};
pub use models::{
    CommentId, IssueConnection, IssueCreateInput, IssueFilter, IssueId, IssuePriority,
    IssueUpdateInput, LinearComment, LinearIssue, LinearTeam, LinearUser, PageInfo, StateId,
    TeamId, UserId, WorkflowState, WorkflowStateKind,
};
