pub(crate) mod canon;
mod chain;
mod cond;
mod num;
mod packed;
mod shared;
mod val;

use crate::eval::as_bool;
use crate::{Expr, Fault, Frame};
use cond::Cond;
use earnest_value::Value;
use num::Stop;
pub use packed::{Coding, PackedTest, PackedUpdate, Slot};
use shared::Shared;
use std::fmt;
use val::Val;

/// The value of a [`Code`] for a caller that keeps only numbers and booleans, from
/// [`Code::scalar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scalar {
    /// The value is this whole number.
    Int(i64),
    /// The value is this boolean.
    Bool(bool),
    /// The value is of another kind; [`Code::eval`] gives it.
    Other,
}

/// An expression together with the form the search evaluates it in.
///
/// Build one with [`Code::new`] once, before the search, and evaluate it in every state with
/// [`Code::eval`] or [`Code::truth`]. Both give the value or the [`Fault`] that [`crate::eval`] and
/// [`crate::truth`] give for [`Code::expr`] when it reads each slot it binds only inside that
/// binding, as a lowered model does; they are faster because numbers and booleans are computed,
/// fields and records are read where they are, without building a [`Value`] for each step, and a
/// part the expression repeats is computed once. A code keeps its bindings in slots of its own
/// and leaves the slots the expression names as they are.
#[derive(Clone)]
pub struct Code {
    expr: Expr,
    form: Form,
    any_size: bool,
}

#[derive(Clone)]
enum Form {
    Test(Cond),
    Value(Val),
}

impl Form {
    fn of(run: &Expr, shared: &Shared) -> Self {
        match Val::of(run, shared) {
            Val::Cond(test) => Self::Test(test),
            value => Self::Value(value),
        }
    }
}

impl Code {
    /// Prepares `expr` for evaluation. The cost is one walk over the expression.
    #[must_use]
    pub fn new(expr: Expr) -> Self {
        let canonical = canon::prepared(std::slice::from_ref(&expr));
        let run = canonical
            .as_ref()
            .and_then(|all| all.first())
            .unwrap_or(&expr);
        let shared = Shared::of(std::slice::from_ref(run));
        let form = Form::of(run, &shared);
        Self {
            expr,
            form,
            any_size: false,
        }
    }

    /// Prepares expressions that are evaluated one after another in one frame, such as an
    /// action's guard and updates, and gives their codes in the order given.
    ///
    /// A part that several of them repeat, the same expression over the same inputs, is
    /// computed once and then read back, until [`Frame::put`] or a code prepared apart writes to
    /// the frame. The codes keep their bindings in slots of their own that no expression names,
    /// so each gives what [`crate::eval`] gives for its expression, whatever order the codes run
    /// in, as long as every expression reads a slot it binds only inside that binding. The
    /// slots they read as inputs are left as they are.
    #[must_use]
    pub fn together(exprs: impl IntoIterator<Item = Expr>) -> Vec<Self> {
        let exprs: Vec<Expr> = exprs.into_iter().collect();
        let canonical = canon::prepared(&exprs);
        let runs = canonical.as_deref().unwrap_or(&exprs);
        let shared = Shared::of(runs);
        let forms: Vec<Form> = runs.iter().map(|run| Form::of(run, &shared)).collect();
        exprs
            .into_iter()
            .zip(forms)
            .map(|(expr, form)| Self {
                expr,
                form,
                any_size: false,
            })
            .collect()
    }

    /// Prepares the expressions of several groups at once, such as the guard and updates of
    /// each action of one model, each group with the slots of its inputs in order, and gives
    /// each group's codes in the order given.
    ///
    /// Within a group the codes share parts as [`Code::together`] makes them. Across groups they
    /// share a part that two or more groups read outside the parts they already share, if it
    /// holds a loop and either reads each of its inputs through a loop or reads fewer than all
    /// the inputs of a group that reads it. Other parts the groups have in common are worked out
    /// in each group, as is a part that reads a slot that is neither an input nor bound. A prefix
    /// of a guard that the branches of an `if` share is one such part when it reads every input
    /// of each branch and one of them only outside loops. A part that one group reads twice is
    /// shared with every group that reads it.
    ///
    /// A shared part that holds a loop and reads only the state, the inputs and other such
    /// parts is worked out once for each state and each set of values of the inputs it reads, by
    /// their position in their group: a second group that reads it with the same values in its
    /// inputs at the same positions reads that answer back, as long as both run in one frame,
    /// one after the other, over one state. Such a part keeps its answers only when more than
    /// one group reads it, or when it reads fewer than all the inputs of its group. A part that
    /// one group reads with every one of its inputs is worked out as [`Code::together`] works
    /// it out, once for each set of values of those inputs, since no other set reads it back.
    ///
    /// An input whose slot an expression binds is read as any other slot, and gets no shared
    /// answer. Answers from another call are never read back. Each code gives what
    /// [`crate::eval`] gives for its expression under the conditions [`Code::together`] names,
    /// in any order of groups, with or without [`Frame::put`] between.
    #[must_use]
    pub fn across(groups: Vec<(Vec<Expr>, Vec<usize>)>) -> Vec<Vec<Self>> {
        let borrowed: Vec<(&[Expr], &[usize])> = groups
            .iter()
            .map(|(exprs, inputs)| (exprs.as_slice(), inputs.as_slice()))
            .collect();
        let runs = canon::across(&borrowed);
        let shared = Shared::across(&runs);
        groups
            .into_iter()
            .zip(runs)
            .map(|((exprs, inputs), runs)| {
                let shared = shared.for_inputs(&inputs);
                exprs
                    .into_iter()
                    .zip(runs)
                    .map(|(expr, run)| Self {
                        form: Form::of(&with_inputs(run, &inputs), &shared),
                        expr,
                        any_size: false,
                    })
                    .collect()
            })
            .collect()
    }

    /// The same code with whole numbers of any size, as a Quint model's integers are:
    /// arithmetic that leaves 64 bits gives a [`Value::Big`] where it gives [`Fault::Overflow`].
    /// The code runs its 64-bit forms first, and only an evaluation that leaves 64 bits starts
    /// again on the general path.
    #[must_use]
    pub fn of_any_size(self) -> Self {
        Self {
            any_size: true,
            ..self
        }
    }

    /// A code for `expr`, a part of this code's expression, with the numbers this code has.
    #[must_use]
    pub fn part(&self, expr: Expr) -> Self {
        let part = Self::new(expr);
        if self.is_of_any_size() {
            part.of_any_size()
        } else {
            part
        }
    }

    /// Whether its whole numbers have any size, as [`Code::of_any_size`] makes them. Two codes
    /// of the same expression give the same values only when this is the same for both.
    #[must_use]
    pub fn is_of_any_size(&self) -> bool {
        self.any_size
    }

    /// The expression as it was given, for printing it or translating it.
    #[must_use]
    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    /// The local slots the expression reads, when it binds no slot and tests no items of a
    /// collection; `None` when it does.
    ///
    /// Such an expression gives the same value or the same [`Fault`] in every frame with the
    /// same state and the same values in these slots, and evaluating it again in that frame
    /// changes nothing in it, so its earlier answer may be used in place of evaluating it.
    #[must_use]
    pub fn slots_read(&self) -> Option<Vec<usize>> {
        let mut slots = Vec::new();
        self.expr.reads_plainly(&mut slots).then(|| {
            slots.sort_unstable();
            slots.dedup();
            slots
        })
    }

    /// The value of the expression in the state and locals of `frame`.
    ///
    /// # Errors
    ///
    /// A [`Fault`] when the expression has no value in this state.
    pub fn eval(&self, frame: &mut Frame<'_>) -> Result<Value, Fault> {
        let found = match &self.form {
            Form::Value(Val::Num(num)) => num.eval(frame).map(Value::Int).map_err(Stop::fault),
            Form::Value(other) => other.eval(frame),
            Form::Test(test) => test.eval(frame).map(Value::Bool),
        };
        match found {
            Err(fault) if self.any_size => {
                again(fault, frame, |frame| crate::eval(&self.expr, frame))
            }
            found => found,
        }
    }

    /// The value of the expression when it is a number or a boolean, without building a
    /// [`Value`]. It has the same effects on the frame as [`Code::eval`], and gives a fault
    /// exactly when [`Code::eval`] does.
    ///
    /// # Errors
    ///
    /// The [`Fault`] that [`Code::eval`] gives.
    #[inline]
    pub fn scalar(&self, frame: &mut Frame<'_>) -> Result<Scalar, Fault> {
        match &self.form {
            Form::Value(Val::Num(num)) if !self.any_size => {
                num.rest(frame).map(Scalar::Int).map_err(Stop::fault)
            }
            _ => self.other_scalar(frame),
        }
    }

    #[inline(never)]
    fn other_scalar(&self, frame: &mut Frame<'_>) -> Result<Scalar, Fault> {
        let found = match &self.form {
            Form::Value(Val::Num(num)) => num.rest(frame).map(Scalar::Int).map_err(Stop::fault),
            Form::Test(cond) => cond.eval(frame).map(Scalar::Bool),
            Form::Value(other) => other.eval(frame).map(|value| scalar_of(&value)),
        };
        match found {
            Err(fault) if self.any_size => {
                again(fault, frame, |frame| crate::eval(&self.expr, frame))
                    .map(|value| scalar_of(&value))
            }
            found => found,
        }
    }

    /// The expression prepared as a test of a packed row, for a guard, a rule or an end, when it
    /// can be judged from the codes of the fields in `slots` alone: comparisons of whole-number
    /// fields with constants or with each other, possibly through arithmetic, a field of true
    /// or false read or compared, a field of listed values compared with a constant or with a
    /// field of the same list, any expression that reads one field of at most 4096 values and
    /// no local slot it does not bind, and `and`, `or`, `not` and `?:` of those. `None` for
    /// every other expression.
    ///
    /// `slots` gives the slot of each field by position, `None` for a field the row does not
    /// hold by a [`Coding`]. `inputs` gives the value of each local slot the expression reads
    /// as an input, by slot; the test is then prepared for those values only, and is right only
    /// if no part of the expression binds another value to those slots.
    #[must_use]
    pub fn packed_test(
        &self,
        slots: &[Option<Slot>],
        inputs: &[(usize, Value)],
    ) -> Option<PackedTest> {
        PackedTest::of(&self.expr, slots, inputs)
    }

    /// The expression prepared as an update of field `field` that writes its answer from one
    /// packed row into another, when the answer can be worked out from the codes of the fields
    /// in `slots` alone: a whole number worked out as [`Code::packed_test`] works out numbers,
    /// a test that [`Code::packed_test`] takes for a field of true or false, a field with the
    /// same coding copied, any expression that reads one field of at most 4096 values or no
    /// field and no loop, and `?:` of those. `None` otherwise, for an answer that is never a
    /// value of the field, and when `slots` has no slot for `field`. `inputs` is as for
    /// [`Code::packed_test`].
    #[must_use]
    pub fn packed_update(
        &self,
        slots: &[Option<Slot>],
        field: usize,
        inputs: &[(usize, Value)],
    ) -> Option<PackedUpdate> {
        PackedUpdate::of(&self.expr, slots, field, inputs)
    }

    /// Whether the expression is true in the state and locals of `frame`, for a guard or a rule.
    ///
    /// # Errors
    ///
    /// A [`Fault`] when the expression has no value in this state, and [`Fault::NullRead`] or
    /// [`Fault::WrongKind`] when its value is not a boolean.
    #[inline]
    pub fn truth(&self, frame: &mut Frame<'_>) -> Result<bool, Fault> {
        match &self.form {
            Form::Test(test) if !self.any_size => test.eval(frame),
            _ => self.other_truth(frame),
        }
    }

    #[inline(never)]
    fn other_truth(&self, frame: &mut Frame<'_>) -> Result<bool, Fault> {
        let found = match &self.form {
            Form::Test(test) => test.eval(frame),
            Form::Value(value) => value.eval(frame).and_then(|value| as_bool(&value)),
        };
        match found {
            Err(fault) if self.any_size => {
                again(fault, frame, |frame| crate::truth(&self.expr, frame))
            }
            found => found,
        }
    }
}

fn with_inputs(mut expr: Expr, inputs: &[usize]) -> Expr {
    expr.every_part_mut(&mut |part| {
        if let Expr::Local(slot) = part
            && let Some(input) = slot
                .checked_sub(canon::INPUT_TOKEN)
                .and_then(|token| inputs.get(token))
        {
            *slot = *input;
        }
    });
    expr
}

fn scalar_of(value: &Value) -> Scalar {
    match value {
        Value::Int(number) => Scalar::Int(*number),
        Value::Bool(flag) => Scalar::Bool(*flag),
        _ => Scalar::Other,
    }
}

impl From<Expr> for Code {
    fn from(expr: Expr) -> Self {
        Self::new(expr)
    }
}

impl PartialEq for Code {
    fn eq(&self, other: &Self) -> bool {
        self.expr == other.expr
    }
}

impl Eq for Code {}

impl fmt::Debug for Code {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.expr.fmt(formatter)
    }
}

#[cold]
#[inline(never)]
pub(super) fn again<T>(
    fault: Fault,
    frame: &mut Frame<'_>,
    general: impl FnOnce(&mut Frame<'_>) -> Result<T, Fault>,
) -> Result<T, Fault> {
    if crate::eval::retried(fault) {
        frame.of_any_size(general)
    } else {
        Err(fault)
    }
}
