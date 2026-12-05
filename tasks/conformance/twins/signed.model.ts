import { m } from "@earnestjs/model";

export const Signed = m.model("Signed", {
	dividend: m.oneOf([-7, 7]),
	divisor: m.oneOf([-2, 2]),
	quotient: m.int(-4, 4).initial(0),
	remainder: m.int(-2, 2).initial(0),
	done: m.boolean().initial(false),
});

export const divide = m.action(Signed, "the pair is divided", {
	when: (state) => !state.done,
	changes: (state) => ({ quotient: m.div(state.dividend, state.divisor), remainder: m.rem(state.dividend, state.divisor), done: true }),
});

export const over = m.end(Signed, "A divided pair is done", (state) => state.done);

export const rebuilt = m.rule(
	Signed,
	"The quotient and the remainder give the number back",
	(state) => !state.done || state.quotient * state.divisor + state.remainder === state.dividend,
);

export const truncated = m.rule(Signed, "The quotient drops its fraction", (state) => !state.done || state.quotient === 3 || state.quotient === -3);

export const signs = m.rule(Signed, "The remainder has the sign of the number", (state) => !state.done || state.remainder * state.dividend > 0);

export const floored = m.rule(Signed, "The quotient is the floor", (state) => !state.done || state.quotient !== -3);
