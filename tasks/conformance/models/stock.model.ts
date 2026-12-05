import { m } from "@earnestjs/model";

const Item = m.enum(["Pen", "Ink"]);

export const Stock = m.model("Stock", {
	shelf: m.map(Item, m.int(1, 2)),
});

export const stock = m.action(Stock, "the clerk stocks one of an item", {
	input: { item: Item },
	when: (state, { item }) => !state.shelf.has(item),
	changes: (state, { item }) => ({ shelf: state.shelf.set(item, 1) }),
});

export const restock = m.action(Stock, "the clerk adds a second pen", {
	input: { item: Item },
	when: (state, { item }) => item === "Pen" && state.shelf.get(item) === 1,
	changes: (state, { item }) => ({ shelf: state.shelf.set(item, 2) }),
});

export const sell = m.action(Stock, "the clerk sells every one of an item", {
	input: { item: Item },
	when: (state, { item }) => state.shelf.has(item),
	changes: (state, { item }) => ({ shelf: state.shelf.delete(item) }),
});

export const counted = m.rule(
	Stock,
	"The shelf has one entry for each of its keys",
	(state) => state.shelf.size <= 2 && state.shelf.keys.size === state.shelf.size && m.mapOf(["Pen", 1]).get("Pen") === 1,
);

export const known = m.rule(
	Stock,
	"An item is on the shelf or has no count",
	(state) =>
		m.forall(Item, (item) => state.shelf.has(item) || state.shelf.get(item) === null) &&
		(state.shelf.isEmpty || m.exists(Item, (item) => state.shelf.has(item))),
);

export const single = m.rule(Stock, "No item is ever stocked twice over", (state) =>
	m.forall(Item, (item) => state.shelf.get(item) !== 2),
);

export type State = m.Infer<typeof Stock>;
