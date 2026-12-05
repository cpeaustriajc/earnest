import { m } from "@earnestjs/model";

const By = m.enum(["key", "mouse"]);

export const Panel = m.model("Panel", {
	open: m.boolean().initial(false),
	page: m.int(1, 3).initial(1),
	last: By.optional().initial(null),
});

export const open = m.action(Panel, "the reader opens the panel", {
	when: (state) => !state.open,
	changes: () => ({ open: true, page: 1 }),
});

export const more = m.action(Panel, "the reader shows the next page", {
	input: { by: By },
	when: (state) => state.open && state.page < 3,
	changes: (state, { by }) => ({ page: state.page + 1, last: by }),
});

export const close = m.action(Panel, "the reader closes the panel", {
	when: (state) => state.open,
	changes: () => ({ open: false }),
});

export const paged = m.rule(
	Panel,
	"A page past the first was reached with a key or the mouse",
	(state) => state.page === 1 || state.last !== null,
);

export const reopens = m.witness(Panel, "Open, show more, close, open: the panel opens on the first page", {
	steps: [open, m.step(more, { by: "mouse" }), close, open],
	expect: (state) => state.open && state.page === 1,
});

export const startsClosed = m.witness(Panel, "The panel starts closed", {
	steps: [],
	expect: (state) => !state.open,
});

export type State = m.Infer<typeof Panel>;
