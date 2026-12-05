import { m } from "@earnestjs/model";

const STEP = 1;
const MAX = 3;
const LIMIT = 2;

const isHot = (temp: number) => temp >= LIMIT;

const raised = (temp: number) => {
	const next = temp + STEP;
	if (next > MAX) return MAX;
	return next;
};

export const Heater = m.model("Heater", {
	temp: m.int(0, 3).initial(0),
	heating: m.boolean().initial(true),
});

export const warm = m.action(Heater, "the element warms the room", {
	when: (state) => state.heating && state.temp < MAX,
	changes: (state) => ({ temp: raised(state.temp) }),
});

export const cut = m.action(Heater, "the thermostat cuts the power", {
	when: (state) => state.heating && isHot(state.temp),
	changes: () => ({ heating: false }),
});

export const cool = m.action(Heater, "the room cools", {
	when: (state) => !state.heating && state.temp > 0,
	changes: (state) => ({ temp: state.temp - STEP }),
});

export const resume = m.action(Heater, "the thermostat restores the power", {
	when: (state) => !state.heating && state.temp === 0,
	changes: () => ({ heating: true }),
});

export const capped = m.rule(Heater, "The temperature never passes the maximum", (state) => state.temp <= MAX);

export type State = m.Infer<typeof Heater>;
