import { m } from "@earnestjs/model";

const Worker = m.enum(["Ada", "Bo"]);

export const Printer = m.model("Printer", {
	tray: m.lock(),
	job: m.lock(Worker),
});

export const claim = m.action(Printer, "a worker claims the printer", {
	input: { worker: Worker },
	when: (state) => state.job.isFree,
	changes: (state, { worker }) => ({ job: state.job.acquire(worker) }),
});

export const load = m.action(Printer, "the worker loads the tray", {
	when: (state) => state.job.isHeld && state.tray.isFree,
	changes: (state) => ({ tray: state.tray.acquire() }),
});

export const print = m.action(Printer, "the page prints", {
	when: (state) => state.tray.isHeld,
	changes: (state) => ({ tray: state.tray.release(), job: state.job.release() }),
});

export const guarded = m.rule(
	Printer,
	"The tray is only held while a worker holds the printer",
	(state) => !state.tray.isHeld || state.job.isHeld,
);

export const owned = m.rule(
	Printer,
	"The holder is the worker who holds the printer",
	(state) =>
		m.forall(Worker, (worker) => !state.job.isHeldBy(worker) || state.job.holder === worker) &&
		(state.job.isHeld || state.job.holder === null),
);

export type State = m.Infer<typeof Printer>;
