use crate::expand::{Whence, chosen};
use crate::explore::Search;
use crate::graph::Graph;
use crate::limits::asked;
use crate::outcome::{
    Change, Finding, FindingKind, Named, Outcome, Path, RuleKind, RuleOutcome, Shown, Status, Step,
    Verdict,
};
use crate::outline::Outline;
use crate::picks::{combinations, sets_of};
use earnest_value::Value;

const STUCK: &str = "no action can happen here, and the model does not mark it as an end";
const NO_START: &str = "the search found no start state, so it judged no state and its rules \
     say nothing";

impl Search<'_> {
    pub(crate) fn shown(&self, value: &Value) -> Shown {
        Shown {
            text: self.model.symbols.show(value),
            json: self.model.symbols.json(value),
        }
    }

    pub(crate) fn named(&self, state: &[Value]) -> Vec<Named> {
        self.model
            .fields
            .iter()
            .zip(state)
            .map(|(field, value)| Named {
                name: field.name.clone(),
                value: self.shown(value),
            })
            .collect()
    }

    pub(crate) fn input_values(
        &self,
        position: usize,
        input: usize,
        before: &[Value],
    ) -> Option<Vec<Value>> {
        let action = self.model.actions.get(position)?;
        match sets_of(self.model, position) {
            Some(_) => combinations(self.model, position, before)
                .0
                .into_iter()
                .nth(input),
            None => chosen(action, input)
                .map(Option::<&Value>::cloned)
                .collect(),
        }
    }

    fn step(&self, from: usize, to: usize) -> Option<Step> {
        self.step_by(from, to, None)
    }

    pub(crate) fn step_by(&self, from: usize, to: usize, only: Option<usize>) -> Option<Step> {
        let (position, input) = self.choice_by(from, to, only)?;
        let before = self.store.state(from);
        let after = self.store.state(to);
        let action = self.model.actions.get(position)?;
        let picked = match sets_of(self.model, position) {
            Some(_) => Some(
                combinations(self.model, position, &before)
                    .0
                    .into_iter()
                    .nth(input)?,
            ),
            None => None,
        };
        let values: Vec<Option<&Value>> = match &picked {
            Some(found) => found.iter().map(Some).collect(),
            None => chosen(action, input).collect(),
        };
        let input = action
            .inputs
            .iter()
            .zip(values)
            .map(|(each, value)| {
                Some(Named {
                    name: each.name.clone(),
                    value: self.shown(value?),
                })
            })
            .collect::<Option<Vec<Named>>>()?;
        let changes = self
            .model
            .fields
            .iter()
            .zip(before.iter().zip(&after))
            .filter(|(_, (old, new))| old != new)
            .map(|(field, (old, new))| Change {
                field: field.name.clone(),
                before: self.shown(old),
                after: self.shown(new),
            })
            .collect();
        Some(Step {
            action: action.id.clone(),
            label: action.label.clone(),
            input,
            changes,
            state: self.named(&after),
        })
    }

    fn path_to(&self, target: usize) -> Path {
        let mut chain = vec![target];
        let mut at = target;
        while let Some(parent) = self.store.parent(at) {
            chain.push(parent);
            at = parent;
        }
        chain.reverse();
        let start = chain
            .first()
            .map_or_default(|id| self.named(&self.store.state(*id)));
        let steps = chain
            .windows(2)
            .filter_map(|pair| {
                let [from, to] = pair else { return None };
                self.step(*from, *to)
            })
            .collect();
        Path { start, steps }
    }

    fn fault_source(&self, whence: Whence) -> String {
        let model = self.model;
        let action_id = |position: usize| model.actions.get(position).map_or("", |found| &found.id);
        match whence {
            Whence::Rule(rule) => format!(
                "the rule `{}`",
                model.rules.get(rule).map_or("", |found| &found.id)
            ),
            Whence::Guard(action) => format!("the condition of the action `{}`", action_id(action)),
            Whence::Update(action) => format!("the change of the action `{}`", action_id(action)),
            Whence::End(end) => format!(
                "the end `{}`",
                model.ends.get(end).map_or("", |found| &found.id)
            ),
        }
    }

    fn findings(&self, later: Option<&(usize, String)>) -> Vec<Finding> {
        let mut findings = Vec::new();
        if self.start_states == Some(0) && !self.model.actions.is_empty() {
            findings.push(Finding {
                kind: FindingKind::NoStart,
                message: NO_START.to_owned(),
                path: Path {
                    start: Vec::new(),
                    steps: Vec::new(),
                },
            });
        }
        if let Some(id) = self.stuck {
            findings.push(Finding {
                kind: FindingKind::Stuck,
                message: STUCK.to_owned(),
                path: self.path_to(id),
            });
        }
        if let Some((id, field)) = self.outside {
            let name = self
                .model
                .fields
                .get(field)
                .map_or("", |found| found.name.as_str());
            findings.push(Finding {
                kind: FindingKind::OutOfRange,
                message: format!("the field `{name}` leaves the values it declares"),
                path: self.path_to(id),
            });
        }
        if let Some((id, whence, fault)) = self.trouble {
            let source = self.fault_source(whence);
            findings.push(Finding {
                kind: FindingKind::Fault,
                message: format!("{source} {} in this state", fault.describe()),
                path: self.path_to(id),
            });
        } else if let Some((id, message)) = later {
            findings.push(Finding {
                kind: FindingKind::Fault,
                message: message.clone(),
                path: self.path_to(*id),
            });
        }
        findings
    }

    fn graph_or_outline(&self) -> (Option<Graph>, Option<Outline>) {
        if !self.gives_graph {
            return (None, None);
        }
        if self.limits.outline
            && let Some(outline) = self.outline()
        {
            return (None, Some(outline));
        }
        (Some(self.graph()), None)
    }

    pub(crate) fn outcome(&mut self) -> Outcome {
        let taken = (!self.gives_graph).then(|| std::mem::take(&mut self.arrows));
        if self.judges_runs() {
            self.finish_search();
        }
        let only_rule = self.limits.only_rule.as_deref();
        let judged_everywhere =
            |unjudged: bool| self.reason.is_none() && !self.cut_short && !unjudged;
        let mut rules: Vec<RuleOutcome> = self
            .model
            .rules
            .iter()
            .zip(self.first_broken.iter().zip(&self.unjudged))
            .filter(|(rule, _)| asked(only_rule, &rule.id))
            .map(|(rule, (first, unjudged))| RuleOutcome {
                id: rule.id.clone(),
                says: rule.says.clone(),
                verdict: match first {
                    Some(_) => Verdict::Broken,
                    None if judged_everywhere(*unjudged) => Verdict::Holds,
                    None => Verdict::Unknown,
                },
                path: first.map(|id| self.path_to(id)),
                kind: RuleKind::Always,
                reason: None,
                repeats_from: None,
            })
            .collect();
        let eventual = self.eventually(taken);
        rules.extend(eventual.rules);
        rules.extend(self.witnesses());
        let findings = self.findings(eventual.trouble.as_ref());
        let (graph, outline) = self.graph_or_outline();
        let failed =
            !findings.is_empty() || rules.iter().any(|rule| rule.verdict == Verdict::Broken);
        let reason = self.reason.clone().or_else(|| Self::unplayed(&rules));
        let status = match (failed, &reason) {
            (true, _) => Status::Fail,
            (false, Some(_)) => Status::Unfinished,
            (false, None) => Status::Pass,
        };
        Outcome {
            status,
            states: self.store.len(),
            rules,
            findings,
            reason,
            computes_beyond_32_bits: self.computed_beyond_32_bits,
            graph,
            outline,
        }
    }
}
