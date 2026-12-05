import { m } from "@earnestjs/model";

export const Upload = m.model("Upload", {
	call: m.request(),
	backoff: m.timer(),
	tries: m.retry({ max: 2 }),
});

export const send = m.action(Upload, "the app sends the file", {
	when: (state) => state.call.isIdle && state.backoff.isIdle,
	changes: (state) => ({ call: state.call.send() }),
});

export const succeed = m.action(Upload, "the server accepts the file", {
	when: (state) => state.call.isPending,
	changes: (state) => ({ call: state.call.succeed() }),
});

export const fail = m.action(Upload, "the server rejects the file", {
	when: (state) => state.call.isPending,
	changes: (state) => ({ call: state.call.fail() }),
});

export const wait = m.action(Upload, "the app backs off before another try", {
	when: (state) => state.call.hasFailed && state.tries.canRetry && state.backoff.isIdle,
	changes: (state) => ({ call: state.call.reset(), backoff: state.backoff.start(), tries: state.tries.again() }),
});

export const wake = m.action(Upload, "the backoff timer fires", {
	when: (state) => state.backoff.isRunning,
	changes: (state) => ({ backoff: state.backoff.fire() }),
});

export const rearm = m.action(Upload, "the app clears the fired timer", {
	when: (state) => state.backoff.hasFired,
	changes: (state) => ({ backoff: state.backoff.reset() }),
});

export const abort = m.action(Upload, "the user starts over while the app waits", {
	when: (state) => state.backoff.isRunning,
	changes: (state) => ({ backoff: state.backoff.cancel(), tries: state.tries.reset() }),
});

export const quiet = m.rule(
	Upload,
	"A settled call has no timer running",
	(state) => !state.call.isSettled || state.backoff.isIdle,
);

export const waiting = m.rule(
	Upload,
	"While the timer is not idle the call is idle",
	(state) => state.backoff.isIdle || state.call.isIdle,
);

export const counted = m.rule(
	Upload,
	"The tries never pass the maximum",
	(state) => state.tries.attempts <= 2 && (!state.tries.isExhausted || !state.tries.canRetry),
);

export const sent = m.end(Upload, "The file is uploaded", (state) => state.call.hasSucceeded);

export const spent = m.end(Upload, "Every try failed", (state) => state.call.hasFailed && state.tries.isExhausted);

export type State = m.Infer<typeof Upload>;
