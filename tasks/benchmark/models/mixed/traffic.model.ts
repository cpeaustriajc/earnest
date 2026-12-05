import { m } from "@earnestjs/model";

const Light = m.enum(["Red", "Green", "Amber"]);

export const Traffic = m.model("Traffic", {
	light: Light.initial("Red"),
	cars: m.int(0, 9).initial(0),
});

export const change = m.action(Traffic, "the light changes", {
	changes: (state) => ({
		light: state.light === "Red" ? "Green" : state.light === "Green" ? "Amber" : "Red",
	}),
});

export const pass = m.action(Traffic, "a car passes", {
	when: (state) => state.cars < 9,
	changes: (state) => ({ cars: state.cars + 1 }),
});

export const counted = m.rule(Traffic, "At most nine cars have passed", (state) => state.cars <= 9);
