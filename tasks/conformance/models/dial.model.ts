import { m } from "@earnestjs/model";

export const Dial = m.model("Dial", {
	column: m.int(0, 5).initial(0),
	row: m.int(0, 5).initial(0),
});

export const east = m.action(Dial, "the dial turns east", {
	when: (state) => state.column < 5,
	changes: (state) => ({ column: state.column + 1 }),
});

export const north = m.action(Dial, "the dial turns north", {
	when: (state) => state.row < 5,
	changes: (state) => ({ row: state.row + 1 }),
});

export const near =m.rule(Dial, "The dial never reaches the far corner", (state) => !(state.column === 5 && state.row === 5));

export const far = m.end(Dial, "The dial is at the far corner", (state) => state.column === 5 && state.row === 5);

export const view = m.view(Dial, {
	title: "Dial",
	state: (state) => `x${state.column} y${state.row}`,
});

export type State = m.Infer<typeof Dial>;
