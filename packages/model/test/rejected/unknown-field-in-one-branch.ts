import { m } from "@earnestjs/model";

const Press = m.enum(["keyboard", "virtual", "mouse"]);

export const Cart = m.model("Cart", {
  cta: m.enum(["Add", "Adding", "InCart"]).initial("Add"),
  pressBy: Press.optional().initial(null),
  seen: m.set(Press),
  count: m.int(0, 3).initial(0),
});

export const press = m.action(Cart, "the buyer presses Add", {
  changes: (state) => {
    if (state.count === 0) {
      return { cta: "Adding", basket: 1 };
    }
    return { cta: "Add" };
  },
});
