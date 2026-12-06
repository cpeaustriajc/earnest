import type { Declaration, Fields, StateOf } from "./declarations.ts";
import type { Model } from "./model.ts";

export {
  booleanOf as boolean,
  enumOf as enum,
  exists,
  forall,
  int,
  lock,
  map,
  oneOf,
  queue,
  record,
  request,
  retry,
  sequence,
  set,
  timer,
} from "./declarations.ts";
export { action, end, eventually, model, rule, setup, step, view, witness } from "./model.ts";
export { div, mapOf, rem, sequenceOf, setOf, some } from "./values.ts";

/**
 * The type a model's state has, or the type of a declaration's values:
 * `type State = m.Infer<typeof Cart>` and `type Press = m.Infer<typeof Press>`.
 */
export type Infer<Declared> =
  Declared extends Model<infer DeclaredFields extends Fields>
    ? StateOf<DeclaredFields>
    : Declared extends Declaration<infer Value, infer _In>
      ? Value
      : never;
