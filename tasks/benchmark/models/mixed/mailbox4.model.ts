import { m } from "@earnestjs/model";

const Letter = m.enum(["Bill", "Card"]);

export const Mailbox = m.model("Mailbox", {
	inbox: m.queue(Letter, { capacity: 4 }),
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

export const counted = m.rule(Mailbox, "The inbox holds at most four letters", (state) => state.inbox.size <= 4);
