import { m } from "@earnestjs/model";

const Letter = m.enum(["Bill", "Card"]);

export const Mailbox = m.model("Mailbox", {
	inbox: m.queue(Letter, { capacity: 2 }),
});

export const deliver = m.action(Mailbox, "the postman delivers a letter", {
	input: { letter: Letter },
	when: (state) => !state.inbox.isFull,
	changes: (state, { letter }) => ({ inbox: state.inbox.send(letter) }),
});

export const read = m.action(Mailbox, "the owner reads the oldest letter", {
	when: (state) => !state.inbox.isEmpty,
	changes: (state) => ({ inbox: state.inbox.receive() }),
});

export const empty = m.action(Mailbox, "the owner empties a full inbox", {
	when: (state) => state.inbox.isFull,
	changes: (state) => ({ inbox: state.inbox.clear() }),
});

export const bills = m.rule(
	Mailbox,
	"A full inbox holds a card",
	(state) => state.inbox.size < 2 || state.inbox.some((letter) => letter === "Card"),
);

export const fronted = m.rule(
	Mailbox,
	"An inbox with letters has a head and includes each of them",
	(state) => (state.inbox.isEmpty || state.inbox.head !== null) && state.inbox.every((letter) => state.inbox.includes(letter)),
);

export type State = m.Infer<typeof Mailbox>;
