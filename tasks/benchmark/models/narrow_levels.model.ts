import { m } from "@earnestjs/model";

export const NarrowLevels = m.model("NarrowLevels", {
	t: m.int(0, 1999).initial(0),
	y: m.int(0, 599).initial(0),
});

export const step = m.action(NarrowLevels, "time passes", {
	when: (state) => state.t < 1999,
	changes: (state) => ({ t: state.t + 1 }),
});

export const shift = m.action(NarrowLevels, "time passes and the walker moves", {
	when: (state) => state.t < 1999 && state.y < 599,
	changes: (state) => ({ t: state.t + 1, y: state.y + 1 }),
});

export const inside = m.rule(NarrowLevels, "The walker stays in the corridor", (state) => state.y <= 599);

export const stopped = m.end(NarrowLevels, "Time is at its last tick", (state) => state.t === 1999);

export type State = m.Infer<typeof NarrowLevels>;
