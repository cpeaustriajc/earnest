import { m } from "@earnestjs/model";

export const Kettle = m.model("Kettle", {
	phase: m.enum(["Cold", "Warm", "Hot", "Off"]).initial("Cold"),
});

export const heat = m.action(Kettle, "the kettle heats the water", {
	when: (state) => state.phase === "Cold",
	changes: () => ({ phase: "Warm" }),
});

export const boil = m.action(Kettle, "the water boils", {
	when: (state) => state.phase === "Warm",
	changes: () => ({ phase: "Hot" }),
});

export const unplug = m.action(Kettle, "someone unplugs the cold kettle", {
	when: (state) => state.phase === "Cold",
	changes: () => ({ phase: "Off" }),
});

export const stopped = m.end(Kettle, "A kettle that is hot or off is done", (state) => state.phase === "Hot" || state.phase === "Off");

export const boils = m.eventually(Kettle, "Every run comes to hot water", {
	reaches: (state) => state.phase === "Hot",
});

export const settles = m.eventually(Kettle, "Every run comes to a kettle that is hot or off", {
	reaches: (state) => state.phase === "Hot" || state.phase === "Off",
});

export const starts_cold = m.witness(Kettle, "The water starts cold", {
	steps: [],
	expect: (state) => state.phase === "Cold",
});

export const hot_at_once = m.witness(Kettle, "One heat makes the water hot", {
	steps: [heat],
	expect: (state) => state.phase === "Hot",
});
