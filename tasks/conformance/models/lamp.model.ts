import { m } from "@earnestjs/model";

export const Lamp = m.model("Lamp", {
	power: m.boolean(),
	level: m.int(0, 2).initial(0),
});

export const toggle = m.action(Lamp, "someone flips the switch", {
	changes: (state) => ({ power: !state.power }),
});

export const brighten = m.action(Lamp, "someone turns the dial up", {
	when: (state) => state.power && state.level < 2,
	changes: (state) => ({ level: state.level + 1 }),
});

export const dim = m.rule(Lamp, "The dial is never at full while the lamp is off", (state) => state.power || state.level < 2);

export type State = m.Infer<typeof Lamp>;
