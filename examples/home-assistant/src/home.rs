//! The simulated smart home: a catalog of two lamps, the command vocabulary, and the replies.
//!
//! Nothing here touches hardware, so the logic builds on any target.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;
use core::str::FromStr;

use esp_agent::model::Embedder;
use esp_agent::ranking::{Query, Ranking, SearchError};
use esp_agent::turns::{
    Command, Conversation, TargetCatalog, TargetId, TargetLookup, TargetMatch, TargetSelector,
    TurnCommands, TurnHandler, TurnOutcome, TurnQuery, Vocabulary, targets,
};

use crate::console::SubmittedLine;

/// Identifier of the desk lamp in the catalog.
pub const DESK: TargetId = 1;
/// Identifier of the floor lamp in the catalog.
pub const FLOOR: TargetId = 2;

// ANCHOR: catalog
/// The lamps, the phrases that name them, and the replies that pick one out of a question.
static LAMPS: TargetCatalog = targets! {
    device Desk = 1, "desk lamp" {
        replies ["desk", "desk one"];
    }
    device Floor = 2, "floor lamp" {
        replies ["floor", "floor one"];
    }
    choose "lamp" from [Desk, Floor];
    group ["living room", "living room lights"] = [Desk, Floor];
};
// ANCHOR_END: catalog

// ANCHOR: examples
/// What the user can ask a lamp to do, with the arguments read from the original input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", cancel("cancel", "never mind"))]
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
    /// Ask which brightness the user wants. The firmware builds it from a shorter command.
    BeginDim,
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
    UnknownTarget(TargetId),
    /// The brightness question needs exactly one lamp.
    NameOneLamp,
}

/// A command that ran, with the targets it ran on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    action: Action,
    targets: Vec<TargetId>,
}

/// The state of one simulated lamp. Its name and replies live in the catalog.
#[derive(Debug, Clone, Copy)]
struct Lamp {
    id: TargetId,
    on: bool,
    brightness: u8,
}

/// The simulated home that one conversation controls.
#[derive(Debug)]
pub struct Home {
    lamps: [Lamp; 2],
    /// The lamp whose brightness the user was asked for, while the question is open.
    awaiting_brightness: Option<TargetId>,
}

impl Home {
    /// Creates a home with both lamps off at full brightness.
    pub const fn new() -> Self {
        Self {
            lamps: [
                Lamp {
                    id: DESK,
                    on: false,
                    brightness: 100,
                },
                Lamp {
                    id: FLOOR,
                    on: false,
                    brightness: 100,
                },
            ],
            awaiting_brightness: None,
        }
    }

    /// Handles a submitted serial line and returns the reply to print, if any.
    pub fn respond(
        &mut self,
        conversation: &mut Conversation<Action>,
        line: &SubmittedLine,
    ) -> Option<String> {
        let input = line.text().trim_start();
        // A new command abandons the question even if the editor truncated the line.
        if self.awaiting_brightness.is_some() && starts_like_command(input) {
            self.awaiting_brightness = None;
        }
        if matches!(line, SubmittedLine::Truncated(_)) {
            return Some(String::from("Please enter a shorter, complete command."));
        }
        let input = input.trim_end();
        if input.is_empty() {
            // An empty line drops both questions, so `|` must evaluate both sides.
            let cancelled = conversation.cancel() | self.awaiting_brightness.take().is_some();
            return cancelled.then(|| String::from("Okay, never mind."));
        }
        let query = Query::new(input).with_ranking(Ranking::word_overlap());
        let outcome = conversation
            .turn(query, MIN_SIMILARITY, self)
            .expect("word overlap ranks without postings");
        // A new command replaces the question, even when it did not run.
        if matches!(
            outcome,
            TurnOutcome::Clarify(_) | TurnOutcome::NeedTarget | TurnOutcome::Failed(_)
        ) {
            self.awaiting_brightness = None;
        }
        Some(self.reply(&outcome))
    }

    #[cfg(test)]
    pub fn state(&self, id: TargetId) -> Option<(bool, u8)> {
        self.lamp(id).map(|lamp| (lamp.on, lamp.brightness))
    }

    fn lamp(&self, id: TargetId) -> Option<&Lamp> {
        self.lamps.iter().find(|lamp| lamp.id == id)
    }

    /// Words the user can say for a target, such as "the desk lamp".
    fn name_of(&self, targets: &[TargetId]) -> String {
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
            names.push_str(LAMPS.name(*id).unwrap_or("device"));
        }
        names
    }

    /// Writes the reply to `outcome` in plain English.
    pub fn reply(&self, outcome: &TurnOutcome<Done, HomeError>) -> String {
        let mut reply = String::new();
        match outcome {
            TurnOutcome::Executed(done) => {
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
                    Action::BeginDim => return String::from(BRIGHTNESS_QUESTION),
                };
            }
            TurnOutcome::Failed(error) => {
                let _ = match error {
                    HomeError::NoTarget => write!(reply, "That command has no lamp."),
                    HomeError::UnknownTarget(id) => write!(reply, "I do not know device {id}."),
                    HomeError::NameOneLamp => write!(reply, "Please name one lamp to dim."),
                };
            }
            TurnOutcome::Clarify(choices) => {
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
                        name = LAMPS.name(*id).unwrap_or("device")
                    );
                }
                reply.push('?');
            }
            TurnOutcome::Cancelled => reply.push_str("Okay, never mind."),
            TurnOutcome::NeedTarget => {
                reply.push_str("Please give the full command and name a lamp.")
            }
            TurnOutcome::Unrecognized if self.awaiting_brightness.is_some() => {
                reply.push_str(BRIGHTNESS_QUESTION);
            }
            TurnOutcome::Unrecognized => {
                reply.push_str("Sorry, I did not understand. Try \"Turn on the lamp\".");
            }
        }
        reply
    }
}

/// The lowest similarity at which a turn is accepted as a command.
const MIN_SIMILARITY: f32 = 0.20;

/// What the firmware asks after "dim <lamp>".
const BRIGHTNESS_QUESTION: &str = "To what brightness?";

// ANCHOR: brightness_followup
/// Recognizes "dim <lamp>" when the lamp is a known selector or the word "it".
fn begin_dim(input: &str) -> Option<Command<'_, Action>> {
    let rest = strip_prefix_ignore_case(trim_sentence(input), "dim ")?.trim();
    let target = if rest.eq_ignore_ascii_case("it") {
        TargetSelector::Previous
    } else if LAMPS.contains_selector(rest) {
        TargetSelector::Explicit(rest)
    } else {
        return None;
    };
    Some(Command {
        action: Action::BeginDim,
        target,
    })
}

/// Tells whether the line opens with a command verb, whether or not it is a valid command.
fn starts_like_command(input: &str) -> bool {
    input.split_whitespace().next().is_some_and(|first| {
        ["dim", "turn", "switch", "trun", "shut", "set"]
            .iter()
            .any(|verb| first.eq_ignore_ascii_case(verb))
    })
}

/// Reads a bare brightness such as "37 percent" or "37%".
fn parse_level(input: &str) -> Option<Percent> {
    let input = trim_sentence(input);
    strip_suffix_ignore_case(input, " percent")
        .or_else(|| strip_suffix_ignore_case(input, "%"))?
        .trim()
        .parse()
        .ok()
}
// ANCHOR_END: brightness_followup

// ANCHOR: handler
impl TurnHandler<Action> for Home {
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
        // A bare brightness answers the question that this firmware asked.
        if let Some(lamp) = self.awaiting_brightness
            && let Some(level) = parse_level(input)
        {
            return Ok(LAMPS.name(lamp).map(|name| Command {
                action: Action::SetBrightness { level },
                target: TargetSelector::Explicit(name),
            }));
        }
        match begin_dim(input) {
            Some(command) => Ok(Some(command)),
            None => Vocabulary::<Action>::derived().parse_turn(
                input,
                embedder,
                min_similarity,
                query,
                &LAMPS,
            ),
        }
    }

    fn cancels(&self, input: &str) -> bool {
        Vocabulary::<Action>::derived().cancels(input)
    }

    fn on_cancel(&mut self, _pending: Option<Action>) {
        // The conversation already dropped its own question; only the firmware's is left.
        self.awaiting_brightness = None;
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch {
        LAMPS.resolve_targets(selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        Vocabulary::<Action>::derived().visit_words(visit);
        LAMPS.visit_words(visit);
    }

    fn matches_target(&self, target: TargetId, reply: &str) -> bool {
        LAMPS.matches_target(target, reply)
    }

    fn dispatch(&mut self, action: Action, targets: &[TargetId]) -> Result<Done, HomeError> {
        if targets.is_empty() {
            return Err(HomeError::NoTarget);
        }
        if let Some(unknown) = targets.iter().find(|id| self.lamp(**id).is_none()) {
            return Err(HomeError::UnknownTarget(*unknown));
        }
        if action == Action::BeginDim {
            let &[lamp] = targets else {
                return Err(HomeError::NameOneLamp);
            };
            self.awaiting_brightness = Some(lamp);
        } else {
            for lamp in self
                .lamps
                .iter_mut()
                .filter(|lamp| targets.contains(&lamp.id))
            {
                match action {
                    Action::SetBrightness { level } => lamp.brightness = level.0,
                    Action::TurnOn | Action::BeginDim => lamp.on = true,
                    Action::TurnOff => lamp.on = false,
                }
            }
            self.awaiting_brightness = None;
        }
        Ok(Done {
            action,
            targets: targets.to_vec(),
        })
    }
}
// ANCHOR_END: handler

/// Removes surrounding whitespace and trailing sentence punctuation.
fn trim_sentence(text: &str) -> &str {
    text.trim().trim_end_matches(['.', '!', '?']).trim_end()
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    text.get(start..)?
        .eq_ignore_ascii_case(suffix)
        .then(|| &text[..start])
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
