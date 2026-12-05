import { m } from "@earnestjs/model";

const States = m.enum([
  "on.low",
  "on.high",
  "off (on.last: on.low)",
  "off (on.last: on.high)",
  "on.low (on.last: on.low)",
  "on.high (on.last: on.high)",
  "on.high (on.last: on.low)",
]);

const UP_when = (state: State): boolean => {
  if (state.state === "on.low" && state.ticks === 0) return true;
  if (state.state === "on.low (on.last: on.low)" && state.ticks === 0) return true;
  return false;
};

const UP_next_state = (state: State): State["state"] => {
  if (state.state === "on.low (on.last: on.low)") return "on.high (on.last: on.low)";
  return "on.high";
};

const OFF_when = (state: State): boolean => {
  if (state.state === "off (on.last: on.low)") return false;
  if (state.state === "off (on.last: on.high)") return false;
  return true;
};

const OFF_next_state = (state: State): State["state"] => {
  if (state.state === "on.low") return "off (on.last: on.low)";
  if (state.state === "on.low (on.last: on.low)") return "off (on.last: on.low)";
  return "off (on.last: on.high)";
};

const ON_when = (state: State): boolean => {
  if (state.state === "off (on.last: on.low)") return true;
  if (state.state === "off (on.last: on.high)") return true;
  return false;
};

const ON_next_state = (state: State): State["state"] => {
  if (state.state === "off (on.last: on.high)") return "on.high (on.last: on.high)";
  return "on.low (on.last: on.low)";
};

const TICK_when = (state: State): boolean => {
  if (state.state === "off (on.last: on.low)" && state.ticks === 0) return true;
  if (state.state === "off (on.last: on.high)" && state.ticks === 0) return true;
  return false;
};

const fresh_holds = (state: State): boolean => {
  if (state.state === "on.high" && state.ticks === 1) return false;
  if (state.state === "on.high (on.last: on.high)" && state.ticks === 1) return false;
  if (state.state === "on.high (on.last: on.low)" && state.ticks === 1) return false;
  return true;
};

export const Dimmer = m.model("Dimmer", {
  state: States.initial("on.low"),
  ticks: m.int(0, 1).initial(0),
});

export const UP = m.action(Dimmer, "UP", {
  when: (state) => UP_when(state),
  changes: (state) => ({ state: UP_next_state(state) }),
});

export const OFF = m.action(Dimmer, "OFF", {
  when: (state) => OFF_when(state),
  changes: (state) => ({ state: OFF_next_state(state) }),
});

export const ON = m.action(Dimmer, "ON", {
  when: (state) => ON_when(state),
  changes: (state) => ({ state: ON_next_state(state) }),
});

export const TICK = m.action(Dimmer, "TICK", {
  when: (state) => TICK_when(state),
  changes: () => ({ ticks: 1 }),
});

export const fresh = m.rule(Dimmer, "The light is never high after a tick", (state) =>
  fresh_holds(state),
);

export type State = m.Infer<typeof Dimmer>;
