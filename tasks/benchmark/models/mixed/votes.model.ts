import { m } from "@earnestjs/model";

const Phase = m.enum(["Idle", "Voting", "Done"]);

export const Votes = m.model("Votes", {
	phase: Phase.initial("Idle"),
	yes: m.int(0, 3).initial(0),
	no: m.int(0, 3).initial(0),
});

export const open = m.action(Votes, "the chair opens the vote", {
	when: (state) => state.phase === "Idle",
	changes: () => ({ phase: "Voting" }),
});

export const voteYes = m.action(Votes, "a member votes yes", {
	when: (state) => state.phase === "Voting" && state.yes + state.no < 3,
	changes: (state) => ({ yes: state.yes + 1 }),
});

export const voteNo = m.action(Votes, "a member votes no", {
	when: (state) => state.phase === "Voting" && state.yes + state.no < 3,
	changes: (state) => ({ no: state.no + 1 }),
});

export const close = m.action(Votes, "the chair closes the vote", {
	when: (state) => state.phase === "Voting",
	changes: () => ({ phase: "Done" }),
});

export const few = m.rule(Votes, "At most three votes are cast", (state) => state.yes + state.no <= 3);

export const decided = m.end(Votes, "The vote is closed", (state) => state.phase === "Done");
