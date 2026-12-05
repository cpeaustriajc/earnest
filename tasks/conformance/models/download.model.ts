import { m } from "@earnestjs/model";

export const Download = m.model("Download", {
	phase: m.enum(["Idle", "Loading", "Done", "Failed"]).initial("Idle"),
	saved: m.boolean().initial(false),
});

export const start = m.action(Download, "the user starts the download", {
	when: (state) => state.phase === "Idle",
	changes: () => ({ phase: "Loading" }),
});

export const finish = m.action(Download, "the last byte arrives", {
	when: (state) => state.phase === "Loading",
	changes: () => ({ phase: "Done", saved: true }),
});

export const fail = m.action(Download, "the connection drops", {
	when: (state) => state.phase === "Loading",
	changes: () => ({ phase: "Failed" }),
});

export const whole = m.rule(Download, "Only a finished download is saved", (state) => !state.saved || state.phase === "Done");

export const done = m.end(Download, "The file is on disk", (state) => state.phase === "Done");

export type State = m.Infer<typeof Download>;
