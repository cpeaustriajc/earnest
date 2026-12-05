import { m } from "@earnestjs/model";

const Press = m.enum(["keyboard", "virtual", "mouse"]);

export const AddToCartFocus = m.model("AddToCartFocus", {
  surface: m.enum(["results", "shortlist"]),
  cta: m.enum(["Add", "Adding", "InCart"]).initial("Add"),
  focus: m.enum(["Add", "InCart", "Heart", "Away", "Lost"]).initial("Add"),
  pressBy: Press.optional().initial(null),
  keyboardAdd: m.boolean().initial(false),
});

export const press = m.action(AddToCartFocus, "the buyer presses Add", {
  input: { by: Press },
  when: (state, { by }) => state.cta === "Add" && (by === "mouse" || state.focus === "Add"),
  changes: (_, { by }) => ({ cta: "Adding", pressBy: by, keyboardAdd: by === "keyboard" }),
});

export const focusLandsOnInCart = m.rule(
  AddToCartFocus,
  "After a keyboard add lands, focus is on In cart",
  (state) => state.pressBy !== "keyboard" || state.cta !== "InCart" || state.focus === "InCart",
);

export const inCart = m.end(
  AddToCartFocus,
  "The item is in the cart",
  (state) => state.cta === "InCart",
);

export const view = m.view(AddToCartFocus, {
  title: "Add to cart focus",
  state: (state) => `${state.cta}, focus on ${state.focus}`,
  group: (state) => state.surface,
  step: { press: "press Add" },
  colors: { broken: "#c62828" },
});

export type State = m.Infer<typeof AddToCartFocus>;
