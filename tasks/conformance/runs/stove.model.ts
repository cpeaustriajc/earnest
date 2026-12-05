import { m } from "@earnestjs/model";

export const Stove = m.model("Stove", {
	heat: m.int(0, 2).initial(0),
	on: m.boolean().initial(false),
});

export const press = m.action(Stove, "the switch is pressed", {
	when: (state) => !state.on,
	changes: () => ({ on: true }),
});

export const warm = m.action(Stove, "the water warms up", {
	when: (state) => state.on && state.heat < 2,
	changes: (state) => ({ heat: state.heat + 1 }),
});

export const simmer = m.action(Stove, "the boiling water simmers on", {
	when: (state) => state.on && state.heat === 2,
	changes: () => ({ on: true }),
});

export const boils = m.eventually(Stove, "The water boils", {
	reaches: (state) => state.heat === 2,
});

export const switchesOff = m.eventually(Stove, "Once the water boils, the stove switches off", {
	after: (state) => state.heat === 2,
	reaches: (state) => !state.on,
});

export type State = m.Infer<typeof Stove>;
