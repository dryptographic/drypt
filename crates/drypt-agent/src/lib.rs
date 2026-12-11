//! BYOK agent runtime: assistance with consent, never custody.
//!
//! An agent can read chain state, simulate transactions, and draft actions.
//! It cannot sign: [`Capability`] has no signing variant, so a compromised
//! model still has no key to steal. Drafts wait in a consent gate until a
//! human approves them, and provider keys live in a [`Keychain`] under a
//! reference the agent config only names.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt::Debug;

use thiserror::Error;

/// What a tool is allowed to do. There is deliberately no `Sign`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    /// Reads chain or wallet state.
    Read,
    /// Runs a transaction against a sandbox, changing nothing.
    Simulate,
    /// Produces an action for a human to approve and sign.
    Draft,
}

/// A capability-scoped tool the agent can invoke.
pub trait Tool: Debug {
    fn name(&self) -> &str;
    fn capability(&self) -> Capability;
    fn run(&self, payload: &str) -> Result<String, String>;
}

/// Where provider secrets live: the OS keychain in Tauri, an encrypted
/// store on the web. The agent only ever holds a reference.
pub trait Keychain {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&mut self, name: &str, secret: &str);
    fn delete(&mut self, name: &str);
}

/// In-memory keychain for tests and headless use.
#[derive(Debug, Default)]
pub struct MemoryKeychain {
    secrets: BTreeMap<String, String>,
}

impl Keychain for MemoryKeychain {
    fn get(&self, name: &str) -> Option<String> {
        self.secrets.get(name).cloned()
    }

    fn set(&mut self, name: &str, secret: &str) {
        self.secrets.insert(name.to_owned(), secret.to_owned());
    }

    fn delete(&mut self, name: &str) {
        self.secrets.remove(name);
    }
}

/// A model endpoint the user brought their own key for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderConfig {
    pub name: String,
    pub base_url: String,
    pub model: String,
    /// Keychain entry holding the API key; never the key itself.
    pub key_ref: String,
}

impl ProviderConfig {
    /// Reads the API key from the keychain at call time.
    pub fn resolve_key(&self, keychain: &dyn Keychain) -> Result<String, Error> {
        keychain.get(&self.key_ref).ok_or(Error::KeyMissing)
    }
}

/// An action waiting for human approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: u64,
    pub tool: String,
    pub payload: String,
}

/// What an invocation produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A read or simulation result.
    Value(String),
    /// A draft queued for approval, with its id.
    DraftQueued(u64),
}

/// Failures the agent can report.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("unknown tool")]
    UnknownTool,
    #[error("tool failed: {0}")]
    ToolFailed(String),
    #[error("provider key is not in the keychain")]
    KeyMissing,
    #[error("no such draft")]
    DraftNotFound,
}

/// Runs tools under a consent gate.
#[derive(Debug, Default)]
pub struct Agent {
    tools: BTreeMap<String, Box<dyn Tool>>,
    drafts: BTreeMap<u64, Draft>,
    next_id: u64,
}

impl Agent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Box<dyn Tool>) {
        self.tools.insert(tool.name().to_owned(), tool);
    }

    pub fn tools(&self) -> Vec<&str> {
        self.tools.keys().map(String::as_str).collect()
    }

    /// Invokes a tool. Drafts are queued for a human, never executed.
    pub fn invoke(&mut self, name: &str, payload: &str) -> Result<Outcome, Error> {
        let capability = self.tools.get(name).ok_or(Error::UnknownTool)?.capability();
        match capability {
            Capability::Read | Capability::Simulate => {
                let tool = self.tools.get(name).ok_or(Error::UnknownTool)?;
                let value = tool.run(payload).map_err(Error::ToolFailed)?;
                Ok(Outcome::Value(value))
            }
            Capability::Draft => {
                let id = self.next_id;
                self.next_id += 1;
                self.drafts.insert(
                    id,
                    Draft {
                        id,
                        tool: name.to_owned(),
                        payload: payload.to_owned(),
                    },
                );
                Ok(Outcome::DraftQueued(id))
            }
        }
    }

    /// Every draft waiting for a human.
    pub fn drafts(&self) -> Vec<&Draft> {
        self.drafts.values().collect()
    }

    /// Human approval: releases the draft for signing outside the agent.
    pub fn approve(&mut self, id: u64) -> Result<Draft, Error> {
        self.drafts.remove(&id).ok_or(Error::DraftNotFound)
    }

    /// Human rejection: drops the draft.
    pub fn reject(&mut self, id: u64) -> Result<Draft, Error> {
        self.drafts.remove(&id).ok_or(Error::DraftNotFound)
    }
}

/// Replaces each secret occurrence in `text` with `[redacted]`.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "[redacted]");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Echo {
        name: String,
        capability: Capability,
    }

    impl Echo {
        fn boxed(name: &str, capability: Capability) -> Box<dyn Tool> {
            Box::new(Self {
                name: name.to_owned(),
                capability,
            })
        }
    }

    impl Tool for Echo {
        fn name(&self) -> &str {
            &self.name
        }

        fn capability(&self) -> Capability {
            self.capability
        }

        fn run(&self, payload: &str) -> Result<String, String> {
            Ok(format!("{}:{payload}", self.name))
        }
    }

    fn agent() -> Agent {
        let mut agent = Agent::new();
        agent.register(Echo::boxed("portfolio", Capability::Read));
        agent.register(Echo::boxed("simulate", Capability::Simulate));
        agent.register(Echo::boxed("transfer", Capability::Draft));
        agent
    }

    #[test]
    fn reads_run_immediately() {
        let mut agent = agent();
        assert_eq!(
            agent.invoke("portfolio", "all"),
            Ok(Outcome::Value("portfolio:all".into()))
        );
        assert_eq!(agent.invoke("missing", "x"), Err(Error::UnknownTool));
    }

    #[test]
    fn drafts_never_execute_without_consent() {
        let mut agent = agent();
        assert_eq!(
            agent.invoke("transfer", "send 5 to 0xabc"),
            Ok(Outcome::DraftQueued(0))
        );
        assert_eq!(agent.drafts().len(), 1);
        let draft = agent.approve(0).unwrap();
        assert_eq!(draft.payload, "send 5 to 0xabc");
        assert!(agent.drafts().is_empty());
        assert_eq!(agent.approve(0), Err(Error::DraftNotFound));
    }

    #[test]
    fn rejection_drops_the_draft() {
        let mut agent = agent();
        agent.invoke("transfer", "send 1").unwrap();
        assert!(agent.reject(0).is_ok());
        assert!(agent.drafts().is_empty());
    }

    #[test]
    fn provider_keys_stay_in_the_keychain() {
        let config = ProviderConfig {
            name: "local".into(),
            base_url: "http://localhost:11434".into(),
            model: "llama".into(),
            key_ref: "drypt/provider/local".into(),
        };
        let mut keychain = MemoryKeychain::default();
        assert_eq!(config.resolve_key(&keychain), Err(Error::KeyMissing));
        keychain.set(&config.key_ref, "sk-secret");
        assert_eq!(config.resolve_key(&keychain), Ok("sk-secret".into()));
        assert!(!format!("{config:?}").contains("sk-secret"));
        keychain.delete(&config.key_ref);
        assert_eq!(config.resolve_key(&keychain), Err(Error::KeyMissing));
    }

    #[test]
    fn redaction_removes_secrets() {
        assert_eq!(
            redact("key=sk-123 addr=abc", &["sk-123"]),
            "key=[redacted] addr=abc"
        );
        assert_eq!(redact("plain", &[""]), "plain");
    }

    #[test]
    fn capabilities_order_from_read_to_draft() {
        assert!(Capability::Read < Capability::Simulate);
        assert!(Capability::Simulate < Capability::Draft);
    }
}
