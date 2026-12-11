//! On-device semantic search for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate stores texts by meaning and searches them for the ones closest to a query. It
//! is the retrieval layer of [`esp-agent`](https://docs.rs/esp-agent), which re-exports it
//! with its default `search` feature, and builds on the embedder of
//! [`esp-agent-model`](https://docs.rs/esp-agent-model).
//!
//! # Searching stored texts
//!
//! A [`Knowledge`] store pairs an [`Embedder`](esp_agent_model::Embedder) with an
//! [`Index`]. It holds texts with a payload each, and any number of [`Agent`]s can borrow
//! it. An agent takes the same [`Model`](esp_agent_model::Model) and returns the stored
//! texts closest in meaning to a query:
//!
//! ```rust,ignore
//! use esp_agent_model::{Embedder, Model, model};
//! use esp_agent_retrieval::{Agent, Knowledge};
//!
//! static POTION: Model = model!("model");
//!
//! let mut knowledge = Knowledge::new(Embedder::new(POTION));
//! knowledge.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
//! knowledge.insert("A watchdog reset in the log means the main task stopped responding.", 2);
//! let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
//! let best = agent.search("What does a watchdog reset mean?", 1);
//! ```
//!
//! [`Agent::new`] returns [`AgentError::ModelMismatch`] when the store was embedded with
//! another model, since vectors of two models cannot be compared.
//!
//! A search scores every stored entry by cosine similarity. Hits come back by descending
//! score, and entries with equal scores keep their insertion order. An [`Index`] stores
//! vectors you computed yourself in the same way.
//!
//! # Reusing buffers
//!
//! [`Index::search_into`] and [`Agent::search_with`] fill a hits vector you keep, and
//! `search_with` embeds the query in a [`Scratch`](esp_agent_model::Scratch). Once the
//! buffers are warm, a call allocates only if they need to grow.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod agent;
mod index;
mod knowledge;
mod retriever;

#[doc(inline)]
pub use agent::{Agent, AgentError};
#[doc(inline)]
pub use index::{Hit, Index};
#[doc(inline)]
pub use knowledge::Knowledge;
#[doc(inline)]
pub use retriever::TextHit;
