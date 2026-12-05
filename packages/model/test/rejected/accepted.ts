import { m } from "@earnestjs/model";

const Press = m.enum(["keyboard", "virtual", "mouse"]);

export const Cart = m.model("Cart", {
  cta: m.enum(["Add", "Adding", "InCart"]).initial("Add"),
  pressBy: Press.optional().initial(null),
  seen: m.set(Press),
  count: m.int(0, 3).initial(0),
});

export const press = m.action(Cart, "the buyer presses Add", {
  changes: (state, { by }) => ({
    cta: "Adding",
    pressBy: by,
    seen: state.seen.add(by),
    count: state.count + 1,
  }),
  when: (state, { by }) => state.cta === "Add" && !state.seen.has(by),
  input: { by: Press },
});

export const counted = m.rule(Cart, "The count is never negative", (state) => state.count >= 0);

export const added = m.end(Cart, "The item is in the cart", (state) => state.cta === "InCart");

export const view = m.view(Cart, { title: "Cart", step: { press: "press Add" } });

export const land = m.action(Cart, "the item lands in the cart", {
  when: (state) => state.cta === "Adding",
  changes: () => ({ cta: "InCart" }),
});

export const addsByMouse = m.witness(Cart, "The buyer adds the item with the mouse", {
  steps: [m.step(press, { by: "mouse" }), land],
  expect: (state) => state.cta === "InCart" && state.pressBy === "mouse",
});

export const tap = m.action(Cart, "the buyer taps the cart", {
  fair: true,
  changes: (state) => ({ count: state.count === 3 ? 0 : state.count + 1 }),
});

export const full = m.setup(Cart, "The cart starts with three items", { count: 3, cta: "InCart" });

export const lands = m.eventually(Cart, "Once added, the item lands in the cart", {
  after: (state) => state.cta === "Adding",
  reaches: (state) => state.cta === "InCart",
});

export const emptied = m.witness(Cart, "A tap empties a full cart", {
  setup: full,
  steps: [tap],
  expect: (state) => state.count === 0,
});
