import { m } from "@earnestjs/model";

const Size = m.int(1, 2);

export const Pile = m.model("Pile", {
	height: m.int(0, 3).initial(0),
	waiting: m.set(Size),
});

export const stack = m.action(Pile, "the mover stacks what is waiting", {
	when: (state) => state.height < 2,
	changes: (state) => {
		for (const size of state.waiting) return { height: state.height + size };
		return { height: state.height };
	},
});

export const low = m.rule(Pile, "The pile is never above three", (state) => state.height <= 3);
