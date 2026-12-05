import { m } from "@earnestjs/model";

export const Grid = m.model("Grid", {
	x: m.int(0, 29).initial(0),
	y: m.int(0, 29).initial(0),
	z: m.int(0, 29).initial(0),
});

export const east = m.action(Grid, "the point moves east", {
	when: (state) => state.x < 29,
	changes: (state) => ({ x: state.x + 1 }),
});

export const north = m.action(Grid, "the point moves north", {
	when: (state) => state.y < 29,
	changes: (state) => ({ y: state.y + 1 }),
});

export const up = m.action(Grid, "the point moves up", {
	when: (state) => state.z < 29,
	changes: (state) => ({ z: state.z + 1 }),
});

export const inside = m.rule(Grid, "The point stays inside the grid", (state) => state.x + state.y + state.z <= 87);

export const corner = m.end(Grid, "The point is at the far corner", (state) => state.x === 29 && state.y === 29 && state.z === 29);

export type State = m.Infer<typeof Grid>;
