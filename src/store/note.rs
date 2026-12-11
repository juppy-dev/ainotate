use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::geom::Rect;

const AGENT_HEADING: &str = "## Agent";
const FOLLOW_UPS_HEADING: &str = "## Follow-ups";
const FOLLOW_UP_SEPARATOR: &str = " — ";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Open,
    Resolved,
    Reopened,
    Closed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Annotate,
    Screen,
    Page,
    Replay,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub dpr: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Target {
    pub selector: String,
    pub tag: String,
    pub text: String,
    #[serde(rename = "box")]
    pub bbox: Rect,
    pub hover: bool,
    pub styles: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Source {
    pub file: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub component: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Frontmatter {
    pub id: u32,
    pub status: Status,
    pub kind: Kind,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewport: Option<Viewport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduced_motion: Option<bool>,
    pub crop: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// Why the latest resolution has no after-image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_skipped: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FollowUp {
    pub at: String,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Note {
    pub front: Frontmatter,
    pub text: String,
    pub agent: Option<String>,
    pub follow_ups: Vec<FollowUp>,
}

#[derive(Debug, Error)]
pub enum NoteFormatError {
    #[error("missing YAML frontmatter delimiter")]
    MissingFrontmatter,
    #[error("invalid YAML frontmatter: {0}")]
    InvalidFrontmatter(#[from] serde_yaml_ng::Error),
    #[error("unexpected note section {0:?}")]
    UnexpectedSection(String),
    #[error("expected a follow-up in the form '- timestamp — text'")]
    InvalidFollowUp,
}

impl Note {
    pub fn parse(markdown: &str) -> Result<Self, NoteFormatError> {
        let contents = markdown
            .strip_prefix("---\n")
            .ok_or(NoteFormatError::MissingFrontmatter)?;
        let closing = contents
            .find("\n---\n")
            .ok_or(NoteFormatError::MissingFrontmatter)?;
        // The final newline can be part of a YAML block scalar.
        let (yaml, closing_and_body) = contents.split_at(closing + 1);
        let front = serde_yaml_ng::from_str(yaml)?;

        let (text, next) = parse_text(&closing_and_body["---\n".len()..]);
        let (agent, next) = match next {
            Some((AGENT_HEADING, markdown)) => {
                let (agent, next) = parse_text(markdown);
                (Some(agent), next)
            }
            _ => (None, next),
        };
        let follow_ups = match next {
            Some((FOLLOW_UPS_HEADING, markdown)) => markdown
                .lines()
                .map(|line| {
                    let (at, text) = line
                        .strip_prefix("- ")
                        .and_then(|line| line.split_once(FOLLOW_UP_SEPARATOR))
                        .ok_or(NoteFormatError::InvalidFollowUp)?;
                    Ok(FollowUp {
                        at: at.into(),
                        text: text.into(),
                    })
                })
                .collect::<Result<_, NoteFormatError>>()?,
            Some((heading, _)) => return Err(NoteFormatError::UnexpectedSection(heading.into())),
            None => Vec::new(),
        };

        Ok(Self {
            front,
            text,
            agent,
            follow_ups,
        })
    }

    pub fn render(&self) -> String {
        let yaml = serde_yaml_ng::to_string(&self.front).expect("frontmatter is serializable");
        let mut markdown = format!("---\n{yaml}---\n");
        render_text(&mut markdown, &self.text);
        if let Some(agent) = &self.agent {
            markdown.push('\n');
            markdown.push_str(AGENT_HEADING);
            markdown.push('\n');
            render_text(&mut markdown, agent);
        }
        if !self.follow_ups.is_empty() {
            markdown.push('\n');
            markdown.push_str(FOLLOW_UPS_HEADING);
            markdown.push('\n');
            for follow_up in &self.follow_ups {
                markdown.push_str("- ");
                markdown.push_str(&follow_up.at);
                markdown.push_str(FOLLOW_UP_SEPARATOR);
                markdown.push_str(
                    &follow_up
                        .text
                        .replace("\r\n", " ")
                        .replace(['\r', '\n'], " "),
                );
                markdown.push('\n');
            }
        }
        markdown
    }
}

fn is_heading(line: &str) -> bool {
    matches!(line, AGENT_HEADING | FOLLOW_UPS_HEADING)
}

fn parse_text(markdown: &str) -> (String, Option<(&str, &str)>) {
    let mut text = String::new();
    let mut rest = markdown;
    for line in markdown.split_inclusive('\n') {
        rest = &rest[line.len()..];
        let content = line.strip_suffix('\n').unwrap_or(line);
        if is_heading(content) {
            // Remove the final line ending and the blank separator emitted by the renderer.
            if let Some(body) = text
                .strip_suffix("\n\n")
                .or_else(|| text.strip_suffix('\n'))
            {
                text.truncate(body.len());
            }
            return (text, Some((content, rest)));
        }
        if content.starts_with('\\') && is_heading(content.trim_start_matches('\\')) {
            text.push_str(&line[1..]);
        } else {
            text.push_str(line);
        }
    }
    if text.ends_with('\n') {
        text.pop();
    }
    (text, None)
}

fn render_text(markdown: &mut String, text: &str) {
    for line in text.split('\n') {
        if is_heading(line.trim_start_matches('\\')) {
            markdown.push('\\');
        }
        markdown.push_str(line);
        markdown.push('\n');
    }
}
