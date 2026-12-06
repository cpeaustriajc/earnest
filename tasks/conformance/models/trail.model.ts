import { m } from "@earnestjs/model";

const Stop = m.enum(["North", "South"]);

export const Trail = m.model("Trail", {
	visited: m.sequence(Stop, { max: 2 }),
});

export const visit = m.action(Trail, "the walker reaches a stop", {
	input: { stop: Stop },
	when: (state) => state.visited.size < 2,
	changes: (state, { stop }) => ({ visited: state.visited.push(stop) }),
});

export const back = m.action(Trail, "the walker forgets the newest stop", {
	when: (state) => !state.visited.isEmpty,
	changes: (state) => ({ visited: state.visited.pop() }),
});

export const skip = m.action(Trail, "the walker forgets the oldest stop", {
	when: (state) => !state.visited.isEmpty,
	changes: (state) => ({ visited: state.visited.shift() }),
});

export const ends = m.rule(
	Trail,
	"The first and last stops are the ones at each end",
	(state) =>
		(state.visited.isEmpty || state.visited.first === state.visited.get(0)) &&
		(state.visited.size < 2 || state.visited.last === state.visited.get(1)),
);

export const kept = m.rule(
	Trail,
	"Includes, every, some and filter see exactly the stops visited",
	(state) =>
		state.visited.every((stop) => state.visited.includes(stop)) &&
		(!state.visited.includes("North") || state.visited.some((stop) => stop === "North")) &&
		state.visited.filter((stop) => stop === "North").size <= state.visited.size &&
		m.sequenceOf("South", "North").last === "North",
);

export const ordered = m.rule(
	Trail,
	"North is never visited right after South",
	(state) => !(state.visited.size === 2 && state.visited.first === "South" && state.visited.last === "North"),
);

export type State = m.Infer<typeof Trail>;
