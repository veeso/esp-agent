//! The simulated smart home: a catalog of two lamps, the command vocabulary, and the replies.
//!
//! Nothing here touches hardware, so the logic builds on any target.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt::Write as _;
use core::str::FromStr;

use esp_agent::entity_resolution::{
    Entity, EntityCatalog, EntityResolver, ResolvePolicy, ResolveScope, TargetLookup, TargetMatch,
};
use esp_agent::model::Embedder;
use esp_agent::ranking::{Query, Ranking, SearchError};
use esp_agent::turns::{
    Command, DraftConversation, DraftTurnOutcome, TargetSelector, TurnCommands, TurnHandler,
    TurnQuery, Vocabulary,
};

use crate::console::SubmittedLine;

/// The identifier of a lamp in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lamp {
    /// The lamp on the desk.
    Desk,
    /// The lamp next to the couch.
    Floor,
}

impl Lamp {
    /// The display name, which also selects the lamp in a command.
    const fn name(self) -> &'static str {
        match self {
            Self::Desk => "desk lamp",
            Self::Floor => "floor lamp",
        }
    }
}

/// The places that scope a lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// The room where both lamps stand.
    LivingRoom,
}

// ANCHOR: catalog
/// The lamps, the phrases and descriptions that name them, the choice between them, and the
/// group that selects both.
fn lamps() -> EntityCatalog<Lamp, Room> {
    let mut catalog = EntityCatalog::new();
    let desk = Entity::new(Lamp::Desk, Lamp::Desk.name())
        .with_aliases(["desk", "desk one"])
        .with_description("the lamp on the desk")
        .with_scope(Room::LivingRoom);
    let floor = Entity::new(Lamp::Floor, Lamp::Floor.name())
        .with_aliases(["floor", "floor one"])
        .with_description("the lamp next to the couch")
        .with_scope(Room::LivingRoom);
    catalog.insert(desk).expect("the desk lamp is new");
    catalog.insert(floor).expect("the floor lamp is new");
    catalog
        .insert_choice("lamp", [Lamp::Desk, Lamp::Floor])
        .expect("both lamps are in the catalog");
    catalog
        .insert_group(
            ["living room", "living room lights"],
            [Lamp::Desk, Lamp::Floor],
        )
        .expect("both lamps are in the catalog");
    catalog
}
// ANCHOR_END: catalog

// ANCHOR: examples
/// What the user can ask a lamp to do, with the arguments read from the original input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", cancel("cancel", "never mind"), drafts)]
pub enum Action {
    /// Switch the lamp on.
    #[command("turn on {target}", "turn {target} on", "switch on {target}")]
    TurnOn,
    /// Switch the lamp off.
    #[command("turn off {target}", "turn {target} off", "switch off {target}")]
    TurnOff,
    /// Set the brightness.
    #[command("dim {target} to {level} percent", "dim {target} to {level}%")]
    SetBrightness {
        /// The new brightness.
        level: Percent,
    },
}

/// A brightness in percent, from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percent(u8);

impl FromStr for Percent {
    type Err = ();

    /// Accepts decimal digits only, from 0 through 100.
    fn from_str(text: &str) -> Result<Self, ()> {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(());
        }
        text.parse::<u8>()
            .ok()
            .filter(|value| *value <= 100)
            .map(Self)
            .ok_or(())
    }
}
// ANCHOR_END: examples

/// Why a command could not run on the simulated devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeError {
    /// The command named no target.
    NoTarget,
    /// The identifier is not in the catalog.
    UnknownTarget(Lamp),
}

/// A command that ran, with the targets it ran on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    action: Action,
    targets: Vec<Lamp>,
}

/// The state of one simulated lamp. Its name and aliases live in the catalog.
#[derive(Debug, Clone, Copy)]
struct LampState {
    id: Lamp,
    on: bool,
    brightness: u8,
}

/// The simulated home that one conversation controls.
#[derive(Debug)]
pub struct Home {
    lamps: [LampState; 2],
    /// Resolves what the user says to a lamp, by name, alias, or description.
    resolver: EntityResolver<Lamp, Room>,
    /// Shares the first description lookup of a line between the draft check and the
    /// resolution of its targets.
    draft_match: RefCell<Option<(Box<str>, TargetMatch<Lamp>)>>,
}

impl Home {
    /// Creates a home with both lamps off at full brightness, in the living room.
    pub fn new(embedder: &Embedder) -> Self {
        let mut resolver = EntityResolver::new(embedder, lamps(), ResolvePolicy::DEFAULT)
            .expect("two lamps fit the default limits");
        // A lamp the home does not have, such as "attic lamp", still shares "lamp" with ours and
        // scores 0.80 with potion-class models. Only a close description may resolve.
        resolver
            .set_policy(ResolvePolicy::DEFAULT.min_similarity(0.9))
            .expect("0.9 is a valid minimum similarity");
        resolver.set_scope(ResolveScope::Within(Room::LivingRoom));
        Self {
            lamps: [Lamp::Desk, Lamp::Floor].map(|id| LampState {
                id,
                on: false,
                brightness: 100,
            }),
            resolver,
            draft_match: RefCell::default(),
        }
    }

    /// Tells whether a selector that joins words, such as "desk and floor", is declared as a
    /// whole. Such a phrase is never resolved by meaning.
    fn declares(&self, target: TargetSelector<'_>) -> bool {
        match target {
            TargetSelector::Explicit(selector) if is_coordinated(selector) => {
                self.resolver.contains_exact_selector(selector)
            }
            _ => true,
        }
    }

    /// Handles a submitted serial line and returns the reply to print, if any.
    pub fn respond(
        &mut self,
        conversation: &mut DraftConversation<Action, Lamp>,
        line: &SubmittedLine,
    ) -> Option<String> {
        let input = line.text().trim_start();
        // A new command abandons the question, even if the editor truncated the line.
        if starts_like_command(input) {
            conversation.cancel();
        }
        if matches!(line, SubmittedLine::Truncated(_)) {
            return Some(String::from("Please enter a shorter, complete command."));
        }
        let input = input.trim_end();
        if input.is_empty() {
            return conversation
                .cancel()
                .then(|| String::from("Okay, never mind."));
        }
        // ANCHOR: brightness_followup
        let query = Query::new(input).with_ranking(Ranking::word_overlap());
        let outcome = conversation.turn(query, MIN_SIMILARITY, self);
        *self.draft_match.get_mut() = None;
        let mut outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => return Some(alloc::format!("That line was not handled: {error}.")),
        };
        // A brightness question is about one lamp.
        if conversation.pending_field().is_some() && conversation.pending_targets().len() > 1 {
            conversation.cancel();
            return Some(String::from("Please name one lamp to dim."));
        }
        // A refused answer leaves its question open, so ask it again.
        if let DraftTurnOutcome::Rejected(_) = outcome
            && let Some(field) = conversation.pending_field()
        {
            outcome = DraftTurnOutcome::NeedField(field);
        }
        Some(self.reply(&outcome))
        // ANCHOR_END: brightness_followup
    }

    #[cfg(test)]
    pub fn state(&self, id: Lamp) -> Option<(bool, u8)> {
        let lamp = self.lamps.iter().find(|lamp| lamp.id == id);
        lamp.map(|lamp| (lamp.on, lamp.brightness))
    }

    /// Words the user can say for a target, such as "the desk lamp".
    fn name_of(&self, targets: &[Lamp]) -> String {
        if targets.len() == self.lamps.len()
            && self.lamps.iter().all(|lamp| targets.contains(&lamp.id))
        {
            return String::from("the living room lights");
        }
        let mut names = String::new();
        for (position, id) in targets.iter().enumerate() {
            if position > 0 {
                names.push_str(" and ");
            }
            names.push_str("the ");
            names.push_str(self.resolver.catalog().name(*id).unwrap_or("device"));
        }
        names
    }

    /// Writes the reply to `outcome` in plain English.
    pub fn reply(&self, outcome: &DraftTurnOutcome<Done, HomeError, Lamp, ActionField>) -> String {
        let mut reply = String::new();
        match outcome {
            DraftTurnOutcome::Executed(done) => {
                let subject = || capitalize(&self.name_of(&done.targets));
                let verb = if done.targets.len() == 1 { "is" } else { "are" };
                let _ = match done.action {
                    Action::TurnOn => write!(reply, "{subject} {verb} on.", subject = subject()),
                    Action::TurnOff => write!(reply, "{subject} {verb} off.", subject = subject()),
                    Action::SetBrightness { level } => {
                        write!(
                            reply,
                            "{subject} {verb} at {level} percent.",
                            subject = subject(),
                            level = level.0
                        )
                    }
                };
            }
            DraftTurnOutcome::Failed(error) => {
                let _ = match error {
                    HomeError::NoTarget => write!(reply, "That command has no lamp."),
                    HomeError::UnknownTarget(id) => write!(reply, "I do not know the lamp {id:?}."),
                };
            }
            DraftTurnOutcome::Clarify(choices) => {
                let _ = write!(reply, "Which lamp, ");
                for (position, id) in choices.iter().enumerate() {
                    if position > 0 {
                        reply.push_str(if position + 1 == choices.len() {
                            " or "
                        } else {
                            ", "
                        });
                    }
                    let _ = write!(
                        reply,
                        "the {name}",
                        name = self.resolver.catalog().name(*id).unwrap_or("device")
                    );
                }
                reply.push('?');
            }
            DraftTurnOutcome::Cancelled => reply.push_str("Okay, never mind."),
            DraftTurnOutcome::NeedTarget => {
                reply.push_str("Please give the full command and name a lamp.")
            }
            DraftTurnOutcome::NeedField(ActionField::Target) => reply.push_str("Which lamp?"),
            DraftTurnOutcome::NeedField(ActionField::SetBrightnessLevel) => {
                reply.push_str("To what brightness?");
            }
            DraftTurnOutcome::Rejected(_) | DraftTurnOutcome::Unrecognized => {
                reply.push_str(UNKNOWN);
            }
        }
        reply
    }
}

/// The lowest similarity at which a turn is accepted as a command.
const MIN_SIMILARITY: f32 = 0.20;

/// What the home says to a line that it does not run.
const UNKNOWN: &str = "Sorry, I did not understand. Try \"Turn on the lamp\".";

/// Tells whether the line opens with a command verb, whether or not it is a valid command.
fn starts_like_command(input: &str) -> bool {
    input.split_whitespace().next().is_some_and(|first| {
        ["dim", "turn", "switch", "trun", "shut", "set"]
            .iter()
            .any(|verb| first.eq_ignore_ascii_case(verb))
    })
}

// ANCHOR: handler
impl TurnHandler<Action> for Home {
    type Target = Lamp;
    type Success = Done;
    type Error = HomeError;

    fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
        ranking.validate()?;
        if ranking.needs_lexical_index() {
            return Err(SearchError::MissingLexicalIndex);
        }
        Ok(())
    }

    fn parse<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, Action>>, SearchError> {
        if !is_single_affirmative_line(input) {
            return Ok(None);
        }
        let command = Vocabulary::<Action>::derived().parse_turn(
            input,
            embedder,
            min_similarity,
            query,
            &self.resolver,
        )?;
        Ok(command.filter(|command| self.declares(command.target)))
    }

    fn cancels(&self, input: &str) -> bool {
        Vocabulary::<Action>::derived().cancels(input)
    }

    /// Holds the commands that the patterns read to the rules of `parse`.
    fn accepts_pattern_command(&self, line: &str, target: Option<&str>) -> bool {
        is_single_affirmative_line(line)
            && target.is_none_or(|selector| self.declares(TargetSelector::Explicit(selector)))
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch<Lamp> {
        if !self.declares(TargetSelector::Explicit(selector)) {
            return TargetMatch::Missing;
        }
        if let Some((_, matched)) = self
            .draft_match
            .borrow_mut()
            .take_if(|(name, _)| name.as_ref() == selector)
        {
            return matched;
        }
        self.resolver.resolve_targets(selector)
    }

    /// Checks a whole selector, such as "the lamp next to the couch", without rescoring it
    /// when its targets are resolved.
    fn accepts_draft_target(&self, selector: &str) -> bool {
        if !self.declares(TargetSelector::Explicit(selector)) {
            return false;
        }
        if self.resolver.contains_exact_selector(selector) {
            return true;
        }
        let mut cached = self.draft_match.borrow_mut();
        if let Some((name, matched)) = cached.as_ref()
            && name.as_ref() == selector
        {
            return !matches!(matched, TargetMatch::Missing);
        }
        let matched = self.resolver.resolve_targets(selector);
        let found = !matches!(matched, TargetMatch::Missing);
        // A spelling candidate must not evict the original selector before it is resolved.
        if cached.is_none() {
            *cached = Some((Box::from(selector), matched));
        }
        found
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        Vocabulary::<Action>::derived().visit_words(visit);
        self.resolver.visit_words(visit);
    }

    fn names_target(&self, selector: &str) -> bool {
        self.resolver.contains_exact_selector(selector)
    }

    fn recognizes_target(&self, selector: &str) -> bool {
        self.resolver.recognizes_selector(selector)
    }

    fn target_available(&self, target: Lamp) -> bool {
        self.resolver.target_available(target)
    }

    fn matches_target_name(&self, target: Lamp, reply: &str) -> bool {
        self.resolver.matches_target_name(target, reply)
    }

    fn matches_target(&self, target: Lamp, reply: &str) -> bool {
        self.resolver.matches_target(target, reply)
    }

    fn dispatch(&mut self, action: Action, targets: &[Lamp]) -> Result<Done, HomeError> {
        if targets.is_empty() {
            return Err(HomeError::NoTarget);
        }
        if let Some(unknown) = targets
            .iter()
            .find(|id| self.resolver.catalog().get(**id).is_none())
        {
            return Err(HomeError::UnknownTarget(*unknown));
        }
        for lamp in self
            .lamps
            .iter_mut()
            .filter(|lamp| targets.contains(&lamp.id))
        {
            match action {
                Action::SetBrightness { level } => lamp.brightness = level.0,
                Action::TurnOn => lamp.on = true,
                Action::TurnOff => lamp.on = false,
            }
        }
        Ok(Done {
            action,
            targets: targets.to_vec(),
        })
    }
}
// ANCHOR_END: handler

/// Identifies phrases that must be declared as a whole rather than resolved by meaning.
fn is_coordinated(selector: &str) -> bool {
    selector.contains([',', '&'])
        || selector
            .split(|ch: char| !ch.is_alphanumeric())
            .any(|word| word.eq_ignore_ascii_case("and") || word.eq_ignore_ascii_case("or"))
}

/// Keeps separate clauses and explicit rejections out of the command parser.
fn is_single_affirmative_line(input: &str) -> bool {
    let input = input.trim_end_matches(|ch: char| ch.is_whitespace() || ".!?;".contains(ch));
    if input.contains(['.', '!', '?', ';']) {
        return false;
    }
    if let Some((_, clause)) = input.rsplit_once(',')
        && clause
            .split(|ch: char| !ch.is_alphanumeric())
            .find(|word| !word.is_empty())
            .is_some_and(|word| word.eq_ignore_ascii_case("no"))
    {
        return false;
    }
    let mut words = input
        .rsplit(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty());
    !words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("no") || word.eq_ignore_ascii_case("not"))
        && !words.any(|word| word.eq_ignore_ascii_case("not"))
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
