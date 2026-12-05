import { m } from "@earnestjs/model";

export const Lift = m.model("Lift", {
	floor: m.int(0, 2),
	doors: m.boolean().initial(false),
});

export const up = m.action(Lift, "the lift goes up a floor", {
	when: (state) => !state.doors && state.floor < 2,
	changes: (state) => ({ floor: state.floor + 1 }),
});

export const down = m.action(Lift, "the lift goes down a floor", {
	when: (state) => !state.doors && state.floor > 0,
	changes: (state) => ({ floor: state.floor - 1 }),
});

export const open = m.action(Lift, "the doors open", {
	when: (state) => !state.doors,
	changes: () => ({ doors: true }),
});

export const shut = m.action(Lift, "the doors shut", {
	when: (state) => state.doors,
	changes: () => ({ doors: false }),
});

export const rides = m.witness(Lift, "The doors open and shut again on any floor", {
	steps: [open, shut],
	expect: (state) => !state.doors,
});

export const climbs = m.witness(Lift, "Two floors up reaches the top floor", {
	steps: [up, up],
	expect: (state) => state.floor === 2,
});

export const arrives = m.witness(Lift, "One floor up reaches the first floor", {
	steps: [up],
	expect: (state) => state.floor === 1,
});

export const grounded = m.witness(Lift, "The lift starts on the ground floor", {
	steps: [],
	expect: (state) => state.floor === 0,
});

export type State = m.Infer<typeof Lift>;
