import { m } from "@earnestjs/model";

const Item = m.record({ qty: m.int(1, 2) });

export const Basket = m.model("Basket", {
	chosen: Item.optional().initial({ qty: 1 }),
	total: m.int(0, 2).initial(0),
});

export const clear = m.action(Basket, "the buyer clears the choice", {
	when: (state) => state.chosen !== null,
	changes: () => ({ chosen: null }),
});

export const price = m.action(Basket, "the till prices the choice", {
	when: (state) => state.total === 0,
	changes: (state) => ({ total: m.some(state.chosen).qty }),
});

export const capped = m.rule(Basket, "The total is never above two", (state) => state.total <= 2);

export const settled = m.end(Basket, "Nothing is chosen", (state) => state.chosen === null);

export type State = m.Infer<typeof Basket>;
