import { m } from "@earnestjs/model";

export const Counter = m.model("Counter", {
	count: m.int(0, 3).initial(0),
});

export const increment = m.action(Counter, "the counter goes up by one", {
	when: (state) => state.count < 3,
	changes: (state) => ({ count: state.count + 1 }),
});

export const bounded = m.rule(Counter, "The count is never above three", (state) => state.count <= 3);

export const even = m.rule(Counter, "Twice the count is even", (state) => m.rem(state.count * 2, 2) === 0);

export const full = m.end(Counter, "The counter is full", (state) => state.count === 3);

export type State = m.Infer<typeof Counter>;
