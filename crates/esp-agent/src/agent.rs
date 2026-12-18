//! The [`Agent`] factory.

use alloc::vec::Vec;

use esp_agent_model::{Embedder, EmbedderConfig, Model};

/// A factory that holds one configured model and creates independent components from it.
///
/// An agent is a small `Copy` value: it holds one [`Embedder`], which pairs a [`Model`] with its
/// [`EmbedderConfig`]. Construction allocates nothing, so firmware can keep an agent in a
/// `static` next to its model. Every component that an agent creates copies the settings of the
/// agent and never borrows it, so components outlive the agent and share only the static model
/// data.
///
/// The agent does not route requests, run commands, or keep memory. Firmware decides how to
/// combine the components and when to run them. Call [`embedder`](Self::embedder) for scratch
/// buffers, tokenization, and pooling.
#[derive(Debug, Clone, Copy)]
pub struct Agent {
    embedder: Embedder,
}

impl Agent {
    /// Creates an agent over `model` with the default [`EmbedderConfig`].
    #[must_use]
    pub const fn new(model: Model) -> Self {
        Self {
            embedder: Embedder::new(model),
        }
    }

    /// Creates an agent over `model` with the given `config`.
    #[must_use]
    pub const fn with_config(model: Model, config: EmbedderConfig) -> Self {
        Self {
            embedder: Embedder::with_config(model, config),
        }
    }

    /// Returns the model of the agent.
    #[must_use]
    pub const fn model(&self) -> &Model {
        self.embedder.model()
    }

    /// Returns the embedder of the agent.
    ///
    /// Use it for scratch buffers, tokenization, and pooling, or copy it to build a component
    /// with a constructor that takes an embedder.
    #[must_use]
    pub const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Embeds `text` into a new vector of one float per model dimension.
    #[must_use]
    pub fn embed(&self, text: &str) -> Vec<f32> {
        self.embedder.embed(text)
    }

    /// Returns the cosine similarity of the embeddings of two texts.
    ///
    /// The result is `0.0` when either text has no known words.
    #[must_use]
    pub fn similarity(&self, a: &str, b: &str) -> f32 {
        self.embedder.similarity(a, b)
    }

    /// Creates an empty [`Corpus`] that stores texts with a payload of type `T`.
    ///
    /// This is [`Corpus::new`] over the embedder of the agent. Use [`Corpus::with_capacity`]
    /// with `*agent.embedder()` to reserve space for a known number of texts.
    ///
    /// [`Corpus`]: crate::search::Corpus
    /// [`Corpus::new`]: crate::search::Corpus::new
    /// [`Corpus::with_capacity`]: crate::search::Corpus::with_capacity
    #[cfg(feature = "search")]
    #[cfg_attr(docsrs, doc(cfg(feature = "search")))]
    #[must_use]
    pub const fn corpus<T>(&self) -> crate::search::Corpus<T> {
        crate::search::Corpus::new(self.embedder)
    }

    /// Creates a [`SemanticClassifier`] with no labels and the default limits.
    ///
    /// This is [`SemanticClassifier::new`] over the embedder of the agent. Use
    /// [`SemanticClassifier::with_limits`] with `agent.embedder()` to set your own limits. The
    /// classifier keeps its own copy of the embedder, so it outlives the agent.
    ///
    /// [`SemanticClassifier`]: crate::classifier::SemanticClassifier
    /// [`SemanticClassifier::new`]: crate::classifier::SemanticClassifier::new
    /// [`SemanticClassifier::with_limits`]: crate::classifier::SemanticClassifier::with_limits
    #[cfg(feature = "classifier")]
    #[cfg_attr(docsrs, doc(cfg(feature = "classifier")))]
    #[must_use]
    pub const fn classifier<K: Eq>(&self) -> crate::classifier::SemanticClassifier<K> {
        crate::classifier::SemanticClassifier::new(&self.embedder)
    }

    /// Creates an [`EntityResolver`] that owns `catalog`, with the default policy and limits.
    ///
    /// This is [`EntityResolver::new`] over the embedder of the agent with
    /// [`ResolvePolicy::DEFAULT`]. Call [`EntityResolver::with_limits`] for other limits.
    ///
    /// # Errors
    ///
    /// Returns the [`ResolverError`] that [`EntityResolver::new`] returns when the catalog is over
    /// a default limit.
    ///
    /// [`EntityResolver`]: crate::entity_resolution::EntityResolver
    /// [`EntityResolver::new`]: crate::entity_resolution::EntityResolver::new
    /// [`EntityResolver::with_limits`]: crate::entity_resolution::EntityResolver::with_limits
    /// [`ResolvePolicy::DEFAULT`]: crate::entity_resolution::ResolvePolicy::DEFAULT
    /// [`ResolverError`]: crate::entity_resolution::ResolverError
    #[cfg(feature = "entity-resolution")]
    #[cfg_attr(docsrs, doc(cfg(feature = "entity-resolution")))]
    pub fn entity_resolver<T, S>(
        &self,
        catalog: crate::entity_resolution::EntityCatalog<T, S>,
    ) -> Result<
        crate::entity_resolution::EntityResolver<T, S>,
        crate::entity_resolution::ResolverError<T>,
    >
    where
        T: Copy + Eq,
        S: Copy + Eq,
    {
        crate::entity_resolution::EntityResolver::new(
            &self.embedder,
            catalog,
            crate::entity_resolution::ResolvePolicy::DEFAULT,
        )
    }

    /// Creates an [`EvidenceExtractor`] with the default policy and limits.
    ///
    /// This is [`EvidenceExtractor::new`] over the embedder of the agent. Call
    /// [`EvidenceExtractor::with_settings`] with `agent.embedder()` for your own policy and
    /// limits. The extractor keeps its own copy of the embedder, so it outlives the agent.
    ///
    /// [`EvidenceExtractor`]: crate::evidence::EvidenceExtractor
    /// [`EvidenceExtractor::new`]: crate::evidence::EvidenceExtractor::new
    /// [`EvidenceExtractor::with_settings`]: crate::evidence::EvidenceExtractor::with_settings
    #[cfg(feature = "evidence")]
    #[cfg_attr(docsrs, doc(cfg(feature = "evidence")))]
    #[must_use]
    pub fn evidence_extractor(&self) -> crate::evidence::EvidenceExtractor {
        crate::evidence::EvidenceExtractor::new(&self.embedder)
    }

    /// Creates a [`Conversation`] with no memory of earlier turns.
    ///
    /// This is [`Conversation::new`] over the embedder of the agent. Use
    /// [`conversation_builder`](Self::conversation_builder) to keep targets for follow-ups.
    ///
    /// [`Conversation`]: crate::turns::Conversation
    /// [`Conversation::new`]: crate::turns::Conversation::new
    #[cfg(feature = "turns")]
    #[cfg_attr(docsrs, doc(cfg(feature = "turns")))]
    #[must_use]
    pub const fn conversation<A, T>(&self) -> crate::turns::Conversation<A, T> {
        crate::turns::Conversation::new(self.embedder)
    }

    /// Starts a [`ConversationBuilder`] that sets the memory of a conversation.
    ///
    /// This is [`Conversation::builder`] over the embedder of the agent.
    ///
    /// [`ConversationBuilder`]: crate::turns::ConversationBuilder
    /// [`Conversation::builder`]: crate::turns::Conversation::builder
    #[cfg(feature = "turns")]
    #[cfg_attr(docsrs, doc(cfg(feature = "turns")))]
    #[must_use]
    pub const fn conversation_builder(&self) -> crate::turns::ConversationBuilder {
        crate::turns::Conversation::builder(self.embedder)
    }

    /// Creates a [`Chunker`] that splits texts as `config` says.
    ///
    /// This is [`Chunker::new`] over the embedder of the agent, so the token limit comes from
    /// the settings of the agent. The lifetime belongs to the separators in `config`, not to
    /// the agent.
    ///
    /// # Errors
    ///
    /// Returns the [`ChunkError`] that [`Chunker::new`] returns when the configuration is
    /// invalid, such as a passage budget above the token limit of the embedder.
    ///
    /// [`Chunker`]: crate::chunker::Chunker
    /// [`Chunker::new`]: crate::chunker::Chunker::new
    /// [`ChunkError`]: crate::chunker::ChunkError
    #[cfg(feature = "chunker")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chunker")))]
    pub fn chunker<'cfg>(
        &self,
        config: crate::chunker::ChunkConfig<'cfg>,
    ) -> Result<crate::chunker::Chunker<'cfg>, crate::chunker::ChunkError> {
        crate::chunker::Chunker::new(&self.embedder, config)
    }
}

impl From<Embedder> for Agent {
    fn from(embedder: Embedder) -> Self {
        Self { embedder }
    }
}
