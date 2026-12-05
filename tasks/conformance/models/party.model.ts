import { m } from "@earnestjs/model";

const Guest = m.enum(["Ann", "Bob"]);

export const Party = m.model("Party", {
	inside: m.set(Guest),
});

export const arrive = m.action(Party, "a guest arrives", {
	input: { guest: Guest },
	when: (state, { guest }) => !state.inside.has(guest) && (guest === "Ann" || state.inside.has("Ann")),
	changes: (state, { guest }) => ({ inside: state.inside.add(guest) }),
});

export const leave = m.action(Party, "a guest leaves", {
	input: { guest: Guest },
	when: (state, { guest }) => state.inside.has(guest),
	changes: (state, { guest }) => ({ inside: state.inside.delete(guest) }),
});

export const algebra = m.rule(
	Party,
	"Union, intersection, difference and subset agree with membership",
	(state) =>
		state.inside.union(m.setOf("Ann")).has("Ann") &&
		state.inside.intersect(m.setOf("Ann")).size <= 1 &&
		state.inside.subtract(state.inside).isEmpty &&
		state.inside.isSubset(m.setOf("Ann", "Bob")),
);

export const members = m.rule(
	Party,
	"Every, some and filter see exactly the guests inside",
	(state) =>
		state.inside.every((guest) => state.inside.has(guest)) &&
		(state.inside.isEmpty || state.inside.some((guest) => guest === "Ann" || guest === "Bob")) &&
		state.inside.filter((guest) => guest === "Ann").size <= 1,
);

export const counted = m.rule(
	Party,
	"The size counts the guests inside",
	(state) =>
		m.forall(Guest, (guest) => !state.inside.has(guest) || state.inside.size >= 1) &&
		(m.exists(Guest, (guest) => !state.inside.has(guest)) || state.inside.size === 2) &&
		m.forall(state.inside, (guest) => guest === "Ann" || guest === "Bob"),
);

export const alone = m.rule(
	Party,
	"Ann and Bob are never inside together",
	(state) => !(state.inside.has("Ann") && state.inside.has("Bob")),
);

export type State = m.Infer<typeof Party>;
