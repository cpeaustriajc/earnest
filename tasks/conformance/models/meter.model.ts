import { m } from "@earnestjs/model";

export const Meter = m.model("Meter", {
	level: m.int(-1, 1).initial(1),
});

export const drain = m.action(Meter, "the meter drains", {
	when: (state) => state.level >= 0,
	changes: (state) => ({ level: state.level - 1 }),
});

export const refill = m.action(Meter, "the meter refills on an even level", {
	when: (state) => m.rem(state.level, state.level + 1) === 0,
	changes: () => ({ level: 1 }),
});

export const floor = m.rule(Meter, "The level is never below minus one", (state) => state.level + 1 >= 0);

export const empty = m.end(Meter, "The meter is below zero", (state) => state.level < 0);

export type State = m.Infer<typeof Meter>;
