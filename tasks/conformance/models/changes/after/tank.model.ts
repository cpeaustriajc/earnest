import { m } from "@earnestjs/model";

export const Tank = m.model("Tank", {
	level: m.int(0, 3).initial(0),
});

export const fill = m.action(Tank, "the pump adds a unit", {
	when: (state) => state.level < 3,
	changes: (state) => ({ level: state.level + 1 }),
});

export const capped = m.rule(Tank, "The level is at most three", (state) => state.level <= 3);

export const floor = m.rule(Tank, "The level is at least one", (state) => state.level >= 1);

export const steady = m.rule(Tank, "The level stays within the tank", (state) => state.level < 4);

export const named = m.rule(Tank, "The level is tiny", (state) => state.level < 4);

export const kept = m.rule(Tank, "The level is never six", (state) => state.level !== 6);

export const fresh = m.rule(Tank, "The level is never seven", (state) => state.level !== 7);

export const full = m.end(Tank, "The tank is full", (state) => state.level === 3);

export type State = m.Infer<typeof Tank>;
