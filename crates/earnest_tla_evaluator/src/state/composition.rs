use super::{
    ActionControl, ActionList, ActionMode, ActionState, Environment, EvaluationError, Evaluator,
    Node, RelationKind, StateFrame, States, Value, evaluate_predicate, run_action, step_action,
};
use std::rc::Rc;

type Control = Result<ActionControl, EvaluationError>;

pub(super) type Visitor<'program, 'visit> =
    dyn FnMut(&mut Evaluator<'program, '_>, &mut [Option<Value>]) -> Control + 'visit;

#[derive(Clone, Copy)]
enum Leg<'state> {
    First,
    Second(&'state [Option<Value>]),
}

fn visit<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    action: &'program Node,
    environment: &Environment<'program>,
    current: StateFrame<'_>,
    (next, scope): (&mut [Option<Value>], &[Rc<()>]),
    leg: Leg<'_>,
    visitor: &mut Visitor<'program, '_>,
) -> Control {
    let inherited = evaluator.deferred_action();
    let mut pending = evaluator.pending.take();
    let mut resume = |engine: &mut Evaluator<'program, '_>, values: &mut [Option<Value>]| {
        std::mem::swap(&mut pending, &mut engine.pending);
        let previous = engine.deferred_action();
        if let Some(mut action) = previous.clone()
            && !inherited
                .as_ref()
                .is_some_and(|outer| Rc::ptr_eq(outer, &action))
        {
            match leg {
                Leg::First => Rc::make_mut(&mut action).bind_next(values),
                Leg::Second(middle) => Rc::make_mut(&mut action).bind_current(middle),
            }
            engine.restore_action(Some(action));
        }
        let result = visitor(engine, values);
        engine.restore_action(previous);
        std::mem::swap(&mut pending, &mut engine.pending);
        result
    };
    let mut unused = Vec::new();
    let mut state = ActionState {
        current,
        next,
        scope,
        mode: ActionMode::Enabled,
        capture: false,
        choice: None,
        incoming: None,
        output: &mut unused,
        visit: Some(&mut resume),
    };
    let result = run_action(evaluator, action, environment.clone(), None, &mut state);
    evaluator.pending = pending;
    result
}

fn intermediates<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    first: &'program Node,
    environment: &Environment<'program>,
    current: StateFrame<'_>,
    mut visitor: impl FnMut(&mut Evaluator<'program, '_>, &[Option<Value>], &[Rc<()>]) -> Control,
) -> Control {
    let mut middle = super::witness_slots(evaluator.program(), environment);
    visit(
        evaluator,
        first,
        environment,
        current,
        (&mut middle.values, &middle.frames),
        Leg::First,
        &mut |engine, values| visitor(engine, values, &middle.frames),
    )
}

pub(super) fn generate<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    first: &'program Node,
    second: &'program Node,
    environment: &Environment<'program>,
    rest: &ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Control {
    let mut target = state.next.to_vec();
    intermediates(
        evaluator,
        first,
        environment,
        state.current,
        |engine, middle, scope| {
            visit(
                engine,
                second,
                environment,
                StateFrame::Successor(middle, scope),
                (&mut target, state.scope),
                Leg::Second(middle),
                &mut |engine, values| {
                    state.next.swap_with_slice(values);
                    let result = step_action(engine, rest.clone(), state);
                    state.next.swap_with_slice(values);
                    result
                },
            )
        },
    )
}

pub(crate) fn holds<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    first: &'program Node,
    second: &'program Node,
    environment: &Environment<'program>,
    states: States<'_>,
) -> Result<bool, EvaluationError> {
    let mut selected = None;
    let result = intermediates(
        evaluator,
        first,
        environment,
        states.current,
        |engine, middle, scope| {
            let inherited = engine.deferred_action();
            let outcome = evaluate_predicate(
                engine,
                second,
                environment,
                States {
                    current: StateFrame::Successor(middle, scope),
                    next: states.next,
                },
                RelationKind::Next,
            )?;
            if outcome == ActionControl::FoundWitness {
                selected = engine.deferred_action();
                if let Some(action) = &mut selected
                    && !inherited
                        .as_ref()
                        .is_some_and(|outer| Rc::ptr_eq(outer, action))
                {
                    Rc::make_mut(action).bind_current(middle);
                }
            }
            Ok(outcome)
        },
    )?;
    if result == ActionControl::FoundWitness {
        evaluator.restore_action(selected);
        return Ok(true);
    }
    Ok(false)
}
