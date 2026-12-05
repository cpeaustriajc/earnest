import { m } from "@earnestjs/model";

export const Grid1k = m.model("Grid1k", {
	a: m.int(0, 9).initial(0),
	b: m.int(0, 9).initial(0),
	c: m.int(0, 9).initial(0),
});

export const turn_a = m.action(Grid1k, "wheel a turns", {
	when: (state) => state.a < 9,
	changes: (state) => ({ a: state.a + 1 }),
});

export const turn_b = m.action(Grid1k, "wheel b turns", {
	when: (state) => state.b < 9,
	changes: (state) => ({ b: state.b + 1 }),
});

export const turn_c = m.action(Grid1k, "wheel c turns", {
	when: (state) => state.c < 9,
	changes: (state) => ({ c: state.c + 1 }),
});

export const inside = m.rule(Grid1k, "Every wheel stays on its dial", (state) => state.a <= 9 && state.b <= 9 && state.c <= 9);

export const stopped = m.end(Grid1k, "Every wheel is at its last notch", (state) => state.a === 9 && state.b === 9 && state.c === 9);

export type State = m.Infer<typeof Grid1k>;
