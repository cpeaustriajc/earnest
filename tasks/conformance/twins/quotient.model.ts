import { m } from "@earnestjs/model";

export const Quotient = m.model("Quotient", {
	number: m.int(0, 9),
	result: m.int(0, 9).initial(0),
	by: m.int(1, 3).initial(1),
	done: m.boolean().initial(false),
});

export const divide = m.action(Quotient, "the number is divided", {
	input: { by: m.int(1, 3) },
	when: (state) => !state.done,
	changes: (state, { by }) => ({ result: m.div(state.number, by), by, done: true }),
});

export const take = m.action(Quotient, "the quotient becomes the number", {
	when: (state) => state.done,
	changes: (state) => ({ number: state.result, done: false }),
});

export const floor = m.rule(
	Quotient,
	"The quotient is the number divided by the divisor, without a fraction",
	(state) => !state.done || (state.result * state.by <= state.number && state.number < state.result * state.by + state.by),
);

export const smaller = m.rule(Quotient, "The quotient is always below the number", (state) => !state.done || state.result < state.number);
