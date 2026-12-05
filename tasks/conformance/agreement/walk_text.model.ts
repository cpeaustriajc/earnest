import { m } from "@earnestjs/model";

const Fruit = m.enum(["Pear", "Apple", "Fig"]);
const Name = m.oneOf(["b", "a", "B"]);

export const Shelf = m.model("Shelf", {
	n: m.int(0, 1).initial(0),
	fruit: m.set(Fruit).initial(m.setOf("Pear", "Fig", "Apple")),
	names: m.set(Name).initial(m.setOf("b", "a", "B")),
	stock: m.map(Fruit, m.int(0, 3)).initial(m.mapOf(["Pear", 1], ["Fig", 2], ["Apple", 3])),
	maybe: m.set(Name.optional()).initial(m.setOf("b", null, "a")),
});

export const open = m.action(Shelf, "the shelf is opened", {
	when: (state) => state.n === 0,
	changes: () => ({ n: 1 }),
});

export const shown = m.rule(Shelf, "The shelf is open", (state) => state.n === 1);

export const appleFirst = m.rule(Shelf, "Apple is the first fruit walked", (state) =>
	m.exists(state.fruit, (item) => item === "Apple" || m.div(6, state.n) > 1),
);

export const pearFirst = m.rule(Shelf, "Pear is the first fruit walked", (state) =>
	m.exists(state.fruit, (item) => item === "Pear" || m.div(6, state.n) > 1),
);

export const upperFirst = m.rule(Shelf, "The capital B is the first name walked", (state) =>
	m.exists(state.names, (item) => item === "B" || m.div(6, state.n) > 1),
);

export const lowerFirst = m.rule(Shelf, "The small b is the first name walked", (state) =>
	m.exists(state.names, (item) => item === "b" || m.div(6, state.n) > 1),
);

export const nullFirst = m.rule(Shelf, "The absent name is walked first", (state) =>
	m.exists(state.maybe, (item) => item === null || m.div(6, state.n) > 1),
);

export const aFirstOfSome = m.rule(Shelf, "The small a is walked before the small b", (state) =>
	m.forall(state.maybe, (item) => item === null || item === "a" || m.div(6, state.n) > 1),
);

export const done = m.end(Shelf, "The shelf is open", (state) => state.n === 1);
