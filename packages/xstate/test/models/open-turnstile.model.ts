import { m } from "@earnestjs/model";

export const OpenTurnstile = m.model("OpenTurnstile", {
  state: m.enum(["locked", "open"]).initial("locked"),
  paid: m.boolean().initial(false),
});

export const PAY = m.action(OpenTurnstile, "PAY", {
  when: (state) => state.state === "locked" && !state.paid,
  changes: () => ({ paid: true }),
});

export const PUSH = m.action(OpenTurnstile, "PUSH", {
  when: (state) => state.state === "locked",
  changes: () => ({ state: "open" }),
});

export const ENTER = m.action(OpenTurnstile, "ENTER", {
  when: (state) => state.state === "open",
  changes: () => ({ state: "locked", paid: false }),
});

export const locked = m.rule(
  OpenTurnstile,
  "The gate is never open unpaid",
  (state) => !(state.state === "open" && !state.paid),
);

export type State = m.Infer<typeof OpenTurnstile>;
