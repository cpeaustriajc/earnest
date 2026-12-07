use crate::graph::Graph;
use crate::outline::Outline;
use serde::{Serialize, Serializer};
use serde_json::Value as Json;

/// One value of a model, already printed both ways.
///
/// It serializes as `json` alone, so a path in the JSON output holds plain JSON values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The value as the text report prints it, such as `"locked"` or `{1, 2}`.
    pub text: String,
    /// The value as the JSON output holds it.
    pub json: Json,
}

impl Serialize for Shown {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(serializer)
    }
}

/// A state field or an action input with its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named {
    /// The field's or the input's name.
    pub name: String,
    /// Its value.
    pub value: Shown,
}

/// One field an action changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    /// The field's name.
    pub field: String,
    /// The value before the action.
    pub before: Shown,
    /// The value after it.
    pub after: Shown,
}

/// One action taken along a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// The action's id.
    pub action: String,
    /// The action's sentence.
    pub label: String,
    /// The value chosen for each input, in the action's input order.
    pub input: Vec<Named>,
    /// The fields whose value changed, in field order. Empty when the action led back to the
    /// same state.
    pub changes: Vec<Change>,
    /// Every field after the action, in field order.
    pub state: Vec<Named>,
}

/// A way to reach a state: a start state, then one action after another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Path {
    /// Every field of the start state, in field order.
    pub start: Vec<Named>,
    /// The actions taken, first to last. Empty when the start state is the state reached.
    pub steps: Vec<Step>,
}

/// What the search learned about one rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Verdict {
    /// True in every reachable state, and judged in every state the search counted: the
    /// search ended at the last state, found no state out of range and no fault, so no state
    /// is left unjudged or unexplored.
    Holds,
    /// False in a reachable state.
    Broken,
    /// Not seen broken, but not judged in every state either: the search stopped at a limit,
    /// the rule can't be evaluated in some state, or a state out of range or a fault in an
    /// action or an end cut the search short, so some state was not judged or not reached.
    Unknown,
}

/// What a [`RuleOutcome`] is the result of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RuleKind {
    /// A rule that must be true in every reachable state.
    #[default]
    Always,
    /// A rule about a state every run reaches.
    Eventually,
    /// A witness: a path the model must be able to take, with a condition at its end.
    Witness,
}

impl RuleKind {
    /// Whether this is [`Self::Always`], the kind the JSON output leaves out.
    #[must_use]
    pub fn is_always(&self) -> bool {
        *self == Self::Always
    }
}

/// One rule's result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RuleOutcome {
    /// The rule's id.
    pub id: String,
    /// The rule's sentence.
    pub says: String,
    /// What the search learned.
    pub verdict: Verdict,
    /// For a rule that must be true in every state, a shortest path to a state that breaks
    /// it. For a rule about a state every run reaches, a path into the run that never
    /// reaches it. For a witness, the path played until it broke. Present exactly when the
    /// verdict is [`Verdict::Broken`].
    pub path: Option<Path>,
    /// What kind of rule this is. It is serialized for every kind but [`RuleKind::Always`].
    #[serde(skip_serializing_if = "RuleKind::is_always")]
    pub kind: RuleKind,
    /// Why a rule about runs or a witness is broken, as a sentence for the report. `None`
    /// for a rule that must be true in every state, and for a verdict that is not
    /// [`Verdict::Broken`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// For a broken rule about runs whose path ends in a loop: the position in the path's
    /// steps of the first step of the loop. The steps from there on can repeat forever.
    /// `None` when the run stops after the path's last step, and for every other rule.
    #[serde(rename = "repeatsFrom", skip_serializing_if = "Option::is_none")]
    pub repeats_from: Option<usize>,
}

/// What kind of trouble a [`Finding`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum FindingKind {
    /// No action can happen in the state and no end marks it.
    Stuck,
    /// A field holds a value outside what it declares.
    OutOfRange,
    /// A rule, an action or an end can't be evaluated in the state.
    Fault,
    /// The model has actions and no start state, so the search judged no state. Its path is
    /// empty.
    NoStart,
}

/// Something wrong with a model that is not a broken rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// The kind of trouble.
    pub kind: FindingKind,
    /// A sentence for the report, naming the field, rule or action involved.
    pub message: String,
    /// A shortest path to the first state where it happens.
    pub path: Path,
}

/// The one-word result of checking a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Status {
    /// Every reachable state was visited and nothing is wrong.
    Pass,
    /// A rule is broken or there is a finding, whether or not the search finished.
    Fail,
    /// The search stopped at a limit with nothing found wrong so far.
    Unfinished,
}

/// Everything one search found.
///
/// It serializes into the fields the JSON output documents for a model, apart from the name,
/// file, line, time and cache state, which the caller adds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    /// The one-word result.
    pub status: Status,
    /// How many distinct states were visited, counting any state out of range. When the search
    /// stopped at a limit, this is the count so far.
    pub states: usize,
    /// One entry per checked rule, in the model's rule order.
    pub rules: Vec<RuleOutcome>,
    /// At most one finding of each kind, in the order stuck, out of range, fault: the first
    /// state the search met with that trouble.
    pub findings: Vec<Finding>,
    /// Why the search stopped early, such as `state limit of 1000`. `None` when it visited
    /// every state.
    pub reason: Option<String>,
    /// Whether any arithmetic the search evaluated gave a number outside 32 bits, which TLC's
    /// integers can't hold. It is not serialized.
    #[serde(skip)]
    pub computes_beyond_32_bits: bool,
    /// The states and arrows for a chart, when the limits asked to keep them. It is not
    /// serialized.
    #[serde(skip)]
    pub graph: Option<Graph>,
    /// What a chart needs of the states and arrows, held in far less memory than
    /// [`Self::graph`], when the limits asked for an outline in its place. It is not serialized.
    #[serde(skip)]
    pub outline: Option<Outline>,
}
