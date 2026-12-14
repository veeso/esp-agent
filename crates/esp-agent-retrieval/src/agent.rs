//! The agent firmware uses to search stored texts.

use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::Model;

use crate::knowledge::Knowledge;
use crate::query::{SearchError, SearchQuery};
use crate::retriever::TextHit;

/// The reason an [`Agent`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentError {
    /// The knowledge store was embedded with a different model than the agent's.
    ///
    /// Vectors of two models are not comparable, so the agent refuses the store instead of
    /// returning meaningless scores.
    ModelMismatch,
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModelMismatch => {
                f.write_str("the knowledge was embedded with a different model than the agent's")
            }
        }
    }
}

impl core::error::Error for AgentError {}

/// An agent that searches a [`Knowledge`] store for the texts closest in meaning to a query.
///
/// An agent holds its [`Model`] and borrows a store, so any number of agents can share
/// one store without copying it. Build it with [`Agent::new`], which checks that the store
/// was embedded with the same model, then search it with [`search`](Self::search) and a
/// [`SearchQuery`]. A plain search ranks hits by descending cosine similarity, breaking
/// ties by insertion order. A query with no known words scores each eligible entry
/// `0.0`. A filter excludes entries before scoring. A hint puts preferred entries
/// first and preserves the same ranking within each group.
///
/// Hits borrow the store, not the agent, so they stay valid after the agent is dropped. An
/// agent is `Copy` whatever its payload, since it only holds a model and a reference.
pub struct Agent<'k, T> {
    model: Model,
    knowledge: &'k Knowledge<T>,
}

impl<T: fmt::Debug> fmt::Debug for Agent<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Agent")
            .field("model", &self.model)
            .field("knowledge", &self.knowledge)
            .finish()
    }
}

impl<T> Clone for Agent<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Agent<'_, T> {}

impl<'k, T> Agent<'k, T> {
    /// Creates an agent that searches `knowledge`.
    ///
    /// # Errors
    ///
    /// Returns [`AgentError::ModelMismatch`] when `knowledge` was not embedded with
    /// `model`, even if it is empty. Two models are the same when they come from the
    /// same [`model!`](esp_agent_model::model!) call.
    pub fn new(model: Model, knowledge: &'k Knowledge<T>) -> Result<Self, AgentError> {
        if model.same_as(knowledge.embedder().model()) {
            Ok(Self { model, knowledge })
        } else {
            Err(AgentError::ModelMismatch)
        }
    }

    /// Returns the stored texts that answer `query`, best first.
    ///
    /// Semantic and hybrid searches embed the query with the same settings used to build
    /// the stored vectors. Lexical search skips query embedding.
    ///
    /// The query's strict filter runs before the search selects the best
    /// hits, so entries it rejects never appear and an empty result stays empty.
    /// Its hint ranks the entries it accepts first without widening the filter. Fewer than
    /// `top_k` hits come back when fewer entries qualify, and none when `top_k` is zero.
    ///
    /// With [`context_hits`](SearchQuery::context_hits) set, the call fills that vector and
    /// returns an empty one. To avoid allocations, reserve room for `top_k` hits and warm
    /// [`scratch`](SearchQuery::scratch) for semantic and hybrid searches and
    /// [`lexical_scratch`](SearchQuery::lexical_scratch) for lexical and hybrid searches.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::MissingLexicalIndex`] when the strategy of the query needs a
    /// lexical index that the store lacks, and [`SearchError::InvalidWeight`] when a
    /// weighted fusion has a weight that is not a finite number between 0 and 1. A
    /// [`Semantic`](crate::SearchStrategy::Semantic) search cannot fail.
    pub fn search<F, H>(
        &self,
        query: SearchQuery<'_, 'k, T, F, H>,
    ) -> Result<Vec<TextHit<'k, T>>, SearchError>
    where
        F: Fn(&T) -> bool,
        H: Fn(&T) -> bool,
    {
        self.knowledge.retriever().search(query)
    }

    /// Returns the model the agent was built with.
    #[must_use]
    pub const fn model(&self) -> &Model {
        &self.model
    }

    /// Returns the store the agent answers from.
    #[must_use]
    pub const fn knowledge(&self) -> &'k Knowledge<T> {
        self.knowledge
    }
}
