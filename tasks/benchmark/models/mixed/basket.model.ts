import { m } from "@earnestjs/model";

const Item = m.enum(["Pen", "Ink", "Cap", "Pad"]);

export const Basket = m.model("Basket", {
	items: m.set(Item),
});

export const add = m.action(Basket, "an item goes in", {
	input: { item: Item },
	when: (state, { item }) => !state.items.has(item),
	changes: (state, { item }) => ({ items: state.items.add(item) }),
});

export const remove = m.action(Basket, "an item comes out", {
	input: { item: Item },
	when: (state, { item }) => state.items.has(item),
	changes: (state, { item }) => ({ items: state.items.delete(item) }),
});

export const counted = m.rule(Basket, "The basket holds at most four items", (state) => state.items.size <= 4);
