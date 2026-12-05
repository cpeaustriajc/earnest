import { m } from "@earnestjs/model";

export const Turnstile = m.model("Turnstile", {
	gate: m.enum(["Locked", "Open"]).initial("Locked"),
	paid: m.boolean().initial(false),
});

export const pay = m.action(Turnstile, "the visitor pays", {
	when: (state) => !state.paid && state.gate === "Locked",
	changes: () => ({ paid: true }),
});

export const push = m.action(Turnstile, "the visitor pushes", {
	when: (state) => state.gate === "Locked",
	changes: () => ({ gate: "Open" }),
});

export const enter = m.action(Turnstile, "the visitor walks through", {
	when: (state) => state.gate === "Open",
	changes: () => ({ gate: "Locked", paid: false }),
});

export const locked = m.rule(
	Turnstile,
	"The gate stays locked until the visitor pays",
	(state) => state.gate === "Locked" || state.paid,
);

export type State = m.Infer<typeof Turnstile>;
