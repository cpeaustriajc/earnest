import { m } from "@earnestjs/model";

export const Cart = m.model("Cart", {
	surface: m.enum(["results", "shortlist"]),
	cta: m.enum(["Add", "Adding", "InCart"]).initial("Add"),
	focus: m.enum(["Add", "InCart", "Lost"]).initial("Add"),
});

export const press = m.action(Cart, "the buyer presses Add", {
	when: (state) => state.cta === "Add",
	changes: () => ({ cta: "Adding" }),
});

export const land = m.action(Cart, "the add lands", {
	when: (state) => state.cta === "Adding",
	changes: (state) => ({ cta: "InCart", focus: state.surface === "results" ? "InCart" : "Lost" }),
});

export const focusLands = m.rule(
	Cart,
	"After an add lands, focus is on In cart",
	(state) => state.cta !== "InCart" || state.focus === "InCart",
);

export const inCart = m.end(Cart, "The item is in the cart", (state) => state.cta === "InCart");

export const view = m.view(Cart, {
	title: "Add to cart focus",
	state: (state) => `${state.cta}, focus on ${state.focus}`,
	group: (state) => state.surface,
	step: { press: "press Add" },
	colors: { broken: "#c62828" },
});

export type State = m.Infer<typeof Cart>;
