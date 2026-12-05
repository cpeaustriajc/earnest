import { m } from "@earnestjs/model";

export const Counter = m.model("Counter", {
	n: m.int(0, 99).initial(0),
});

export const increment = m.action(Counter, "the counter goes up by one", {
	when: (state) => state.n < 99,
	changes: (state) => ({ n: state.n + 1 }),
});

export const bounded = m.rule(Counter, "The count is never above ninety-nine", (state) => state.n <= 99);

export const full = m.end(Counter, "The counter is full", (state) => state.n === 99);
