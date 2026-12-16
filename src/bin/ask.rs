//! Puts speaker questions to a model server with an OpenAI-style chat endpoint, within a time limit.

use anyhow::Context as _;
use narrative_graph::{DocumentAnalysis, ResolvedSpeaker, SpeakerQuestion};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Lines at least this certain are not asked about: the bar a line must clear to be quoted.
const CERTAIN: f32 = narrative_graph::WORTH_QUOTING;
const LONGEST_REPLY: usize = 4 * 1024 * 1024;

pub struct Server<'a> {
    /// The address without its scheme.
    address: &'a str,
    model: Option<&'a str>,
    /// How often this model names the right speaker.
    trust: f32,
    limit: Duration,
}

impl<'a> Server<'a> {
    pub fn new(
        url: &'a str,
        model: Option<&'a str>,
        trust: f32,
        limit: Duration,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (0.0..=1.0).contains(&trust),
            "--ask-trust must be from 0 to 1"
        );
        Ok(Self {
            address: url
                .strip_prefix("http://")
                .context("--ask takes an address that starts with http://")?,
            model,
            trust,
            limit,
        })
    }

    /// Ask the questions with the most doubt first, until the time is up. A server that cannot be
    /// reached or fails ends the asking with a warning, and the answers so far are kept.
    pub fn ask(&self, text: &str, read: &DocumentAnalysis) -> Vec<ResolvedSpeaker> {
        let deadline = Instant::now() + self.limit;
        let mut questions = read.speaker_questions(text, CERTAIN);
        questions.sort_by_key(|q| {
            std::cmp::Reverse(q.lines.iter().filter(|line| line.known.is_none()).count())
        });
        let mut found = Vec::new();
        for question in &questions {
            match self.reply(&self.request(text, question), deadline) {
                Ok(Some(reply)) => found.extend(question.answers(&reply, self.trust)),
                Ok(None) => break,
                Err(error) => {
                    eprintln!("Going on without the model server: {error:#}");
                    break;
                }
            }
        }
        found
    }

    fn request(&self, text: &str, question: &SpeakerQuestion) -> Value {
        let letters: Vec<String> = ('A'..='Z')
            .take(question.people.len())
            .chain(['?'])
            .map(String::from)
            .collect();
        let numbers: Vec<String> = (1..=question.lines.len()).map(|n| n.to_string()).collect();
        let answers: serde_json::Map<String, Value> = numbers
            .iter()
            .map(|n| (n.clone(), json!({ "enum": letters })))
            .collect();
        let mut body = json!({
            "messages": [{ "role": "user", "content": question.prompt(text) }],
            "temperature": 0,
            "max_tokens": 40 + 12 * numbers.len(),
            "chat_template_kwargs": { "enable_thinking": false },
            "response_format": {
                "type": "json_schema",
                "json_schema": {
                    "name": "speakers",
                    "strict": true,
                    "schema": {
                        "type": "object",
                        "properties": answers,
                        "required": numbers,
                        "additionalProperties": false,
                    },
                },
            },
        });
        if let Some(model) = self.model {
            body["model"] = model.into();
        }
        body
    }

    /// The reply, or `None` when the time is up.
    fn reply(&self, body: &Value, deadline: Instant) -> anyhow::Result<Option<String>> {
        let (host, path) = self.address.split_once('/').unwrap_or((self.address, ""));
        let path = path.trim_end_matches('/').trim_end_matches("v1");
        let left = || {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
        };
        let Some(time) = left() else {
            return Ok(None);
        };
        let with_port = if host.rsplit(']').next().is_some_and(|h| h.contains(':')) {
            host.to_string()
        } else {
            format!("{host}:80")
        };
        let socket = with_port
            .to_socket_addrs()
            .with_context(|| format!("Find {host}"))?
            .next()
            .with_context(|| format!("Find {host}"))?;
        let mut stream = TcpStream::connect_timeout(&socket, time.min(Duration::from_secs(10)))
            .with_context(|| format!("Connect to {host}"))?;
        let body = body.to_string();
        let slash = if path.is_empty() || path.ends_with('/') {
            ""
        } else {
            "/"
        };
        stream.set_write_timeout(left())?;
        // HTTP/1.0 asks for the whole reply in one piece.
        write!(
            stream,
            "POST /{path}{slash}v1/chat/completions HTTP/1.0\r\nHost: {host}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .with_context(|| format!("Write to {host}"))?;
        let mut received = Vec::new();
        let mut piece = [0; 8 * 1024];
        loop {
            let Some(time) = left() else {
                return Ok(None);
            };
            stream.set_read_timeout(Some(time))?;
            match stream.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => received.extend_from_slice(&piece[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None)
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e).with_context(|| format!("Read from {host}")),
            }
            anyhow::ensure!(
                received.len() <= LONGEST_REPLY,
                "The reply from {host} is too long"
            );
        }
        let received = String::from_utf8_lossy(&received);
        let (head, body) = received
            .split_once("\r\n\r\n")
            .with_context(|| format!("{host} did not send an HTTP reply"))?;
        let status = head.split_whitespace().nth(1).unwrap_or_default();
        anyhow::ensure!(status == "200", "{host} answered with status {status}");
        let reply: Value =
            serde_json::from_str(body).with_context(|| format!("Read the reply from {host}"))?;
        Ok(Some(
            reply["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ))
    }
}
