import { m } from "@earnestjs/model";

export const Grid10m = m.model("Grid10m", {
	a: m.int(0, 9).initial(0),
	b: m.int(0, 9).initial(0),
	c: m.int(0, 9).initial(0),
	d: m.int(0, 9).initial(0),
	e: m.int(0, 9).initial(0),
	f: m.int(0, 9).initial(0),
	g: m.int(0, 9).initial(0),
});

export const turn_a = m.action(Grid10m, "wheel a turns", {
	when: (state) => state.a < 9,
	changes: (state) => ({ a: state.a + 1 }),
});

export const turn_b = m.action(Grid10m, "wheel b turns", {
	when: (state) => state.b < 9,
	changes: (state) => ({ b: state.b + 1 }),
});

export const turn_c = m.action(Grid10m, "wheel c turns", {
	when: (state) => state.c < 9,
	changes: (state) => ({ c: state.c + 1 }),
});

export const turn_d = m.action(Grid10m, "wheel d turns", {
	when: (state) => state.d < 9,
	changes: (state) => ({ d: state.d + 1 }),
});

export const turn_e = m.action(Grid10m, "wheel e turns", {
	when: (state) => state.e < 9,
	changes: (state) => ({ e: state.e + 1 }),
});

export const turn_f = m.action(Grid10m, "wheel f turns", {
	when: (state) => state.f < 9,
	changes: (state) => ({ f: state.f + 1 }),
});

export const turn_g = m.action(Grid10m, "wheel g turns", {
	when: (state) => state.g < 9,
	changes: (state) => ({ g: state.g + 1 }),
});

export const inside = m.rule(
	Grid10m,
	"Every wheel stays on its dial",
	(state) => state.a <= 9 && state.b <= 9 && state.c <= 9 && state.d <= 9 && state.e <= 9 && state.f <= 9 && state.g <= 9,
);

export const stopped = m.end(
	Grid10m,
	"Every wheel is at its last notch",
	(state) => state.a === 9 && state.b === 9 && state.c === 9 && state.d === 9 && state.e === 9 && state.f === 9 && state.g === 9,
);

export type State = m.Infer<typeof Grid10m>;
