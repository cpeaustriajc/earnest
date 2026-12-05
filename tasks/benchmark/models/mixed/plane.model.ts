import { m } from "@earnestjs/model";

export const Plane = m.model("Plane", {
	x: m.int(0, 19).initial(0),
	y: m.int(0, 19).initial(0),
});

export const east = m.action(Plane, "the point moves east", {
	when: (state) => state.x < 19,
	changes: (state) => ({ x: state.x + 1 }),
});

export const north = m.action(Plane, "the point moves north", {
	when: (state) => state.y < 19,
	changes: (state) => ({ y: state.y + 1 }),
});

export const inside = m.rule(Plane, "The point stays inside the plane", (state) => state.x + state.y <= 38);

export const corner = m.end(Plane, "The point is at the far corner", (state) => state.x === 19 && state.y === 19);
