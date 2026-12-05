import { m } from "@earnestjs/model";

export const Oven = m.model("Oven", {
	door: m.enum(["Closed", "Open"]).initial("Closed"),
	heat: m.enum(["Off", "On"]).initial("Off"),
});

export const open = m.action(Oven, "the cook opens the door", {
	when: (state) => state.door === "Closed",
	changes: () => ({ door: "Open" }),
});

export const close = m.action(Oven, "the cook closes the door", {
	when: (state) => state.door === "Open",
	changes: () => ({ door: "Closed" }),
});

export const start = m.action(Oven, "the cook starts the heat", {
	when: (state) => state.heat === "Off" && state.door === "Closed",
	changes: () => ({ heat: "On" }),
});

export const stop = m.action(Oven, "the cook stops the heat", {
	when: (state) => state.heat === "On",
	changes: () => ({ heat: "Off" }),
});

export const safe = m.rule(
	Oven,
	"The oven never heats with the door open",
	(state) => !(state.door === "Open" && state.heat === "On"),
);

export const closed = m.rule(
	Oven,
	"The door is closed whenever the heat is off",
	(state) => state.door === "Closed" || state.heat === "On",
);

export type State = m.Infer<typeof Oven>;
