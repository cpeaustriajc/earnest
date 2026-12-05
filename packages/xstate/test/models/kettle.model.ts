import { m } from "@earnestjs/model";

const States = m.enum([
  "on.lid.shut, on.water.cold",
  "on.lid.open, on.water.cold",
  "on.lid.shut, on.water.hot",
  "broken",
  "on.lid.open, on.water.hot",
]);

const FILL_cups = m.int(1, 2);

const OPEN_when = (state: State): boolean => {
  if (state.state === "on.lid.shut, on.water.cold") return true;
  if (state.state === "on.lid.shut, on.water.hot") return true;
  return false;
};

const OPEN_next_state = (state: State): State["state"] => {
  if (state.state === "on.lid.shut, on.water.hot") return "on.lid.open, on.water.hot";
  return "on.lid.open, on.water.cold";
};

const SHUT_when = (state: State): boolean => {
  if (state.state === "on.lid.open, on.water.cold") return true;
  if (state.state === "on.lid.open, on.water.hot") return true;
  return false;
};

const SHUT_next_state = (state: State): State["state"] => {
  if (state.state === "on.lid.open, on.water.hot") return "on.lid.shut, on.water.hot";
  return "on.lid.shut, on.water.cold";
};

const FILL_when = (state: State, cups: m.Infer<typeof FILL_cups>): boolean => {
  if (
    state.state === "on.lid.open, on.water.cold" &&
    state.cups === 0 &&
    state.size === "small" &&
    cups === 1
  )
    return true;
  if (state.state === "on.lid.open, on.water.cold" && state.cups === 0 && state.size === "large")
    return true;
  if (
    state.state === "on.lid.open, on.water.cold" &&
    state.cups === 1 &&
    state.size === "large" &&
    cups === 1
  )
    return true;
  if (
    state.state === "on.lid.open, on.water.hot" &&
    state.cups === 0 &&
    state.size === "small" &&
    cups === 1
  )
    return true;
  if (state.state === "on.lid.open, on.water.hot" && state.cups === 0 && state.size === "large")
    return true;
  if (
    state.state === "on.lid.open, on.water.hot" &&
    state.cups === 1 &&
    state.size === "large" &&
    cups === 1
  )
    return true;
  return false;
};

const FILL_next_cups = (state: State, cups: m.Infer<typeof FILL_cups>): State["cups"] => {
  if (state.cups === 1) return 2;
  return cups;
};

const HEAT_when = (state: State): boolean => {
  if (state.state === "on.lid.shut, on.water.cold" && state.cups === 1) return true;
  if (state.state === "on.lid.shut, on.water.cold" && state.cups === 2) return true;
  if (state.state === "on.lid.open, on.water.cold") return true;
  return false;
};

const HEAT_next_state = (state: State): State["state"] => {
  if (state.state === "on.lid.open, on.water.cold") return "broken";
  return "on.lid.shut, on.water.hot";
};

const POUR_when = (state: State): boolean => {
  if (state.state === "on.lid.shut, on.water.hot") return true;
  if (state.state === "on.lid.open, on.water.hot") return true;
  return false;
};

const POUR_next_state = (state: State): State["state"] => {
  if (state.state === "on.lid.open, on.water.hot") return "on.lid.open, on.water.cold";
  return "on.lid.shut, on.water.cold";
};

const POUR_next_cups = (state: State): State["cups"] => {
  if (state.cups === 1) return 0;
  if (state.cups === 2) return 1;
  return -1;
};

export const Kettle = m.model("Kettle", {
  state: States.initial("on.lid.shut, on.water.cold"),
  cups: m.int(0, 2).initial(0),
  size: m.enum(["small", "large"]).initial("large"),
});

export const OPEN = m.action(Kettle, "OPEN", {
  when: (state) => OPEN_when(state),
  changes: (state) => ({ state: OPEN_next_state(state) }),
});

export const SHUT = m.action(Kettle, "SHUT", {
  when: (state) => SHUT_when(state),
  changes: (state) => ({ state: SHUT_next_state(state) }),
});

export const FILL = m.action(Kettle, "FILL", {
  input: { cups: FILL_cups },
  when: (state, input) => FILL_when(state, input.cups),
  changes: (state, input) => ({ cups: FILL_next_cups(state, input.cups) }),
});

export const HEAT = m.action(Kettle, "HEAT", {
  when: (state) => HEAT_when(state),
  changes: (state) => ({ state: HEAT_next_state(state) }),
});

export const POUR = m.action(Kettle, "POUR", {
  when: (state) => POUR_when(state),
  changes: (state) => ({ state: POUR_next_state(state), cups: POUR_next_cups(state) }),
});

export const shut = m.rule(
  Kettle,
  "The lid is shut while the water is hot",
  (state) => state.state !== "on.lid.open, on.water.hot",
);

export type State = m.Infer<typeof Kettle>;
