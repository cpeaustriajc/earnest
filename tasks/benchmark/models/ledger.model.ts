import { m } from "@earnestjs/model";

const Letter = m.enum(["Bill", "Card", "Note"]);
const Tally = m.record({ a: m.int(0, 9), b: m.int(0, 9) });

export const Ledger = m.model("Ledger", {
	inbox: m.queue(Letter, { capacity: 5 }),
	tally: Tally.initial({ a: 0, b: 0 }),
});

export const deliver = m.action(Ledger, "a letter arrives", {
	input: { letter: Letter },
	when: (state) => !state.inbox.isFull,
	changes: (state, { letter }) => ({ inbox: state.inbox.send(letter) }),
});

export const read = m.action(Ledger, "the oldest letter is read", {
	when: (state) => !state.inbox.isEmpty,
	changes: (state) => ({ inbox: state.inbox.receive() }),
});

export const bumpA = m.action(Ledger, "the first count goes up", {
	when: (state) => state.tally.a < 9,
	changes: (state) => ({ tally: { ...state.tally, a: state.tally.a + 1 } }),
});

export const bumpB = m.action(Ledger, "the second count goes up", {
	when: (state) => state.tally.b < 9,
	changes: (state) => ({ tally: { ...state.tally, b: state.tally.b + 1 } }),
});

export const consistent = m.rule(
	Ledger,
	"The inbox is within its capacity and the counts are on their dials",
	(state) => state.inbox.size <= 5 && state.inbox.every((letter) => state.inbox.includes(letter)) && state.tally.a <= 9 && state.tally.b <= 9,
);

export type State = m.Infer<typeof Ledger>;
