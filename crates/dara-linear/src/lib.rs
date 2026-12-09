#![forbid(unsafe_code)]
//! Typed async client for the Linear GraphQL API.

pub mod client;
pub mod models;

pub use client::{LinearApiKey, LinearClient, LinearError, DEFAULT_LINEAR_GRAPHQL_URL};
pub use models::{
    IssueConnection, IssueCreateInput, IssueFilter, IssueUpdateInput, LinearComment, LinearIssue,
    LinearTeam, LinearUser, PageInfo, WorkflowState,
};
