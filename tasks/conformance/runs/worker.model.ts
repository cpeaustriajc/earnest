import { m } from "@earnestjs/model";

export const Worker = m.model("Worker", {
	busy: m.boolean().initial(false),
	done: m.boolean().initial(false),
});

export const fidget = m.action(Worker, "the worker looks busy, or stops looking busy", {
	when: (state) => !state.done,
	changes: (state) => ({ busy: !state.busy }),
});

export const finish = m.action(Worker, "the worker finishes the job", {
	fair: true,
	when: (state) => !state.done,
	changes: () => ({ done: true }),
});

export const over = m.end(Worker, "The job is done", (state) => state.done);

export const finishes = m.eventually(Worker, "The job gets done", {
	reaches: (state) => state.done,
});

export type State = m.Infer<typeof Worker>;
