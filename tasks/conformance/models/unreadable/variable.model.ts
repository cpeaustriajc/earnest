import { m } from "@earnestjs/model";

export const Score = m.model("Score", {
	points: m.int(0, 3).initial(0),
});

export const gain = m.action(Score, "the player gains a point", {
	when: (state) => state.points < 3,
	changes: (state) => {
		const base = state.points;
		let next = base + 1;
		return { points: next };
	},
});

export const low = m.rule(Score, "The score is never above three", (state) => state.points <= 3);
