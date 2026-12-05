import { m } from "@earnestjs/model";

const Wide = m.int(0, 99);

export const Slow = m.model("Slow", {
	a: m.int(0, 9).initial(0),
	b: m.int(0, 9).initial(0),
	c: m.int(0, 9).initial(0),
});

export const first = m.action(Slow, "the first wheel turns", {
	when: (state) => state.a < 9,
	changes: (state) => ({ a: state.a + 1 }),
});

export const second = m.action(Slow, "the second wheel turns", {
	when: (state) => state.b < 9,
	changes: (state) => ({ b: state.b + 1 }),
});

export const third = m.action(Slow, "the third wheel turns", {
	when: (state) => state.c < 9,
	changes: (state) => ({ c: state.c + 1 }),
});

export const heavy = m.rule(Slow, "No sum of three wide numbers and the wheels is below zero", (state) =>
	m.forall(Wide, (firstWide) => m.forall(Wide, (secondWide) => m.forall(Wide, (thirdWide) => firstWide + secondWide + thirdWide + state.a + state.b + state.c >= 0))),
);

export const stopped = m.end(Slow, "Every wheel is at its last notch", (state) => state.a === 9 && state.b === 9 && state.c === 9);

export type State = m.Infer<typeof Slow>;
