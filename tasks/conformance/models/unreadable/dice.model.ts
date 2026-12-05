import { m } from "@earnestjs/model";

export const Dice = m.model("Dice", {
	rolls: m.int(0, 2).initial(0),
});

export const roll = m.action(Dice, "the player rolls", {
	when: (state) => state.rolls < 2,

	changes: (state) => ({ rolls: Math.random() < 1 ? state.rolls + 1 : state.rolls }),
});

export const few = m.rule(Dice, "The player rolls at most twice", (state) => state.rolls <= 2);
