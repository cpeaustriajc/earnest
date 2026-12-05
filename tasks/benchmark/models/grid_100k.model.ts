import { m } from "@earnestjs/model";

export const Grid100k = m.model("Grid100k", {
	a: m.int(0, 9).initial(0),
	b: m.int(0, 9).initial(0),
	c: m.int(0, 9).initial(0),
	d: m.int(0, 9).initial(0),
	e: m.int(0, 9).initial(0),
});

export const turn_a = m.action(Grid100k, "wheel a turns", {
	when: (state) => state.a < 9,
	changes: (state) => ({ a: state.a + 1 }),
});

export const turn_b = m.action(Grid100k, "wheel b turns", {
	when: (state) => state.b < 9,
	changes: (state) => ({ b: state.b + 1 }),
});

export const turn_c = m.action(Grid100k, "wheel c turns", {
	when: (state) => state.c < 9,
	changes: (state) => ({ c: state.c + 1 }),
});

export const turn_d = m.action(Grid100k, "wheel d turns", {
	when: (state) => state.d < 9,
	changes: (state) => ({ d: state.d + 1 }),
});

export const turn_e = m.action(Grid100k, "wheel e turns", {
	when: (state) => state.e < 9,
	changes: (state) => ({ e: state.e + 1 }),
});

export const inside = m.rule(
	Grid100k,
	"Every wheel stays on its dial",
	(state) => state.a <= 9 && state.b <= 9 && state.c <= 9 && state.d <= 9 && state.e <= 9,
);

export const stopped = m.end(
	Grid100k,
	"Every wheel is at its last notch",
	(state) => state.a === 9 && state.b === 9 && state.c === 9 && state.d === 9 && state.e === 9,
);

export type State = m.Infer<typeof Grid100k>;
