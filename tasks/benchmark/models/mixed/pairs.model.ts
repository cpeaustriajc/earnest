import { m } from "@earnestjs/model";

export const Pairs = m.model("Pairs", {
	a: m.int(0, 14).initial(0),
	b: m.int(0, 14).initial(0),
});

export const raiseB = m.action(Pairs, "the upper number goes up", {
	when: (state) => state.b < 14,
	changes: (state) => ({ b: state.b + 1 }),
});

export const raiseA = m.action(Pairs, "the lower number catches up by one", {
	when: (state) => state.a < state.b,
	changes: (state) => ({ a: state.a + 1 }),
});

export const ordered = m.rule(Pairs, "The lower number never passes the upper", (state) => state.a <= state.b);

export const level = m.end(Pairs, "Both numbers are at the top", (state) => state.a === 14 && state.b === 14);
