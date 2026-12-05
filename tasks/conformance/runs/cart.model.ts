import { m } from "@earnestjs/model";

export const Cart = m.model("Cart", {
	approved: m.boolean().initial(false),
	offers: m.boolean().initial(false),
	paid: m.boolean().initial(false),
});

export const approve = m.action(Cart, "the shop approves the cart", {
	when: (state) => !state.approved,
	changes: () => ({ approved: true }),
});

export const offer = m.action(Cart, "the cart offers checkout", {
	when: (state) => state.approved && !state.offers,
	changes: () => ({ offers: true }),
});

export const pay = m.action(Cart, "the buyer pays", {
	when: (state) => state.offers && !state.paid,
	changes: () => ({ paid: true }),
});

export const paidFor = m.end(Cart, "The cart is paid for", (state) => state.paid);

export const offered = m.eventually(Cart, "Once approved, the cart offers checkout", {
	after: (state) => state.approved,
	reaches: (state) => state.offers,
});

export const approvedSoon = m.eventually(Cart, "The cart is approved", {
	reaches: (state) => state.approved,
});

export type State = m.Infer<typeof Cart>;
