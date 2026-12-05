import { m } from "@earnestjs/model";

export const Turnstile = m.model("Turnstile", {
  gate: m.enum(["locked", "open"]).initial("locked"),
  paid: m.boolean().initial(false),
  visitors: m.int(0, 3).initial(0),
});

export const pay = m.action(Turnstile, "the visitor pays", {
  when: (state) => !state.paid,
  changes: () => ({ paid: true }),
});

export const push = m.action(Turnstile, "the visitor pushes", {
  when: (state) => state.paid && state.visitors < 3,
  changes: (state) => ({ gate: "open", visitors: state.visitors + 1 }),
});

export const staysLocked = m.rule(
  Turnstile,
  "The gate stays locked until the visitor pays",
  (state) => state.gate === "locked" || state.paid,
);

export const full = m.end(
  Turnstile,
  "Three visitors went through",
  (state) => state.visitors === 3,
);

export type State = m.Infer<typeof Turnstile>;
