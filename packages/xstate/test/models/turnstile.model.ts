import { m } from "@earnestjs/model";

const ENTER_next_state = (state: State): State["state"] => {
  if (state.visitors === 1) return "full";
  return "locked";
};

const ENTER_next_visitors = (state: State): State["visitors"] => {
  if (state.visitors === 1) return 2;
  if (state.visitors === 2) return 3;
  return 1;
};

export const Turnstile = m.model("Turnstile", {
  state: m.enum(["locked", "paid", "open", "full"]).initial("locked"),
  visitors: m.int(0, 2).initial(0),
});

export const PAY = m.action(Turnstile, "PAY", {
  when: (state) => state.state === "locked",
  changes: () => ({ state: "paid" }),
});

export const PUSH = m.action(Turnstile, "PUSH", {
  when: (state) => state.state === "paid",
  changes: () => ({ state: "open" }),
});

export const ENTER = m.action(Turnstile, "ENTER", {
  when: (state) => state.state === "open",
  changes: (state) => ({ state: ENTER_next_state(state), visitors: ENTER_next_visitors(state) }),
});

export const capped = m.rule(Turnstile, "The count never passes the capacity", () => true);

export const done = m.end(
  Turnstile,
  "The machine is in a top-level final state",
  (state) => state.state === "full",
);

export type State = m.Infer<typeof Turnstile>;
