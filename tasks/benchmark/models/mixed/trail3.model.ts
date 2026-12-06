import { m } from "@earnestjs/model";

const Stop = m.enum(["North", "South", "East"]);

export const Trail = m.model("Trail", {
	visited: m.sequence(Stop, { max: 3 }),
});

export const visit = m.action(Trail, "the walker visits a stop", {
	input: { stop: Stop },
	when: (state) => state.visited.size < 3,
	changes: (state, { stop }) => ({ visited: state.visited.push(stop) }),
});

export const undo = m.action(Trail, "the walker turns back", {
	when: (state) => state.visited.size > 0,
	changes: (state) => ({ visited: state.visited.pop() }),
});

export const counted = m.rule(Trail, "The walker has visited at most three stops", (state) => state.visited.size <= 3);
