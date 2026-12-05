import { m } from "@earnestjs/model";

export const Clock = m.model("Clock", {
	skew: m.int(-10, 10).initial(0),
	hand: m.int(0, 2).initial(0),
	synced: m.boolean().initial(false),
});

export const tick = m.action(Clock, "the hand moves on", {
	changes: (state) => ({ hand: state.hand === 2 ? 0 : state.hand + 1 }),
});

export const sync = m.action(Clock, "the clock syncs with the server", {
	fair: true,
	when: (state) => !state.synced && state.skew <= 5,
	changes: () => ({ synced: true }),
});

export const behind = m.setup(Clock, "The clock runs 10 behind", { skew: -10 });

export const ahead = m.setup(Clock, "The clock runs 10 ahead", { skew: 10 });

export const close = m.rule(Clock, "The clock is at most 5 behind", (state) => state.skew >= -5);

export const syncs = m.eventually(Clock, "The clock syncs", {
	reaches: (state) => state.synced,
});

export const goesRound = m.witness(Clock, "Three ticks bring the hand back to the top", {
	steps: [tick, tick, tick],
	expect: (state) => state.hand === 0,
});

export const catchesUp = m.witness(Clock, "A clock behind can sync", {
	setup: behind,
	steps: [sync],
	expect: (state) => state.synced,
});

export const syncsAhead = m.witness(Clock, "A clock ahead can sync", {
	setup: ahead,
	steps: [sync],
	expect: (state) => state.synced,
});

export type State = m.Infer<typeof Clock>;
