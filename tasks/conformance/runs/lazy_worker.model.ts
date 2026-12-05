import { m } from "@earnestjs/model";

export const LazyWorker = m.model("LazyWorker", {
	busy: m.boolean().initial(false),
	done: m.boolean().initial(false),
});

export const fidget = m.action(LazyWorker, "the worker looks busy, or stops looking busy", {
	when: (state) => !state.done,
	changes: (state) => ({ busy: !state.busy }),
});

export const finish = m.action(LazyWorker, "the worker finishes the job", {
	when: (state) => !state.done,
	changes: () => ({ done: true }),
});

export const over = m.end(LazyWorker, "The job is done", (state) => state.done);

export const finishes = m.eventually(LazyWorker, "The job gets done", {
	reaches: (state) => state.done,
});

export type State = m.Infer<typeof LazyWorker>;
