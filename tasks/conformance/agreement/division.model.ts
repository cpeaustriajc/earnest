import { m } from "@earnestjs/model";

export const Split = m.model("Split", {
	n: m.int(0, 3).initial(3),
	q: m.int(0, 3).initial(0),
});

export const cut = m.action(Split, "the number is cut", {
	input: { by: m.int(0, 2) },
	changes: (state, { by }) => ({ q: m.div(state.n, by) }),
});

export const Below = m.model("Below", {
	n: m.int(-1, 1).initial(-1),
	q: m.int(-1, 1).initial(0),
});

export const slice = m.action(Below, "the number is cut", {
	changes: (state) => ({ q: m.div(state.n, 1) }),
});
