//! Structural Markdown and plain-text chunking with heading preservation and UUID v5 IDs.

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Validated / typed document path identifying a source file inside vector storage (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DocPath(String);

impl DocPath {
    /// Borrow the underlying path string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for DocPath {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for DocPath {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for DocPath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DocPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Lowercase SHA-256 hex digest of a chunk's canonical text (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContentHash(String);

impl ContentHash {
    /// Borrow the hex digest slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ContentHash {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Deterministic UUID v5 point identifier stored in Qdrant (`#[serde(transparent)]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PointId(Uuid);

impl PointId {
    /// Return the inner [`Uuid`].
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl From<Uuid> for PointId {
    fn from(id: Uuid) -> Self {
        Self(id)
    }
}

impl fmt::Display for PointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// Fixed UUID v5 namespace for deterministic `dara-rag` point identifiers.
pub const DARA_RAG_NAMESPACE: Uuid = Uuid::from_bytes([
    0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
]);

/// Compute lowercase hex SHA-256 [`ContentHash`] of `text`.
#[must_use]
pub fn content_sha256(text: &str) -> ContentHash {
    ContentHash(hex::encode(Sha256::digest(text.as_bytes())))
}

/// Compute deterministic [`PointId`] (UUID v5) from `doc_path`, `chunk_index`, and SHA-256 of `chunk_text`.
#[must_use]
pub fn deterministic_point_id(doc_path: &DocPath, chunk_index: usize, chunk_text: &str) -> PointId {
    let digest = content_sha256(chunk_text);
    let key = format!("{doc_path}#{chunk_index}:{digest}");
    PointId(Uuid::new_v5(&DARA_RAG_NAMESPACE, key.as_bytes()))
}

/// Configuration controlling structural chunk sizes and overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkConfig {
    /// Target maximum characters per chunk body (default `1200`).
    pub max_chars: usize,
    /// Trailing characters carried over between consecutive chunks within a section (default `150`).
    pub overlap_chars: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            max_chars: 1200,
            overlap_chars: 150,
        }
    }
}

impl ChunkConfig {
    /// Construct a [`ChunkConfig`] clamping `overlap_chars` strictly below `max_chars`.
    #[must_use]
    pub fn new(max_chars: usize, overlap_chars: usize) -> Self {
        let safe_max = max_chars.max(32);
        let safe_overlap = overlap_chars.min(safe_max / 2);
        Self {
            max_chars: safe_max,
            overlap_chars: safe_overlap,
        }
    }
}

/// Single structural chunk with heading hierarchy and deterministic point ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentChunk {
    pub point_id: PointId,
    pub doc_path: DocPath,
    pub chunk_index: usize,
    pub headings: Vec<String>,
    pub text: String,
    pub content_hash: ContentHash,
}

/// Split a Markdown or plain-text document into structural chunks preserving heading context.
#[must_use]
pub fn chunk_markdown(doc_path: &DocPath, input: &str, config: &ChunkConfig) -> Vec<DocumentChunk> {
    let safe_cfg = ChunkConfig::new(config.max_chars, config.overlap_chars);
    let sections = split_markdown_sections(input);
    let mut raw_chunks: Vec<(Vec<String>, String)> = Vec::new();

    for (headings, body) in sections {
        let trimmed = body.trim();
        let header_prefix = if headings.is_empty() {
            String::new()
        } else {
            format!("{}\n\n", headings.join(" > "))
        };
        for piece in split_with_overlap(trimmed, safe_cfg.max_chars, safe_cfg.overlap_chars) {
            let full_text = format!("{header_prefix}{piece}");
            raw_chunks.push((headings.clone(), full_text));
        }
    }

    raw_chunks
        .into_iter()
        .enumerate()
        .map(|(idx, (headings, text))| {
            let content_hash = content_sha256(&text);
            let point_id = deterministic_point_id(doc_path, idx, &text);
            DocumentChunk {
                point_id,
                doc_path: doc_path.clone(),
                chunk_index: idx,
                headings,
                text,
                content_hash,
            }
        })
        .collect()
}

fn parse_heading_level(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
        Some((hashes, trimmed.trim_end().to_string()))
    } else {
        None
    }
}

fn split_markdown_sections(input: &str) -> Vec<(Vec<String>, String)> {
    let mut sections = Vec::new();
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut current_body = String::new();
    let mut in_fence = false;

    for line in input.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if !in_fence {
            if let Some((level, heading_text)) = parse_heading_level(line) {
                if !current_body.trim().is_empty() {
                    let crumb = heading_stack.iter().map(|(_, h)| h.clone()).collect();
                    sections.push((crumb, std::mem::take(&mut current_body)));
                } else {
                    current_body.clear();
                }
                while heading_stack.last().is_some_and(|(lvl, _)| *lvl >= level) {
                    heading_stack.pop();
                }
                heading_stack.push((level, heading_text));
                continue;
            }
        }
        current_body.push_str(line);
        current_body.push('\n');
    }

    if !current_body.trim().is_empty() {
        let crumb = heading_stack.iter().map(|(_, h)| h.clone()).collect();
        sections.push((crumb, current_body));
    }
    sections
}

fn split_with_overlap(text: &str, max_chars: usize, overlap_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return vec![text.to_string()];
    }

    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let hard_end = (start + max_chars).min(chars.len());
        let end = if hard_end == chars.len() {
            hard_end
        } else {
            find_natural_break(&chars, start, hard_end)
        };
        let slice: String = chars[start..end].iter().collect();
        let trimmed = slice.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(overlap_chars).max(start + 1);
    }
    out
}

fn find_natural_break(chars: &[char], start: usize, hard_end: usize) -> usize {
    let min_break = start + (hard_end - start) / 2;
    for idx in (min_break..hard_end).rev() {
        if chars[idx] == '\n' {
            return idx + 1;
        }
    }
    for idx in (min_break..hard_end).rev() {
        if chars[idx].is_whitespace() {
            return idx + 1;
        }
    }
    hard_end
}

#[cfg(test)]
mod tests {
    use super::split_with_overlap;

    #[test]
    fn split_with_overlap_advances_when_overlap_reaches_break_offset() {
        let parts = split_with_overlap("hello\nworld extra", 10, 6);
        assert!(parts.len() >= 2);
    }
}
